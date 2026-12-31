// Driven only by desktop::bots::tests::race::isolated_desktop_learning_race.
// Two independent Electron processes and renderer gestures, one CTSK writer,
// authenticated desktop registration and private Win32 Lite test desktop.
import assert from "node:assert/strict"
import {createInterface} from "node:readline"
import {createRequire} from "node:module"
import {realpath,writeFile,readdir,chmod,lstat,mkdir} from "node:fs/promises"
import {join} from "node:path"
import {tmpdir} from "node:os"
import {DatabaseSync} from "node:sqlite"
import {build} from "esbuild"
import {_electron} from "playwright-core"

assert.equal(process.platform,"win32")
assert(!process.stdin.isTTY)
const input=createInterface({input:process.stdin,crlfDelay:Infinity})
const lines=input[Symbol.asyncIterator]()
async function read(){
  const {value,done}=await lines.next()
  assert(!done,"Rust driver disconnected")
  return JSON.parse(value)
}
const init=await read()
const {space,roots}=init
assert.equal(roots.length,4)
assert.equal(new Set(roots.map(r=>r.id)).size,4)
const temp=await realpath(tmpdir())
async function privateRoot(name){
  assert.match(name,/^r11-[a-f0-9]{32}$/)
  const path=join(temp,name)
  assert.equal(await realpath(path),path)
  return path
}
const profile=await privateRoot(init.profile),scratch=await privateRoot(init.scratch)
assert.notEqual(profile,scratch)
const require=createRequire(import.meta.url)
const executablePath=require("electron")
for(const [script,entry] of [["main","test/learningRaceMain.mjs"],["preload","electron/preload.ts"]]){
  await build({entryPoints:[entry],bundle:true,platform:"node",target:"node22",external:["electron"],
    alias:{"@jitl/quickjs-wasmfile-release-sync/emscripten-module":require.resolve("@jitl/quickjs-wasmfile-release-sync/emscripten-module")},
    define:{__TASK_CENTER__:"true",__BOTS__:"true",__LEARNING__:"true",__LAUNCH__:"false"},
    outfile:join(scratch,script+".cjs")})
}
await writeFile(join(scratch,"window.html"),'<meta http-equiv="Content-Security-Policy" content="default-src \'none\'"><button>Review</button>')
let transport=Promise.resolve(),phase
const receipts=[]
function invoke(command){
  const job=transport.then(async()=>{
    process.stdout.write(JSON.stringify(command)+"\n")
    const result=await read()
    if(result.error)console.error("Rejected",command.op,result.error)
    return result
  })
  transport=job.catch(stop)
  return job
}
const observed=cmd=>cmd.op==="bot.commit"?cmd.action:
  cmd.op==="session.learning"?cmd.input.op:cmd.op==="outcome.command"?cmd.input.action:null
// Hold both signed preparations before either journal publishes. At the
// second barrier both commits (or both approved publish/withdraw intents)
// exist, so force each serialization order without racing the clock.
function order(first,second,drop){
  let release,finish
  const prepared=new Promise(ready=>{release=ready})
  const commits=new Promise(ready=>{finish=ready})
  const pending=new Map(),previews=new Map()
  const learning=first.startsWith("learning.")
  async function route(index,command){
    if(command.op==="bot.prepare"){
      assert(learning)
      assert.equal(command.request.expected,1)
      assert.equal(command.request.action,index===0?"learning.propose":"learning.withdraw")
      const reply=await invoke(command)
      assert(reply.ok?.intent_ref,reply.error)
      previews.set(index,reply.ok)
      if(previews.size===2)release()
      await prepared
      return reply
    }
    const action=observed(command)
    if(action!==first&&action!==second)return invoke(command)
    assert(!pending.has(action))
    assert.equal(index,["approve","learning.propose"].includes(action)?0:1)
    if(learning)assert.equal(command.intent_ref,previews.get(index).intent_ref)
    pending.set(action,command)
    if(pending.size===2)finish()
    await commits
    if(action===first){
      const reply=await invoke(command)
      if(learning){
        assert.equal(reply.ok?.status,"accepted",JSON.stringify(reply))
        assert.equal(reply.ok.revision,2)
        receipts.push({command,result:reply.ok})
      }else assert(!reply.error,reply.error)
      phase.complete()
      return drop?{error:"fixture: lost committed response"}:reply
    }
    await phase.done
    const reply=await invoke(command)
    if(learning){
      assert.equal(reply.ok?.status,"rejected",JSON.stringify(reply))
      assert.equal(reply.ok.request_digest,command.request_digest)
      assert.equal(reply.ok.code,"ERR_APPROVAL_STALE")
    }
    return reply
  }
  const state={route,pending,previews}
  state.done=new Promise(resolve=>{state.complete=resolve})
  return state
}
const apps=new Map()
let stop
const failure=new Promise((_,reject)=>{stop=reject})
async function open(index){
  await mkdir(join(scratch,"browser-"+index),{recursive:true})
  const app=await _electron.launch({executablePath,timeout:90000,
    env:{...process.env,CENTAURUS_RACE_PROFILE:profile},
    args:[join(scratch,"main.cjs"),"--user-data-dir="+join(scratch,"browser-"+index),"--disable-gpu",
      "--disable-background-networking","--disable-backgrounding-occluded-windows","--host-resolver-rules=MAP * ~NOTFOUND"]})
  const item={app,closed:false}
  apps.set(index,item)
  const ready=await app.evaluate(async({app})=>{
    const end=Date.now()+30000
    while(!app.raceReady&&!app.raceError&&Date.now()<end)await new Promise(r=>setTimeout(r,50))
    return app.raceError||app.raceReady
  })
  assert.equal(ready,true)
  const pump=async()=>{
    while(!item.closed){
      const command=await app.evaluate(({app})=>app.raceNext())
      const reply=phase?await phase.route(index,command):await invoke(command)
      await app.evaluate(({app},result)=>app.raceReply(result),reply)
    }
  }
  pump().catch(e=>{if(!item.closed)stop(e)})
  const page=await app.firstWindow()
  page.setDefaultTimeout(30000)
  page.on("pageerror",stop)
  const capabilities=await page.evaluate(()=>window.harness.learning.available())
  assert(capabilities.enabled&&capabilities.handoff,JSON.stringify(capabilities))
  item.page=page
  return page
}
async function close(index){
  const item=apps.get(index)
  if(item){
    item.closed=true
    await item.app.close()
    apps.delete(index)
  }
}
const learn=(page,request)=>page.evaluate(({space,request})=>window.harness.learning.read(space,request),{space,request})
const preview=(page,task)=>learn(page,{action:"learning.preview",domain:"project",task})
async function gesture(page,request){
  const host=[...apps.values()].find(item=>item.page===page)
  await host.app.evaluate(({BrowserWindow})=>{
    const win=BrowserWindow.getAllWindows()[0]
    win.show()
    win.focus()
    win.webContents.focus()
  })
  await page.bringToFront()
  await page.waitForFunction(()=>document.hasFocus())
  await page.evaluate(({request,space})=>{
    const button=document.querySelector("button")
    window.result=undefined
    button.dataset.learningAction=request.action
    button.onclick=async()=>{
      try{
        const api=window.harness.learning
        window.result={value:await (request.action==="recover"?api.recover(space):api.apply(space,request))}
      }catch(e){window.result={error:String(e)}}
    }
  },{request,space})
  await page.locator("button").click()
}
async function answer(page){
  await page.waitForFunction(()=>!!window.result,null,{timeout:45000})
  return page.evaluate(()=>window.result)
}
const database=new DatabaseSync(join(profile,"project-tasks","tasks.sqlite3"),{readOnly:true})
const scalar=(sql,...args)=>database.prepare(sql).get(...args).n
const decisions=()=>scalar("SELECT count(*) n FROM learning_decision")
async function compete(pages,id,adopt){
  const [left,right]=pages
  const initial=await preview(left,id)
  assert.equal(initial.expected,0)
  const proposal=({preview,expected})=>({domain:"project",action:"learning.propose",expected,preview})
  await gesture(left,proposal(initial))
  assert.deepEqual(await answer(left),{value:{status:"accepted",revision:1}})
  const [a,b]=await Promise.all(pages.map(page=>preview(page,id)))
  assert(a.expected===1&&b.expected===1&&b.source&&a.preview!==b.preview)
  const remove={domain:"project",action:"learning.withdraw",target:b.source,expected:1}
  const before=decisions()
  await gesture(right,proposal(a))
  assert.match((await answer(right)).error,/ERR_LEARNING_CHANGED/)
  assert.equal(decisions(),before)
  const actions=["learning.propose","learning.withdraw"]
  if(!adopt)actions.reverse()
  phase=order(...actions,adopt)
  // A second attribution at the same expected revision is a supported
  // host request. The normal UI offers only withdrawal for that row.
  await gesture(left,proposal(a))
  await gesture(right,remove)
  const [x,y]=await Promise.all(pages.map(async page=>{
    const row=await answer(page)
    if(phase.pending.size!==2)throw Error("Intent rejected before the barrier: "+row.error)
    return row
  }))
  assert.equal(phase.previews.size,2)
  assert.equal(phase.pending.size,2)
  assert.notEqual(phase.previews.get(0).intent_ref,phase.previews.get(1).intent_ref)
  assert.notEqual(phase.pending.get(actions[0]).op_key,phase.pending.get(actions[1]).op_key)
  phase=undefined
  assert.equal(decisions(),before+1)
  assert.match((adopt?y:x).error,/ERR_LEARNING_CHANGED/)
  if(adopt){
    assert.match(x.error,/ERR_LEARNING_UNKNOWN/)
    await close(0)
    pages[0]=await open(0)
    await gesture(pages[0],{action:"recover"})
    assert.deepEqual(await answer(pages[0]),{value:"accepted"})
    await gesture(pages[0],{action:"recover"})
    assert.deepEqual(await answer(pages[0]),{value:"none"})
  }else assert.deepEqual(y,{value:{status:"accepted",revision:2}})
  const saved=receipts.at(-1)
  const query={...saved.command,op:"operation.get"}
  delete query.intent_ref
  for(let i=0;i<2;i++)assert.deepEqual((await invoke(query)).ok,saved.result)
  assert.equal(decisions(),before+1)
  const target=saved.result.target
  assert.equal(scalar("SELECT count(*) n FROM learning_decision WHERE target=? AND revision=2 AND action=?",target,actions[0]),1)
  assert.equal(scalar("SELECT count(DISTINCT candidate) n FROM learning_credit WHERE root_id=? AND target=?",id,target),1)
  assert.equal(scalar("SELECT count(*) n FROM learning_credit WHERE root_id=? AND target=?",id,target),adopt?2:1)
  for(const page of pages){
    const list=await learn(page,{domain:"project",action:"memory.list"})
    assert.equal(list.items.filter(row=>row.kind==="attribution").length,1)
  }
  console.error("Dual prepared revision 1, winner",actions[0],adopt?"lost reply recovered after Electron restart":"stale adoption refused")
}

async function publication(pages,root,publishFirst){
  const [left,right]=pages
  const {id,session,output:{artifact,version,hash,decision}}=root
  const name=publishFirst?"复核交付甲":"复核交付乙"
  const old=scalar("SELECT count(*) n FROM skills WHERE state='active'")
  const method=input=>left.evaluate(req=>window.harness.projects.learning(req),{space,session,kind:"learn",input})
  await left.evaluate(ref=>window.harness.projects.openSession(ref),{space,id:session})
  const withdrawal={space,action:"withdraw",artifact,version,hash,decision}
  phase=publishFirst?order("approve","withdraw"):order("withdraw","approve")
  const [result,revoke]=await Promise.all([
    method({op:"draft",task:id,name}),
    right.evaluate(req=>window.harness.projects.outcome(req),withdrawal)
  ].map(async request=>{
    try{return {status:"fulfilled",value:await request}}
    catch(reason){
      if(phase.pending.size!==2)throw reason
      return {status:"rejected",reason}
    }
  }))
  assert.equal(phase.pending.size,2,[result.reason,revoke.reason].join(" "))
  assert.equal(revoke.status,"fulfilled",String(revoke.reason))
  assert.equal(phase.pending.get("withdraw").input.decision,decision)
  phase=undefined
  assert.equal(result.status,publishFirst?"fulfilled":"rejected",String(result.reason))
  assert.equal(scalar("SELECT count(*) n FROM skills WHERE state='active'"),old+Number(publishFirst))
  if(publishFirst){
    const {slug,version,digest}=result.value
    assert.equal(result.value.name,name)
    assert.equal(result.value.scripts,false)
    assert.equal(scalar("SELECT count(*) n FROM skills WHERE slug=? AND version=? AND package_hash=?",slug,version,digest),1)
    await assert.rejects(method({op:"load",slug,version,digest}))
  }
  assert.deepEqual((await method({op:"search",query:name})).items,[])
  await assert.rejects(preview(right,id))
  assert.equal(decisions(),4)
  console.error("Publication",publishFirst?"first, source withdrawn, load denied":"after withdrawal refused")
}
async function exercise(){
  const pages=[await open(0),await open(1)]
  assert.notEqual(apps.get(0).app.process().pid,apps.get(1).app.process().pid)
  assert.equal(decisions(),0)
  await compete(pages,roots[0].id,true)
  await compete(pages,roots[1].id,false)
  await publication(pages,roots[2],true)
  await publication(pages,roots[3],false)
  for(const [index,questions] of [[0,["确认发布","加载","确认发布"]],[1,["撤回验收","撤回验收"]]])
    assert.deepEqual(await apps.get(index).app.evaluate(({app})=>app.raceQuestions),questions)
  // Each draft has a separate skill.publish journal root, even when
  // withdrawal wins. Neither attempt may replace a reviewed source task.
  assert.equal(scalar("SELECT count(*) n FROM tasks"),6)
  for(const {id,session} of roots){
    assert.equal(scalar("SELECT count(*) n FROM tasks WHERE root_task_id=task_id AND task_id=? AND session_id=? AND space_id=?",id,session,space),1)
  }
  assert.equal(scalar(`SELECT count(*) n FROM tasks t JOIN tool_journal j USING(owner_id,space_id,task_id)
    WHERE t.root_task_id=t.task_id AND j.execution_id=t.task_id AND j.tool_name='skill.publish'`),2)
  assert.equal(scalar("SELECT count(*) n FROM personal_inference"),0)
  assert.equal(scalar("SELECT count(*) n FROM learning_credit"),3)
  assert.equal(scalar("SELECT count(DISTINCT candidate) n FROM learning_credit"),2)
  console.error("Four isolated roots, four decisions, two independent candidates, one live attribution, zero model attempts")
}
// Publications are deliberately read-only. Restore only these synthetic
// files' writable bit so the owning Rust Temp can remove its own directory.
async function cleanup(dir){
  assert.equal(await realpath(dir),dir)
  for(const item of await readdir(dir,{withFileTypes:true})){
    const file=join(dir,item.name)
    assert(!item.isSymbolicLink())
    if(item.isDirectory())await cleanup(file)
    else if(item.name==="SKILL.md"){
      assert.equal((await lstat(file)).nlink,1)
      await chmod(file,0o600)
    }
  }
}
let timeout
try{
  const limit=new Promise((_,reject)=>{timeout=setTimeout(()=>reject(Error("isolated race timeout")),240000)})
  await Promise.race([exercise(),failure,limit])
}finally{
  clearTimeout(timeout)
  try{await Promise.all([...apps.keys()].map(close))}
  finally{
    input.close()
    process.stdin.unref?.()
    database.close()
    const skills=join(profile,"skills")
    if(await lstat(skills).catch(e=>{if(e.code!=="ENOENT")throw e}))await cleanup(skills)
  }
}
process.stdout.write("verified\n")
