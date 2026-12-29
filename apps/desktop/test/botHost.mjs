// Protocol and storage boundary tests. No real account, certificate or user directory.
import assert from "node:assert/strict"
import {build} from "esbuild"
import {mkdtemp,rm} from "node:fs/promises"
import {tmpdir} from "node:os"
import {join} from "node:path"
import {runInNewContext} from "node:vm"
import {checkMemberChannel} from "./memberChannel.mjs"
const result=await build({stdin:{contents:'export * from "./electron/tasks/botHost"; export * from "./electron/security/pendingOperation"',
  resolveDir:process.cwd(),loader:"ts"},bundle:true,write:false,format:"esm",platform:"node"})
const {botHost,botJournal,botScope,contextJournal,pendingJournal}=await import("data:text/javascript;base64,"+Buffer.from(result.outputFiles[0].contents).toString("base64"))
const client={client_id:"1".repeat(64),registration_ref:"2".repeat(64)}
const space="3".repeat(32),workspace="4".repeat(64),member="5".repeat(32),hash="6".repeat(64)
const example={...client,action:"bot.pause",op_key:"7".repeat(32),request_digest:hash,created_at:1,...botScope(client,workspace,null)}
const caps=["bot_maintenance_v1","bot_read_v1","bot_draft_v1","bot_receipt_v1","assignment_request_v1"]
const actions=["bot.pause","bot.create","bot.list","bot.binding.list","assignment.request","operation.get"]
const current=()=>true
const messages=[]
let outcome="cancel",lookup=false
async function rpc(m){
  messages.push(m)
  if(m.op==="bot.read")return {items:[{bot_id:member,label:"A",grant:"secret"}],secret:true}
  if(m.op==="bot.prepare")return {intent_ref:"c".repeat(32),request_digest:hash,expires_ms:Date.now()+10000}
  if(m.op==="operation.get"&&!lookup)return {status:"unknown",request_digest:hash}
  if(m.op==="bot.commit"){
    if(outcome==="cancel")return {status:"rejected",request_digest:hash,code:"cancelled"}
    if(outcome==="wrong")return {status:"rejected",request_digest:"1".repeat(64),code:"cancelled"}
    if(outcome==="disconnect")throw Error()
  }
  return {status:"accepted",action:m.action,request_digest:hash,bot_id:member,op_ref:"b".repeat(64)}
}
async function scopedRefs(){
  const other="8".repeat(32)
  const calls=[]
  const journal={...client,list:()=>[],record:()=>true,clear:()=>{}}
  const assignmentRow={assignment_id:"9".repeat(32),task_id:"1".repeat(32),kind:"bot_model",account:"hidden"}
  const enhanced=botHost(async m=>{
    if(m.request.action==="bot.binding.list")return {bot_id:member,model_member:true,available:false,route:{model:"hidden"}}
    assert.equal(m.request.models,true)
    return {items:[assignmentRow]}
  },workspace,[...caps,"assignment_read_v1","task_center_bot_v1"],[...actions,"bot.binding.list","assignment.list"],journal,true)
  const scoped=await enhanced.invoke(false,space,{action:"bot.binding.list"},current)
  assert.equal(scoped.available,false)
  assert.equal(scoped.model_member,true)
  assert(!Object.hasOwn(scoped,"route"))
  const listRequest={action:"assignment.list",bot_id:scoped.bot_id}
  await assert.rejects(enhanced.invoke(false,space,{...listRequest,models:true},current))
  const read=await enhanced.invoke(false,space,listRequest,current)
  assert.equal(read.items[0].kind,"bot_model")
  assert(!Object.hasOwn(read.items[0],"account"))
  assert.notEqual(read.items[0].assignment_id,assignmentRow.assignment_id)
  const readActions=["bot.list","bot.get","bot.binding.list","bot.binding.get","assignment.get","operation.get"]
  const all=[...readActions,"bot.trial","bot.revision.publish","bot.binding.enable","bot.binding.revoke","assignment.request"]
  const raw={bot_id:member,draft_id:"0".repeat(32),assignment_id:"9".repeat(32),trial_id:"a".repeat(32),slug:"e".repeat(32)}
  let delayed
  async function send(m){
    calls.push(m)
    if(m.op==="bot.read")return delayed?.promise??(m.space?raw:{bot_id:member,draft_id:raw.draft_id})
    if(m.op==="bot.prepare")return {intent_ref:"c".repeat(32),request_digest:hash,expires_ms:Date.now()+10000}
    assert(["bot.commit","operation.get"].includes(m.op))
    return {status:"accepted",action:m.action,request_digest:hash,bot_id:member,op_ref:"b".repeat(64),
      ...(m.action==="bot.trial"&&{target_id:raw.trial_id})}
  }
  const on=botHost(send,workspace,[...caps,"bot_manage_v1","bot_binding_v1","bot_trial_v1","assignment_read_v1"],all,journal,true)
  const list=s=>on.invoke(false,s,{action:s?"bot.binding.list":"bot.list"},current)
  const early=await list(space)
  assert(!early.profile_ref&&!early.draft_ref)
  const profile=await list(null),first=await list(space),second=await list(other)
  assert.equal(first.profile_ref,profile.bot_id)
  assert.equal(first.draft_ref,profile.draft_id)
  for(const name of Object.keys(raw)){
    assert.notEqual(first[name],raw[name])
    assert.notEqual(first[name],second[name])
    assert.notEqual(first[name],profile[name])
  }
  const assignment={action:"assignment.get",bot_id:second.bot_id,assignment_id:first.assignment_id}
  const trial={action:"bot.trial",bot_id:profile.bot_id,draft_id:profile.draft_id,
    skills:[{slug:first.slug,version:1,digest:hash}]}
  const publish={action:"bot.revision.publish",space,bot_id:profile.bot_id,trial_id:first.trial_id}
  const enable={action:"bot.binding.enable",bot_id:first.bot_id,trial_id:first.trial_id}
  const rejected=async(write,scope,request)=>{
    const before=calls.length
    await assert.rejects(on.invoke(write,scope,request,current),/ERR_BOT_CHANGED/)
    assert.equal(calls.length,before)
  }
  await rejected(false,null,{action:"bot.get",bot_id:first.bot_id})
  await rejected(false,other,{action:"bot.binding.get",bot_id:first.bot_id})
  await rejected(false,other,assignment)
  await rejected(true,other,trial)
  await rejected(true,null,{...publish,space:other})
  await rejected(true,null,{...publish,space:null})
  await rejected(true,other,{...enable,bot_id:second.bot_id})
  await rejected(true,other,{action:"assignment.request",bot_id:profile.bot_id})
  const receipt=await on.invoke(true,space,trial,current)
  assert.equal(receipt.target_id,first.trial_id)
  assert.deepEqual(calls.at(-2).request.skills,[{slug:raw.slug,version:1,digest:hash}])
  await on.invoke(true,null,publish,current)
  assert.equal(calls.at(-2).request.trial_id,raw.trial_id)
  await on.invoke(true,space,enable,current)
  const active=await list(space)
  await on.invoke(true,space,{action:"bot.binding.revoke",bot_id:active.bot_id},current)
  await rejected(false,space,{action:"bot.binding.get",bot_id:active.bot_id})
  const previous=await list(space)
  delayed=Promise.withResolvers()
  const late=list(space)
  on.clear()
  delayed.resolve(raw)
  await assert.rejects(late,/ERR_BOT_CHANGED/)
  await rejected(false,space,{action:"bot.binding.get",bot_id:previous.bot_id})
  assert.notEqual((await list(space)).bot_id,previous.bot_id)
  const ro=botHost(send,workspace,["bot_receipt_v1","bot_read_v1","assignment_read_v1"],readActions,journal,true)
  assert.deepEqual(ro.available,{enabled:false,maintenance:false,readOnly:true})
  assert((await ro.invoke(false,null,{action:"bot.list"},current)).bot_id)
  await assert.rejects(ro.invoke(true,null,{action:"bot.create",label:"A"},current))
  journal.list=()=>[example]
  assert.equal(await ro.recover(space,current,async()=>assert.fail("accepted receipt needs no approval")),"accepted")
  assert.deepEqual(calls.at(-1),{op:"operation.get",action:example.action,op_key:example.op_key,request_digest:hash})
}
await scopedRefs()

// Private member transport, actual reference resolution and journal lifecycle.
// The model daemon is never contacted by this fixture.
async function memberLease(){
  const session="8".repeat(32),draft="9".repeat(32),intent="a".repeat(32)
  const log=[],stored=[]
  const journal={...client,list:()=>stored.slice(),record:p=>{stored.push(p);return true},
    clear:p=>{assert.equal(p,stored[0]);stored.shift()}}
  let outcome="accepted",readback="unknown",revoked=false
  const send=async cmd=>{
    log.push(cmd)
    if(cmd.op==="operation.get")return {status:readback,action:cmd.action,bot_id:member,op_ref:hash,request_digest:hash}
    assert.equal(cmd.op,"bot.read","model actions must not fall back to local commands")
    return {bot_id:member,draft_id:draft,model_member:true,route:{account:"hidden"},
      role:{boundary:{location:"model",tools:["calculate"]}}}
  }
  const features=[...caps,"bot_model_v1","bot_trial_v1","bot_draft_v1"]
  const names=[...actions,"bot.trial","bot.revision.save"]
  const on=botHost(send,workspace,features,names,journal,true)
  const item=await on.invoke(false,space,{action:"bot.binding.list"},current)
  assert.deepEqual(item.role.boundary,{location:"model",tools:["calculate"]})
  assert.equal(item.route,undefined)
  const trial={action:"bot.trial",bot_id:item.bot_id,draft_id:item.draft_id,draft_rev:1,expected:0}
  const order={action:"assignment.request",bot_id:item.bot_id,version:1,expected:1,generation:2,session,goal:"synthetic"}
  const route={provider:"Claude",model:"offline"}
  const run=async perform=>perform(async(method,p)=>{
    log.push({method,...p})
    if(method==="member.prepare"){
      assert.equal(stored.length,0)
      if(outcome==="stale")revoked=true
      return {intent_ref:intent,request_digest:hash,expires_ms:Date.now()+10000}
    }
    assert.deepEqual(Object.keys(p).sort(),["action","intent_ref","op_key","request_digest","space"])
    if(method==="member.cancel")return {}
    assert.equal(method,"member.commit")
    assert.equal(stored.length,1)
    assert.equal(stored[0].subject,member)
    assert.equal(stored[0].op_key,p.op_key)
    assert(!Object.hasOwn(stored[0],"goal")&&!Object.hasOwn(stored[0],"route"))
    assert.equal(p.intent_ref,intent)
    if(outcome==="disconnect")throw Error("disconnected")
    if(outcome==="cancel")return {status:"rejected",code:"cancelled",request_digest:hash}
    return {status:"accepted",action:p.action,bot_id:member,target_id:session,op_ref:hash,request_digest:hash,permit:"hidden"}
  })
  const apply=(request,launch)=>on.invoke(true,space,request,()=>!revoked,{launch,run})
  for(const host of [botHost(send,workspace,caps,names,journal,true),botHost(send,workspace,features,names,journal,false)]){
    assert.equal(host.canModel,false)
    await assert.rejects(host.invoke(true,space,trial,current,{launch:{session,route},run}))
  }
  for(const bad of [{session},{session,route:{...route,account:"secret"}},{session,route,proof:hash},
    {session,route:{...route,provider:"unknown"}},{session,route:{...route,model:"a/../b"}}]){
    await assert.rejects(apply(trial,bad))
  }
  await assert.rejects(apply({...trial,sample:"unsafe"},{session,route}))
  await assert.rejects(apply({...order,permit:hash},{session}))
  await assert.rejects(apply(order,{session,route}))
  await assert.rejects(apply(order,{session:draft}))
  for(const tools of [["read_file"],["calculate","calculate"]]){
    await assert.rejects(on.invoke(true,null,{action:"bot.revision.save",model:true,tools},current))
  }
  assert.equal(log.length,1)
  const result=await apply(trial,{session,route})
  assert.equal(result.permit,undefined)
  assert.deepEqual(log.at(-2).route,route)
  assert.equal(log.at(-2).session,session)
  assert.deepEqual(log.at(-2).request,{...trial,bot_id:member,draft_id:draft})
  assert.equal(stored.length,0)
  outcome="stale"
  await assert.rejects(apply(order,{session}),/ERR_BOT_CHANGED/)
  assert.equal(log.at(-1).method,"member.cancel")
  assert.equal(stored.length,0)
  revoked=false
  outcome="cancel"
  await assert.rejects(apply(order,{session}),/ERR_BOT_CANCELLED/)
  assert(!Object.hasOwn(log.at(-2),"route"))
  assert.equal(stored.length,0)
  outcome="disconnect"
  await assert.rejects(apply(order,{session}),/ERR_BOT_UNKNOWN/)
  assert.equal(stored.length,1)
  const before=log.length
  await assert.rejects(apply(order,{session}),/ERR_BOT_UNKNOWN/)
  readback="accepted"
  await assert.rejects(apply(order,{session}),/ERR_BOT_CHANGED/)
  assert.deepEqual(log.slice(before).map(row=>row.op),["operation.get","operation.get"])
  assert.equal(stored.length,0)
}
await memberLease()

const dir=await mkdtemp(join(tmpdir(),"centaurus-bot-journal-"))
try{
  if(process.platform==="win32"){
    const cipher={isEncryptionAvailable:()=>true,encryptString:text=>Buffer.from(text),decryptString:value=>value.toString()}
    const slots=botJournal(dir,client,cipher,workspace)
    for(const bad of [{scope_ref:example.scope_ref+"\n"},{action:"bot.trial"},{scope_id:hash},{scope_ref:"w:"+workspace.toUpperCase()+" "},
      {registration_ref:"a".repeat(64)},{...botScope(client,workspace,space)},{op_key:"a".repeat(33)}]){
      assert.throws(()=>slots.record({...example,...bad}))
    }
    assert.throws(()=>contextJournal(dir,client,cipher).record({...example,action:"send"}))
    assert.throws(()=>pendingJournal(dir,client,cipher).record({...example,action:"hold"}))
    assert(slots.record(example))
    assert.equal(slots.record(example),false)
    assert.equal(slots.list().length,1)
    assert.throws(()=>slots.clear({...example,request_digest:"b".repeat(64)}))
    assert.deepEqual(botJournal(dir,{...client,registration_ref:hash},cipher,workspace).list(),[])
    slots.clear(example)
    const on=botHost(rpc,workspace,caps,actions,slots,true)
    const read=async host=>(await host.invoke(false,null,{action:"bot.list"},current)).items[0]
    const row=await read(on)
    assert.notEqual(row.bot_id,member)
    assert.deepEqual(Object.keys(row),["bot_id","label"])
    const local=await on.invoke(false,space,{action:"bot.binding.list"},current)
    const assignment={action:"assignment.request",bot_id:local.items[0].bot_id}
    const apply=()=>on.invoke(true,space,assignment,current)
    await assert.rejects(on.invoke(true,null,assignment,current))
    await assert.rejects(on.invoke(true,space,{...assignment,bot_id:member},current))
    await assert.rejects(on.invoke(true,space,{...assignment,bot_id:row.bot_id},current))
    await assert.rejects(apply(),/ERR_BOT_CANCELLED/)
    assert.equal(slots.list().length,0)
    assert.equal(messages.at(-2).request.bot_id,member)
    assert(!("request" in messages.at(-1)))
    outcome="wrong"
    await assert.rejects(apply(),/ERR_BOT_UNKNOWN/)
    assert.equal(slots.list().length,1)
    const count=messages.length
    await assert.rejects(apply(),/ERR_BOT_UNKNOWN/)
    assert.deepEqual(messages.slice(count).map(m=>m.op),["operation.get"])
    lookup=true
    await assert.rejects(apply(),/ERR_BOT_CHANGED/)
    assert.equal(slots.list().length,0)
    lookup=false
    outcome="disconnect"
    await assert.rejects(apply(),/ERR_BOT_UNKNOWN/)
    assert.equal(slots.list().length,1)
    on.clear()
    await assert.rejects(apply(),/ERR_BOT_CHANGED/)
    const off=botHost(rpc,workspace,caps,actions,slots,false)
    assert.deepEqual(off.available,{enabled:false,maintenance:true})
    await assert.rejects(off.invoke(true,null,{action:"bot.create",label:"A"},current))
    outcome="ok"
    const target=await read(off)
    assert.equal((await off.invoke(true,null,{action:"bot.pause",bot_id:target.bot_id,expected:1},current)).status,"accepted")
    assert.equal(slots.list().length,1)
    assert.equal(await off.recover(space,current,async()=>false),"pending")
    assert.equal(slots.list().length,1)
    assert.equal(await off.recover(space,current,async(action,project,summary,digest)=>{
      assert.equal(action,"assignment.request")
      assert.equal(project,space)
      assert.match(summary,/^A /)
      assert.equal(digest,hash)
      return true
    }),"cleared")
    assert.equal(slots.list().length,0)
    assert.equal(await off.recover(space,current,async()=>true),"none")
  }
}finally{await rm(dir,{recursive:true,force:true})}

// Run the actual preload bundle with a small DOM adapter. A closure captured
// before selection must fail even after the user removes the recipient.
const preload=await build({entryPoints:["electron/preload.ts"],bundle:true,write:false,platform:"node",format:"cjs",external:["electron"]})
let api
const listeners=[],calls=[],clicks=[]
let deferred
const ipcRenderer={on(){},invoke:async(name,args)=>{calls.push([name,args]);return name==="project-bot-apply"?deferred.promise:true}}
class Element{}
class KeyboardEvent{}
const button={dataset:{chatTicket:"abc"},getClientRects:()=>[1],contains:()=>true,removeAttribute(){delete this.dataset.chatTicket}}
const field={value:"hello",getClientRects:()=>[1]}
const box={querySelector:sel=>sel.startsWith("button")?button:field,closest:()=>null}
const target=Object.assign(new Element(),{closest:()=>box})
runInNewContext(preload.outputFiles[0].text,{require:name=>{assert.equal(name,"electron");return {ipcRenderer,contextBridge:{exposeInMainWorld:(_,v)=>api=v}}},
  Element,KeyboardEvent,crypto,setTimeout,window:{addEventListener:(name,fn)=>{if(name==="click"){clicks.push(fn);if(fn.name==="captureChat")listeners.push(fn)}}},
  document:{hasFocus:()=>true,querySelectorAll:()=>[button]},performance})
assert.equal(listeners.length,1)
const click=()=>listeners[0]({isTrusted:true,target})
field.value=" /LeArN sample"
click()
assert.equal(api.claimChat("abc",field.value.trim()),undefined)
field.value="hello"
click()
const late=api.claimChat("abc","hello")
assert.equal(typeof late,"function")
const pending=api.recipient(true)
assert(!button.dataset.chatTicket)
assert.equal((await late()).error,"ERR_POLICY_CHANGED")
assert(await pending)
button.dataset.chatTicket="abc"
click()
assert.equal(api.claimChat("abc","hello"),undefined)
assert(await api.recipient(false))
assert.equal((await late()).error,"ERR_POLICY_CHANGED")
assert.equal(calls.filter(([name])=>name==="personal-chat").length,0)
button.dataset.chatTicket="new"
click()
await api.claimChat("new","hello")()
assert.equal(calls.at(-1)[1].ticket,"new")
const session="a".repeat(32)
await assert.rejects(api.bots.apply(space,{action:"bot.trial"},{session}),/ERR_BOT_CHANGED/)
await api.recipient(true)
deferred=Promise.withResolvers()
const running=api.bots.apply(space,{action:"assignment.request"},{session})
assert.equal(calls.at(-1)[0],"project-bot-apply")
const token=calls.at(-1)[1].stop
assert.match(token,/^[a-f0-9]{32}$/)
const stopButton=Object.assign(new Element(),{closest:sel=>sel==="button[data-member-stop]:enabled"?stopButton:null,getClientRects:()=>[1]})
const stop=trusted=>clicks.find(fn=>fn.name==="captureMemberStop")({isTrusted:trusted,target:stopButton})
stop(false)
assert.equal(calls.at(-1)[0],"project-bot-apply")
stop(true)
assert.deepEqual(calls.at(-1),["project-bot-stop",token])
deferred.resolve(true)
await running
stop(true)
assert.equal(calls.filter(([name])=>name==="project-bot-stop").length,1)
if(process.platform==="win32")await checkMemberChannel()
console.log("B2 bot host and preload boundaries passed")
