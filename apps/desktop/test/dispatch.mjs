// Exercise the real desktop/daemon and an isolated, pre-authorized queued run.
// Optionally seed with an older package to exercise the on-disk upgrade.
import assert from "node:assert/strict"
import {spawn} from "node:child_process"
import {randomUUID} from "node:crypto"
import {once} from "node:events"
import {mkdtemp,readFile,rm,stat} from "node:fs/promises"
import {createRequire} from "node:module"
import {tmpdir} from "node:os"
import {join,resolve,dirname} from "node:path"
import {createInterface} from "node:readline"
import {DatabaseSync,backup} from "node:sqlite"
import {_electron} from "playwright-core"
import {build} from "esbuild"

async function load(entry){
  const result=await build({entryPoints:["electron/"+entry+".ts"],bundle:true,write:false,format:"esm",platform:"node"})
  return import("data:text/javascript;base64,"+Buffer.from(result.outputFiles[0].contents).toString("base64"))
}
const {dispatchController}=await load("tasks/dispatch")
const gate={action:"hold",run_id:"1".repeat(64),expected_revision:1,expected_gate_revision:1,guard:"2".repeat(64)}
async function boundary(){
  const commands=[]
  let accept=false,live=true,enabled=true
  const controller=dispatchController(async cmd=>{
    commands.push(cmd)
    if(cmd.op==="dispatch.inspect")return {title:"预览",dispatch:gate}
    if(cmd.op==="dispatch.hold")throw Error("lost reply")
    assert.equal(cmd.op,"dispatch.receipt")
    return {decided:2,gate_revision:2,held:true}
  },()=>enabled,async()=>accept)
  const issue=()=>controller.issue(gate,"a".repeat(32),"b".repeat(32),()=>live)
  const first=issue()
  assert.deepEqual(Object.keys(first).sort(),["action","token"])
  await assert.rejects(controller.act({...first,id:"c".repeat(32)}))
  assert(!await controller.act(first.token))
  await assert.rejects(controller.act(first.token))
  const old=issue()
  live=false
  await assert.rejects(controller.act(old.token))
  live=true;accept=true
  const next=issue()
  assert(await controller.act(next.token))
  assert.deepEqual(commands.map(c=>c.op),["dispatch.inspect","dispatch.inspect","dispatch.hold","dispatch.receipt"])
  assert.deepEqual(commands[2].input,commands[3].input)
  const last=issue()
  controller.clear()
  await assert.rejects(controller.act(last.token))
  enabled=false
  assert.equal(issue(),undefined)
}
await boundary()

// Feed the real frame router, subscription and console reader while the
// confirmation callback is pending. Only a scope change cancels the intent.
async function duringPrompt(change){
  const {consoleReader}=await load("tasks/agentConsole")
  const {subscriptions}=await load("runtime/daemonFrames")
  const routes=subscriptions(),subscription=randomUUID(),stream="f".repeat(32),epoch="1"
  const space="a".repeat(32),row={id:"b".repeat(32),group:"active"}
  const query={space,filter:{group:"all",mode:"all",query:""},cursor:null}
  const notice=Promise.withResolvers()
  const writes=[]
  async function send(cmd,listener){
    switch(cmd.op){
      case "console.snapshot":return {at:Date.now(),snapshot:"3".repeat(64),offset:0,rows:[row],counts:{all:1},
        watch:{anchor:randomUUID(),stream,epoch,head:"0",deadline:Date.now()+120000}}
      case "console.subscribe":{
        const ack={v:1,subscription,stream,epoch,after:"0"}
        routes.install(ack,listener)
        return ack
      }
      case "console.unsubscribe":routes.remove(cmd.subscription);return true
      case "console.detail":return {dispatch:gate,steps:[],evidence:[],usage:{}}
      case "console.changes":return {head:"1",snapshot:"4".repeat(64),at:Date.now(),rows:[{...row,done:1}]}
      case "dispatch.inspect":return {title:"整理清单",dispatch:gate}
      case "dispatch.hold":writes.push(cmd);return {decided:2,gate_revision:2,held:true}
      default:assert.fail(cmd.op)
    }
  }
  const prompt=Promise.withResolvers(),answer=Promise.withResolvers()
  const control=dispatchController(send,()=>true,()=>{prompt.resolve();return answer.promise})
  const reader=consoleReader(send,()=>assert.fail(),()=>true,(snapshot,reset)=>notice.resolve({snapshot,reset}),control.issue)
  const detail=page=>reader.detail({snapshot:page.snapshot,ref:page.rows[0].ref})
  try{
    const {ok:first}=await reader.snapshot(query)
    assert(await reader.watch(first.snapshot))
    const token=(await detail(first)).ok.dispatch.token
    const action=control.act(token)
    await prompt.promise
    const frame={lane:"events",id:subscription,payload:{v:1,stream,epoch,kind:"changed",class:"progress",seq:"1"}}
    routes.route(frame,Buffer.byteLength(JSON.stringify(frame)))
    assert.deepEqual(await notice.promise,{snapshot:first.snapshot,reset:false})
    const {ok:next}=await reader.snapshot({...query,cursor:first.current})
    assert.notEqual(next.snapshot,first.snapshot)
    assert.equal(next.rows[0].done,1)
    assert.notEqual((await detail(next)).ok.dispatch.token,token)
    if(change==="close")reader.close()
    if(change==="switch")await reader.snapshot({...query,space:"c".repeat(32)})
    answer.resolve(true)
    if(change)await assert.rejects(action,/ERR_APPROVAL_STALE/)
    else assert(await action)
    assert.equal(writes.length,change?0:1)
  }finally{reader.close()}
}
for(const change of [null,"close","switch"])await duringPrompt(change)
const [, ,target,previous]=process.argv
const packed=target==="-"?undefined:target
const profile=await mkdtemp(join(tmpdir(),"centaurus-dispatch-"))
const directory=join(profile,"project-tasks"),file=join(directory,"tasks.sqlite3")
const binary=app=>app?join(dirname(resolve(app)),"resources","agent-daemon.exe"):resolve("../../target/release/agent-daemon.exe")
const session="2".repeat(32),id="3".repeat(32)
async function request(exe,db,owner,seed=false,denied=false){
  const child=spawn(binary(exe),["local-tasks",db],{windowsHide:true,stdio:["pipe","pipe","inherit"]})
  const close=once(child,"close")
  const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]()
  async function send(input){
    child.stdin.write(JSON.stringify(input)+"\n")
    const reply=JSON.parse((await lines.next()).value)
    if(denied){assert.equal(reply.error,"ERR_SCOPE_INVALID");return}
    assert.equal(reply.error,undefined,input.op+" "+reply.error)
    return reply.ok
  }
  try{
    await send({op:"task_space_v1",owner,create:false})
    if(denied)return
    const {home:space}=await send({op:"space.list"})
    if(seed){
      const goal="整理清单；核对派发开关"
      const generation=await send({op:"session.save",input:{space,id:session,generation:0,goal:"",model:"auto",
        kind:"",sources:[],message:{goal,response:"整理清单",edit:false}}})
      const draft={space,session,id,revision:1,generation,goal,mode:"work",action:"checklist",sources:[]}
      const {digest}=await send({op:"task.mode.preview",draft})
      await send({op:"task.mode.submit",draft,digest})
    }
    const task=await send({op:"task.detail",space,id})
    assert.equal(task.state,"queued")
    assert.equal(task.spent,0)
    return task
  }finally{child.stdin.end();assert.equal((await close)[0],0)}
}
async function windowTest(exe,run){
  const app=await _electron.launch({executablePath:exe?resolve(exe):createRequire(import.meta.url)("electron"),
    args:[...(exe?[]:["."]),"--user-data-dir="+profile,"--disable-gpu","--window-position=-2500,0"],timeout:30000})
  try{
    const page=await app.firstWindow()
    const errors=[]
    page.on("pageerror",e=>errors.push(e.message))
    page.setDefaultTimeout(10000)
    assert.equal(await app.evaluate(({app,BrowserWindow,dialog})=>{
      const win=BrowserWindow.getAllWindows()[0]
      win.setPosition(-2500,0)
      win.setSize(1440,900)
      app.questions=[]
      dialog.showMessageBox=async(window,opts)=>{
        if(window!==win||opts.defaultId!==0||opts.cancelId!==0||opts.buttons[0]!=="取消")throw Error("unexpected prompt")
        const response=opts.buttons[1]===app.allow?1:0
        app.questions.push(opts.buttons[1])
        // Windows may focus the owner before showMessageBox resolves. A
        // passive refresh must not revoke the action that is being confirmed.
        if(["暂停执行","继续执行"].includes(opts.buttons[1])){
          await win.webContents.executeJavaScript("window.dispatchEvent(new Event('focus'))")
          await new Promise(resolve=>setTimeout(resolve,80))
        }
        if(app.defer===opts.buttons[1]){
          app.defer=null
          await new Promise(resolve=>{app.answer=resolve;app.notify()})
        }
        return {response}
      }
      return app.getPath("userData")
    }),profile)
    await page.getByLabel("任务目标",{exact:true}).waitFor()
    const click=name=>page.getByRole("button",{name,exact:true}).click()
    const allow=name=>app.evaluate(({app},value)=>{app.allow=value},name)
    await run({app,page,click,allow})
    assert.deepEqual(errors,[])
  }finally{await app.close()}
}
function inspect(){
  const db=new DatabaseSync(file,{readOnly:true})
  try{
    const row=db.prepare("SELECT t.revision,t.state,a.approval_id,a.expires_at_ms,a.state AS approval,j.execution_id FROM tasks t JOIN task_runs r USING(owner_id,space_id,task_id) JOIN approvals a USING(execution_id) JOIN tool_journal j USING(execution_id) WHERE t.task_id=?").get(id)
    const version=db.prepare("PRAGMA user_version").get().user_version
    const receipts=version===8?db.prepare("SELECT count(*) n FROM dispatch_receipts").get().n:0
    return {version,receipts,row}
  }finally{db.close()}
}
try{
  const seed=previous??packed
  await windowTest(seed,async({page})=>{await page.evaluate(()=>window.harness.projects.list())})
  const owner=await readFile(join(directory,"owner"),"utf8")
  const original=await request(seed,file,owner,true)
  const before=inspect(),identity=(await stat(file,{bigint:true})).ino
  assert.equal(before.version,previous?7:8)
  assert.equal(before.row.approval,"approved")
  if(previous){
    const db=new DatabaseSync(file,{readOnly:true}),restored=join(profile,"restore.sqlite3")
    try{await backup(db,restored)}finally{db.close()}
    assert.deepEqual(await request(previous,restored,owner),original)
  }
  await windowTest(packed,async({page,click,allow,app})=>{
    await click("Agent 控制台")
    const row=page.locator(".ac-row").filter({hasText:"核对派发开关"})
    await row.click()
    await click("暂停执行")
    await page.getByRole("button",{name:"暂停执行",exact:true}).waitFor()
    assert.deepEqual(await app.evaluate(({app})=>app.questions),["暂停执行"])
    assert.equal(inspect().receipts,0)
    await allow("暂停执行")
    await click("暂停执行")
    await row.getByText("已暂停",{exact:true}).waitFor()
    assert.deepEqual(await app.evaluate(({app})=>app.questions),["暂停执行","暂停执行"])
    assert.deepEqual(inspect(),{version:8,receipts:1,row:before.row})
  })
  if(previous)await request(previous,file,owner,false,true)
  assert.equal((await stat(file,{bigint:true})).ino,identity)
  await windowTest(packed,async({app,page,allow,click})=>{
    await click("Agent 控制台")
    await page.locator(".ac-row").filter({hasText:"已暂停"}).click()
    await click("打开原任务")
    const detail=page.locator(".project-detail")
    await detail.getByText("已暂停",{exact:true}).waitFor()
    assert.equal(await detail.getByText("启动任务").count(),0)
    assert.equal(await detail.getByLabel("编辑消息").count(),0)
    for(const action of ["pause","amend"]){
      const error=await page.evaluate(async input=>{
        try{await window.harness.projects.control(input);return null}catch(e){return e.message}
      },{space:original.space,id,revision:before.row.revision,action,...action==="amend"?{goal:"修改清单"}:{}})
      assert.match(error,/任务已暂停/)
    }
    assert.deepEqual(inspect(),{version:8,receipts:1,row:before.row})
    assert.deepEqual(await app.evaluate(({app})=>app.questions),[])
    await click("继续对话")
    await page.locator(".project-loop-current").filter({hasText:"已暂停"}).waitFor()
    await page.locator(".chat-current-turn .goal-pen").waitFor({state:"detached"})
    await click("Agent 控制台")
    await page.locator(".ac-row").filter({hasText:"已暂停"}).click()
    await click("打开原任务")
    await detail.getByText("已暂停",{exact:true}).waitFor()
    await allow("继续执行")
    await app.evaluate(({app})=>{
      app.defer="继续执行"
      app.waitForPrompt=new Promise(resolve=>{app.notify=resolve})
    })
    const button=await detail.locator(".dispatch-action").elementHandle()
    await click("继续执行")
    await app.evaluate(({app})=>app.waitForPrompt)
    // Expanding the records releases the original execution observation and
    // issues a new one. The outstanding native confirmation stays attached.
    await click("执行记录")
    await detail.locator(".exec-log").getByText("第 1 次执行",{exact:true}).waitFor()
    assert(await button.evaluate(el=>el.isConnected&&el.disabled&&el.textContent.includes("核对中")))
    await button.dispose()
    await app.evaluate(({app})=>app.answer())
    await detail.getByText("启动任务").waitFor()
    await detail.getByLabel("编辑消息").waitFor({state:"attached"})
    assert.deepEqual(inspect(),{version:8,receipts:2,row:before.row})
    await allow("确认执行")
    await click("启动任务")
    await detail.locator(".project-outcome.pending").waitFor()
    const after=inspect()
    assert.equal(after.row.state,"completed")
    assert.equal(after.row.approval,"consumed")
    assert.equal(after.row.execution_id,before.row.execution_id)
    assert.equal(after.receipts,2)
    assert.equal(await detail.locator(".dispatch-action").count(),0)
  })
  console.log("Dispatch passed: scoped single-use actions, lost reply, cancel, hold, restart, release and explicit launch",previous?"with CTSK 7 restore, upgrade and old-client refusal":"")
}finally{await rm(profile,{recursive:true,force:true,maxRetries:5,retryDelay:150})}
