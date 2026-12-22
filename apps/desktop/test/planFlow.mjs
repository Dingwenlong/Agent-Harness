// Offline only. Substitute the personal channel at build time in a disposable
// application. The production main process contains no fixture or test flag.
import assert from "node:assert/strict"
import { createRequire } from "node:module"
import { copyFile, cp, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises"
import { join, resolve } from "node:path"
import { tmpdir } from "node:os"
import { setTimeout as delay } from "node:timers/promises"
import { build } from "esbuild"
import { _electron } from "playwright-core"

const root=await mkdtemp(join(tmpdir(),"centaurus-plan-flow-"))
const profile=join(root,"profile")
const dir=join(root,"apps","desktop")
const release=join(root,"target","release")
const bin=process.platform==="win32"?"agent-daemon.exe":"agent-daemon"
const channel=`
import {planningInput} from "../workPlan"
async function packageBinary(){
  if(app.isPackaged||!app.commandLine.hasSwitch("user-data-dir"))throw Error("not isolated")
  return "isolated"
}
function attach(){
  let active=true
  const item={id:"f".repeat(32),text:planningInput("整理用户选择的资料，写一段简明介绍"),model:"offline",account:"isolated",
    status:"completed",outcome:"accepted",answer:JSON.stringify([["materials","*"],["report","本机项目摘要"],["draft","根据资料写一段简明介绍"]]),
    created_at_ms:1,input:0,output:0,total:0}
  return {open:async()=>{},close:()=>{active=false},live:()=>active,
    act:async()=>({auth_state:"authorized",configured:true,config_revision:2}),
    rpc:async(method)=>{
      app.testCalls.push(method)
      if(method==="text.status")return {config:2,account:item.account,model:item.model,auth:"authorized",quota:"unknown",run:null}
      if(method==="text.history")return {items:[item]}
      throw Error("outbound method refused")
    }}
}
`
let app
try {
  await mkdir(dir,{recursive:true})
  await mkdir(release,{recursive:true})
  await copyFile(resolve("../../target/release",bin),join(release,bin))
  await cp("dist",join(dir,"dist"),{recursive:true})
  await writeFile(join(dir,"package.json"),JSON.stringify({name:"plan-offline",version:"1.0.0",main:"dist/main.cjs"}))
  let substituted=false
  await build({entryPoints:["electron/main.ts"],bundle:true,platform:"node",external:["electron"],
    outfile:join(dir,"dist","main.cjs"),plugins:[{name:"isolated-personal",setup(build){
      build.onLoad({filter:/[\\/]personal\.ts$/},async ({path})=>{
        const source=await readFile(path,"utf8")
        const start=source.indexOf("async function packageBinary()")
        const end=source.indexOf("async function promptUsage(")
        assert(start>0&&end>start)
        substituted=true
        return {contents:source.slice(0,start)+channel+source.slice(end),loader:"ts"}
      })
    }}]})
  assert(substituted)
  app=await _electron.launch({executablePath:createRequire(import.meta.url)("electron"),
    args:[dir,"--user-data-dir="+profile,"--disable-gpu"],timeout:30000})
  const page=await app.firstWindow()
  page.setDefaultTimeout(10000)
  const errors=[]
  page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("external request")})
  page.on("pageerror",e=>errors.push(e.message))
  const click=name=>page.getByRole("button",{name,exact:true}).click()
  const state=()=>page.evaluate(()=>window.harness.command({op:"state"}))
  assert.equal(await app.evaluate(({app})=>app.getPath("userData")),profile)
  await app.evaluate(({app,dialog,BrowserWindow})=>{
    app.testCalls=[]
    app.prompts=[]
    const win=BrowserWindow.getAllWindows()[0]
    win.focus()
    dialog.showMessageBox=async(owner,d)=>{
      app.prompts.push(d)
      if(owner!==win||d.defaultId!==0||d.cancelId!==0)throw Error("invalid confirmation")
      const cancel=d.title==="Centaurus · 授权本机工具"&&app.prompts.length===2
      return {response:cancel?0:1,checkboxChecked:false}
    }
  })
  await click("选择画布")
  await click("启用画布")
  await page.locator(".ct-board").first().waitFor()
  await page.getByLabel("任务目标").fill("仅在工作台的草稿")
  await assert.rejects(page.evaluate(()=>window.harness.command({op:"run",kind:"todo",key:"wp1_forged",inputs:[],
    board:1,revision:1,title:"伪造计划"})))
  await assert.rejects(page.evaluate(()=>window.harness.command({op:"chief_start",task:{
    key:"wp2-r1-b1-o5",goal:"伪造迭代",board:1,revision:1,inputs:[2],atoms:[],required:[],max_chars:80,retries:0}})))
  const foreground=async()=>{
    await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].focus())
    await page.waitForFunction(()=>document.hasFocus())
  }
  await click("设置")
  await page.getByRole("tab",{name:"模型与授权"}).click()
  await click("Token Plan 授权")
  await foreground()
  await click("查看本机文本记录")
  await page.waitForFunction(()=>document.querySelector(".shell")?.inert)
  for(let tick=0;tick<120;tick++){
    if(await app.evaluate(({app,BrowserWindow})=>
      app.testCalls.includes("text.history")&&!!BrowserWindow.getAllWindows()[0].contentView.children.length))break
    await delay(75)
  }
  assert(await app.evaluate(({app})=>app.testCalls.includes("text.history")),"isolated history loaded")
  const press=async name=>{
    for(let i=0;i<160;i++){
      if(await app.evaluate(async({BrowserWindow},name)=>{
        const win=BrowserWindow.getAllWindows()[0]
        const wc=win.contentView.children[0]?.webContents
        if(!wc||wc.isLoadingMainFrame())return false
        win.focus()
        wc.focus()
        const code=(text)=>{
          const btn=[...document.querySelectorAll("button")].find(b=>b.textContent===text&&!b.disabled)
          if(!btn)return false
          btn.click()
          return true
        }
        return wc.executeJavaScript("("+code.toString()+")("+JSON.stringify(name)+")")
      },name))return
      await delay(55)
    }
    assert.fail("missing isolated action: "+name)
  }
  await press("保存到资料空间")
  await press("返回工作台")
  const dialog=page.getByRole("dialog",{name:"核对工作计划"})
  await dialog.waitFor()
  const run=dialog.getByRole("button",{name:"核对并执行"})
  assert(await run.isDisabled())
  await dialog.getByLabel("创意方向",{exact:true}).check()
  await foreground()
  await run.click()
  await dialog.getByText(/已取消授权/).waitFor()
  assert.equal((await state()).mode_tasks.length,0)
  await foreground()
  await run.click()
  await page.locator(".ct-decisions").getByText("待验收",{exact:true}).first().waitFor()
  const task=(await state()).mode_tasks[0]
  assert.equal(task.title,"本机项目摘要")
  assert.equal(task.outcome,"pending")
  assert.deepEqual(task.inputs,[2])
  assert.match(task.key,/^wp1_[0-9a-f]{64}$/)
  await page.getByText(/验收通过后，可根据结果/).waitFor()
  assert.equal(await page.getByRole("button",{name:"根据结果继续"}).count(),0)
  await click("验收通过")
  await page.locator(".ct-decisions").getByText("已验收",{exact:true}).first().waitFor()
  await click("根据结果继续")
  assert.equal(await page.getByLabel("交付目标").inputValue(),"根据资料写一段简明介绍")
  assert.equal(await page.getByLabel("最多返工").inputValue(),"2")
  assert(await page.getByRole("button",{name:"核对并启动"}).isDisabled())
  await page.getByText(/本机模型已停用/).waitFor()
  assert.equal((await state()).runs.length,0)
  await click("新建任务")
  assert.equal(await page.getByLabel("任务目标").inputValue(),"仅在工作台的草稿")
  const {prompts,calls}=await app.evaluate(({app})=>({prompts:app.prompts,calls:app.testCalls}))
  assert.deepEqual(prompts.map(d=>d.title),["Centaurus · 保存到资料空间","Centaurus · 授权本机工具","Centaurus · 授权本机工具","任务验收"])
  assert(prompts[1].detail.includes("创意方向")&&prompts[1].detail.includes("SHA-256"))
  assert(!JSON.stringify(prompts).includes("仅在工作台的草稿"))
  assert(calls.every(method=>["text.status","text.history"].includes(method)))
  assert.deepEqual(errors,[])
  console.log("Offline plan handoff, native cancellation, execution, evidence and acceptance passed")
}finally{
  if(app)await app.close()
  await rm(root,{recursive:true,maxRetries:5})
}
