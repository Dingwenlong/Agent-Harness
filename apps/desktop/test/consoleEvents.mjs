// Isolated main-process protocol tests. No desktop process, account or network.
import assert from "node:assert/strict"
import {build} from "esbuild"
import {PassThrough} from "node:stream"
import {randomUUID} from "node:crypto"
import {mock} from "node:test"

async function load(entry){
  const result=await build({entryPoints:["electron/"+entry+".ts"],bundle:true,write:false,format:"esm",platform:"node"})
  return import("data:text/javascript;base64,"+Buffer.from(result.outputFiles[0].contents).toString("base64"))
}
const {readFrames,subscriptions,counter}=await load("runtime/daemonFrames")
const {watchPage}=await load("tasks/consoleWatch")
const id=randomUUID(),stream="a".repeat(32),epoch="3",after="9007199254740992"
const ack={subscription:id,v:1,stream,epoch,after}
const packet=(seq,patch={})=>({lane:"events",id,payload:{v:1,kind:"changed",stream,epoch,seq:String(BigInt(after)+BigInt(seq)),class:"attention",...patch}})
const seen=[],routes=subscriptions()
const install=()=>routes.install(ack,{stream,epoch,after,receive:(...a)=>seen.push(a)})
const route=f=>routes.route(f,Buffer.byteLength(JSON.stringify(f)))
assert.throws(()=>route(packet(1)))
assert(!counter("01")&&!counter("-1")&&!counter("9223372036854775808"))
assert(counter("9223372036854775807"))
const pipe=new PassThrough()
const serialized=JSON.stringify({id:randomUUID(),lane:"tasks",payload:{ok:ack}})
const lines=[]
let bad=false
readFrames(pipe,line=>{
  if(!lines.length)install()
  else if(JSON.parse(line).lane==="events")route(JSON.parse(line))
  lines.push(line)
},()=>{bad=true})
pipe.write(serialized+"\n"+JSON.stringify(packet(1))+"\n"+JSON.stringify(packet(1))+"\n")
assert.deepEqual(seen,[["changed","9007199254740993"]])
const large=JSON.stringify({id:randomUUID(),lane:"tasks",payload:{ok:"核对".repeat(2100)}})
const bytes=Buffer.from(large+"\n"+JSON.stringify(packet(2))+"\n")
for(let i=0;i<bytes.length;i+=13)pipe.write(bytes.subarray(i,i+13))
assert(!bad)
assert.equal(lines[3],large)
assert.equal(seen.length,2)
assert.throws(()=>route(packet(3,{goal:"unexpected"})))
assert.throws(()=>route(packet(3,{class:"private"})))
assert.throws(()=>route(packet(3,{seq:3})))
assert.throws(()=>route(packet(3,{v:2})))
route(packet(4))
assert.deepEqual(seen.at(-1),["reset"])
route(packet(5))
assert.equal(seen.length,3)
const other=subscriptions()
other.install(ack,{stream,epoch,after,receive:kind=>seen.push(kind)})
other.route(packet(1,{epoch:"4"}),210)
assert.equal(seen.at(-1),"reset")
other.route(packet(2),210)
assert.equal(seen.length,4)
pipe.write('{"lane":"events","id":"'+id+'","payload":"'+ "x".repeat(1030))
assert(bad,"reject oversized unterminated events during accumulation")
pipe.destroy()

const commands=[],signals=[]
let emit,reply
const lease=watchPage(async(cmd,sub)=>{
  commands.push(cmd.op)
  if(sub){
    emit=sub.receive
    emit("changed",String(BigInt(after)+1n))
    return ack
  }
  if(cmd.op==="console.changes")return {head:String(BigInt(after)+2n)}
  return true
},{anchor:randomUUID(),stream,epoch,head:after,deadline:Date.now()+20000},v=>signals.push(v))
assert(await lease.start())
const change=lease.changes().then(data=>{reply=data})
await new Promise(resolve=>setTimeout(resolve,25))
assert(!reply)
assert.deepEqual(signals,[false])
emit("changed",String(BigInt(after)+2n))
await change
assert(!lease.dirty())
emit("reset")
emit("changed",String(BigInt(after)+3n))
lease.close()
assert.deepEqual(signals,[false,true])
assert.deepEqual(commands,["console.subscribe","console.changes","console.unsubscribe"])
// Advance the 120 s clock without sleeping. Keep heartbeats healthy, then
// race renewal against a queued change. Only the full snapshot can renew.
const {consoleReader}=await load("tasks/agentConsole")
mock.timers.enable({apis:["Date","setTimeout"],now:1000000})
try{
  let sub,ttl=120000
  const requests=[],notices=[]
  const reader=consoleReader(async (request,listener)=>{
    requests.push(request)
    if(request.op==="console.unsubscribe")return true
    if(request.op==="console.subscribe"){
      sub=listener
      return {...ack,subscription:randomUUID()}
    }
    assert.equal(request.op,"console.snapshot")
    return {snapshot:"e".repeat(64),at:Date.now(),rows:[{id:"d".repeat(32),group:"active"}],
      counts:{all:51},offset:request.cursor?.offset??0,more:!request.cursor,
      watch:{anchor:randomUUID(),head:after,stream,epoch,deadline:Date.now()+ttl}}
  },async()=>assert.fail(),()=>true,(token,reset)=>notices.push([token,reset]))
  const loadPage=async cursor=>{
    const {ok}=await reader.snapshot({space:"c".repeat(32),filter:{group:"all",mode:"all",query:""},cursor})
    assert(await reader.watch(ok.snapshot))
    return ok
  }
  const first=await loadPage(null)
  const second=await loadPage(first.next)
  for(let i=0;i<10;i++){
    mock.timers.tick(10000)
    sub.receive("heartbeat")
  }
  mock.timers.tick(9999)
  assert.deepEqual(notices,[])
  sub.receive("changed",String(BigInt(after)+1n))
  mock.timers.tick(20)
  assert.deepEqual(notices,[[second.snapshot,false]])
  const old=sub
  const fresh=await loadPage(second.current)
  assert.equal(fresh.offset,50)
  assert.notEqual(fresh.snapshot,second.snapshot)
  assert.notEqual(fresh.rows[0].ref,second.rows[0].ref)
  assert.equal(requests.filter(r=>r.op==="console.snapshot").length,3)
  old.receive("reset")
  assert.equal(notices.length,1)
  sub.receive("reset")
  assert.deepEqual(notices.at(-1),[fresh.snapshot,true])
  assert.deepEqual(await reader.detail({snapshot:fresh.snapshot,ref:fresh.rows[0].ref}),{error:"changed"})

  // An earlier authorization deadline and a failed heartbeat are hard resets.
  ttl=12000
  const limited=await loadPage(null)
  mock.timers.tick(ttl)
  assert.deepEqual(notices.at(-1),[limited.snapshot,true])
  ttl=120000
  const stalled=await loadPage(null)
  mock.timers.tick(15000)
  assert.deepEqual(notices.at(-1),[stalled.snapshot,true])
  reader.close()
  mock.timers.tick(120000)
  assert.equal(notices.length,4)
}finally{mock.timers.reset()}
console.log("Bounded frames, sequence checks, same-page renewal, authorization expiry and resets passed")
