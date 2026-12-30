// Synthetic RPCs only. Exercise the real main-process selection table and isolated preload.
import assert from "node:assert/strict"
import {runInNewContext} from "node:vm"
import {build} from "esbuild"
import {readFile} from "node:fs/promises"

const bundle=await build({stdin:{contents:'export * from "./electron/tasks/learningHost"; export * from "./electron/tasks/botHost"; export * from "./shared/learning"',
  resolveDir:process.cwd(),loader:"ts"},bundle:true,write:false,format:"esm",platform:"node"})
const {learningHost,botHost,advance,isLearnCommand}=await import("data:text/javascript;base64,"+Buffer.from(
  "let time=1;const performance={now:()=>time};export function advance(ms){time+=ms}\n"+bundle.outputFiles[0].text).toString("base64"))
for(const message of ["/learn"," /LeArN ","\n/LEARN sample","\t/learn\nsample"])assert.ok(isLearnCommand(message))
for(const message of ["/learning","/learner","quote /learn sample","//learn","/learn!"])assert.ok(!isLearnCommand(message))
const workspace="a".repeat(64),space="b".repeat(32),other="c".repeat(32),member="d".repeat(32)
const session="2".repeat(32),task="3".repeat(32),target="4".repeat(64),source="5".repeat(64),hash="6".repeat(64)
const client={workspace,client_id:"7".repeat(64),registration_ref:"8".repeat(64)}
const operations=[]
const journal={...client,list:()=>operations,record:r=>!!operations.push(r),clear:r=>assert.equal(operations.shift(),r)}
const caps=["memory_read_v1","memory_decision_v1","learning_read_v1","learning_decision_v1","learning_maintenance_v1"]
const actions=["operation.get","learning.status","memory.list","memory.correct","memory.revoke","learning.preview","learning.propose","learning.withdraw"]
const current=()=>true
const calls=[]
let evidence=1,gate
const rpc=async m=>{
  calls.push(m)
  const q=m.request
  if(m.op==="bot.read"){
    if(gate)await gate
    if(q.action.startsWith("bot."))return {items:[{bot_id:member,label:"sample"}]}
    if(q.action==="memory.list")return {secret:true,items:[
      {target,revision:2,content:"synthetic",usage:"note",kind:"memory",event:"internal"},
      {target:source,revision:1,content:"source title",usage:"note",kind:"attribution",grant:"internal"}]}
    if(q.action==="learning.preview")return {root:task,session,event:evidence,group:source,attempt:8,evaluation:7,subject:"internal",
      target:source,title:"sample",expected:0,kind:"task",count:1,version:"internal",use_id:null}
  }
  if(m.op==="bot.prepare")return {request_digest:hash,intent_ref:"9".repeat(32),expires_ms:Date.now()+10_000}
  if(m.op==="bot.commit")return {status:"accepted",target,revision:3,request_digest:hash,result_digest:target,accepted_ms:3}
  assert.fail("unexpected RPC")
}
const bots=botHost(rpc,workspace,["bot_read_v1","bot_receipt_v1","assignment_request_v1"],
  ["bot.list","bot.binding.list","operation.get"],journal,true)
const host=learningHost(rpc,caps,actions,journal,true,bots)
assert.deepEqual(host.available,{enabled:true,maintenance:true,bots:true})
const project={action:"memory.list",domain:"project"}
const personal={action:"memory.list",domain:"personal"}
const preview={action:"learning.preview",domain:"project",task}
const invoke=(scope,q,write=false)=>host.invoke(write,scope,q,current)
const reject=(scope,q,write=false)=>assert.rejects(invoke(scope,q,write),/ERR_(LEARNING|BOT)_CHANGED/)
const correct={action:"memory.correct",domain:"project",expected:0,content:"hello"}
const revoke={action:"memory.revoke",domain:"project",expected:2}
const prepared=()=>calls.findLast(m=>m.op==="bot.prepare")
const absent=learningHost(rpc,[],[],journal,true)
assert.deepEqual(absent.available,{enabled:false,maintenance:false,bots:false})
const receipts=learningHost(rpc,caps,["learning.status","operation.get"],journal,true)
assert.deepEqual(receipts.available,{enabled:false,maintenance:false,bots:false,lookupOnly:true})
assert.equal(await receipts.recover(space,current,()=>assert.fail("nothing to resolve")),"none")
await assert.rejects(receipts.invoke(true,space,correct,current))
await assert.rejects(absent.invoke(false,space,project,current))
for(const cap of caps.slice(0,4)){
  const partial=learningHost(rpc,caps.filter(c=>c!==cap),actions,journal,true)
  assert.equal(partial.available.enabled,false)
  await assert.rejects(partial.invoke(true,space,correct,current))
}
await reject(space,personal)
await reject(null,project)
await reject(null,{...preview,domain:"personal"})
await reject(space,{...project,session})
await reject(space,{...project,domain:"session"})
await reject(space,{...preview,use_id:target})
await reject(space,{...project,domain:"bot",bot_id:member})
await reject(space,{...correct,source},true)
await reject(space,{...correct,content:"a".repeat(513)},true)
await reject(space,{...correct,content:"a\u0000b"},true)
await reject(space,{...correct,usage:"detail"},true)
await reject(space,{...revoke,target},true)
await reject(space,{...revoke,target:source},true)
await reject(space,correct)
await reject(space,preview,true)
assert.equal(calls.length,0)

const workspaceBot=(await bots.invoke(false,null,{action:"bot.list"},current)).items[0].bot_id
const scopedBot=(await bots.invoke(false,space,{action:"bot.binding.list"},current)).items[0].bot_id
const bot={...project,domain:"bot",bot_id:scopedBot}
const disabled=learningHost(rpc,caps,actions,journal,true,{...bots,available:{enabled:false}})
await assert.rejects(disabled.invoke(false,space,bot,current),/ERR_LEARNING_CHANGED/)
await assert.rejects(disabled.invoke(true,space,{...correct,domain:"bot",bot_id:scopedBot},current),/ERR_LEARNING_CHANGED/)
await reject(space,{...bot,bot_id:workspaceBot})
await reject(other,bot)
const [botRow,botEvidence]=(await invoke(space,bot)).items
assert.equal(calls.at(-1).request.bot_id,member)
assert.notEqual(botRow.target,target)
await reject(space,{...revoke,target:botRow.target},true)
bots.clear()
await reject(space,bot)
const nextBot=(await bots.invoke(false,space,{action:"bot.binding.list"},current)).items[0].bot_id
const nextDomain={domain:"bot",bot_id:nextBot}
await reject(space,{...revoke,...nextDomain,target:botRow.target},true)
await reject(space,{...nextDomain,action:"learning.withdraw",target:botEvidence.target,expected:1},true)
await reject(space,{...correct,...nextDomain,source:botEvidence.target,source_rev:1},true)
assert.equal(calls.some(m=>m.op==="bot.prepare"),false)

const rows=await invoke(space,project)
assert.deepEqual(Object.keys(rows),["items"])
const [memory,attribution]=rows.items
assert.deepEqual(Object.keys(memory).sort(),["content","kind","revision","target","usage"])
assert.match(memory.target,/^[a-f0-9]{32}$/)

// WORK-07. Never accept a renderer-supplied scope token as a durable anchor,
// a budget/receiver override or a reply that grew beyond the approved depth.
{
  let change=v=>v,last,wait
  const local=learningHost(async m=>{
    if(m.request.action!=="memory.explain")return rpc(m)
    last=m.request
    const {budget:b}=last
    assert.equal(b.purpose,"local_review")
    assert.deepEqual(b.items,[{target,required:true,revision:2}])
    const bodies=[{hint:"独立核对",shortened:false},{method:"只看本机\n核对原件"},
      {condition:"local_checklist",except:"withdrawn_source"},
      {goal:"synthetic",receipt:"verified",count:1,acceptance:1,evaluation:1}]
    const frames=bodies.map((body,level)=>({body,level,index:0,revision:2})).filter(f=>b.layers[f.level])
    const bytes=b.layers.map((n,i)=>n?Buffer.byteLength(JSON.stringify(frames[i]))+(i===0?2:1):0)
    const remaining=b.total-b.execution-b.output-bytes.reduce((a,b)=>a+b)
    if(wait)await wait
    return change({mode:"full",baseline:hash,frames,bytes,coverage:bytes.map(n=>n?1:0),remaining})
  },caps,[...actions,"memory.explain"],journal,true)
  assert.equal(local.available.layers,true)
  const [{target:token}]=(await local.invoke(false,space,project,current)).items
  const q={action:"memory.explain",domain:"project",target:token,expected:2,level:0}
  const explain=(params={},p=space)=>local.invoke(false,p,{...q,...params},current)
  const cases=JSON.parse(await readFile(new URL("../../../docs/regression/disclosure.json",import.meta.url),"utf8"))
  const limit=cases.pair.repeat(cases.max_utf16/2)
  const dirty=[...cases.extra,...cases.blank,limit,limit+"x"]
  for(const [a,b] of cases.forbidden)
    for(let cp=a.codePointAt(0);cp<=b.codePointAt(0);cp++)dirty.push(String.fromCodePoint(cp))
  for(const suffix of dirty)await assert.rejects(explain({target:token.slice(0,31)+suffix}))
  for(const extra of [{target},{target:"abc"},{expected:1},{level:4},{level:-1},{level:0.5},
    {budget:{}},{purpose:"cloud"},{recipient:member},{domain:"session",session}]){
    await assert.rejects(explain(extra))
  }
  await assert.rejects(explain({},other))
  assert.equal(last,undefined)
  for(let level=0;level<=3;level++){
    const view=await explain({level})
    assert.deepEqual(last.budget.layers,[1024,2048,2048,8192].map((n,i)=>i<=level?n:0))
    assert.ok(view.hint&&view.bytes>0&&!("baseline" in view))
    assert.equal(!!view.method,level>=1)
    assert.equal(!!view.except,level>=2)
    assert.equal(!!view.evidence,level===3)
  }
  for(change of [r=>({...r,mode:"delta"}),r=>({...r,bytes:[1,0,0,0]}),
    // The desktop explicitly requires this item. Even a correctly charged
    // empty optional array cannot satisfy the request.
    r=>({...r,frames:[],bytes:[2,0,0,0],coverage:[0,0,0,0],remaining:16384-2048-1024-2}),
    r=>({...r,coverage:[1,0,0,1]}),r=>({...r,frames:[...r.frames,r.frames[0]]})]){
    await assert.rejects(explain(),/ERR_LEARNING_CHANGED/)
  }
  change=r=>r
  let finish
  wait=new Promise(resolve=>{finish=resolve})
  const delayed=explain({level:3})
  local.clearView()
  finish()
  await assert.rejects(delayed,/ERR_LEARNING_CHANGED/)
  await assert.rejects(explain(),/ERR_LEARNING_CHANGED/)
}
assert.equal(memory.content,"synthetic")
assert.equal(JSON.stringify(rows).includes("internal"),false)
const edit={...revoke,target:memory.target}
await reject(other,edit,true)
await reject(null,{...edit,domain:"personal"},true)
await reject(space,{...edit,domain:"session",session},true)
await reject(space,{...edit,expected:3},true)
await reject(space,{...edit,action:"learning.withdraw"},true)
await reject(space,{...edit,tag:"extra"},true)
const promote={...correct,source:attribution.target,source_rev:1,usage:"detail"}
await reject(space,{...promote,source_rev:2},true)
assert.deepEqual(await invoke(space,promote,true),{status:"accepted",revision:3})
assert.deepEqual(prepared().request,{...promote,source})
await reject(space,edit,true)

const selected=await invoke(space,preview)
assert.deepEqual(selected,{preview:selected.preview,kind:"task",title:"sample",count:1,expected:0})
const propose={action:"learning.propose",domain:"project",preview:selected.preview,expected:0}
await reject(other,propose,true)
await reject(space,{...propose,task},true)
evidence++
await reject(space,propose,true)
assert.equal(calls.filter(m=>m.op==="bot.prepare").length,1)
const next=await invoke(space,preview)
assert.notEqual(selected.preview,next.preview)
await invoke(space,{...propose,preview:next.preview},true)
assert.deepEqual(prepared().request,{action:"learning.propose",domain:"project",task,expected:0})
await invoke(null,{...correct,domain:"personal"},true)
assert.equal("space" in prepared(),false)

const stale={...revoke,target:(await invoke(space,project)).items[0].target}
advance(120_001)
await reject(space,stale,true)
let resume
gate=new Promise(resolve=>{resume=resolve})
const delayed=invoke(space,project)
host.clear()
resume()
await assert.rejects(delayed,/ERR_LEARNING_CHANGED/)
gate=undefined
assert.equal(operations.length,0)

// The display token may expire inside Lite, but not before dispatch. A
// genuine authority change, unlike display expiry, must force receipt lookup.
async function aging(mode){
  const send=async m=>{
    if(m.op==="bot.cancel")return {status:"cancelled",request_digest:hash}
    if(m.op==="bot.prepare"&&mode==="early")advance(120_001)
    if(m.op==="bot.commit"){
      advance(120_001)
      if(mode==="cancel")return {status:"rejected",request_digest:hash,code:"cancelled"}
      if(mode==="revoked")bots.clear()
      if(mode==="unmounted")agingHost.clearView()
    }
    if(m.op==="operation.get")return {status:"accepted",request_digest:hash,target,result_digest:hash,revision:1,accepted_ms:3}
    return rpc(m)
  }
  const agingHost=learningHost(send,caps,actions,journal,true,bots)
  const bot_id=(await bots.invoke(false,space,{action:"bot.binding.list"},current)).items[0].bot_id
  const route={domain:"bot",bot_id}
  const row=(await agingHost.invoke(false,space,{...route,action:"memory.list"},current)).items[0]
  const write=agingHost.invoke(true,space,{...revoke,...route,target:row.target},current)
  if(mode==="early")await assert.rejects(write,/ERR_LEARNING_CHANGED/)
  else if(mode==="cancel")await assert.rejects(write,/ERR_LEARNING_CANCELLED/)
  else if(mode==="revoked"){
    await assert.rejects(write,/ERR_LEARNING_UNKNOWN/)
    assert.equal(operations.length,1)
    assert.equal(await agingHost.recover(space,current,assert.fail),"accepted")
  }else assert.deepEqual(await write,{status:"accepted",revision:3})
  assert.equal(operations.length,0)
}
for(const mode of ["early","accepted","cancel","unmounted","revoked"])await aging(mode)

// Disabled builds can revoke but never materialize a body, preview or new decision.
const maintenance=learningHost(rpc,caps,actions,journal,false)
const list=await maintenance.invoke(false,space,project,current)
assert.ok(list.items.every(r=>r.content===""))
await assert.rejects(maintenance.invoke(true,space,correct,current))
await assert.rejects(maintenance.invoke(false,space,preview,current))
await maintenance.invoke(true,space,{...revoke,target:list.items[0].target},current)
assert.equal(prepared().request.target,target)
assert.equal(operations.length,0)

const historyList={action:"history.list",domain:"project"}
const historyWrite={action:"history.correct",domain:"project",expected:0,source_rev:0}
{
  const anchor={target,session,position:1,version:1,role:"goal",text:"old",residence:"local",scope:"session",
    revision:0,state:"current",selectable:true,audience:hash,hidden:true}
  let first=anchor,second={...anchor,target:source,position:2,text:"new"}
  const service=async m=>{
    if(m.request?.action==="history.list"){
      assert.equal(m.op,"bot.read")
      return m.request.page?{items:[second]}:{items:[first],next:1}
    }
    return rpc(m)
  }
  const all=[...actions,"history.list","history.correct","history.withdraw"]
  const features=[...caps,"history_correction_v1"]
  const init=edit=>learningHost(service,features,all,journal,edit)
  const h=init(true)
  assert.equal(h.available.corrections,"edit")
  await assert.rejects(learningHost(service,caps,all,journal,true).invoke(false,space,historyList,current))
  const read=(page=0,host=h)=>host.invoke(false,space,{...historyList,page},current).then(x=>x.items[0])
  const write=(q,scope=space)=>h.invoke(true,scope,q,current)
  const cases=JSON.parse(await readFile(new URL("../../../docs/regression/disclosure.json",import.meta.url),"utf8"))
  const denied=[...cases.extra]
  for(const [a,b] of cases.forbidden)
    for(let cp=a.codePointAt(0);cp<=b.codePointAt(0);cp++)denied.push(String.fromCodePoint(cp))
  const noteLimit=cases.pair.repeat(512)
  const before=calls.length
  for(const content of [...denied.map(sep=>"first"+sep+"second"),...cases.blank,noteLimit+"x","\ud800","\udfff"]){
    await reject(space,{...correct,content},true)
  }
  assert.equal(calls.length,before)
  for(const content of [...cases.allowed,noteLimit]){
    await invoke(space,{...correct,content},true)
    assert.equal(prepared().request.content,content)
  }
  const off=learningHost(rpc,caps,[...actions,"memory.explain"],journal,false)
  const [{target:handle}]=(await off.invoke(false,space,project,current)).items
  assert.equal(off.available.layers,undefined)
  const reads=calls.length
  await assert.rejects(off.invoke(false,space,{action:"memory.explain",domain:"project",
    target:handle,expected:2,level:0},current),/ERR_LEARNING_CHANGED/)
  assert.equal(calls.length,reads)
  for(const sep of denied){
    const text="first"+sep+"second"
    first=anchor
    await assert.rejects(h.invoke(false,space,{...historyList,query:text},current),/ERR_LEARNING_CHANGED/)
    first={...anchor,text}
    await assert.rejects(read(),/ERR_LEARNING_CHANGED/)
  }
  const limit=cases.pair.repeat(cases.max_utf16/2)
  assert.equal(limit.length,4096)
  for(const text of [...cases.blank,limit+"a"]){
    first={...anchor,text}
    await assert.rejects(read(),/ERR_LEARNING_CHANGED/)
  }
  for(const text of [...cases.allowed,limit]){
    first={...anchor,text}
    assert.equal((await read()).text,text)
  }
  first=anchor
  const old=await read(),next=await read(1)
  assert.equal(old.session,next.session)
  assert.equal(old.audience,next.audience)
  for(const id of [target,source,hash,session,"hidden"])assert(!JSON.stringify([old,next]).includes(id))
  for(const bad of [{page:-1},{query:"x".repeat(129)},{target},{domain:"session",session}]){
    await assert.rejects(h.invoke(false,space,{...historyList,...bad},current))
  }
  const request={...historyWrite,target:old.target,source:next.target}
  for(const bad of [{source:old.target},{source:"abc"},{target:"abc"},{source},{target},{expected:1},{source_rev:1},{text:"forged"}])
    await assert.rejects(write({...request,...bad}))
  await assert.rejects(write(request,other))
  for(const override of [{session:other},{audience:source},{selectable:false},{residence:"cloud"}]){
    second={...anchor,target:source,...override}
    await assert.rejects(write({...request,source:(await read(1)).target}))
  }
  await write(request)
  assert.deepEqual(prepared().request,{...historyWrite,target,source})
  await assert.rejects(write(request))
  first={...anchor,residence:"cloud",scope:"project"}
  second={...first,target:source,session:other,role:"response"}
  const pair=async()=>({...request,target:(await read()).target,source:(await read(1)).target})
  const expiring=await pair()
  advance(120001)
  await assert.rejects(write(expiring))
  const closing=await pair()
  h.clearView()
  await assert.rejects(write(closing))
  await write(await pair())
  const m=init(false)
  assert.equal(m.available.corrections,"withdraw")
  await assert.rejects(read(0,m))
  first={...first,state:"replaced",replacement:source,revision:1}
  const item=await read(0,m)
  assert(!JSON.stringify(item).includes(source))
  const undo={...historyList,action:"history.withdraw",target:item.target,expected:1}
  await assert.rejects(m.invoke(true,space,{...undo,source_rev:0},current))
  await assert.rejects(m.invoke(true,space,{...undo,action:"history.correct"},current))
  await m.invoke(true,space,undo,current)
  assert.deepEqual(prepared().request,{...undo,target})
  assert.equal(operations.length,0)
}
const preload=await build({entryPoints:["electron/preload.ts"],bundle:true,write:false,platform:"node",format:"cjs",external:["electron"]})
let api,capture,desktop,focused=true
const callsIPC=[]
class Element{}
const ipcRenderer={on(){},invoke:async(name,args)=>{callsIPC.push([name,args]);return true}}
runInNewContext(preload.outputFiles[0].text,{require:name=>{assert.equal(name,"electron");return {ipcRenderer,
  contextBridge:{exposeInMainWorld:(_,v)=>{desktop=v;api=v.learning}}}},Element,crypto,setTimeout,
  window:{addEventListener:(name,fn)=>{if(name==="click"&&fn.name==="captureLearning")capture=fn}},
  document:{hasFocus:()=>focused,querySelectorAll:()=>[]},performance})
const click=(action,trusted=true,visible=true)=>capture({isTrusted:trusted,target:Object.assign(new Element(),{
  closest:()=>({dataset:{learningAction:action},getClientRects:()=>visible?[1]:[],closest:()=>null})})})
const send=()=>api.apply(space,correct)
await assert.rejects(send())
click(correct.action,false)
await assert.rejects(send())
click(correct.action,true,false)
await assert.rejects(send())
click(revoke.action)
await assert.rejects(send())
click(correct.action)
await new Promise(r=>setTimeout(r,2))
await assert.rejects(send())
click(correct.action)
focused=false
await assert.rejects(send())
focused=true
click(correct.action)
await send()
await assert.rejects(send())
await assert.rejects(api.recover(space))
click("recover")
await api.recover(space)
assert.deepEqual(callsIPC.map(([name])=>name),["project-learning-apply","project-learning-recover"])
await assert.rejects(api.template(space,"import"))
click("template.export")
await assert.rejects(api.template(space,"import"))
click("template.import")
await api.template(space,"import")
assert.equal(callsIPC.at(-1)[0],"project-learning-template")
await assert.rejects(api.template(space,"import"))
click("teaching.draft")
await assert.rejects(api.teach(space,task,{verify:true}))
click("teaching.verify")
await api.teach(space,task,{verify:true})
assert.equal(callsIPC.at(-1)[0],"project-learning-teach")
await assert.rejects(api.teach(space,task,{verify:true}))
click("history.correct",false)
await assert.rejects(api.apply(space,historyWrite))
click("history.correct")
await api.apply(space,historyWrite)
await assert.rejects(api.apply(space,historyWrite))
await desktop.recipient(true)
const count=callsIPC.length
click("history.correct")
await assert.rejects(api.apply(space,historyWrite))
await assert.rejects(api.read(space,historyList))
assert.equal((await desktop.homeChat({action:"context"})).error,"ERR_POLICY_CHANGED")
assert.equal(callsIPC.length,count)
console.log("B3 learning host and preload: scopes, correction anchors, redaction, proof drift, revocation and one-shot gestures passed")
