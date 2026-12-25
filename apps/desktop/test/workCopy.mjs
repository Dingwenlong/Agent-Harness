// An isolated local workspace with an accepted synthetic answer. No personal
// process is opened and the fixture never supplies a renderer with a grant.
import assert from "node:assert/strict"
import { initializeDesktopProfile } from "./runtimeFixture.mjs"
import { spawnSync } from "node:child_process"
import { mkdir, mkdtemp, rm } from "node:fs/promises"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import { pathToFileURL } from "node:url"
import { build } from "esbuild"
import { _electron } from "playwright-core"

const scratch=await mkdtemp(join(tmpdir(),"centaurus-work-copy-"))
const profile=join(scratch,"profile")
const daemon=resolve("../../target/release",process.platform==="win32"?"agent-daemon.exe":"agent-daemon")
const id="d".repeat(32)
const answer="会议改到周五。<em>只保存为文本</em>"
const source={id,status:"completed",outcome:"accepted",answer,text:"仅供核对的问题",account:"test-only-account"}
const history=async()=>({items:[source]})
let app
try{
  await mkdir(profile)
  await initializeDesktopProfile(scratch, profile)
  const file=join(scratch,"copy.mjs")
  await build({entryPoints:["electron/tasks/workCopy.ts"],platform:"node",format:"esm",bundle:true,outfile:file})
  const {copyWorkAnswer:copy}=await import(pathToFileURL(file).href)
  let imports=0
  async function studio(cmd){
    if(cmd.op==="import"){
      imports++
      assert.equal(cmd.mime,"text/plain")
      assert.equal(Buffer.from(cmd.data,"base64").toString(),answer)
      assert(!JSON.stringify(cmd).includes(id))
    }
    const child=spawnSync(daemon,["workspace",join(profile,"studio.sqlite3")],{
      input:JSON.stringify(cmd)+"\n",encoding:"utf8",windowsHide:true,timeout:10000
    })
    assert.equal(child.status,0)
    const {ok,error}=JSON.parse(child.stdout)
    assert(!error,error)
    return ok
  }
  const yes=async detail=>{
    assert(!JSON.stringify(detail).includes(source.text))
    assert(!JSON.stringify(detail).includes(source.account))
    assert.equal(detail.excerpt,answer)
    return true
  }
  const live=()=>true
  const reject=async fn=>assert.rejects(fn,e=>e==="ERR_POLICY_CHANGED")
  for(const invalid of [{id:"0".repeat(32)},{status:"failed"},{outcome:"pending"},{outcome:"rejected"},
      {answer:null},{answer:"a\0b"},{answer:"a".repeat(65537)}]){
    await reject(()=>copy(id,async()=>({items:[{...source,...invalid}]}),live,yes,studio))
  }
  let valid=true
  await reject(()=>copy(id,history,()=>valid,async()=>{valid=false;return true},studio))
  let reads=0
  await reject(()=>copy(id,async()=>({items:[reads++?{...source,answer:"changed"}:source]}),live,yes,studio))
  assert.equal(await copy(id,history,live,async()=>false,studio),undefined)
  assert.equal(imports,0)
  const asset=await copy(id,history,live,yes,studio)
  assert(asset>0)
  assert.equal(await copy(id,history,live,yes,studio),asset)
  assert.equal(imports,1)
  const space="a".repeat(32)
  const other=await copy(id,history,live,yes,studio,undefined,space)
  assert.notEqual(other,asset)
  assert.equal((await studio({op:"state"})).assets.find(a=>a.id===other).space,space)
  assert.equal(await copy(id,history,live,yes,studio,undefined,space),other)
  assert.equal(await copy(id,history,live,yes,studio),asset)
  assert.equal(imports,2)
  const state=await studio({op:"state"})
  assert(!JSON.stringify(state).includes(source.text))
  assert(!JSON.stringify(state).includes(source.account))
  const board=state.boards[0].id
  const note=await studio({op:"note",name:"会议规则.md",text:"先确认时间，再发送通知。"})
  const atom=await studio({op:"propose",board,draft:{name:"会议规则",kind:"rule",source:note.result,
    body:"简报必须核对日期。",quote:"先确认时间",aliases:[],previous:null,requires:null}})
  await studio({op:"review_atom",board,id:atom.result,decision:"approve"})

  // The isolated renderer and modal are covered in workSurface.mjs. Here
  // substitute only the exit from that surface, using the actual asset id.
  app=await _electron.launch({executablePath:createRequire(import.meta.url)("electron"),
    args:[".","--user-data-dir="+profile,"--disable-gpu"],timeout:25000})
  const page=await app.firstWindow()
  page.setDefaultTimeout(10000)
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  const button=name=>page.getByRole("button",{name,exact:true})
  const click=name=>button(name).click()
  await click("选择画布")
  await page.locator(".choice-menu button").last().click()
  await app.evaluate(({app,ipcMain},fixture)=>{
    if(app.isPackaged||app.getPath("userData")!==fixture.profile)throw Error("isolated profile required")
    const model={display_name:"Test ChatGPT",slug:"test-chatgpt"}
    ipcMain.removeHandler("personal-models")
    ipcMain.handle("personal-models",()=>({custom:[],plan:{config_revision:1,selected:model,models:[model]}}))
    app.opened=[]
    ipcMain.removeHandler("personal-chat")
    ipcMain.handle("personal-chat",(_e,{action})=>{
      if(action==="prepare")return {delivery:{ticket:"c".repeat(32),granted:true,name:"测试项目",session:"12345678",instructions:"仅输出文本"}}
      app.opened.push(action)
      if(action==="send")return {running:true}
      if(action==="save")return {asset:fixture.asset}
      return {result:{kind:"text",status:"completed",body:fixture.answer,model:"test-chatgpt",
        outcome:action==="review"?"accepted":"pending",canSave:true}}
    })
  },{profile,asset,answer})
  await page.getByLabel("任务目标").fill("仅在本机的草稿")
  await click("添加资料")
  await page.getByRole("dialog").getByRole("button",{name:/创意方向/}).click()
  await click("完成")
  await click("选择画布")
  await click("不关联画布")
  assert.equal(await page.getByLabel("任务目标").inputValue(),"仅在本机的草稿")
  assert.equal(await page.locator(".ct-attachments").getByText(/创意方向/).count(),0)
  await click("选择模型")
  await page.locator(".model-row").filter({hasText:"Test ChatGPT"}).click()
  await page.getByLabel("任务目标").fill("单独核对一段文字")
  await click("发送")
  await click("采纳回答")
  await click("保存到资料库")
  await page.getByLabel("资料正文").filter({hasText:answer}).waitFor()
  assert.equal(await page.getByLabel("资料正文").locator("em").count(),0)
  await button("提炼知识").waitFor()
  await click("准备本机简报")
  await page.waitForFunction(()=>document.querySelector(".board-goal")?.value==="生成资料覆盖报告")
  const selection=page.locator(".picked p")
  assert.equal(await selection.count(),1)
  assert.match(await selection.innerText(),/v1/)
  const draft=await page.evaluate(()=>window.harness.command({op:"state"}))
  assert(draft.boards[0].scene.nodes.some(n=>n.id===asset))
  assert.deepEqual(draft.jobs,[])
  assert.deepEqual(draft.mode_tasks,[])
  // A saved answer can be re-selected, but prior knowledge and approvals
  // must never be attached to a project draft automatically.
  assert.doesNotMatch(await page.locator(".chief-body").innerText(),/简报必须核对日期|会议规则/)
  await click("任务记录")
  await page.locator(".unified-center").waitFor()
  assert.equal(await button("云端模型记录").count(),0)
  await click("新对话")
  await click("选择画布")
  await page.locator(".choice-menu button").last().click()
  // New sessions cannot inherit drafts or selected files from an earlier session.
  assert.equal(await page.getByLabel("任务目标").inputValue(),"")
  assert.equal(await page.locator(".ct-attachments").getByText(/创意方向/).count(),0)
  assert.deepEqual(await app.evaluate(({app})=>app.opened),["send","poll","review","save"])
  const result=await page.evaluate(()=>window.harness.command({op:"state"}))
  assert.deepEqual(result.jobs,[])
  assert.deepEqual(result.mode_tasks,[])
  assert.deepEqual(errors,[])
  console.log("Accepted text only, cancellation, evidence recheck, deduplication, draft isolation and explicit local source selection passed")
}finally{
  if(app)await app.close()
  await rm(scratch,{recursive:true,maxRetries:5})
}
