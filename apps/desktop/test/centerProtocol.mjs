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
// The trusted host alone asks for the richer shape. The renderer only gets
// a fresh display alias for this window, page and particular row.
const bot={id:"c".repeat(32),space:home,label:"设计审校"}
const assigned={...row,bot}
answer=()=>({...data,rows:[assigned]})
await denied(shape)
await denied({...shape,bots:true})
// A model assignment is negotiated separately from the original B1 rows.
// Only a fresh resolve reveals a receipt. Neither gate nor account is IPC data.
{
  const receipt={model:"test-mini",provider:"openai",version:2,billing:"api_project",attempts:2}
  const entry={...row,kind:"bot_model",bot,receipt,account:secret}
  let active=true,report=receipt,gate=null,valid
  const models=centerReader(async q=>{
    if(q.op==="dispatch.inspect")return {dispatch:gate}
    return q.input.resolve?{kind:entry.kind,space:home,id,session:home,board:null,receipt:report,
      dispatch:{token:secret},account:secret}:{...data,rows:[entry]}
  },()=>false,()=>{},()=>active,(_,space,task,current)=>{
    assert.deepEqual([space,task],[home,id])
    valid=current
    return {action:"hold",token:proof.slice(0,32)}
  })
  async function read(){
    const {ok}=await models.list(shape)
    assert(!JSON.stringify(ok).includes("test-mini"))
    return models.resolve({view:"center",snapshot:ok.snapshot,ref:ok.rows[0].ref})
  }
  const first=await read()
  assert.deepEqual(first.ok.receipt,receipt)
  assert(!first.ok.dispatch&&!JSON.stringify(first).includes(secret))
  gate={action:"hold"}
  const next=await read()
  assert.equal(next.ok.dispatch.action,"hold")
  assert(valid())
  models.reset()
  assert(!valid())
  gate=null
  for(const bad of [{provider:"other"},{model:"Z:/private"},{account:secret},{attempts:7},{billing:"chatgpt_plan"}]){
    report={...receipt,...bad}
    assert.equal((await read()).error,"denied")
  }
  active=false
  assert.equal((await models.list(shape)).error,"denied")
}
let negotiated=true,projection=assigned,observed
const enhanced=centerReader(async({input})=>{
  observed=input
  return input.resolve?{kind:"task",space:home,id,session:home,board:null}:{...data,rows:[projection]}
},()=>false,()=>{},()=>negotiated)
const {ok:expanded}=await enhanced.list(shape)
assert.equal(observed.bots,true)
const assignedRow=expanded.rows[0]
assert.equal(assignedRow.botLabel,bot.label)
assert.match(assignedRow.botRef,/^[a-f0-9]{32}$/)
assert.deepEqual(expanded.memberGroups,[[assignedRow.ref]])
for(const raw of [bot.id,proof,id,home,secret])assert(!JSON.stringify(expanded).includes(raw))
const select={view:"center",snapshot:expanded.snapshot,ref:assignedRow.ref}
const rail={...shape,members:true,scope:expanded.scopes[0].ref}
for(const forbidden of [{scope:"all"},{scope:home},{query:"x"},{group:"active"},{cursor:"1".repeat(32)}]){
  assert.equal((await enhanced.list({...rail,...forbidden})).error,"denied")
}
const summary=(await enhanced.list(rail)).ok
assert.equal(observed.rail,true)
assert.equal(observed.space,home)
assert.deepEqual(summary.memberGroups,[[summary.rows[0].ref]])
assert.notEqual(summary.rows[0].botRef,assignedRow.botRef)
assert(enhanced.observation("close",{view:"center",snapshot:summary.snapshot}))
// A project summary cannot replace the foreground cockpit's row references.
assert.equal((await enhanced.resolve(select)).ok.id,id)
assert.equal(observed.bots,true)
assert.equal((await enhanced.resolve({...select,ref:assignedRow.botRef})).error,"denied")
const fresh=(await enhanced.list(shape)).ok
assert.notEqual(fresh.rows[0].botRef,assignedRow.botRef)
negotiated=false
assert.equal((await enhanced.list(rail)).error,"denied")
assert.equal((await enhanced.resolve({...select,snapshot:fresh.snapshot,ref:fresh.rows[0].ref})).error,"changed")
assert.equal((await enhanced.list(shape)).error,"denied")
assert(!Object.hasOwn(observed,"bots"))
negotiated=true
for(const bad of [undefined,null,{}, {...bot,id:"x"}, {...bot,space:other}, {...bot,label:" "},
  {...bot,label:"x\ny"},{...bot,label:"😀".repeat(65)},{...bot,leak:secret}]){
  projection={...row,bot:bad}
  assert.equal((await enhanced.list(shape)).error,"denied")
}
for(const bad of [{kind:"plan",bot},{botLabel:bot.label},{botRef:assignedRow.botRef}]){
  projection={...row,...bad}
  assert.equal((await enhanced.list(shape)).error,"denied")
}
projection={...row,bot:{...bot,label:"😀".repeat(64)}}
assert.equal((await enhanced.list(shape)).ok.rows[0].botLabel,projection.bot.label)
projection=row
const plain=(await enhanced.list(shape)).ok.rows[0]
assert(!Object.hasOwn(plain,"botRef")&&!Object.hasOwn(plain,"botLabel"))
enhanced.reset()
const assignedTwice={...assigned,id:"5".repeat(32)}
let batch=[assigned,assignedTwice]
const grouped=centerReader(async()=>({...data,rows:batch,counts:{...data.counts,all:2,attention:2}}),
  ()=>false,()=>{},()=>true)
const combined=(await grouped.list(shape)).ok
assert.deepEqual(combined.memberGroups,[combined.rows.map(r=>r.ref)])
assert.notEqual(combined.rows[0].botRef,combined.rows[1].botRef)
batch=[assigned,{...assignedTwice,bot:{...bot,id:"3".repeat(32)}}]
assert.equal((await grouped.list(shape)).ok.memberGroups.length,2,"equal labels are not equal identities")
batch=[assigned,assigned]
assert.equal((await grouped.list(shape)).error,"denied")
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
