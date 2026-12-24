// Exercise the actual transport with memory pipes. No credential store,
// machine profile, operating system window, or subprocess is needed.
import assert from "node:assert/strict"
import {build} from "esbuild"

const fixture=String.raw`
import {EventEmitter} from "node:events"
import {Duplex,PassThrough} from "node:stream"
export const app=Object.assign(new EventEmitter(),{
  getPath:()=>"isolated-profile",getAppPath:()=>"app",isPackaged:!!globalThis.transportTest.packaged,
})
globalThis.transportTest.app=app
export function createConnection(path){
  const state=globalThis.transportTest
  state.pipe=Object.assign(new Duplex({read(){},write(data,encoding,callback){
    state.frames.push(JSON.parse(data.toString()));callback()
  }}),{path,unref(){}})
  return state.pipe
}
export function spawn(...args){
  const {calls,frames}=globalThis.transportTest
  calls.push(args)
  const child=Object.assign(new EventEmitter(),{stdin:new PassThrough(),stdout:new PassThrough(),unref(){}})
  child.stdin.on("data",data=>{
    if (/^[0-9]+-[0-9]+\n$/.test(data.toString())) globalThis.transportTest.proof=data.toString()
    else frames.push(JSON.parse(data.toString()))
  })
  globalThis.transportTest.child=child
  return child
}
`
globalThis.transportTest={calls:[],frames:[]}
async function bundle(packaged){
const {outputFiles}=await build({
  entryPoints:["electron/runtime/daemon.ts"],platform:"node",bundle:true,format:"esm",write:false,
  define:packaged?{"process.platform":'"win32"',"process.resourcesPath":'"resources"'}:{},
  plugins:[{name:"memory-pipes",setup(builder){
    builder.onResolve({filter:/^(electron|node:child_process|node:net)$/},args=>({path:args.path,namespace:"fixture"}))
    builder.onLoad({filter:/.*/,namespace:"fixture"},()=>({contents:fixture,loader:"js",resolveDir:process.cwd()}))
  }}],
})

return import("data:text/javascript;base64,"+Buffer.from(outputFiles[0].contents).toString("base64"))
}
const {startDaemon}=await bundle(false)
const service=startDaemon()
const {calls,child,frames}=globalThis.transportTest
assert.equal(calls.length,1)
const [binary,args,options]=calls[0]
assert.deepEqual(args,["desktop","isolated-profile"])
assert.equal(options.shell,false)
assert.equal(options.windowsHide,true)
const reply=(frame,payload)=>child.stdout.write(JSON.stringify({...frame,payload})+"\n")
const received=[]
let closed=0
const connect=()=>service.lease(binary,v=>received.push(v),()=>closed++)
assert.throws(()=>service.lease("other.exe",()=>{},()=>{}))
const old=connect()
assert.throws(connect)
assert.deepEqual(frames[0].payload,{lease:"open"})
const one=service.tasks({op:"space.list"})
const two=service.studio({op:"state"})
old.write({method:"plan.status"})
assert.deepEqual(frames.map(f=>f.lane),["personal","tasks","studio","personal"])
assert.equal(frames[3].id,frames[0].id)
assert.equal(new Set(frames.map(f=>f.id)).size,3)
reply(frames[2],{ok:"studio"})
reply(frames[0],{challenge:"first"})
reply(frames[1],{ok:"tasks"})
assert.deepEqual(await Promise.all([one,two]),["tasks","studio"])
assert.deepEqual(received,[{challenge:"first"}])
old.release()
assert.deepEqual(frames[4],{...frames[0],payload:{lease:"close"}})
assert.throws(()=>old.write({challenge:"first",choice:1}))
const current=connect()
assert.notEqual(frames[5].id,frames[0].id)
reply(frames[0],{notice:"stale"})
reply(frames[5],{notice:"live"})
assert.deepEqual(received,[{challenge:"first"},{notice:"live"}])
assert.throws(()=>current.write({method:"text.send",value:"x".repeat(1_048_576)}))
const pending=service.tasks({op:"space.list"})
reply({...frames.at(-1),lane:"studio"},{ok:"wrong lane"})
await assert.rejects(pending)
assert.equal(closed,1)
await assert.rejects(service.tasks({op:"space.list"}))
assert.throws(connect)
assert.equal(calls.length,1)
assert.equal(options.detached,false)
delete globalThis.transportTest
console.log("One daemon, interleaved task/content replies, private lease revocation and fail-closed routing passed")

const state=globalThis.transportTest={calls:[],frames:[],packaged:true}
const {startDaemon:launch}=await bundle(true)
const flush=()=>new Promise(resolve=>setImmediate(resolve))
const offer={connect:"c".repeat(64),proof:"a".repeat(64)}
const line=value=>JSON.stringify(value)+"\n"
for(const scenario of ["first","fresh","reattach","forged"]){
  state.frames.length=0
  state.proof=undefined
  const first=scenario==="first"
  const daemon=launch(first?"4294967295-9099999999999999":undefined)
  const child=state.child
  assert.equal(state.calls.at(-1)[2].detached,true)
  assert.deepEqual(state.calls.at(-1)[1],["desktop-resident","isolated-profile",...(first?["--first-profile"]:[])])
  assert.equal(state.proof,first?"4294967295-9099999999999999\n":undefined)
  const reply=daemon.tasks({op:"profile.prepare"})
  assert.equal(state.frames.length,0)
  if(first||scenario==="fresh"){
    child.stdout.write(line({resident:true}))
    await flush()
    assert.equal(state.frames.length,1)
    child.stdout.write(line({...state.frames[0],payload:{ok:"ready"}}))
    assert.equal(await reply,"ready")
    state.app.emit("will-quit")
    continue
  }
  child.stdout.write(line(offer))
  await flush()
  child.emit("close")
  assert.equal(state.frames.length,0)
  assert(state.pipe.path.endsWith("centaurus-desktop-"+offer.connect))
  if(scenario==="forged"){
    state.pipe.push(line({proof:"b".repeat(64)}))
    await assert.rejects(reply)
    assert.equal(state.frames.length,0)
    continue
  }
  state.pipe.push(line({proof:offer.proof}))
  await flush()
  assert.equal(state.frames.length,1)
  state.pipe.push(line({...state.frames[0],payload:{ok:"attached"}}))
  assert.equal(await reply,"attached")
  const lost=daemon.tasks({op:"task.review"})
  state.pipe.destroy()
  await assert.rejects(lost)
  assert.equal(state.frames.length,2)
}
assert.equal(state.calls.length,4)
delete globalThis.transportTest
console.log("Windows resident bootstrap, proof-before-write, helper exit and no replay passed")
