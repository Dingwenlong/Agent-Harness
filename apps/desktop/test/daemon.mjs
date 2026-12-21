// Exercise the actual transport with memory pipes. No credential store,
// machine profile, operating system window, or subprocess is needed.
import assert from "node:assert/strict"
import {build} from "esbuild"

const fixture=`
import {EventEmitter} from "node:events"
import {PassThrough} from "node:stream"
export const app=Object.assign(new EventEmitter(),{
  getPath:()=>"isolated-profile",getAppPath:()=>"app",isPackaged:false,
})
export function spawn(...args){
  const {calls,frames}=globalThis.transportTest
  calls.push(args)
  const child=Object.assign(new EventEmitter(),{stdin:new PassThrough(),stdout:new PassThrough()})
  child.stdin.on("data",data=>frames.push(JSON.parse(data.toString())))
  globalThis.transportTest.child=child
  return child
}
`
globalThis.transportTest={calls:[],frames:[]}
const {outputFiles}=await build({
  entryPoints:["electron/daemon.ts"],platform:"node",bundle:true,format:"esm",write:false,
  plugins:[{name:"memory-pipes",setup(builder){
    builder.onResolve({filter:/^(electron|node:child_process)$/},args=>({path:args.path,namespace:"fixture"}))
    builder.onLoad({filter:/.*/,namespace:"fixture"},()=>({contents:fixture,loader:"js",resolveDir:process.cwd()}))
  }}],
})

const fixtureModule="data:text/javascript;base64,"+Buffer.from(outputFiles[0].contents).toString("base64")
const {startDaemon}=await import(fixtureModule)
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
delete globalThis.transportTest
console.log("One daemon, interleaved task/content replies, private lease revocation and fail-closed routing passed")
