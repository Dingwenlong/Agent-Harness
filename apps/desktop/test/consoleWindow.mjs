// Manual Windows release benchmark. The only profile used is created here.
// Usage from apps/desktop: node test/consoleWindow.mjs [path/to/Centaurus.exe] [--idle]
import assert from "node:assert/strict"
import {spawn} from "node:child_process"
import {randomUUID} from "node:crypto"
import {once} from "node:events"
import {mkdtemp,readFile,rm} from "node:fs/promises"
import {createRequire} from "node:module"
import {tmpdir} from "node:os"
import {dirname,join,resolve} from "node:path"
import {createInterface} from "node:readline"
import {DatabaseSync} from "node:sqlite"
import {setTimeout as delay} from "node:timers/promises"
import {_electron} from "playwright-core"

const idle=process.argv.includes("--idle")
const packed=process.argv.slice(2).find(arg=>arg!=="--idle")
const exe=packed?resolve(packed):createRequire(import.meta.url)("electron")
const binary=packed?join(dirname(exe),"resources","agent-daemon.exe"):resolve("../../target/release/agent-daemon.exe")
const profile=await mkdtemp(join(tmpdir(),"centaurus-window-"))
let app
async function open(){
  app=await _electron.launch({executablePath:exe,
    args:[...(packed?[]:["."]),"--user-data-dir="+profile,"--disable-gpu"],timeout:30000})
  const page=await app.firstWindow()
  assert.equal(await app.evaluate(({BrowserWindow,dialog,app})=>{
    const [win]=BrowserWindow.getAllWindows()
    win.setPosition(-2600,0)
    win.setSize(1440,900)
    dialog.showMessageBox=async(_win,options)=>({response:options.buttons[1]==="验收通过"?1:0})
    return app.getPath("userData")
  }),profile)
  await page.getByLabel("任务目标",{exact:true}).waitFor()
  return page
}

async function seed(){
  const owner=await readFile(join(profile,"project-tasks","owner"),"utf8")
  const daemon=spawn(binary,["desktop",profile],{windowsHide:true,stdio:["pipe","pipe","ignore"],
    env:{SystemRoot:process.env.SystemRoot}})
  const closed=once(daemon,"close")
  const reader=createInterface({input:daemon.stdout})[Symbol.asyncIterator]()
  async function send(op,data={}){
    const id=randomUUID()
    daemon.stdin.write(JSON.stringify({lane:"tasks",id,payload:{op,...data}})+"\n")
    const {value}=await reader.next()
    const reply=JSON.parse(value)
    assert.equal(reply.id,id)
    assert("ok" in reply.payload,op+" "+reply.payload.error)
    return reply.payload.ok
  }
  const key=()=>randomUUID().replaceAll("-","")
  const reviews=[]
  try{
    await send("task_space_v1",{owner,create:false})
    const {home:space}=await send("space.list")
    for(let n=0;n<1002;n++){
      const session=key(),id=key(),goal="整理清单；核对库存第 "+n+" 组"
      const generation=await send("session.save",{input:{space,id:session,generation:0,model:"auto",
        goal:"",kind:"",sources:[],message:{goal,response:"整理清单",edit:false}}})
      const draft={space,session,id,revision:1,generation,goal,mode:"work",action:"checklist",sources:[]}
      const {digest}=await send("task.mode.preview",{draft})
      const {revision}=await send("task.mode.submit",{draft,digest})
      if(n>=1000)continue
      await send("task.control",{input:{space,id,revision,action:"advance",op_key:key()}})
      const deadline=Date.now()+10000
      for(;;){
        const task=await send("task.detail",{space,id})
        if(task.state==="completed"){
          if(n>=980)reviews.push({space,id,revision:task.revision,hash:task.hash,decision:"accept"})
          break
        }
        assert(Date.now()<deadline,task.state)
        await delay(3)
      }
    }
  }finally{
    daemon.stdin.end()
    const [code]=await closed
    assert.equal(code,0)
  }
  return reviews
}

function report(name,samples){
  console.log(name,"samples in ms",samples.map(ms=>ms.toFixed(1)).join(" "))
  samples.sort((a,b)=>a-b)
  const at=p=>samples[Math.ceil(p*samples.length)-1].toFixed(1)
  console.log(name,"n",samples.length,"p50",at(.5),"p95",at(.95),"max",at(1),"ms")
}

// Only the disposable fixture is observed. Count outgoing console requests
// without changing the pipe, collecting payloads or changing the application.
async function observeSubscriptions(){
  await app.evaluate(({app})=>{
    const socket=process.getBuiltinModule("node:net").Socket.prototype
    const write=socket.write
    let opened=0,closed=0
    socket.write=function(frame,...args){
      const result=write.call(this,frame,...args)
      if(typeof frame==="string"&&frame.startsWith('{"lane":"tasks",')){
        if(frame.includes('"op":"console.subscribe"'))opened++
        if(frame.includes('"op":"console.unsubscribe"'))closed++
      }
      return result
    }
    app.consoleCounts=finish=>{
      if(finish)socket.write=write
      return {opened,closed,balance:opened-closed}
    }
  })
}
async function subscriptions(label,balance,finish=false){
  const counts=await app.evaluate(({app},finish)=>app.consoleCounts(finish),finish)
  console.log(label,"client subscriptions",counts)
  assert.equal(counts.balance,balance)
  return counts
}
function ledger(){
  const db=new DatabaseSync(join(profile,"project-tasks","tasks.sqlite3"),{readOnly:true})
  try{
    db.exec("BEGIN")
    const tables=["tasks","task_runs","task_units","personal_inference","api_rounds","tool_journal","dispatch_receipts","feedback_events"]
    const counts=Object.fromEntries(tables.map(name=>[name,db.prepare("SELECT count(*) n FROM "+name).get().n]))
    return {...counts,revisions:db.prepare("SELECT sum(revision) n FROM tasks").get().n}
  }finally{db.close()}
}
async function observeIdle(page,live){
  const before=ledger()
  assert.equal(before.tasks,1002)
  console.log("idle baseline",JSON.stringify(before))
  const start=performance.now()
  for(let minute=0;minute<=10;minute++){
    if(minute)await delay(60000)
    try{
      await live()
    }catch(e){
      const state=await page.evaluate(()=>({
        visibility:document.visibilityState,
        status:document.querySelector(".ac-context [role=status]")?.textContent,
        error:document.querySelector(".agent-console [role=alert]")?.textContent,
        rows:document.querySelectorAll(".ac-row").length,
      }))
      console.log("idle interrupted",minute,state,await app.evaluate(({app})=>app.consoleCounts(false)))
      throw e
    }
    assert.equal(await page.locator(".ac-row").count(),50)
    const counts=await subscriptions("idle "+minute,1)
    const usage=await app.evaluate(({app})=>app.getAppMetrics().filter(m=>["Browser","Tab"].includes(m.type))
      .map(m=>[m.type,Math.round(m.memory.workingSetSize/1024),m.cpu.cumulativeCPUUsage]))
    console.log("idle elapsed s, working set MiB, CPU s",Math.floor((performance.now()-start)/1000),JSON.stringify(usage))
    assert.deepEqual(ledger(),before)
    if(minute===0)assert(counts.opened>=53)
  }
  assert(performance.now()-start>=600000)
  console.log("idle ledger unchanged",JSON.stringify(ledger()))
}

try{
  const first=await open()
  assert.equal((await first.evaluate(()=>window.harness.projects.list())).tasks.length,0)
  await app.close()
  app=undefined
  const reviews=await seed()
  const page=await open()
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  if(idle){
    await observeSubscriptions()
    await subscriptions("before opening",0)
  }
  const button=name=>page.getByRole("button",{name,exact:true})
  // Start before the user action, stop when React has committed the new
  // counts, 50 rows and the first row has layout. No refresh or focus event.
  const measure=(ended,input)=>page.evaluate(async({ended,input})=>{
    const start=performance.now()
    const ready=new Promise((resolve,reject)=>{
      const timeout=setTimeout(()=>{observer.disconnect();reject(Error("console timeout"))},12000)
      const observer=new MutationObserver(()=>{
        const el=document.querySelector(".agent-console")
        if(!el||el.getAttribute("aria-busy")!=="false")return
        const counts=Array.from(el.querySelectorAll(".ac-tabs span"),e=>Number(e.textContent))
        const rows=el.querySelectorAll(".ac-row")
        if(counts.join(",")!==[1002,2,0,1000-ended,ended].join(",")||
           rows.length!==50||!rows[0].getBoundingClientRect().height)return
        observer.disconnect()
        clearTimeout(timeout)
        resolve(performance.now()-start)
      })
      observer.observe(document.body,{subtree:true,childList:true,characterData:true,attributes:true})
    })
    if(input)await window.harness.projects.review(input)
    else Array.from(document.querySelectorAll("button")).find(b=>b.textContent.trim()==="Agent 控制台").click()
    return ready
  },{ended,input})
  const live=()=>page.locator(".ac-context").getByText(/实时更新/).waitFor()
  const memory=async label=>console.log(label,"working set MiB",await app.evaluate(({app})=>
    app.getAppMetrics().filter(m=>["Browser","Tab"].includes(m.type))
      .map(m=>[m.type,Math.round(m.memory.workingSetSize/1024)])))
  // Compare retained DOM counters at equivalent points, outside timed samples.
  const metrics=await page.context().newCDPSession(page)
  const retained=async label=>{
    await metrics.send("HeapProfiler.collectGarbage")
    console.log(label,await metrics.send("Memory.getDOMCounters"))
    await memory(label)
  }
  const warm=[],events=[]
  for(let i=0;i<53;i++){
    if(i>0)await button("新对话").click()
    await button("Agent 控制台").waitFor()
    const elapsed=await measure(0)
    await live()
    if(i===2||i===52){
      const label=i===2?"warm":"after 50 cycles"
      await memory(label)
      await retained(label+" after GC")
      if(idle)await subscriptions(label,1)
    }
    if(i>=3)warm.push(elapsed)
  }
  report("open-to-layout",warm)
  for(const review of reviews){
    events.push(await measure(events.length+1,review))
    await live()
  }
  report("review-intent-to-layout",events)
  if(idle)await observeIdle(page,live)
  await button("新对话").click()
  await page.locator(".agent-console").waitFor({state:"detached"})
  await retained("closed after GC")
  if(idle)await subscriptions("after closing",0,true)
  assert.deepEqual(errors,[])
  await metrics.detach()
}finally{
  if(app)await app.close()
  await rm(profile,{recursive:true,force:true,maxRetries:5})
}
