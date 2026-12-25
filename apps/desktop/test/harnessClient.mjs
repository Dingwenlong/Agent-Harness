import assert from "node:assert/strict"
import {build} from "esbuild"

const result=await build({
  stdin:{loader:"ts",resolveDir:process.cwd(),contents:`
    export * from "./shared/sdk"
    export * from "./web/shell/harnessTransport"
    export * from "./test/harnessConsumer"
  `},platform:"browser",format:"esm",bundle:true,write:false,metafile:true
})
assert(!Object.keys(result.metafile.inputs).some(path=>path.includes("electron/")))
assert.equal(Object.values(result.metafile.outputs)[0].imports.length,0)
const {HarnessClient,HarnessError,consume,observe,desktopTransport,sdkVersion,protocol}=
  await import("data:text/javascript;base64,"+Buffer.from(result.outputFiles[0].contents).toString("base64"))
assert.equal(sdkVersion,"0.2.1-r2")
assert.deepEqual(protocol,{name:"centaurus.runtime",min:1,max:1})
const code=expected=>error=>error instanceof HarnessError&&error.code===expected&&error.message===expected&&
  typeof error.correlation==="string"&&!JSON.stringify(error).includes("private")
const reads=["project.open","task.get","artifact.get","conversation.find"]
const events=["project.snapshot","events.next","events.cancel"]
const session={protocol:protocol.name,version:1,valid_until:Date.now()+60000,capabilities:reads}
const page={project:"here",projects:[{token:"here",name:"Example",path:"private"}],
  rows:[{row:"row",title:"Task",state:"waiting",grant:"private"}],more:false}
const detail={title:"Task",goal:"goal",criterion:"check",state:"waiting",key:"private"}
const history={items:[],cursor:null,local_only:true,provenance:"unknown",availability:"available",reason_code:"ok",secret:"private"}

// Run exactly the same consumer against a desktop-shaped restricted bridge and
// an independent in-memory implementation. Neither sees the original channel.
for(const desktop of [true,false]){
  const calls=[]
  let listener,readTask=async()=>detail,tried=0
  function host(overrides={}){
    const description={...session,...overrides}
    const onLost=f=>{listener=f;return ()=>{listener=undefined}}
    const source={
      onLost,describe:async()=>description,
      open:async()=>{calls.push("open");if(!tried++)throw {code:"busy",message:"private"};return page},
      evidence:async()=>{calls.push("task");return readTask()},
      find:async()=>{calls.push("history");return history}
    }
    if(!desktop)return source
    return desktopTransport({onRuntimeClosed:onLost,async runtime(req){
      switch(req.action){
        case "describe":return {session:description}
        case "list":return {page:await source.open()}
        case "read":return {detail:await source.evidence()}
        case "history":return {history:await source.find()}
        default:assert.fail("unexpected desktop action")
      }
    }})
  }
  await assert.rejects(consume(host({version:2}),()=>{}),code("protocol_incompatible"))
  await assert.rejects(consume(host({protocol:"other"}),()=>{}),code("protocol_incompatible"))
  await assert.rejects(consume(host({valid_until:0}),()=>{}),code("revoked"))
  await assert.rejects(consume(host({capabilities:[null]}),()=>{}),code("invalid_response"))
  await assert.rejects(consume(host({capabilities:[]}),()=>{}),code("capability_unavailable"))
  assert.deepEqual(calls,[])
  assert.equal(listener,undefined)
  let cleared=0
  const {client,page:first}=await consume(host({capabilities:[...reads,...events,"task.submit","client.revoke","member.write","desktop.handoff"]}),()=>cleared++)
  assert.deepEqual(calls,["open","open"])
  assert(!first.live&&first.history)
  for(const action of ["member.write","task.submit","client.revoke","desktop.handoff",...events])assert(!client.can(action))
  assert(!("request" in client)&&!("revoke" in client)&&!("host" in client))
  await assert.rejects(client.prepare("do not send"),code("capability_unavailable"))
  await assert.rejects(client.task("unknown"),code("stale"))
  await assert.rejects(client.open({project:"elsewhere"}),code("stale"))
  await assert.rejects(client.find("elsewhere",{}),code("stale"))
  const task=await client.task("row")
  const found=await client.find(first.project,{mode:"search",query:"example"})
  assert(!JSON.stringify([first,task,found]).includes("private"))
  assert.deepEqual(calls,["open","open","task","history"])
  readTask=async()=>({...detail,version:1})
  await assert.rejects(client.task("row"),code("invalid_response"))
  let complete
  readTask=()=>new Promise(resolve=>{complete=resolve})
  const old=client.task("row")
  listener("disconnected")
  complete(detail)
  await assert.rejects(old,code("disconnected"))
  assert.equal(cleared,1)
  assert.equal(listener,undefined)
  assert(!client.can("project.open"))
  await assert.rejects(client.task("row"),code("disconnected"))
  const limited=(await consume(host({capabilities:reads.slice(0,3)}),()=>{})).client
  assert(!limited.can("conversation.find"))
  await assert.rejects(limited.find("here",{}),code("capability_unavailable"))
  limited.disconnect()
}

// The independent observer has no capability to inspect bodies. Its cursor
// stays inside the SDK, including on reset, cancellation and resumed demand.
const space="a".repeat(32),scope_id="b".repeat(64),cursor="c".repeat(32)
const start={cursor,seq:0},one={status:"changed",cursor:"d".repeat(32),seq:1}
const two={status:"changed",cursor:"e".repeat(32),seq:2}
const replies=[{status:"idle",...start},one,one,two,{...two,seq:5}]
const frames=[]
let subscription=start,lost,revoke,finish
const reader=observe({
  description:{...session,type:"session.describe",project:space,capabilities:["project.open",...events]},
  onLost:f=>{revoke=f;return ()=>{revoke=undefined}},
  async request(frame){
    frames.push(frame)
    if(frame.op==="events.cancel")return {status:"cancelled"}
    if(frame.op==="events.next")return replies.shift()??new Promise(resolve=>{finish=resolve})
    return {space,scope_id,tasks:[{task_ref:"1".repeat(32)}],subscription}
  }
},space)
const {client:watch,page:snap}=await consume(reader,()=>{lost=true})
assert(snap.live&&!JSON.stringify(snap).includes(cursor))
const signal=new AbortController().signal
const previous=watch.changes(signal)
await watch.snapshot()
await assert.rejects(previous.next(),code("stale"))
const beforeRead=frames.length
const iterator=watch.changes(signal)
assert.equal(frames.length,beforeRead)
assert.deepEqual((await iterator.next()).value,{seq:1,status:"changed"})
assert.equal(frames.length,beforeRead+2)
await assert.rejects(watch.changes(signal).next(),code("busy"))
assert.deepEqual((await iterator.next()).value,{seq:2,status:"changed"})
await assert.rejects(iterator.next(),code("stale"))
assert.deepEqual(frames.slice(beforeRead).map(f=>f.cursor),[cursor,cursor,one.cursor,one.cursor,two.cursor,two.cursor])
assert.equal(frames.at(-1).op,"events.cancel")
await assert.rejects(watch.changes(signal).next(),code("stale"))
await watch.snapshot()
replies.push({status:"reset"})
await assert.rejects(watch.changes(signal).next(),code("stale"))
subscription=null
assert(!(await watch.snapshot()).live)
await assert.rejects(watch.changes(signal).next(),code("stale"))
subscription=start
await watch.snapshot()
const abort=new AbortController()
const pending=watch.changes(abort.signal).next()
await assert.rejects(watch.snapshot(),code("busy"))
await assert.rejects(watch.open(),code("busy"))
abort.abort()
finish(one)
assert((await pending).done)
assert.equal(frames.at(-1).op,"events.cancel")
await watch.snapshot()
const late=watch.changes(signal).next()
revoke("revoked")
assert(lost&&!watch.can("events.next"))
finish(one)
await assert.rejects(late,code("revoked"))
for(const reason of ["access_denied","denied","disconnected"]){
  const source=observe({
    description:{...session,type:"session.describe",project:space,capabilities:["project.open",...events]},
    onLost:()=>()=>{},
    async request(f){
      if(f.op==="events.next")return {type:"error",code:reason,detail:"private"}
      return {space,scope_id,tasks:[],subscription:start}
    }
  },space)
  let cleared=false
  const {client}=await consume(source,()=>{cleared=true})
  await assert.rejects(client.changes(signal).next(),code(reason==="access_denied"?"denied":reason))
  assert(cleared&&!client.can("project.open"))
}

// Only the separate checklist.local.v1 contract can offer an intent. The
// trusted host stores one minimal operation before submission, never the text.
let slot=null,prepared,sent=0,verified=0,mode="timeout",accepted=true
const digest="a".repeat(64),intent_ref="c".repeat(32),task_ref="d".repeat(32)
const acceptedReply={status:"accepted",request_digest:digest,task_ref,revision:1,foreground:"private"}
const host={
  describe:async()=>({...session,capabilities:["project.open","checklist.local.v1"]}),
  onLost:()=>()=>{},open:async()=>page,
  checklist:{
    pending:async()=>slot,
    async prepare(project,text,key){
      assert.equal(project,"here")
      assert.match(key,/^[a-f0-9]{32}$/)
      prepared=key
      return {intent_ref,request_digest:digest,proof:"private"}
    },
    async reserve(project,op){assert(!slot);slot=op},
    async submit(project,op,ref){
      assert.equal(ref,intent_ref)
      assert.deepEqual(slot,{op_key:prepared,request_digest:digest})
      sent++
      if(mode==="timeout"||mode==="disconnected")throw {code:mode,message:"private"}
      return {status:"rejected",code:"cancelled",request_digest:mode==="wrong"?"0".repeat(64):digest}
    },
    async lookup(project,op){assert.deepEqual(slot,op);verified++;return accepted?acceptedReply:{status:"unknown"}},
    async settle(project,op){assert.deepEqual(slot,op);slot=null}
  }
}
const connect=async()=>{const c=await HarnessClient.connect(host,()=>{});await c.open();return c}
const writer=await connect()
assert(!writer.can("events.next"))
const intent=await writer.prepare("input")
assert.deepEqual(intent,{intent_ref,request_digest:digest})
await assert.rejects(writer.submit({...intent}),code("stale"))
assert.deepEqual(await writer.submit(intent),{task_ref,revision:1})
await assert.rejects(writer.submit(intent),code("stale"))
assert.deepEqual([slot,sent,verified],[null,1,1])
mode="cancelled"
await assert.rejects(writer.submit(await writer.prepare("input")),code("cancelled"))
assert.deepEqual([slot,sent,verified],[null,2,1])
mode="wrong";accepted=false
await assert.rejects(writer.submit(await writer.prepare("input")),code("unknown"))
await assert.rejects(writer.prepare("input"),code("unknown"))
assert(slot&&sent===3&&verified===2)
accepted=true
assert.deepEqual(await writer.recover(),{task_ref,revision:1})
assert.deepEqual([slot,sent,verified],[null,3,3])
mode="disconnected"
await assert.rejects(writer.submit(await writer.prepare("input")),code("unknown"))
assert(slot&&sent===4&&verified===3)
const fresh=await connect()
assert.deepEqual(await fresh.recover(),{task_ref,revision:1})
assert.deepEqual([slot,sent,verified],[null,4,4])
fresh.disconnect()
// Hold each response with the previous iterator paused at yield. A new
// snapshot/open replaces the old cursor. Writes and failed loads drain it.
for(const action of ["open","snapshot","prepare","submit","failedOpen"]){
  const controller=new AbortController()
  let begin,release,active=false,armed=false,cancels=0,collision=false
  const started=new Promise(resolve=>{begin=resolve})
  const gate=new Promise(resolve=>{release=resolve})
  async function hold(name,value){
    if(armed&&(name===action||name==="open"&&action==="failedOpen")){
      active=true
      begin()
      await gate
      active=false
      if(action==="failedOpen")throw {code:"stale"}
    }
    return value
  }
  const test=await HarnessClient.connect({
    describe:async()=>({...session,capabilities:["project.open",...events,"checklist.local.v1"]}),
    onLost:()=>()=>{},open:()=>hold("open",page),
    events:{
      snapshot:()=>hold("snapshot",{...page,subscription:start}),next:async()=>one,
      async cancel(project,token){
        collision||=active||project!=="here"||token!==one.cursor
        cancels++
      }
    },
    checklist:{pending:async()=>null,prepare:()=>hold("prepare",{intent_ref,request_digest:digest}),
      reserve:async()=>{},submit:()=>hold("submit",acceptedReply),settle:async()=>{}}
  },()=>{})
  await test.open()
  await test.snapshot()
  const iter=test.changes(controller.signal)
  assert.equal((await iter.next()).value.seq,1)
  const preview=action==="submit"?await test.prepare("draft"):undefined
  armed=true
  const request=action==="submit"?test.submit(preview):action==="prepare"?test.prepare("draft"):
    action==="snapshot"?test.snapshot():test.open()
  await started
  controller.abort()
  await Promise.resolve()
  assert.equal(cancels,0,action)
  release()
  if(action==="failedOpen")await assert.rejects(request,code("stale"))
  else await request
  await iter.return()
  assert.equal(collision,false,action)
  assert.equal(cancels,["open","snapshot"].includes(action)?0:1,action)
  test.disconnect()
}
console.log("R2-05 SDK browser build, desktop + standalone contract, observer and journal replay protection passed")
