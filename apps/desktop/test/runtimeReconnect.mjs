// Memory transports drive the real bootstrap + main-process adapter. The
// standalone Rust/Win32 pipe and package are covered by separate host tests.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {EventEmitter} from "node:events"
import {bundle} from "./daemonFixture.mjs"

const state=globalThis.transportTest={calls:[],frames:[],packaged:true}
const {startDaemon,desktopWindow}=await bundle(true)
const flush=()=>new Promise(resolve=>setImmediate(resolve))
const send=async data=>{state.pipe.push(JSON.stringify(data)+"\n");await flush()}
const offer={runtime_attached:true,connect:"c".repeat(64),proof:"d".repeat(64),instance_epoch:"e".repeat(32),
  pid:144,created:"134121234567891234"}
const proof={type:"desktop.verified",proof:offer.proof,instance_epoch:offer.instance_epoch,pid:offer.pid,created:offer.created}
const session={type:"session.describe",host_mode:"standalone",instance_epoch:offer.instance_epoch,
  registration_id:"b".repeat(32),valid_until:Date.now()+1_200_000,capabilities:["project.open","task.get","artifact.get","desktop.handoff"]}
async function begin(){
  state.frames.length=0
  state.calls.length=0
  const daemon=startDaemon()
  await assert.rejects(daemon.tasks({op:"profile.prepare"}))
  await assert.rejects(daemon.studio({op:"state"}))
  state.child.stdout.write(JSON.stringify(offer)+"\n")
  await flush()
  state.child.emit("close")
  assert.equal(state.pipe.path,"\\\\.\\pipe\\centaurus-runtime-desktop-"+offer.connect)
  assert.deepEqual(state.frames,[])
  return daemon
}
async function pair(){
  await send(proof)
  assert.deepEqual(state.frames,[{op:"desktop.pair",instance_epoch:offer.instance_epoch}])
}
for(const change of [{proof:"0".repeat(64)},{pid:1},{created:"1"},{instance_epoch:"f".repeat(32)},{resident:true}]){
  const daemon=await begin()
  await send({...proof,...change})
  assert.equal(await daemon.mode,"unavailable")
  assert.deepEqual(state.frames,[])
  assert.equal(state.calls.length,1)
  state.app.emit("will-quit")
}
for(const change of [{host_mode:"desktop"},{capabilities:["project.open"]},{valid_until:1},{instance_epoch:"a".repeat(32)}]){
  const daemon=await begin()
  await pair()
  await send({...session,...change})
  assert.equal(await daemon.mode,"unavailable")
  assert.equal(state.frames.length,1)
  state.app.emit("will-quit")
}
{
  const daemon=await begin()
  state.pipe.push("x".repeat(4096))
  await flush()
  assert.equal(await daemon.mode,"unavailable")
  assert.deepEqual(state.frames,[])
  state.app.emit("will-quit")
}
const space="a".repeat(32),id="b".repeat(32),ref="c".repeat(32),project={
  space,scope_id:"d".repeat(64),projects:[{space,name:"测试项目"}],tasks:[{id,task_ref:ref}],sessions:[],after_task:null,after_session:null,
}
// Pairing remains limited to 4 KiB. Only verified business frames can grow.
const output="# 待办清单\n\n"+"- [ ] 检查版本\n".repeat(256)
const hash=createHash("sha256").update(output).digest("hex")
const task={task_id:id,session_id:"8".repeat(32),run_ref:"9".repeat(64),task_revision:3,attempt:1,
  title:"检查版本",goal:"检查版本",criterion:"保留原文",recovery_state:"candidate",state:"completed",outcome:"pending",version:1,hash}
const artifact={version:1,hash,output,evidence:"生成一条",outcome:"pending"}
for(const scenario of ["handoff","different-owner","invalid-artifact","disconnect","stale"]){
  const daemon=await begin()
  await pair()
  await send(scenario==="handoff"?{...session,capabilities:[...session.capabilities,"conversation.find"]}:session)
  assert.equal(await daemon.mode,"runtime_attached")
  assert.equal(await daemon.reattached,false)
  await assert.rejects(daemon.tasks({op:"task_space_v1"}))
  await assert.rejects(daemon.tasks({op:"task.review"}))
  await assert.rejects(daemon.studio({op:"state"}))
  assert.throws(()=>daemon.lease(state.calls[0][0],()=>{},()=>{}))
  const contents=Object.assign(new EventEmitter(),{send:()=>{}})
  let focused=true,invoke,loaded=0
  const win=Object.assign(new EventEmitter(),{isDestroyed:()=>false,isEnabled:()=>true,isFocused:()=>focused,
    isVisible:()=>true,contentView:{children:[]},webContents:contents})
  const switching=desktopWindow(win,daemon,(channel,fn)=>{assert.equal(channel,"runtime");invoke=fn},async()=>{loaded++})
  await flush()
  assert.deepEqual(await invoke({action:"describe"}),{session:{protocol:"centaurus.runtime",version:1,
    valid_until:session.valid_until,capabilities:["project.open","task.get","artifact.get",
      ...(scenario==="handoff"?["conversation.find"]:[])]}})
  assert.equal(loaded,1)
  assert.deepEqual(await invoke({action:"mode"}),{mode:"runtime_attached"})
  const page=invoke({action:"list"})
  assert.deepEqual(state.frames.at(-1),{op:"project.open"})
  await send(project)
  assert.deepEqual(state.frames.at(-1),{op:"task.get",space,task_ref:ref})
  await send(task)
  const {page:{rows,project:projectToken,history}}=await page
  const lookup={action:"history",project:projectToken,query:{mode:"search",query:"原文"}}
  if(scenario==="handoff"){
    assert.equal(history,true)
    const request=invoke(lookup)
    assert.deepEqual(state.frames.at(-1),{op:"conversation.find",query:{project_ref:space,limit:12,mode:"search",query:"原文"}})
    const status={provenance:"unverified",availability:"available",reason_code:"source_unverified",local_only:true}
    const text="原文".repeat(1500)
    const original={...status,source_ref:"1".repeat(64),position:1,version:1,role:"assistant",text,range:{start:0,end:text.length}}
    await send({...status,cursor:null,items:[{...original,ticket:"never",session_id:task.session_id}]})
    assert.deepEqual(await request,{history:{...status,cursor:null,items:[original]}})
    const denied=invoke(lookup)
    await send({type:"error",code:"unavailable"})
    assert.deepEqual(await denied,{error:"stale"})
    assert.deepEqual(await invoke({...lookup,query:{...lookup.query,send:true}}),{error:"stale"})
  }else{
    assert.equal(history,undefined)
    assert.deepEqual(await invoke(lookup),{error:"stale"})
  }
  const row=rows[0].row
  assert.notEqual(row,ref)
  assert(!JSON.stringify(rows).includes(id))
  const before=state.frames.length
  for(const request of [{action:"list",project:space},{action:"read",row:id},{action:"read",row,op:"task.get"},{action:"handoff",row},{action:"task.submit"}])
    assert.equal((await invoke(request)).error,"stale")
  assert.equal(state.frames.length,before)
  if(scenario==="stale"){
    contents.emit("did-start-navigation")
    assert.equal((await invoke({action:"read",row})).error,"stale")
    daemon.shutdown()
    await switching
    state.app.emit("will-quit")
    continue
  }
  const read=invoke({action:"read",row})
  await send(task)
  assert.deepEqual(state.frames.at(-1),{op:"artifact.get",space,task_ref:ref,version:1,hash})
  if(scenario==="disconnect"||scenario==="invalid-artifact"){
    if(scenario==="disconnect")state.pipe.destroy()
    else await send({...artifact,output:"changed"})
    assert.deepEqual(await read,{error:"unavailable"})
    assert.equal(await switching,undefined)
    assert.equal(state.calls.length,1)
    state.app.emit("will-quit")
    continue
  }
  await send(artifact)
  const {detail}=await read
  assert.equal(detail.output,output)
  assert.equal(detail.reviewable,true)
  assert(!JSON.stringify(detail).includes(task.run_ref))
  focused=false
  assert.equal((await invoke({action:"handoff",row})).error,"stale")
  focused=true
  const handoff=async message=>{
    const result=invoke({action:"handoff",row})
    await send(task)
    await send(artifact)
    assert.deepEqual(state.frames.at(-1),{op:"desktop.handoff"})
    await send(message)
    return {result}
  }
  const busy=await handoff({type:"error",code:"instance_busy"})
  assert.deepEqual(await busy.result,{error:"busy"})
  assert.equal(state.calls.length,1)
  const next=await handoff({type:"handoff.ready"})
  assert.equal(state.calls.length,2)
  assert.equal(state.frames.some(f=>f.lane||!["desktop.pair","desktop.handoff","project.open","task.get","artifact.get","conversation.find"].includes(f.op)),false)
  state.child.stdout.write(JSON.stringify(scenario==="handoff"?{resident:true}:offer)+"\n")
  const host=await switching
  if(scenario==="handoff"){
    assert.equal(await host.daemon.mode,"owned")
    await host.ready()
    const {ready,review}=await next.result
    assert.equal(ready,true)
    assert.deepEqual(review,{space,id,session:task.session_id,run_ref:task.run_ref,attempt:1,revision:3,
      hash,version:1,evidence:artifact.evidence,state:"completed",outcome:"pending"})
    assert.deepEqual(await invoke({action:"mode"}),{mode:"owned"})
  }else{
    assert.equal(host,undefined)
    assert.deepEqual(await next.result,{error:"unavailable"})
  }
  state.app.emit("will-quit")
}
delete globalThis.transportTest
console.log("Direct Runtime attach: peer + epoch, no legacy frames, scoped reads, stale rejection, drain and owned-only switch passed")
