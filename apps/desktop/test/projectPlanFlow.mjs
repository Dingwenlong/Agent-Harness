// Offline personal channel in a disposable app. The real disclosure view,
// project daemon, SQLite store and local tools run unchanged.
import assert from "node:assert/strict"
import { createHash } from "node:crypto"
import { copyFile, cp, mkdir, mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { basename, dirname, join, resolve } from "node:path"
import { setTimeout as delay } from "node:timers/promises"
import { build } from "esbuild"
import { _electron } from "playwright-core"

const parent = resolve(tmpdir())
const root = await mkdtemp(join(parent, "centaurus-project-plan-"))
const profile = join(root, "profile")
const dir = join(root, "apps", "desktop")
const material = join(root, "local-only.txt")
const localDraft = "仅保存在工作台的草稿"
const contents = "仅在本机读取的发布记录"
const report = {
  goal: "把我选择的文件整理成进展报告。",
  answer: JSON.stringify([["materials","*"],["report","进展报告"]]),
}
const checklist = {
  goal: "安排一场产品测试，列出准备步骤。",
  answer: JSON.stringify([["checklist","安排测试",["准备材料","核对清单"]]]),
}
const sha = text => createHash("sha256").update(text).digest("hex")

const channel = `
import { projectInput as fixtureInput } from "../projectPlan"
async function packageBinary(){
  if(app.isPackaged||!app.commandLine.hasSwitch("user-data-dir"))throw Error("not isolated")
  app.trace.opened++
  return "offline"
}
function attach(win,file,valid,textOwner) {
  let active=true
  const live=()=>active&&valid()
  const state={config:2,account:"ChatGPT 0001",model:"example",auth:"authorized",quota:"unknown",run:null}
  const {scenario,trace}=app
  const expected=fixtureInput(scenario.goal)
  const items=[]
  return {open:async()=>{},close:()=>{active=false},live,
    act:async()=>({auth_state:"authorized",configured:true,config_revision:2}),
    rpc:async(method,p={})=>{
      trace.calls.push({method,p})
      if(method==="text.status")return state
      if(method==="text.history")return {items}
      if(method==="text.send"){
        if(p.text!==expected||p.expected_config_revision!==state.config||items.length)throw "ERR_INVALID_REQUEST"
        const consent=await confirmText(textOwner(),{account:state.account,model:state.model,
          text:p.text,instructions:"只返回文本",seconds:120,maxBytes:65536},live)
        if(!consent)throw "ERR_PLAN_CANCELLED"
        trace.sent.push(p)
        items.push({id:p.id,text:p.text,answer:scenario.answer,created_at_ms:1000,
          model:state.model,account:state.account,status:"completed",outcome:"pending",input:3,output:5,total:8})
        return state
      }
      const item=items.find(i=>i.id===p.id)
      if(method==="text.review"&&item&&item.outcome==="pending"){
        item.outcome=p.accept?"accepted":"rejected"
        return state
      }
      if(method==="text.project_copy"&&item?.outcome==="accepted"){
        return {origin:item.id.repeat(2),text:item.text,answer:item.answer}
      }
      throw "ERR_INVALID_REQUEST"
    }}
}
`

async function prepare() {
  const bin = process.platform === "win32" ? "agent-daemon.exe" : "agent-daemon"
  const release = join(root, "target", "release")
  await mkdir(release, {recursive:true})
  await copyFile(resolve("../../target/release",bin),join(release,bin))
  await mkdir(dir,{recursive:true})
  await writeFile(material,contents)
  await cp("dist",join(dir,"dist"),{recursive:true})
  await writeFile(join(dir,"package.json"),JSON.stringify({name:"project-plan-offline",version:"1.0.0",main:"dist/main.cjs"}))
  let substituted=false
  await build({entryPoints:["electron/main.ts"],bundle:true,platform:"node",external:["electron"],
    outfile:join(dir,"dist","main.cjs"),plugins:[{name:"isolated-personal",setup(build){
      build.onLoad({filter:/[\\/]personal\.ts$/},async({path})=>{
        const source=await readFile(path,"utf8")
        const start=source.indexOf("async function packageBinary()")
        const end=source.indexOf("async function promptUsage(")
        assert(start>0 && end>start)
        substituted=true
        return {contents:source.slice(0,start)+channel+source.slice(end),loader:"ts"}
      })
    }}]})
  assert(substituted)
}

async function until(test,description) {
  const end=Date.now()+12000
  while(Date.now()<end){
    if(await test())return
    await delay(60)
  }
  assert.fail("Timed out waiting for "+description)
}

async function session(scenario,test){
  const app=await _electron.launch({executablePath:createRequire(import.meta.url)("electron"),
    args:[dir,"--user-data-dir="+profile,"--disable-gpu"],timeout:30000})
  try{
    const page=await app.firstWindow()
    page.setDefaultTimeout(12000)
    const errors=[]
    page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("external request")})
    page.on("pageerror",e=>errors.push(e.message))
    assert.equal(await app.evaluate(({app})=>app.getPath("userData")),profile)
    await app.evaluate(({app,dialog,BrowserWindow},args)=>{
      const win=BrowserWindow.getAllWindows()[0]
      app.scenario=args.scenario
      app.trace={sent:[],calls:[],prompts:[],picks:0,opened:0}
      dialog.showOpenDialog=async owner=>{
        if(owner!==win)throw Error("invalid picker")
        app.trace.picks++
        return {canceled:false,filePaths:[args.material]}
      }
      dialog.showMessageBox=async(owner,d)=>{
        if(owner!==win || d.defaultId!==0 || d.cancelId!==0 || d.buttons[0]!=="取消")throw Error("invalid prompt")
        app.trace.prompts.push(d)
        const response=app.allow===d.buttons[1]?1:0
        app.allow=null
        return {response}
      }
      win.focus()
    },{scenario,material})
    const click=name=>page.getByRole("button",{name,exact:true}).click()
    const allow=name=>app.evaluate(({app},name)=>{app.allow=name},name)
    const trace=()=>app.evaluate(({app})=>app.trace)
    const list=()=>page.evaluate(()=>window.harness.projects.list())
    const home=page.getByLabel("任务目标",{exact:true})
    await home.waitFor()
    await test({app,page,home,click,allow,trace,list})
    assert.deepEqual(errors,[])
  }finally{
    for(const w of app.windows().reverse())if(!w.isClosed())await w.close().catch(()=>{})
    await app.close()
  }
  assert.deepEqual((await readdir(profile)).filter(file=>file.startsWith("studio.sqlite3")),[])
}

async function plan({app,page,home,click,trace,list,allow},scenario,checkCancel=false){
  await home.fill(localDraft)
  await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].focus())
  await page.waitForFunction(()=>document.hasFocus())
  await click("ChatGPT 规划")
  await until(()=>app.evaluate(({BrowserWindow})=>{
    const win=BrowserWindow.getAllWindows()[0]
    const child=win.contentView.children[0]?.webContents
    return child&&!child.isLoadingMainFrame()&&child.session!==win.webContents.session&&!child.session.isPersistent()
  }),"isolated project planner")
  const view=(fn,...args)=>app.evaluate(({BrowserWindow},js)=>{
    const win=BrowserWindow.getAllWindows().find(w=>!w.isModal())
    const wc=win.contentView.children[0].webContents
    win.focus()
    wc.focus()
    return wc.executeJavaScript(js)
  },"("+fn.toString()+")(..."+JSON.stringify(args)+")")
  const press=name=>until(()=>view(label=>{
    const button=[...document.querySelectorAll("button")].find(b=>b.textContent===label&&!b.disabled)
    if(!button)return false
    button.click()
    return true
  },name),name)
  await until(()=>view(()=>document.querySelector('textarea[aria-label="本次输入"]')?.disabled===false),"project goal")
  assert.deepEqual(await view(()=>[window.personalText.surface,typeof window.harness,typeof window.require,
    document.querySelector("textarea").value]),["project","undefined","undefined",""])
  assert(!await view(draft=>document.body.innerText.includes(draft),localDraft))
  for(const [method,p] of [["send",{id:"d".repeat(32),text:localDraft,expected_config_revision:2}],
      ["saveProject",{id:"a".repeat(32),answer:scenario.answer}],["project_copy",{id:"b".repeat(32)}]]){
    assert.equal(await view(async(m,args)=>(await window.personalText.request(m,args)).error,method,p),"ERR_INVALID_REQUEST")
  }
  await view(goal=>{
    const field=document.querySelector("textarea")
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype,"value").set.call(field,goal)
    field.dispatchEvent(new Event("input",{bubbles:true}))
  },scenario.goal)
  const disclosed=await view(()=>document.querySelector(".compose .plan-raw pre").textContent)
  assert(disclosed.startsWith("Centaurus Project Plan v1\n")&&disclosed.endsWith(scenario.goal))
  assert(![localDraft,contents,basename(material)].some(value=>disclosed.includes(value)))
  async function send(accept){
    const next=app.waitForEvent("window",{timeout:10000})
    await press("核对并发送")
    const review=await next
    await review.waitForFunction(()=>document.getElementById("text")?.textContent)
    assert.equal(await review.locator("#text").textContent(),disclosed)
    assert.equal(await review.evaluate(()=>typeof window.personalText),"undefined")
    await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows().find(w=>w.isModal()).focus())
    await review.locator("#disclosure").evaluate(el=>{el.scrollTop=el.scrollHeight})
    await review.getByRole("button",{name:accept?"确认发送一次":"取消",exact:true}).click()
  }
  if(checkCancel){
    await send(false)
    await until(()=>view(()=>document.body.innerText.includes("已取消，未发送")),"cancelled disclosure")
    assert.equal((await trace()).sent.length,0)
    assert.equal(await view(()=>document.querySelector("textarea").value),scenario.goal)
  }
  await send(true)
  await until(()=>view(()=>document.body.innerText.includes("采纳回答")),"completed plan")
  assert(!await view(()=>document.body.innerText.includes("保存到个人项目")))
  await press("采纳回答")
  await allow("保存计划")
  await press("保存到个人项目")
  await page.locator(".project-plan").waitFor()
  const {calls,sent,prompts}=await trace()
  const [{id}]=sent
  assert.deepEqual(sent,[{id,text:disclosed,expected_config_revision:2}])
  const operations=calls.filter(c=>!["text.status","text.history","text.send"].includes(c.method))
  assert.deepEqual(operations,[{method:"text.review",p:{id,accept:true}},
    {method:"text.project_copy",p:{id}},{method:"text.project_copy",p:{id}}])
  assert.equal(calls.filter(c=>c.method==="text.send").length,checkCancel?2:1)
  assert.deepEqual(prompts.map(p=>p.buttons[1]),["保存计划"])
  assert(prompts[0].detail.includes(sha(scenario.answer)))
  const state=await list()
  const saved=state.plans.find(p=>p.goal===scenario.goal)
  assert(saved&&!saved.delivered&&saved.space===state.home)
  assert.equal(saved.hash,sha(scenario.answer))
  assert.equal(saved.answer,scenario.answer)
  assert(!("origin" in saved))
  return {space:saved.space,id:saved.id}
}

async function deliver({page,allow,click,list,trace},ref,expected,decision){
  await allow("仅执行这一次")
  await click("预览并执行")
  const result=page.locator(".project-detail")
  await result.getByText("待验收",{exact:true}).first().waitFor()
  const before=await list()
  const task=before.tasks.find(t=>t.id===ref.id)
  assert.equal(task.outcome,"pending")
  assert.equal(task.state,"completed")
  const saved=before.plans.find(p=>p.id===ref.id)
  assert(saved.delivered)
  const detail=await page.evaluate(ref=>window.harness.projects.detail(ref),ref)
  assert.equal(detail.plan.hash,saved.hash)
  assert.equal(detail.goal,saved.goal)
  assert.equal(detail.hash,sha(detail.output))
  assert(detail.output.includes(expected))
  assert.equal(detail.sources.length,saved.action==="report"?1:0)
  await allow(decision)
  await click(decision)
  const accepted=decision==="验收通过"
  await result.getByText(accepted?"已验收":"未采用",{exact:true}).first().waitFor()
  const receipt=await list()
  const prompts=(await trace()).prompts
  const replay=await page.evaluate(ref=>window.harness.projects.runPlan(ref,[]),ref)
  assert.equal(replay.id,ref.id)
  assert.equal(replay.hash,detail.hash)
  assert.equal(replay.outcome,accepted?"accepted":"rejected")
  assert.deepEqual(await list(),receipt)
  assert.deepEqual((await trace()).prompts,prompts)
}

try{
  await prepare()
  let ref
  await session(report,async ctx=>{
    ref=await plan(ctx,report,true)
    const {click,list,page,trace}=ctx
    const saved=await list()
    assert.equal(saved.tasks.length,0)
    await assert.rejects(page.evaluate(ref=>window.harness.projects.runPlan(ref,[{name:"fake",text:"forged"}]),ref))
    await assert.rejects(page.evaluate(ref=>window.harness.projects.runPlan({...ref,space:"0".repeat(32)},[]),ref))
    assert.equal((await trace()).picks,0)
    await click("选择文件")
    await click("预览并执行")
    await page.locator(".project-plan [role=status]").filter({hasText:"已取消执行"}).waitFor()
    const {prompts,sent}=await trace()
    assert.equal(prompts[1].buttons[1],"仅执行这一次")
    assert(prompts[1].detail.includes(basename(material))&&prompts[1].detail.includes(sha(contents).slice(0,12)))
    assert.equal(sent.length,1)
    assert.deepEqual(await list(),saved)
  })
  await session(null,async ctx=>{
    const {click,page,trace,list}=ctx
    await click("任务中心")
    await page.locator("button.project-plan-row").filter({hasText:"进展报告"}).click()
    await click("选择文件")
    await deliver(ctx,ref,contents,"验收通过")
    const {prompts,calls,picks,opened}=await trace()
    assert.equal(opened,0)
    assert.deepEqual(prompts.map(d=>d.buttons[1]),["仅执行这一次","验收通过"])
    assert.equal(picks,1)
    assert.deepEqual(calls,[])
    assert.equal((await list()).tasks.length,1)
    assert.equal(await readFile(material,"utf8"),contents)
  })
  await session(checklist,async ctx=>{
    const restored=await ctx.page.evaluate(ref=>window.harness.projects.runPlan(ref,[]),ref)
    assert.equal(restored.outcome,"accepted")
    const ref2=await plan(ctx,checklist)
    assert.notEqual(ref.id,ref2.id)
    await deliver(ctx,ref2,"- [ ] 准备材料\n- [ ] 核对清单","不采用")
    const {picks,sent,prompts}=await ctx.trace()
    assert.equal(picks,0)
    assert.equal(sent.length,1)
    assert.deepEqual(prompts.map(d=>d.buttons[1]),["保存计划","仅执行这一次","不采用"])
    assert.equal((await ctx.list()).tasks.length,2)
  })
  console.log("Offline project planning, disclosure, saved copy, cancellation, restart, report, checklist, review and replay passed")
}finally{
  if(dirname(root)===parent&&basename(root).startsWith("centaurus-project-plan-"))
    await rm(root,{recursive:true,maxRetries:5,retryDelay:200})
}
