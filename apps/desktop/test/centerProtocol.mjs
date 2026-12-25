import assert from "node:assert/strict"
import {build} from "esbuild"
import {mock} from "node:test"
import {randomUUID} from "node:crypto"

const r=await build({entryPoints:["electron/tasks/taskCenter.ts"],bundle:true,write:false,format:"esm",platform:"node"})
const {centerReader}=await import("data:text/javascript;base64,"+Buffer.from(r.outputFiles[0].contents).toString("base64"))
const home="a".repeat(32),other="b".repeat(32),id="1".repeat(32),secret="do-not-export"
const shape={view:"center",scope:"all",mode:"all",group:"all",legacyStatus:null,query:"",cursor:null}
const row={id,space:home,kind:"task",title:"整理清单",mode:"work",group:"attention",stage:"approval",outcome:"pending",
  invalidated:false,withdrawn:false,created:null,boards:[],detached:false,source:secret,policy:secret,raw:secret}
const proof="2".repeat(64)
const data={snapshot:proof,at:Date.now(),offset:0,coverage:"full",rows:[row],counts:{all:1,attention:1,active:0,ended:0,acceptance:0,debug:secret},
  previous:null,next:null,scopes:[{space:home,name:"Project",boards:[],path:secret}],leak:secret}
let calls=0,answer=()=>data,signal
const released=[],changes=[]
const reader=centerReader(async(q,subscription)=>{
  calls++
  if(q.op==="console.subscribe"){signal=subscription;return {subscription:randomUUID()}}
  if(q.op==="console.unsubscribe"){released.push(q.subscription);return true}
  assert.equal(q.op,"space.page")
  assert.equal(q.view,"center")
  return answer(q.input)
},()=>true,(...args)=>changes.push(args))
const denied=async q=>assert.equal((await reader.list(q)).error,"denied")
for(const invalid of [{owner:home},{space:home},{scope:home},{after:null},{query:"x".repeat(49)},{query:"a\n"},{cursor:1},
  {view:"all"},{group:"unknown"},{mode:"task"},{legacyStatus:"forged"}])await denied({...shape,...invalid})
assert.equal(calls,0)
const alias=reader.project(home)
const {ok:first}=await reader.list(shape)
for(const value of [home,secret,proof,id])assert(!JSON.stringify(first).includes(value))
assert.equal(first.scopes[0].ref,alias)
assert.equal(first.rows[0].projectLabel,"Project")
const target={view:"center",snapshot:first.snapshot,ref:first.rows[0].ref}
answer=i=>{
  assert.deepEqual(i.resolve,{snapshot:proof,kind:"task",space:home,id})
  return {kind:"task",space:home,id,session:home,board:null,grant:secret}
}
assert.deepEqual((await reader.resolve(target)).ok,{kind:"task",space:home,id,session:home,board:null})
reader.observation("close",{view:"center",snapshot:first.snapshot})
answer=()=>data
const back=(await reader.list(shape)).ok
assert.equal(back.focus,back.rows[0].ref)
assert.notEqual(first.snapshot,back.snapshot)
assert.notEqual(first.rows[0].ref,back.focus)
assert.equal((await reader.resolve(target)).error,"changed")
answer=()=>({...data,coverage:"partial",counts:null})
assert.equal((await reader.list(shape)).ok.counts,null)
answer=()=>({...data,rows:[{...row,space:other}]})
await denied(shape)
answer=()=>({...data,rows:[{...row,stage:secret}]})
await denied(shape)
mock.timers.enable({apis:["setTimeout"]})
try{
  let resume
  answer=()=>new Promise(r=>{resume=r})
  const pending=reader.list(shape)
  mock.timers.tick(8000)
  assert.deepEqual(await pending,{error:"timeout"})
  resume(data)
  await new Promise(r=>setImmediate(r))
  answer=()=>({...data,watch:{anchor:randomUUID(),stream:home,epoch:"1",head:"2",deadline:data.at+120000}})
  const {ok:p}=await reader.list({...shape,scope:alias})
  const info={view:"center",snapshot:p.snapshot}
  assert(await reader.observation("watch",info))
  signal.receive("changed","3")
  mock.timers.tick(20)
  assert.deepEqual(changes,[[p.snapshot,false]])
  signal.receive("reset")
  assert.equal(released.length,1)
  assert.deepEqual(changes.at(-1),[p.snapshot,true])
  assert(!reader.observation("watch",info))
  const {ok:q}=await reader.list({...shape,scope:alias})
  const starting=reader.observation("watch",{view:"center",snapshot:q.snapshot})
  reader.reset()
  assert.equal(await starting,false)
  assert.equal(released.length,2)
  signal.receive("reset")
  assert.equal(changes.length,2)
  await denied({...shape,scope:alias})
}finally{mock.timers.reset()}
console.log("center protocol: allowlist, scope, expiry, late replies, focus, watch lifecycle ok")
