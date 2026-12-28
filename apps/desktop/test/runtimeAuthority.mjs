// Main-process lifecycle interleavings. No filesystem outside the temporary profile.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {EventEmitter} from "node:events"
import {mkdir,mkdtemp,rm,stat,writeFile} from "node:fs/promises"
import {tmpdir} from "node:os"
import {join} from "node:path"
import {mock} from "node:test"
import {build} from "esbuild"

const scratch=await mkdtemp(join(tmpdir(),"centaurus-authority-"))
const profile=join(scratch,"project-tasks")
const sha=s=>createHash("sha256").update(s).digest("hex")
const tick=()=>new Promise(resolve=>setImmediate(resolve))
async function load(name){
  const result=await build({entryPoints:["electron/"+name+".ts"],bundle:true,platform:"node",format:"esm",write:false,
    plugins:[{name:"isolated-app",setup(builder){
      builder.onResolve({filter:/^electron$/},()=>({path:"electron",namespace:"fixture"}))
      builder.onLoad({filter:/.*/,namespace:"fixture"},()=>({
        contents:"export const app={getPath:()=>"+JSON.stringify(scratch)+"},dialog={}"
      }))
    }}]})
  return import("data:text/javascript;base64,"+Buffer.from(result.outputFiles[0].contents).toString("base64"))
}
const capabilities=["execution_authority_v1","agent_dispatch_gate_v1","dispatch_challenge_v1"]
async function grants(){
  const {executionAuthority}=await load("runtime/executionAuthority")
  const sent=[]
  let closed=0
  const run=(n,control_epoch=1)=>({run_ref:sha("run/"+n),control_epoch,renewal_proof:sha("proof/"+n)})
  const drain=Promise.withResolvers()
  const authority=executionAuthority(async cmd=>{
    sent.push(cmd)
    if(cmd.op==="run.release_all")return drain.promise
    return true
  },()=>{closed++})
  mock.timers.enable({apis:["setInterval"]})
  try{
    authority.negotiate(capabilities)
    const before=authority.generation()
    authority.install(run(1),before,"tasks")
    authority.install(run(2),before,"personal")
    authority.install(run(2),before,"personal")
    mock.timers.tick(9999)
    assert.equal(sent.length,0)
    mock.timers.tick(1)
    await tick()
    assert.deepEqual(sent,[1,2].map(n=>({op:"run.renew",control_epoch:1,run_ref:run(n).run_ref,proof:run(n).renewal_proof})))
    authority.releasePersonal("personal")
    await tick()
    assert.deepEqual(sent.at(-1),{op:"run.release",run_ref:run(2).run_ref,control_epoch:1})
    mock.timers.tick(10000)
    await tick()
    assert.equal(sent.length,4)
    assert.deepEqual(sent.at(-1),sent[0])
    const done=authority.releaseAll()
    assert.equal(authority.releaseAll(),done)
    assert.deepEqual(sent.slice(-2),[{op:"run.release",run_ref:run(1).run_ref,control_epoch:1},{op:"run.release_all"}])
    assert.equal(authority.wait(),done)
    drain.resolve(true)
    await done
    authority.install(run(3),before,"tasks")
    mock.timers.tick(10000)
    assert.equal(sent.length,6)
    authority.install(run(4),authority.generation(),"tasks")
    authority.disconnect()
    mock.timers.tick(10000)
    assert.equal(sent.length,6)
    assert.equal(closed,0)
    const failed=executionAuthority(async()=>false,()=>{closed++})
    failed.negotiate(capabilities)
    await assert.rejects(failed.releaseAll(),/ERR_SCOPE_INVALID/)
    assert.equal(closed,1)
    const old=executionAuthority(async()=>assert.fail(),()=>{closed++})
    old.negotiate(["agent_dispatch_gate_v1"])
    assert.throws(()=>old.install(run(4),old.generation(),"tasks"),/ERR_SCOPE_INVALID/)
    assert.equal(closed,2)
  }finally{mock.timers.reset()}
}

async function sessions(){
  const {registerProjectTasks}=await load("ipc/projectTasks")
  const owner="a".repeat(32),db=join(profile,"tasks.sqlite3")
  await mkdir(profile)
  await writeFile(db,"")
  const {dev,ino}=await stat(db,{bigint:true})
  await writeFile(join(profile,"owner"),owner)
  await writeFile(join(profile,"binding"),sha(owner+":"+dev+"-"+ino))
  const disconnected=Promise.withResolvers(),botRead=Promise.withResolvers(),inFlight=Promise.withResolvers()
  const webContents=Object.assign(new EventEmitter(),{isDestroyed:()=>false,send(){}})
  const win=Object.assign(new EventEmitter(),{webContents,isDestroyed:()=>false,contentView:{children:[]}})
  const channels=new Map(),ops=[]
  let delayed=false
  const service=async req=>{
    if(req.op==="profile.prepare")return {ready:true}
    if(req.op==="task_space_v1")return {capability:req.op,client_id:sha("cid"),registration_ref:sha("rid"),pending_root:scratch,
      capabilities:["execution_authority_v1","bot_read_v1","bot_receipt_v1","assignment_read_v1"],
      bot_actions:["bot.binding.list","bot.binding.get","operation.get"],bot_workspace:sha("workspace")}
    ops.push(req.op)
    if(req.op==="bot.read"){
      if(delayed){inFlight.resolve();return botRead.promise}
      return {items:[{bot_id:owner}]}
    }
    if(req.op==="session.open")return {...req,draft:{goal:"",kind:"",sources:[],model:"auto"}}
    if(req.op==="session.archive")return true
    assert.fail(req.op)
  }
  let blocked
  const bridge=registerProjectTasks(win,(k,v)=>channels.set(k,v),service,undefined,disconnected.promise,undefined,{
    releaseRuns:async()=>{ops.push("release");await blocked?.promise},storage:{}
  })
  await bridge.ensureLedger()
  const space="b".repeat(32),ref={space,id:"c".repeat(32)},next={space:"d".repeat(32),id:"e".repeat(32)}
  const open=(ref,before=null)=>channels.get("project-open-session")({ref,before})
  const read=(space,bot_id)=>channels.get("project-bot-read")({space,
    request:bot_id?{action:"bot.binding.get",bot_id}:{action:"bot.binding.list"}})
  assert.deepEqual(await channels.get("project-bot-available")(),{enabled:false,maintenance:false,readOnly:true})
  const blank=(await read(space)).items[0].bot_id
  await read(next.space)
  await assert.rejects(read(space,blank),/ERR_BOT_CHANGED/)
  await open(ref)
  ops.length=0
  await open(ref)
  await open(ref,2)
  assert.deepEqual(ops,["session.open","session.open"])
  const prior=(await read(space)).items[0].bot_id
  await open({...ref,id:"f".repeat(32)})
  await assert.rejects(read(space,prior),/ERR_BOT_CHANGED/)
  ops.length=0
  blocked=Promise.withResolvers()
  const switched=open(next)
  await tick()
  assert.deepEqual(ops,["release"])
  blocked.resolve()
  await switched
  assert.deepEqual(ops,["release","session.open"])
  assert.deepEqual(await bridge.scope(),{space:next.space,session:next.id})
  await channels.get("project-archive-session")({ref:next,generation:2,archived:true})
  assert.deepEqual(ops.slice(-2),["release","session.archive"])
  await channels.get("project-release-session")()
  assert.equal(await bridge.scope(),undefined)
  ops.length=0
  win.webContents.emit("did-start-navigation",{},"about:blank",false,false)
  assert.deepEqual(ops,[])
  win.webContents.emit("did-start-navigation",{},"about:blank",false,true)
  await tick()
  win.webContents.emit("render-process-gone")
  await tick()
  win.emit("closed")
  await tick()
  assert.deepEqual(ops,["release","release","release"])
  blocked=Promise.withResolvers()
  const failed=open(ref)
  blocked.reject(Error("offline"))
  await assert.rejects(failed)
  assert.equal(ops.at(-1),"release")
  assert.equal(await bridge.scope(),undefined)
  const old=(await read(space)).items[0].bot_id
  delayed=true
  const late=read(space,old)
  await inFlight.promise
  disconnected.resolve()
  await tick()
  botRead.resolve({bot_id:owner})
  await assert.rejects(late,/ERR_BOT_CHANGED/)
  const count=ops.length
  await assert.rejects(read(space,old),/ERR_BOT_CHANGED/)
  assert.equal(ops.length,count)
  assert.deepEqual(await channels.get("project-bot-available")(),{enabled:false,maintenance:false})
}
try{
  await grants()
  await sessions()
  console.log("Execution authority passed: task-scoped renewal, release ACK, stale grants, failed close, session and document lifecycle")
}finally{await rm(scratch,{recursive:true,force:true,maxRetries:5})}
