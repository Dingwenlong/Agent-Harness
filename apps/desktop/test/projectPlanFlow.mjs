// Offline personal channel in a disposable app. The real disclosure view,
// project daemon, SQLite store and local tools run unchanged.
import {isolated,initializeFixture,pairedDesktop} from "./runtimeFixture.mjs"
import assert from "node:assert/strict"
import { createHash,randomUUID } from "node:crypto"
import { copyFile, cp, mkdir, mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { basename, dirname, join, resolve } from "node:path"
import { setTimeout as delay } from "node:timers/promises"
import { build } from "esbuild"
import { _electron } from "playwright-core"

const parent = resolve(tmpdir())
const center=process.argv.includes("--center")
const root = await mkdtemp(join(parent, "centaurus-project-plan-"))
let profile = join(root, "profile")
let dir = join(root, "apps", "desktop"),paired
const material = join(root, "local-only.txt")
const duplicate = join(root, "local-copy.txt")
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
const multiple = {
  goal: "先核对两份资料，再合并重复项生成进展报告。",
  answer: JSON.stringify([["materials","*"],["report","合并进展报告"]]),
  steps: ["inspect","measure","dedupe","prepare","verify","finish"],
}
const interrupted = {
  ...multiple, goal:"核对并整理测试报告。", holdAt:2,
  answer:JSON.stringify([["materials","*"],["report","测试报告"]]),
}
const sha = text => createHash("sha256").update(text).digest("hex")

const channel = `
import { projectInput as fixtureInput } from "../../shared/projectPlan"
import {reflectionInput} from "../../shared/reflection"
async function packageBinary(){
  if(app.isPackaged!==${!!isolated}||!app.commandLine.hasSwitch("user-data-dir"))throw Error("not isolated")
  if(!app.trace)throw Error("fixture not ready")
  return "offline"
}
function attach(win,file,valid,textOwner,confirmLoop,daemon) {
  let active=true
  const live=()=>active&&valid()
  const state={config:2,account:"ChatGPT 0001",model:"example",auth:"authorized",quota:"unknown",run:null}
  const {scenario,trace}=app
  const expected=scenario&&(scenario.reflection?reflectionInput(scenario.goal):fixtureInput(scenario.goal))
  const items=[]
  // Composer reads the catalog on entry and on return. Track a work lease
  // separately, from its first non-catalog request until the channel closes.
  let context,working=false
  const work=()=>{
    if(!working){working=true;trace.scopes.push(context);trace.opened++}
    if(!scenario||!context)throw "ERR_SCOPE_INVALID"
  }
  return {open:async scope=>{context=scope},close:()=>{if(active&&working)trace.closed++;active=false},live,
    act:async action=>{
      work()
      if(action!=="status")throw "ERR_INVALID_REQUEST"
      return {auth_state:"authorized",configured:true,config_revision:2}
    },
    rpc:async(method,p={},permit,decide)=>{
      if(["plan.status","model.status","provider.list"].includes(method)){
        trace.metadata.push({method,p:structuredClone(p)})
        if(method==="plan.status")return {auth_state:state.auth,config_revision:state.config}
        if(method==="model.status")return {configured:true,config_revision:state.config,selected:{display_name:"Fixture",slug:state.model}}
        return {profiles:[]}
      }
      work()
      trace.calls.push({method,p:structuredClone(p)})
      if(method==="text.loop_run"){
        if(!scenario.steps||!live()||p.session!==context?.session||p.space!==context?.space)
          throw "ERR_INVALID_REQUEST"
        const ref={space:p.space,id:p.id}
        const task=(op,data={})=>daemon.tasks({op,...ref,...data})
        const source=await task("loop.source")
        if(p.hash!==source.hash||source.origin!==trace.sent[0].id.repeat(2))throw "ERR_POLICY_CHANGED"
        trace.grants.push({origin:source.origin,hash:p.hash})
        const choice=await confirmLoop({account:state.account,model:state.model,goal:scenario.goal,
          action:"report",maxCalls:6,seconds:600})
        if(!choice)throw "ERR_PLAN_CANCELLED"
        let current=await task("loop.start",{sources:p.sources,controlled:!!scenario.controlled})
        let stopped=false,paused=false
        app.control=async request=>{
          if(request.id!==p.id||request.space!==p.space)return request.op==="agent.progress"?null:false
          if(request.op==="agent.progress")return {stage:paused?"paused":"planning",facts:current.facts}
          if(request.op==="agent.hold"){
            await task("loop.mark",{stage:request.paused?"pause":"resume"})
            paused=request.paused
            return true
          }
          if(request.op==="agent.stop"){stopped=true;return true}
          throw "ERR_INVALID_REQUEST"
        }
        try{
          for(const [i,action] of scenario.steps.entries()){
            const step=i+1
            await task("loop.mark",{step,stage:"request"})
            if(scenario.controlled)await task("loop.mark",{stage:"sending"})
            trace.feedback.push(structuredClone(current))
            while((paused||scenario.holdAt===step)&&!stopped&&live())await new Promise(r=>setTimeout(r,30))
            if(stopped||!live()){
              trace.stopped.push(step)
              await task("loop.step",{action:"stop"})
              return null
            }
            if(!current.allowed.includes(action))throw "ERR_INVALID_REQUEST"
            await task("loop.mark",{step,stage:"completed"})
            while(scenario.controlled&&!stopped&&(await task("dispatch.inspect")).stage==="paused")await new Promise(r=>setTimeout(r,30))
            if(stopped){await task("loop.step",{action:"stop"});return null}
            current=await task("loop.step",{action})
            if(action==="finish")return current.task
          }
          throw "ERR_INVALID_REQUEST"
        }catch(error){
          trace.failure=String(error)
          throw error
        }finally{app.control=undefined}
      }
      if(method==="text.status")return state
      if(method==="text.delivery"){
        // Keep the next draft's read in flight while the previous answer is visible.
        if(scenario?.slowRefresh&&items.length&&!app.releaseRefresh)
          await new Promise(done=>{app.releaseRefresh=done})
        let permission
        try{permission=await daemon.tasks({op:"plan.permission",...context})}catch{throw "ERR_PROJECT_RULE"}
        return {...state,name:"合成项目",session:context.session.slice(0,8),granted:true,
          permit:permission,binding:"f".repeat(64),instructions:"只返回文本",seconds:120,maxBytes:65536}
      }
      if(method==="text.history")return {items:scenario.reflection?[...items,{id:"c".repeat(32),text:"ordinary message"}]:items}
      if(method==="text.send"){
        if(p.text!==expected||p.expected_config_revision!==state.config||items.length)throw "ERR_INVALID_REQUEST"
        const challenge={account:state.account,model:state.model,text:p.text,instructions:"只返回文本",seconds:120,maxBytes:65536}
        const consent=decide?decide("send",trace.mismatch?{...challenge,text:p.text+"!"}:challenge):await confirmText(textOwner(),challenge,live)
        if(!consent||!permit||!await permit())throw "ERR_PLAN_CANCELLED"
        trace.sent.push(p)
        trace.sendScopes.push(context)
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

// Bundled into the disposable main process only. Exercise the real project-create
// reply, main-process attachment, row resolution and renderer routing. Substitute
// the resident notification, progress and a delay before publishing the delivery.
function centerFixture(app,win,daemon,ipcMain){
  const [hash,space,session,id]=app.commandLine.getSwitchValue("tc04").split(",")
  const state=app.observation={lists:0,targets:[],created:[],opened:[],progress:0}
  const handle=ipcMain.handle.bind(ipcMain)
  ipcMain.handle=(name,fn)=>handle(name,async(event,input)=>{
    if(name==="project-list"&&input===undefined)state.lists++
    if(name==="project-open-session")state.opened.push(input.ref)
    const reply=await fn(event,input)
    if(name==="project-create")state.created=reply.spaces.map(({id,centerRef})=>({id,centerRef}))
    if(name==="project-list"&&input?.ref)state.targets.push(reply.ok)
    return reply
  })
  const tasks=daemon.tasks
  if(!hash){
    // Same project and title as the attached job, different session and root.
    app.enqueue=async({space,session,id,goal})=>{
      const generation=await tasks({op:"session.save",input:{space,id:session,generation:0,model:"auto",
        goal:"",kind:"",sources:[],message:{goal,response:"检查交付",edit:false}}})
      const draft={space,session,id,revision:1,generation,goal,mode:"work",action:"checklist",sources:[]}
      const {digest}=await tasks({op:"task.mode.preview",draft})
      await tasks({op:"task.mode.submit",draft,digest})
    }
    return
  }
  const load=win.loadFile.bind(win)
  win.loadFile=file=>load(file,{hash})
  daemon.tasks=async(cmd,sub)=>{
    if(cmd.op==="agent.progress"&&cmd.id===id&&cmd.space===space){
      state.progress++
      return app.settled?null:{stage:"planning",facts:[]}
    }
    const reply=await tasks(cmd,sub)
    if(cmd.op==="task_space_v1")return {...reply,active:{id,space,session}}
    if(cmd.op==="space.page"&&cmd.view!=="center"&&!app.settled)
      return {...reply,plans:reply.plans.map(p=>p.id===id&&p.space===space&&p.session===session?
        {...p,delivered:false}:p)}
    return reply
  }
}

async function prepare() {
  const bin = process.platform === "win32" ? "agent-daemon.exe" : "agent-daemon"
  if(isolated){
    paired=await pairedDesktop(root,profile)
    dir=paired.app
  }else{
    const release=join(root,"target","release")
    await mkdir(release,{recursive:true})
    await copyFile(resolve("../../target/release",bin),join(release,bin))
    await mkdir(dir,{recursive:true})
    await cp("dist",join(dir,"dist"),{recursive:true})
  }
  await writeFile(material,contents)
  await writeFile(duplicate,contents)
  await writeFile(join(dir,"package.json"),JSON.stringify({name:"project-plan-offline",version:"1.0.0",main:"dist/main.cjs"}))
  let substituted=false
  await build({entryPoints:["electron/main.ts"],bundle:true,platform:"node",external:["electron"],
    define:{__TASK_CENTER__:JSON.stringify(center)},
    outfile:join(dir,"dist","main.cjs"),plugins:[{name:"isolated-personal",setup(build){
      // Synthetic decisions use the same SQLite commands as the previous
      // offline suite. Only this disposable test bundle can drive the adapter.
      build.onLoad({filter:/[\\/]main\.ts$/},async({path})=>{
        const source=await readFile(path,"utf8")
        const entry="const daemon=startDaemon(firstProfile)"
        assert(source.includes(entry))
        return {loader:"ts",contents:source.replace(entry,entry+`
          const tasks=daemon.tasks
          daemon.tasks=(cmd,sub)=>cmd.op.startsWith("agent.")&&app.control?app.control(cmd):tasks(cmd,sub)
          ${center?";("+centerFixture.toString()+")(app,win,daemon,ipcMain)":""}
        `)}
      })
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
  if(center)await build({entryPoints:["web/app.tsx"],bundle:true,target:"chrome136",loader:{".svg":"dataurl"},
    outfile:join(dir,"dist","app.js"),define:{"process.env.NODE_ENV":'"production"',__APP_VERSION__:'"0.2.2"',__BUILD_LABEL__:'"Test"'}})
  await paired?.seal()
}

async function until(test,description) {
  const end=Date.now()+12000
  while(Date.now()<end){
    if(await test())return
    await delay(60)
  }
  assert.fail("Timed out waiting for "+description)
}

const onlyControlled=center||process.argv.includes("--controlled")
async function session(scenario,test,route){
  if(onlyControlled&&!scenario?.controlled)return
  const app=await _electron.launch({executablePath:paired?.exe??createRequire(import.meta.url)("electron"),
    args:[...(paired?[]:[dir]),"--user-data-dir="+profile,"--disable-gpu",
      ...(route?["--tc04="+[route.hash,route.space,route.session,route.id].join(",")]:[])],timeout:30000})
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
      app.trace={metadata:[],scopes:[],grants:[],feedback:[],stopped:[],sent:[],sendScopes:[],calls:[],prompts:[],picks:0,opened:0,closed:0}
      dialog.showOpenDialog=async owner=>{
        if(owner!==win)throw Error("invalid picker")
        app.trace.picks++
        return {canceled:false,filePaths:args.scenario?.steps?[args.material,args.duplicate]:[args.material]}
      }
      dialog.showMessageBox=async(owner,d)=>{
        if(owner!==win || d.defaultId!==0 || d.cancelId!==0 || d.buttons[0]!=="取消")throw Error("invalid prompt")
        app.trace.prompts.push(d)
        const response=app.allow===d.buttons[1]?1:0
        app.allow=null
        if(app.defer===d.buttons[1]){
          app.defer=null
          await new Promise(resolve=>{app.answer=()=>{app.answer=null;resolve()}})
        }
        return {response}
      }
      win.focus()
    },{scenario,material,duplicate})
    const click=async name=>{
      const button=page.getByRole("button",{name,exact:true})
      // Each write rechecks foreground ownership. The receipt can be visible
      // while the next delivery is still preparing. Wait before the one click.
      if(["授权并开始","发送","采纳回答","保存计划"].includes(name)){
        await until(async()=>{
          if(!await button.isVisible()||!await button.isEnabled())return false
          return await app.evaluate(({BrowserWindow})=>{
            const win=BrowserWindow.getAllWindows()[0]
            if(!win||win.isDestroyed()||!win.isVisible()||!win.isEnabled())return false
            if(!win.isFocused())win.focus()
            return win.isFocused()
          })&&await page.evaluate(()=>document.hasFocus())
        },"foreground and enabled button: "+name)
      }
      await button.click()
    }
    const allow=name=>app.evaluate(({app},name)=>{app.allow=name},name)
    const trace=()=>app.evaluate(({app})=>app.trace)
    const list=()=>page.evaluate(()=>window.harness.projects.list())
    const home=page.getByLabel("任务目标",{exact:true})
    await page.locator(route?'.task-center[aria-busy="false"] .tc-line':".ct-composer textarea:enabled").first().waitFor({timeout:45000})
    await test({app,page,home,click,allow,trace,list})
    assert.deepEqual(errors,[])
    for(const call of (await trace()).metadata)assert.deepEqual(call.p,{})
  }catch(error){
    // Retire the synthetic active notice even when an assertion fails, so
    // the packaged exit guard cannot keep the disposable process running.
    if(route){
      await app.evaluate(({app})=>{app.settled=true}).catch(()=>{})
      await app.windows()[0]?.evaluate(()=>window.harness.projects.list()).catch(()=>{})
    }
    throw error
  }finally{
    for(const w of app.windows().reverse())if(!w.isClosed())await w.close().catch(()=>{})
    await app.close()
  }
  assert.deepEqual((await readdir(profile)).filter(file=>file==="content"||file.startsWith("studio.sqlite3")),[])
}

async function plan({app,page,home,click,trace,list,allow},scenario,checkCancel=false){
  await home.fill(localDraft)
  await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].focus())
  await page.waitForFunction(()=>document.hasFocus())
  const model=page.locator(".model-list .model-row").filter({hasText:"Fixture"})
  const trigger=page.getByRole("button",{name:"选择模型",exact:true})
  await trigger.click()
  // Initial draft restoration can focus the composer and dismiss this menu.
  // Only reopen a dismissed picker. Never repeat a send or approval.
  await until(async()=>{
    if(await model.isVisible()){
      try{await model.click({timeout:600});return true}
      catch(error){if(error.name!=="TimeoutError")throw error}
    }
    if(await trigger.getAttribute("aria-expanded")==="false")await trigger.click()
    return false
  },"offline model picker")
  assert.equal((await trace()).sent.length,0)
  await home.fill(scenario.goal)
  if(scenario.noModel){
    await page.locator(".home-chat-hint").getByText(/此项目禁止/).waitFor()
    assert(await page.getByRole("button",{name:"发送",exact:true}).isDisabled())
    assert.equal((await trace()).calls.some(c=>c.method==="text.send"),false)
    return
  }
  await page.locator(".home-chat-hint").getByText(/自动 · 规划/).waitFor()
  if(checkCancel){
    await app.evaluate(({app})=>{app.trace.mismatch=true})
    await click("发送")
    await page.getByText(/已取消发送/).waitFor()
    assert.equal((await trace()).sent.length,0)
    assert.equal(await home.inputValue(),scenario.goal)
    await app.evaluate(({app})=>{app.trace.mismatch=false})
  }
  await click("发送")
  const accept=page.getByRole("button",{name:"采纳回答",exact:true})
  await accept.waitFor()
  if(scenario.slowRefresh){
    await until(()=>app.evaluate(({app})=>!!app.releaseRefresh),"next delivery pending")
    try{
      assert(await accept.isDisabled())
      assert(await page.getByRole("button",{name:"不采纳",exact:true}).isDisabled())
      assert(!(await trace()).calls.some(c=>c.method==="text.review"))
    }finally{
      await app.evaluate(({app})=>app.releaseRefresh())
    }
  }
  assert.equal(await page.locator("html[data-work-surface]").count(),0)
  const disclosed=(await trace()).sent[0].text
  assert(disclosed.startsWith("Centaurus Project Plan v1\n")&&disclosed.endsWith(scenario.goal))
  assert(![localDraft,contents,basename(material)].some(value=>disclosed.includes(value)))
  const save=page.getByRole("button",{name:"保存计划",exact:true})
  assert.equal(await save.count(),0)
  await click("采纳回答")
  // Arm the native dialog only once the review has returned to the renderer.
  // If review failed, report that boundary rather than timing out on save.
  const issue=page.locator('.project-error[role="alert"]').first()
  try{
    await save.or(issue).first().waitFor()
    if(await issue.isVisible())assert.fail(await issue.innerText())
  }catch(error){
    const methods=(await trace()).calls.map(c=>c.method)
    const focused=await page.evaluate(()=>document.hasFocus())
    throw new Error(`Review did not expose save (focused=${focused}, calls=${methods.join(",")}): ${error.message}`,{cause:error})
  }
  await allow("保存计划")
  await click("保存计划")
  await page.locator(".project-plan").waitFor()
  const {calls,sent,prompts,metadata}=await trace()
  const [{id}]=sent
  assert.deepEqual(sent,[{id,text:disclosed,expected_config_revision:2}])
  const catalog=["plan.status","model.status","provider.list"].map(method=>({method,p:{}}))
  assert.ok(metadata.length>=catalog.length)
  for(let i=0;i<metadata.length;i+=catalog.length)assert.deepEqual(metadata.slice(i,i+catalog.length),catalog)
  const operations=calls.filter(c=>!["text.status","text.history","text.send","text.delivery"].includes(c.method))
  assert.deepEqual(operations,[{method:"text.review",p:{id,accept:true}},
    {method:"text.project_copy",p:{id}},{method:"text.project_copy",p:{id}}])
  assert.equal(calls.filter(c=>c.method==="text.send").length,checkCancel?2:1)
  assert.deepEqual(prompts.map(p=>p.buttons[1]),["保存计划"])
  assert(prompts.at(-1).detail.includes(sha(scenario.answer)))
  const state=await list()
  const saved=state.plans.find(p=>p.goal===scenario.goal)
  assert(saved&&!saved.delivered&&saved.space===(scenario.space??state.home))
  // Reopening a draft may read its scope. Only this project's gesture sends.
  assert.deepEqual((await trace()).sendScopes,[{space:saved.space,session:saved.session}])
  assert.equal(saved.hash,sha(scenario.answer))
  assert.equal(saved.answer,scenario.answer)
  assert(!("origin" in saved))
  return {space:saved.space,id:saved.id}
}

async function deliver({app,page,allow,click,list,trace},ref,expected,decision,loop=false){
  await allow(loop?"允许本次执行":"仅执行这一次")
  await click(loop?"授权并开始":"预览并执行")
  const result=page.locator(".project-detail")
  const pending=result.getByText("待确认",{exact:true}).first()
  await pending.waitFor()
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
  if(!loop)assert.equal(detail.sources.length,saved.action==="report"?1:0)
  await allow(decision)
  const accepted=decision==="验收通过"
  await click(accepted?"满意，收下结果":"不满意")
  await result.getByText(accepted?"已完成":"未采用",{exact:true}).first().waitFor()
  const receipt=await list()
  const prompts=(await trace()).prompts
  const replay=await page.evaluate(ref=>window.harness.projects.runPlan(ref,[]),ref)
  assert.equal(replay.id,ref.id)
  assert.equal(replay.hash,detail.hash)
  assert.equal(replay.outcome,accepted?"accepted":"rejected")
  assert.deepEqual(await list(),receipt)
  assert.deepEqual((await trace()).prompts,prompts)
  return detail
}

const loopRuns=trace=>trace.calls.filter(c=>c.method==="text.loop_run").map(c=>c.p)
const progress=(page,ref)=>page.evaluate(r=>window.harness.projects.loopStatus(r),ref)

async function observeCenter({page,trace},goal,other=false){
  const before=await trace()
  await page.locator(".project-plan-footer").getByRole("button",{name:"驾驶舱",exact:true}).click()
  const view=page.locator('.task-center[aria-busy="false"]')
  const row=view.locator(other?'.tc-line[data-group="acceptance"]':".tc-line").filter({hasText:goal})
  await row.waitFor()
  assert.equal(await view.locator(".tc-line").count(),other?2:1)
  await view.getByText("执行页验收",{exact:true}).first().waitFor()
  assert.equal(await row.getAttribute("data-kind"),"task")
  assert.equal(await row.getAttribute("aria-disabled"),"true")
  assert.equal(await view.locator(".tc-scope,.tc-source,.dispatch-action,.ac-detail").count(),0)
  assert.equal(await view.getByRole("button",{name:/暂停执行|继续执行|停止执行|编辑消息/}).count(),0)
  await row.press("Enter")
  await view.locator(".tc-back").waitFor()
  const after=await trace()
  for(const key of ["sent","feedback","prompts","grants","calls"])assert.deepEqual(after[key],before[key])
  return row
}

async function openLoop(ctx,scenario){
  const ref=await plan(ctx,scenario)
  const {click,page,trace}=ctx
  // Switching mode must invalidate the earlier file selection.
  await click("选择文件")
  await click("多步自主执行")
  const start=page.getByRole("button",{name:"授权并开始",exact:true})
  await start.waitFor()
  assert(await start.isDisabled())
  await click("选择文件")
  await until(()=>start.isEnabled(),"fresh multi-step selection")
  assert.equal((await trace()).picks,2)
  return ref
}

function verifyFeedback(trace,scenario,approvals) {
  const {sent,prompts,opened,closed}=trace
  const consent=prompts.filter(p=>p.buttons[1]==="允许本次执行")
  assert.equal(consent.length,approvals)
  for(const prompt of consent){
    assert.equal(prompt.message,"允许 ChatGPT 根据每一步结果继续？")
    for(const fragment of [scenario.goal,basename(material),basename(duplicate),sha(scenario.answer),"6","10"])
      assert(prompt.detail.includes(fragment))
    assert(!prompt.detail.includes(contents))
  }
  assert.equal(sent.length,1)
  assert.equal(opened,closed)
  assert.equal(loopRuns(trace).length,approvals)
  assert(!trace.calls.some(c=>["text.loop_open","text.loop_step","text.loop_result"].includes(c.method)))
  for(const request of loopRuns(trace)){
    assert.deepEqual(Object.keys(request).sort(),["hash","id","session","sources","space"])
    assert.equal(request.hash,sha(scenario.answer))
    assert.equal(request.space,trace.scopes[0].space)
    assert.equal(request.session,trace.scopes[0].session)
  }
  assert.deepEqual(trace.grants,Array.from({length:approvals},()=>
    ({origin:sent[0].id.repeat(2),hash:sha(scenario.answer)})))
  const steps=trace.feedback
  assert.equal(steps.length,scenario.holdAt??scenario.steps.length)
  assert(steps.length<=6)
  for(const [i,step] of steps.entries()){
    assert.deepEqual(Object.keys(step).sort(),["allowed","facts"])
    assert(step.allowed.includes(scenario.steps[i])&&step.allowed.includes("stop"))
    assert(step.allowed.every(a=>[...scenario.steps,"stop"].includes(a)))
    assert.equal(new Set(step.allowed).size,step.allowed.length)
    assert.deepEqual(step.facts.map(f=>f.action),scenario.steps.slice(0,i))
    if(i)assert.deepEqual(step.facts.slice(0,-1),steps[i-1].facts)
    for(const fact of step.facts){
      assert.deepEqual(Object.keys(fact).sort(),["action","count","extra"])
      for(const n of [fact.count,fact.extra])assert(Number.isSafeInteger(n)&&n>=0&&n<=1048576)
    }
  }
  const feedback=JSON.stringify(steps)
  for(const privateValue of [material,basename(material),basename(duplicate),localDraft,contents,sha(contents),scenario.answer])
    assert(!feedback.includes(privateValue))
}

try{
  await prepare()
  let ref
  const slowReport={...report,slowRefresh:true}
  await session(slowReport,async ctx=>{
    ref=await plan(ctx,slowReport,true)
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
    await click("任务记录")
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
  let completed,stopped
  await session(multiple,async ctx=>{
    const {page,click,trace,list}=ctx
    completed=await openLoop(ctx,multiple)
    const saved=await list()
    // Decline first. No loop claim, tool or follow-up request can be created.
    await click("授权并开始")
    await page.locator(".project-plan [role=status]").filter({hasText:"已取消执行"}).waitFor()
    assert.deepEqual(await list(),saved)
    assert.equal(await progress(page,completed),null)
    const denied=await trace()
    assert.equal(loopRuns(denied).length,1)
    assert.deepEqual(denied.feedback,[])

    const detail=await deliver(ctx,completed,contents,"验收通过",true)
    const run=await trace()
    verifyFeedback(run,multiple,2)
    const steps=run.feedback
    assert.deepEqual(steps.at(-1).facts,[
      {action:"inspect",count:2,extra:1},
      {action:"measure",count:2,extra:2*Array.from(contents).length},
      {action:"dedupe",count:1,extra:1},
      {action:"prepare",count:detail.output.replace(/\n$/,"").split("\n").length,extra:Array.from(detail.output).length},
      {action:"verify",count:2,extra:2},
    ])
    assert.deepEqual(steps.at(-1).allowed,["finish","stop"])
    assert.deepEqual(detail.sources.map(s=>s.name),[basename(material),basename(duplicate)])
    assert.equal(detail.output.split(contents).length,2)
    for(const field of ["原始资料对应表","输入统计",basename(material),basename(duplicate)])assert(detail.output.includes(field))
    assert.match(detail.evidence,/ChatGPT 决策顺序.*归并正文.*核对结构和覆盖（2\/2）/)
    assert.equal(await progress(page,completed),null)
    assert.equal((await list()).tasks.length,saved.tasks.length+1)
    assert.equal((await page.evaluate(r=>window.harness.projects.runLoop(r,[]),completed)).hash,detail.hash)
    assert.deepEqual(await trace(),run)
  })
  await session(null,async({app,page,list,trace,click})=>{
    // Simulate only the reconnect and settlement notifications in this window.
    // The stored plan, observed console, and final delivery use the real daemon.
    const stored=await list()
    assert(stored.plans.some(p=>p.id===completed.id&&p.delivered))
    await app.evaluate(({ipcMain,app},{stored,id})=>{
      const attached={...stored,plans:stored.plans.map(p=>p.id===id?
        {...p,background:true,delivered:false}:p)}
      app.settled=false
      ipcMain.removeHandler("project-list")
      ipcMain.handle("project-list",()=>app.settled?stored:attached)
      ipcMain.removeHandler("project-loop-status")
      ipcMain.handle("project-loop-status",(_,ref)=>ref.id===id&&!app.settled?{stage:"planning",facts:[]}:null)
    },{stored,id:completed.id})
    await click("任务记录")
    await page.locator(".project-plan-row").filter({hasText:"后台任务"}).click()
    for(const settled of [false,true]){
      await page.locator(".project-loop-current").filter({hasText:"选择下一步"}).waitFor()
      await click("查看 Agent 控制台")
      await page.locator(".ac-row").filter({hasText:multiple.goal}).waitFor()
      if(settled)await app.evaluate(({app})=>{app.settled=true})
      await click("返回执行")
    }
    await page.locator(".project-detail .project-outcome.accepted").waitFor()
    assert.deepEqual((await trace()).calls,[])
    assert.deepEqual((await trace()).prompts,[])
  })
  const gated={...multiple,goal:"分步核对两份报告并整理进展。",controlled:true,holdAt:1}
  let attachedPlan,ordinary
  await session(gated,async ctx=>{
    const {page,click,trace,app,allow}=ctx
    if(center){
      await click("添加项目")
      await page.getByLabel("项目名称",{exact:true}).fill("执行页验收")
      await click("创建项目")
      await page.getByLabel("项目名称",{exact:true}).waitFor({state:"hidden"})
      const created=await app.evaluate(({app})=>app.observation.created)
      assert.equal(created.length,2)
      assert(created.every(p=>/^[a-f0-9]{32}$/.test(p.centerRef)&&p.id!==p.centerRef))
      const data=await ctx.list()
      gated.space=data.spaces.find(s=>s.name==="执行页验收").id
      assert.notEqual(gated.space,data.home)
      for(const project of data.spaces)
        assert.equal(created.find(s=>s.id===project.id)?.centerRef,project.centerRef)
    }
    const ref=await openLoop(ctx,gated)
    await allow("允许本次执行")
    await click("授权并开始")
    await until(async()=>(await trace()).feedback.length===1,"controlled model ticket")
    const authorized=await progress(page,ref)
    assert.equal(authorized.controlled,true)
    assert.deepEqual(Object.keys(authorized.dispatch).sort(),["action","token"])
    assert.equal(await page.evaluate(r=>window.harness.projects.holdLoop(r,true),ref),false)
    // Cancellation must not replace the open panel, even for one poll tick.
    await click("执行记录")
    const panel=await page.locator(".project-plan .turn-execution").elementHandle()
    // LANG-08. One request is still in flight. This isolated desktop has no
    // application-language grant, so each choice must remain window-local.
    if(isolated){
      const before=await trace()
      for(const language of ["en","zh-TW","zh-CN"]){
        const choice=await page.evaluate(language=>window.harness.locale({action:"choose",language}),language)
        assert.equal(choice.temporary,true)
        await page.waitForFunction(language=>document.documentElement.lang===language,language)
        assert(await panel.evaluate(el=>el.isConnected&&!!el.querySelector(".exec-log")))
        const current=await progress(page,ref)
        assert.equal(current.controlled,true)
        assert.equal(current.dispatch.action,"hold")
        const after=await trace()
        assert.deepEqual(after.calls,before.calls)
        assert.deepEqual(after.feedback,before.feedback)
        assert.deepEqual(after.prompts,before.prompts)
      }
    }
    const beforeCancel=(await trace()).prompts.length
    await click("暂停执行")
    await until(async()=>(await trace()).prompts.length===beforeCancel+1,"declined hold")
    await page.getByRole("button",{name:"暂停执行",exact:true}).waitFor()
    assert(await panel.evaluate(el=>el.isConnected&&!!el.querySelector(".exec-log")))
    assert.equal((await progress(page,ref)).dispatch.action,"hold")
    await page.locator(".project-plan .goal-message").hover()
    await click("编辑消息")
    await until(async()=>(await trace()).prompts.length===beforeCancel+2,"declined edit hold")
    await page.getByRole("button",{name:"编辑消息",exact:true,disabled:false}).waitFor()
    assert.equal(await page.locator(".goal-editor").count(),0)
    assert(await panel.evaluate(el=>el.isConnected&&!el.parentElement.querySelector('[role="alert"]')))
    await panel.dispose()
    await allow("暂停执行")
    await click("暂停执行")
    await page.locator(".project-loop-current").filter({hasText:"暂停中"}).waitFor()
    await app.evaluate(({app})=>{app.scenario.holdAt=2})
    await page.locator(".project-loop-current").filter({hasText:"已暂停"}).waitFor()
    await page.getByRole("button",{name:"规划助手 · 已暂停"}).waitFor()
    assert.equal((await trace()).feedback.length,1)
    if(center){
      const observed=await observeCenter(ctx,gated.goal)
      assert.equal(await observed.getAttribute("data-stage"),"paused")
      await click("返回执行")
      await page.locator(".project-loop-current").filter({hasText:"已暂停"}).waitFor()
      assert.equal((await progress(page,ref)).dispatch.action,"release")
      await allow("继续执行")
      await click("继续执行")
      await until(async()=>(await trace()).feedback.length===2,"original decision resumed once")
      await app.evaluate(({app})=>{app.scenario.holdAt=0})
      await page.locator(".project-detail .project-outcome.pending").waitFor()
      const run=await trace()
      assert.equal(run.feedback.length,6)
      assert.equal(loopRuns(run).length,1)
      assert.deepEqual(run.feedback.at(-1).facts.map(f=>f.action),gated.steps.slice(0,-1))
      const after=await ctx.list()
      assert.equal(after.tasks.filter(t=>t.id===ref.id).length,1)
      const plan=after.plans.find(p=>p.id===ref.id&&p.space===ref.space)
      assert(plan.delivered)
      assert.equal(plan.session,await page.evaluate(async r=>(await window.harness.projects.detail(r)).session,ref))
      attachedPlan={...ref,session:plan.session}
      const key=()=>randomUUID().replaceAll("-","")
      ordinary={space:ref.space,session:key(),id:key()}
      await app.evaluate(({app},input)=>app.enqueue(input),{...ordinary,goal:gated.goal})
      return
    }
    await click("查看 Agent 控制台")
    const row=page.locator(".ac-row").filter({hasText:gated.goal})
    await row.click()
    await allow("继续执行")
    await click("继续执行")
    await until(async()=>(await trace()).feedback.length===2,"original decision resumed once")
    await row.getByText("等待模型回执",{exact:true}).waitFor()
    // Let the original plan settle step 2 and reserve step 3 while the
    // native confirmation is outstanding. This emits real progress frames.
    await row.click()
    const evidence=page.locator(".ac-detail")
    await evidence.getByText("2 / 6",{exact:true}).waitFor()
    await page.locator(".ac-context").getByText(/实时更新/).waitFor()
    const button=await evidence.locator(".dispatch-action").elementHandle()
    await allow("暂停执行")
    await app.evaluate(({app})=>{app.defer="暂停执行"})
    await click("暂停执行")
    await until(()=>app.evaluate(({app})=>!!app.answer),"pending console hold")
    await app.evaluate(({app})=>{app.scenario.holdAt=3})
    await until(async()=>{
      const run=await trace()
      assert.equal(run.failure,undefined)
      return run.feedback.length===3
    },"third controlled request")
    await evidence.getByText("3 / 6",{exact:true}).waitFor()
    assert(await button.evaluate(el=>el.isConnected&&el.disabled&&el.textContent.includes("核对中")))
    await button.dispose()
    await app.evaluate(({app})=>app.answer())
    await row.getByText("暂停中",{exact:true}).waitFor()
    await app.evaluate(({app})=>{app.scenario.holdAt=4})
    await row.getByText("已暂停",{exact:true}).waitFor()
    assert.equal((await trace()).feedback.length,3)
    await click("返回执行")
    assert.deepEqual((await progress(page,ref)).facts.map(f=>f.action),["inspect","measure"])
    await allow("继续执行")
    await click("继续执行")
    await until(async()=>(await trace()).feedback.length===4,"resume after progress")
    await app.evaluate(({app})=>{app.scenario.holdAt=0})
    await page.locator(".project-detail .project-outcome.pending").waitFor()
    assert.equal((await trace()).feedback.length,6)
    assert.equal(loopRuns(await trace()).length,1)
  })
  if(center)for(const hash of ["tasks","console"])await session(gated,async ctx=>{
    const {page,app,trace,click}=ctx
    const state=()=>app.evaluate(({app})=>app.observation)
    const view=page.locator('.task-center[aria-busy="false"]')
    const rows=view.locator('.tc-line[data-kind="task"]').filter({hasText:gated.goal})
    assert.equal(await page.evaluate(()=>location.hash),"")
    assert.equal(await rows.count(),2)
    assert.equal(await view.locator(".tc-scope").inputValue()==="all",hash==="tasks")
    const initial=await state()
    assert.equal(initial.lists,0)
    assert.deepEqual(initial.opened,[])
    assert(initial.progress>0)
    if(hash==="tasks"){
      await rows.and(page.locator('[data-stage="queued"]')).click()
      await page.locator(".project-detail").waitFor()
      const {targets,lists}=await state()
      assert.equal(lists,0)
      assert.equal(targets.length,1)
      assert.equal(targets[0].id,ordinary.id)
      assert.equal(targets[0].session,ordinary.session)
      assert(!targets[0].background)
      await page.locator(".project-detail .detail-navigation button").first().click()
    }
    await rows.and(page.locator('[data-group="acceptance"]')).click()
    for(const settled of [false,true]){
      await page.locator(".project-loop-current").filter({hasText:"选择下一步"}).waitFor()
      const {targets,opened}=await state()
      const target=targets.at(-1)
      assert.equal(target.kind,"task")
      assert.equal(target.background,true)
      for(const key of ["space","session","id"])assert.equal(target[key],attachedPlan[key])
      assert.deepEqual(opened.at(-1),{space:attachedPlan.space,id:attachedPlan.session})
      await observeCenter(ctx,gated.goal,true)
      if(settled)await app.evaluate(({app})=>{app.settled=true})
      await click("返回执行")
    }
    await page.locator(".project-detail .project-outcome.pending").waitFor()
    assert.equal(loopRuns(await trace()).length,0)
    assert.equal((await trace()).prompts.length,0)
  },{hash,...attachedPlan})
  await session({...interrupted,holdAt:1},async ctx=>{
    const {page,click,allow,trace,list}=ctx
    stopped=await openLoop(ctx,interrupted)
    const original=await list()
    await allow("允许本次执行")
    await click("授权并开始")
    // Hold at the first receipt until the real subscription and detail are installed.
    await until(async()=>(await trace()).feedback.length===1,"first decision")
    await click("查看 Agent 控制台")
    const consolePage=page.locator(".agent-console")
    const active=consolePage.locator(".ac-row").filter({hasText:interrupted.goal})
    await active.getByText("等待模型回执",{exact:true}).waitFor()
    await consolePage.getByText(/实时更新/).waitFor()
    await active.click()
    await consolePage.getByText("1 / 6",{exact:true}).waitFor()
    const oldStep=await consolePage.locator(".ac-detail li").first().elementHandle()
    await ctx.app.evaluate(({app})=>{app.scenario.holdAt=2})
    await until(async()=>(await trace()).feedback.length===2,"second decision")
    const state=await progress(page,stopped)
    assert.equal(state.stage,"planning")
    assert.deepEqual(state.facts,[{action:"inspect",count:2,extra:1}])
    await consolePage.getByText("2 / 6",{exact:true}).waitFor()
    assert(await oldStep.evaluate(el=>el.isConnected),"incremental re-read unmounted the evidence")
    await oldStep.dispose()
    assert.equal(await consolePage.locator(".ac-detail li").count(),3)
    assert(!((await consolePage.innerText()).includes(contents)))
    await click("关闭执行详情")
    await click("返回执行")
    assert.deepEqual(await progress(page,stopped),state)
    assert.equal((await trace()).feedback.length,2)
    // The initial run has the same explicit controls as a reattached job.
    // An edit must never take ownership of a manual pause.
    await click("暂停执行")
    await page.getByRole("button",{name:"继续执行",exact:true}).waitFor()
    assert.equal((await progress(page,stopped)).stage,"paused")
    assert(await page.getByRole("button",{name:"编辑消息",exact:true}).isDisabled())
    // Development hides to tray. The Windows package asks about background
    // authority first. Cancel must keep this exact owner and paused job.
    await ctx.app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].close())
    if(paired){
      await until(async()=>(await trace()).prompts.at(-1)?.title==="退出 Centaurus","background choice")
      const prompt=(await trace()).prompts.at(-1)
      assert.deepEqual(prompt.buttons,["取消","继续任务并退出","停止任务并退出"])
      assert.match(prompt.detail,/暂停中的任务不会自行恢复/)
      assert.equal((await progress(page,stopped)).stage,"paused")
      assert.equal(loopRuns(await trace()).length,1)
      assert(await ctx.app.evaluate(({BrowserWindow})=>{
        const win=BrowserWindow.getAllWindows()[0]
        if(!win.isVisible()||win.isMinimized())return false
        win.hide()
        return true
      }))
    }
    await until(()=>ctx.app.evaluate(({BrowserWindow})=>{
      const win=BrowserWindow.getAllWindows()[0]
      return !!win&&!win.isDestroyed()&&(!win.isVisible()||win.isMinimized())
    }),"background window")
    await ctx.app.evaluate(({app})=>{app.emit("second-instance")})
    await page.waitForFunction(()=>document.hasFocus())
    assert.equal((await progress(page,stopped)).stage,"paused")
    assert.equal((await trace()).feedback.length,2)
    await click("继续执行")
    await page.getByRole("button",{name:"暂停执行",exact:true}).waitFor()
    assert.deepEqual(await progress(page,stopped),state)
    assert.equal(loopRuns(await trace()).length,1)
    assert.equal(await progress(page,completed),null)
    assert.equal(await page.evaluate(r=>window.harness.projects.stopLoop(r),completed),false)
    await page.locator(".goal-message").hover()
    await click("编辑消息")
    const editor=page.getByLabel("编辑最后一条消息")
    assert.equal(await editor.inputValue(),interrupted.goal)
    assert.equal(await page.getByRole("button",{name:"继续执行",exact:true}).count(),0)
    assert.equal((await progress(page,stopped)).stage,"paused")
    await editor.fill("修改后的目标")
    await click("取消编辑")
    await until(async()=>(await progress(page,stopped)).stage==="planning","resume original loop")
    assert.equal((await trace()).feedback.length,2)
    await click("停止执行")
    await page.getByRole("alert").filter({hasText:"已停止执行"}).first().waitFor()
    const after=await list()
    const interruptedPlan=after.plans.find(p=>p.id===stopped.id)
    assert.equal(interruptedPlan.delivered,false)
    assert.equal(interruptedPlan.blocked,true)
    assert.equal(interruptedPlan.lastTool,"inspect")
    assert.equal(interruptedPlan.interruption,"cancelled")
    assert.deepEqual(after.tasks.filter(t=>t.id!==stopped.id),original.tasks)
    assert.equal(after.tasks.find(t=>t.id===stopped.id).state,"needs_review")
    assert.equal(await progress(page,stopped),null)
    const run=await trace()
    verifyFeedback(run,interrupted,1)
    assert.deepEqual(run.stopped,[2])
    await assert.rejects(page.evaluate(r=>window.harness.projects.runLoop(r,[]),stopped))
    await assert.rejects(page.evaluate(r=>window.harness.projects.runPlan(r,[]),stopped))
    assert.deepEqual(await trace(),run)
  })
  await session(null,async({page,list,trace})=>{
    const after=await list()
    assert.equal(after.plans.find(p=>p.id===stopped.id).interruption,"cancelled")
    await assert.rejects(page.evaluate(r=>window.harness.projects.selectLoop(r),stopped))
    const task=await page.evaluate(r=>window.harness.projects.runLoop(r,[]),completed)
    assert.equal(task.outcome,"accepted")
    assert.equal((await trace()).opened,0)
    assert.deepEqual(await list(),after)
  })
  const revised={...interrupted,goal:"核对每份资料的覆盖情况。"}
  await session(revised,async ctx=>{
    const {page,click,allow,trace,list}=ctx
    const active=await openLoop(ctx,revised)
    const original=await list()
    await allow("允许本次执行")
    await click("授权并开始")
    await until(async()=>(await trace()).feedback.length===2,"editing a live plan")
    await page.locator(".goal-message").hover()
    await click("编辑消息")
    const next="修改后只统计资料数量"
    await page.getByLabel("编辑最后一条消息").fill(next)
    await click("提交修改并重新执行")
    await until(async()=>await ctx.home.inputValue()===next,"edited plan draft")
    assert.equal(await page.getByRole("button",{name:"ChatGPT 规划",exact:true}).count(),0)
    assert.equal((await list()).plans.find(p=>p.id===active.id).interruption,"cancelled")
    assert.equal(await progress(page,active),null)
    const audited=await list()
    assert.deepEqual(audited.tasks.filter(t=>t.id!==active.id),original.tasks)
    assert.equal(audited.tasks.find(t=>t.id===active.id).state,"needs_review")
    const history=await trace()
    verifyFeedback(history,revised,1)
    assert.deepEqual(history.stopped,[2])
    assert(!JSON.stringify(history).includes(next))
  })
  const scoped={...checklist,goal:"请帮忙为另一个项目制定产品测试清单。"}
  await session(scoped,async ctx=>{
    const {click,page,allow,list}=ctx
    await until(async()=>await ctx.home.inputValue()==="修改后只统计资料数量","restored plan draft")
    assert.deepEqual((await ctx.trace()).sent,[])
    await click("添加项目")
    await page.getByLabel("项目名称",{exact:true}).fill("独立规划")
    await click("创建项目")
    await page.getByLabel("项目名称",{exact:true}).waitFor({state:"hidden"})
    const created=await list()
    const space=created.spaces.find(s=>s.name==="独立规划").id
    assert.notEqual(space,created.home)
    const ref=await plan(ctx,{...scoped,space})
    const source=(await list()).plans.find(p=>p.id===ref.id)
    const detail=await deliver(ctx,ref,"准备材料","验收通过")
    assert.equal(detail.space,space)
    assert.equal(detail.session,source.session)
    const sessions=await page.evaluate(space=>window.harness.projects.sessions(space,false),space)
    assert(sessions.entries.some(s=>!s.first&&s.id===source.session))
  })
  await session(report,async ctx=>{
    await ctx.click("新对话 · 个人项目")
    await ctx.click("项目设置 · 个人项目")
    const rules=ctx.page.locator(".project-rules")
    await rules.locator("label").filter({hasText:"本项目禁止联网调用"}).click()
    await rules.getByText("禁止联网调用模型",{exact:true}).waitFor()
    await ctx.click("保存规则")
    await rules.waitFor({state:"detached"})
    assert.deepEqual((await ctx.trace()).prompts,[])
    await plan(ctx,{...report,noModel:true})
  })
  // Only synthetic text is sent to the offline adapter.
  profile=join(root,"reflection-profile")
  await initializeFixture(root,profile,paired?.config)
  const reflection={reflection:true,goal:"两次汇总的退款计入口径不一致",
    answer:JSON.stringify({cause:"统计口径不同",preference:"先核对金额的统计口径",checks:["units","evidence"]})}
  await session(reflection,async({app,page,home,allow,click,trace})=>{
    await home.fill("准备清单；核对本机资料；核对本机资料")
    await allow("确认执行")
    await click("发送")
    await page.locator(".project-detail .project-outcome.pending").waitFor()
    await allow("验收通过")
    await click("满意，收下结果")
    await click("存为常用模板")
    const sheet=page.getByRole("dialog",{name:"记忆与技能"})
    await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].focus())
    await page.waitForFunction(()=>document.hasFocus())
    await sheet.locator(".learning-advanced > summary").click()
    await sheet.getByRole("button",{name:"用 ChatGPT 复盘"}).click()
    const view=(fn,...args)=>app.evaluate(({BrowserWindow},js)=>{
      const win=BrowserWindow.getAllWindows().find(w=>!w.isModal())
      const child=win.contentView.children[0]?.webContents
      if(!child||child.isLoadingMainFrame())return false
      win.focus();child.focus()
      return child.executeJavaScript(js)
    },"("+fn.toString()+")(..."+JSON.stringify(args)+")")
    const press=label=>until(()=>view(name=>{
      const button=[...document.querySelectorAll("button")].find(b=>b.textContent===name&&!b.disabled)
      if(!button)return false
      button.click();return true
    },label),label)
    await until(()=>view(()=>window.personalText?.surface==="reflect"&&document.querySelector("textarea")?.disabled===false),"empty reflection input")
    assert.equal(await view(()=>document.querySelector("textarea").value),"")
    assert.deepEqual(await view(async()=>await window.personalText.request("history",{})),{items:[]})
    assert.equal(await view(async()=> (await window.personalText.request("review",{id:"c".repeat(32),accept:true})).error),"ERR_SCOPE_INVALID")
    assert.equal(await view(async()=> (await window.personalText.request("send",{id:"a".repeat(32),text:"no prefix",expected_config_revision:2})).error),"ERR_INVALID_REQUEST")
    await view(goal=>{
      const el=document.querySelector("textarea")
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype,"value").set.call(el,goal)
      el.dispatchEvent(new Event("input",{bubbles:true}))
    },reflection.goal)
    const next=app.waitForEvent("window")
    await press("核对并发送")
    const review=await next
    await review.waitForFunction(()=>document.getElementById("text")?.textContent)
    const text=await review.locator("#text").textContent()
    assert(text.endsWith(reflection.goal)&&!text.includes("核对本机资料"))
    await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows().find(w=>w.isModal()).focus())
    await review.locator("#disclosure").evaluate(el=>{el.scrollTop=el.scrollHeight})
    await review.locator("#yes").click()
    await until(()=>view(()=>document.body.innerText.includes("采纳回答")),"completed reflection")
    const {id}=(await trace()).sent[0]
    assert.equal(await view(async id=>(await window.personalText.request("adoptReflection",{id})).error,id),"ERR_SCOPE_INVALID")
    await press("采纳回答")
    await press("带回建议")
    await until(()=>view(()=>document.body.innerText.includes("已取消")),"cancelled adoption")
    await allow("带回建议")
    await press("带回建议")
    await sheet.getByRole("button",{name:"填入本机偏好"}).click()
    assert.equal(await sheet.getByLabel("本机偏好",{exact:true}).inputValue(),"先核对金额的统计口径")
    assert.equal((await trace()).sent.length,1)
    await sheet.getByRole("button",{name:"查看技能核对项"}).click()
    await sheet.getByLabel("统一单位和统计口径").check()
    await allow("确认发布")
    await sheet.getByRole("button",{name:"保存为模板",exact:true}).click()
    await sheet.getByText(/技能已发布/).waitFor()
    const summary=(await trace()).prompts.at(-1).detail
    assert(summary.includes("统计口径")&&!summary.includes("为关键结论")&&!summary.includes("核对本机资料")&&!summary.includes("先核对金额"))
  })
  console.log(center?"TC-04: fresh project, same-run resume, #tasks / #console main attachment and same-title task isolation passed":
    onlyControlled?"Controlled loop cancellation, native confirmation and in-flight progress passed":
    "Offline project planning, bounded feedback, stop, restart, report, checklist, review and replay passed")
}finally{
  if(dirname(root)===parent&&basename(root).startsWith("centaurus-project-plan-"))
    await rm(root,{recursive:true,maxRetries:5,retryDelay:200})
}
