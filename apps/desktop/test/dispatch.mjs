// Exercise the real desktop/daemon and an isolated, pre-authorized queued run.
// Optionally seed with an older package to exercise the on-disk upgrade.
import {isolated,pairedDesktop} from "./runtimeFixture.mjs"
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
  const result=await build({stdin:{contents:'export * from "./electron/'+entry+'"; export {applyLocale} from "./shared/uiLocale"',
    resolveDir:process.cwd(),loader:"ts"},bundle:true,write:false,format:"esm",platform:"node"})
  return import("data:text/javascript;base64,"+Buffer.from(result.outputFiles[0].contents).toString("base64"))
}
const {dispatchController,DispatchNotSent,applyLocale}=await load("tasks/dispatch")
const gate={action:"hold",run_id:"1".repeat(64),expected_revision:1,expected_gate_revision:1,guard:"2".repeat(64)}
const store={client_id:"1".repeat(64),registration_ref:"2".repeat(64),data:[],
  record(p){this.data.push(p);return true},
  list(){return [...this.data]},
  clear(p){assert(this.data.includes(p));this.data.splice(this.data.indexOf(p),1)},
}
const challenge=()=>({title:"预览",dispatch:gate,explanation_version:1,detail:"风险披露",operation_id:"3".repeat(32),
  scope_id:"4".repeat(64),request_digest:"5".repeat(64),challenge_id:"6".repeat(32),expires_at:Date.now()+120000})
const decision={decided:2,gate_revision:2,held:true,task_id:"b".repeat(32)}
async function boundary(){
  const commands=[]
  let accept=false,live=true,enabled=true
  const controller=dispatchController(async cmd=>{
    commands.push(cmd)
    if(cmd.op==="dispatch.prepare")return challenge()
    if(cmd.op==="dispatch.cancel")return true
    if(cmd.op==="dispatch.hold")throw Error("lost reply")
    assert.equal(cmd.op,"dispatch.receipt")
    return decision
  },()=>enabled,async()=>{assert.equal(store.data.length,1);return accept},()=>store)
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
  assert.deepEqual(commands.map(c=>c.op),["dispatch.prepare","dispatch.cancel","dispatch.prepare","dispatch.hold","dispatch.receipt"])
  assert.equal(commands[2].op_key,commands[4].op_key)
  assert.equal(commands[3].request_digest,commands[4].request_digest)
  assert.match(commands[3].presentation_digest,/^[a-f0-9]{64}$/)
  assert.deepEqual(Object.keys(commands[3]).sort(),["challenge_id","op","presentation_digest","request_digest"])
  assert.equal(store.data.length,0)
  const last=issue()
  controller.clear()
  await assert.rejects(controller.act(last.token))
  enabled=false
  assert.equal(issue(),undefined)
}
await boundary()

async function recovery(){
  let version=0,prompt=0,writes=0,committed=false,commands=[]
  const sender=async cmd=>{
    commands.push(cmd)
    if(cmd.op==="dispatch.prepare")return {...challenge(),explanation_version:version}
    if(cmd.op==="dispatch.cancel")return true
    if(cmd.op==="dispatch.receipt")return committed?decision:null
    if(cmd.op==="dispatch.hold"){writes++;throw Error("lost reply")}
    assert.fail(cmd.op)
  }
  const create=(target=store)=>dispatchController(sender,()=>true,async()=>{prompt++;return true},()=>target)
  const act=controller=>controller.act(controller.issue(gate,"a".repeat(32),decision.task_id,()=>true).token)
  await assert.rejects(act(create()),/ERR_APPROVAL_STALE/)
  version=1
  await assert.rejects(act(create({...store,record(){throw Error("disk full")}})),/disk full/)
  assert.equal(writes,0)
  assert.equal(prompt,0)
  await assert.rejects(act(create()),/ERR_DISPATCH_UNKNOWN/)
  assert.equal(writes,1)
  assert.equal(prompt,1)
  assert.equal(store.list().length,1)
  const original=store.list()[0]
  commands=[]
  const restarted=create()
  await restarted.recover()
  assert.deepEqual(store.list(),[original])
  committed=true
  await restarted.recover()
  assert.equal(store.list().length,0)
  assert.equal(writes,1)
  assert.equal(prompt,1)
  for(const cmd of commands)assert.deepEqual(cmd,{op:"dispatch.receipt",action:"hold",space:"a".repeat(32),
    op_key:original.op_key,request_digest:original.request_digest})
}
await recovery()

async function reconciliation(action){
  const space="a".repeat(32),current={...gate,action},result={...decision,held:action==="hold"}
  const commands=[],dialogs=[]
  let mode="cancel",receipt=null,inspect=current,approve=()=>false
  const send=async cmd=>{
    commands.push(cmd)
    if(cmd.op==="dispatch.prepare")return {...challenge(),dispatch:current}
    if(cmd.op==="dispatch.cancel")throw Error("cancel reply lost")
    if(cmd.op==="dispatch.receipt"){
      if(receipt instanceof Error)throw receipt
      return receipt
    }
    if(cmd.op==="dispatch.inspect")return {
      controlled:true,stage:action==="hold"?"queued":"paused",title:"核对清单",dispatch:inspect,
    }
    assert.equal(cmd.op,"dispatch."+action)
    if(mode==="success")return result
    if(mode==="preflight")throw new DispatchNotSent()
    if(mode==="lost")throw Error("ERR_APPROVAL_STALE") // a used challenge alone proves nothing
    return {status:"rejected",challenge_id:cmd.challenge_id,
      request_digest:mode==="wrong"?"0".repeat(64):cmd.request_digest}
  }
  const open=()=>dispatchController(send,()=>true,async(title,message,detail,button,cancel)=>{
    dialogs.push(button)
    if(button==="Clear reminder only"||button==="僅解除待核對"){
      const en=button==="Clear reminder only"
      applyLocale("zh-CN")
      assert.equal(message,"核对清单")
      assert.equal(title,en?"Review previous action":"核對上次操作")
      assert.equal(cancel,en?"Cancel":"取消")
      assert(detail.startsWith(new Date(original.created_at).toLocaleString(en?"en":"zh-TW")+" · "))
      assert(detail.includes(action==="hold"?(en?"Queued":"排隊中"):(en?"Paused":"已暫停")))
      assert.match(detail,en?/neither undo nor resend/:/不會復原或重新傳送/)
      return false
    }
    if(button!=="仅解除待核对")return mode!=="cancel"
    assert.equal(message,"核对清单")
    assert.match(detail,/任务修订 1 · 派发修订 1/)
    assert.match(detail,/不会撤销或重发/)
    return approve()
  },()=>store)
  let controller=open()
  const act=()=>controller.act(controller.issue(current,space,result.task_id,()=>true).token)
  assert.equal(await act(),false)
  assert.equal(store.list().length,0)
  mode="preflight"
  await assert.rejects(act(),/ERR_APPROVAL_STALE/)
  assert.equal(store.list().length,0)
  mode="reject"
  await assert.rejects(act(),/ERR_APPROVAL_STALE/)
  assert.equal(store.list().length,0)
  assert.equal(commands.some(c=>c.op==="dispatch.receipt"),false)
  mode="wrong"
  await assert.rejects(act(),/ERR_DISPATCH_UNKNOWN/)
  const [original]=store.list()
  assert(original)
  controller=open()
  dialogs.length=commands.length=0
  await controller.recover()
  const review=controller.issue(current,space,result.task_id,()=>true)
  assert.equal(review.review,true)
  receipt=Error("ERR_SCOPE_INVALID")
  await assert.rejects(act(),/ERR_SCOPE_INVALID/)
  receipt={...result,task_id:"0".repeat(32)}
  await assert.rejects(act(),/ERR_DISPATCH_UNKNOWN/)
  assert.deepEqual(dialogs,[])
  receipt=null
  assert.equal(await act(),false) // user cancels reconciliation
  assert.deepEqual(dialogs,["仅解除待核对"])
  for(const lang of ["en","zh-TW"]){
    applyLocale(lang)
    assert.equal(await act(),false)
  }
  assert.deepEqual(dialogs,["仅解除待核对","Clear reminder only","僅解除待核對"])
  assert.deepEqual(store.list(),[original])
  approve=()=>{inspect={...current,expected_gate_revision:2};return true}
  await assert.rejects(act(),/ERR_APPROVAL_STALE/)
  assert.deepEqual(store.list(),[original])
  inspect=current
  approve=()=>true
  assert.equal(await act(),false) // release is not a successful dispatch
  assert.equal(store.list().length,0)
  assert.equal(await controller.act(review.token),false) // stale review token cannot submit
  assert(commands.every(cmd=>["dispatch.inspect","dispatch.receipt"].includes(cmd.op)))
  mode="lost"
  await assert.rejects(act(),/ERR_DISPATCH_UNKNOWN/)
  assert.equal(store.list().length,1)
  assert.notEqual(store.list()[0].op_key,original.op_key)
  // An opposite action must also check the old slot. A late receipt for the
  // old action cannot authorize the new one, or allow a pending edit.
  inspect={...current,action:action==="hold"?"release":"hold",expected_gate_revision:2}
  const opposite=controller.issue(inspect,space,result.task_id,()=>true)
  assert.equal(opposite.review,true)
  receipt=result
  assert.equal(await controller.act(opposite.token),false)
  assert.equal(store.list().length,0)
  assert.equal(commands.filter(cmd=>cmd.op==="dispatch."+action).length,1)
  receipt=null
  inspect=current
  await assert.rejects(act(),/ERR_DISPATCH_UNKNOWN/)
  approve=()=>{receipt=result;return true}
  assert.equal(await act(),false) // receipt arrived while the dialog was open
  assert.equal(store.list().length,0)
  assert.equal(commands.filter(cmd=>cmd.op==="dispatch."+action).length,2)
  mode="success"
  assert.equal(await act(),true)
  assert.equal(store.list().length,0)
}
for(const action of ["hold","release"])await reconciliation(action)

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
  let raced=false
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
      case "console.detail":{
        if(raced)throw Error("ERR_CONSOLE_STALE")
        return {dispatch:gate,steps:[],evidence:[],usage:{}}
      }
      case "console.changes":return {head:"1",snapshot:"4".repeat(64),at:Date.now(),rows:[{...row,done:1}]}
      case "dispatch.prepare":return challenge()
      case "dispatch.cancel":return true
      case "dispatch.hold":writes.push(cmd);return decision
      default:assert.fail(cmd.op)
    }
  }
  const prompt=Promise.withResolvers(),answer=Promise.withResolvers()
  const control=dispatchController(send,()=>true,()=>{prompt.resolve();return answer.promise},()=>store)
  const reader=consoleReader(send,()=>assert.fail(),()=>true,(snapshot,reset)=>notice.resolve({snapshot,reset}),control.issue)
  const detail=page=>reader.detail({snapshot:page.snapshot,ref:page.rows[0].ref})
  try{
    const {ok:first}=await reader.snapshot(query)
    assert(await reader.watch(first.snapshot))
    const token=(await detail(first)).ok.dispatch.token
    const action=control.act(token)
    await prompt.promise
    const frame={lane:"events",id:subscription,payload:{v:1,stream,epoch,kind:"changed",class:"progress",seq:"1"}}
    raced=true
    const delayed=detail(first)
    await new Promise(resolve=>setImmediate(resolve))
    routes.route(frame,Buffer.byteLength(JSON.stringify(frame)))
    assert.deepEqual(await delayed,{error:"changed",progress:true})
    assert.deepEqual(await notice.promise,{snapshot:first.snapshot,reset:false})
    raced=false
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
if(process.argv[2]==="--boundary"){
  console.log("Dispatch boundary, cancellation, old explanation, save failure, rejection, reconciliation, recovery and progress passed")
  process.exit(0)
}
const [, ,target,previous]=isolated?[]:process.argv
const packed=target==="-"?undefined:target
const scratch=await mkdtemp(join(tmpdir(),"centaurus-dispatch-"))
const profile=isolated?join(scratch,"profile"):scratch
let paired
const directory=join(profile,"project-tasks"),file=join(directory,"tasks.sqlite3")
const binary=app=>app?join(dirname(resolve(app)),"resources","agent-daemon.exe"):isolated??resolve("../../target/release/agent-daemon.exe")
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
  const app=await _electron.launch({executablePath:exe?resolve(exe):paired?.exe??createRequire(import.meta.url)("electron"),
    args:[...(exe||paired?[]:["."]),"--user-data-dir="+profile,"--disable-gpu","--window-position=-2500,0"],timeout:30000})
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
    await page.getByLabel("任务目标",{exact:true}).waitFor({timeout:45000})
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
  if(isolated){
    paired=await pairedDesktop(scratch,profile)
    // Only the disposable bundle can prepare a queued, authorized sample
    // without automatically starting it. No renderer or production hook.
    await build({entryPoints:["electron/main.ts"],bundle:true,platform:"node",external:["electron"],
      outfile:join(paired.app,"dist","main.cjs"),plugins:[{name:"queue-fixture",setup(builder){
        builder.onLoad({filter:/[\\/]main\.ts$/},async({path})=>{
          const source=await readFile(path,"utf8")
          const anchor="const daemon=startDaemon(firstProfile)"
          assert(source.includes(anchor))
          return {loader:"ts",contents:source.replace(anchor,anchor+";app.queueTask=daemon.tasks;app.testJournal=require('./security/pendingOperation').pendingJournal")}
        })
      }}]})
    await paired.seal()
  }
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
    if(isolated){
      // The original desktop has closed. Releasing its gate must never renew
      // authority for an old queue entry or implicitly take over that run.
      const code=await page.evaluate(async input=>{
        try{await window.harness.projects.control(input);return ""}catch(e){return e.message}
      },{space:original.space,id,revision:before.row.revision,action:"advance"})
      assert.match(code,/原执行端已断开/)
      assert.deepEqual(inspect(),{version:8,receipts:2,row:before.row})
      const checks=await app.evaluate(({app,safeStorage})=>{
        const dir=process.resourcesPath+"\\runtime-test-app-root"
        const client={client_id:"1".repeat(64),registration_ref:"2".repeat(64)}
        const record={...client,scope_id:"3".repeat(64),scope_ref:"4".repeat(32)+":"+"5".repeat(32),
          op_key:"6".repeat(32),action:"hold",request_digest:"7".repeat(64),created_at:Date.now()}
        const rejected=fn=>{try{fn();return false}catch{return true}}
        const journal=app.testJournal(dir,client,safeStorage)
        const separate={...client,client_id:"8".repeat(64)}
        const other=app.testJournal(dir,separate,safeStorage)
        const second={...record,scope_id:"9".repeat(64)}
        const third={...record,...separate}
        const registration={...client,registration_ref:"a".repeat(64)}
        const tests=[journal.record(record),!journal.record({...record,created_at:record.created_at+1}),
          journal.record(second),other.record(third),journal.list().length===2,other.list().length===1,
          !app.testJournal(dir,registration,safeStorage).list().length,
          rejected(()=>journal.record({...record,request_digest:"b".repeat(64)})),
          rejected(()=>journal.record({...record,action:"release"})),
          rejected(()=>journal.clear({...record,request_digest:"b".repeat(64)})),
          rejected(()=>app.testJournal(dir,registration,safeStorage).record({...record,...registration}))]
        journal.clear(record)
        journal.clear(second)
        other.clear(third)
        return [...tests,!journal.list().length,!other.list().length]
      })
      assert(checks.every(Boolean))
      const live=await app.evaluate(async({app},space)=>{
        const id="4".repeat(32),session="5".repeat(32),goal="整理清单；同连接执行"
        const send=app.queueTask
        const generation=await send({op:"session.save",input:{space,id:session,generation:0,goal:"",model:"auto",
          kind:"",sources:[],message:{goal,response:"整理清单",edit:false}}})
        const draft={space,session,id,revision:1,generation,goal,mode:"work",action:"checklist",sources:[]}
        const {digest}=await send({op:"task.mode.preview",draft})
        const result=await send({op:"task.mode.submit",draft,digest})
        return {id,space,state:result.state,revision:result.revision,private:Object.hasOwn(result,"foreground")}
      },original.space)
      assert.equal(live.private,false)
      assert.equal(live.state,"queued")
      await click("Agent 控制台")
      const row=page.locator(".ac-row").filter({hasText:"同连接执行"})
      await row.click()
      await allow("暂停执行")
      await click("暂停执行")
      await row.getByText("已暂停",{exact:true}).waitFor()
      await allow("继续执行")
      await row.click()
      await click("继续执行")
      await row.getByText("已暂停",{exact:true}).waitFor({state:"detached"})
      await row.click()
      await page.getByRole("button",{name:"暂停执行",exact:true}).waitFor()
      await allow("确认执行")
      await click("打开原任务")
      await click("启动任务")
      await detail.locator(".project-outcome.pending").waitFor()
      const db=new DatabaseSync(file,{readOnly:true})
      try{
        const completed=db.prepare("SELECT t.state, a.state approval FROM tasks t JOIN task_runs r USING(owner_id,space_id,task_id) JOIN approvals a USING(execution_id) WHERE t.task_id=?").get(live.id)
        assert.equal(completed.state,"completed")
        assert.equal(completed.approval,"consumed")
      }finally{db.close()}
      assert.deepEqual(inspect(),{version:8,receipts:4,row:before.row})
      return
    }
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
}finally{await rm(scratch,{recursive:true,force:true,maxRetries:5,retryDelay:150})}
