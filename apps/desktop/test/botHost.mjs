// Protocol and storage boundary tests. No real account, certificate or user directory.
import assert from "node:assert/strict"
import {build} from "esbuild"
import {mkdtemp,rm} from "node:fs/promises"
import {tmpdir} from "node:os"
import {join} from "node:path"
import {runInNewContext} from "node:vm"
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
const listeners=[],calls=[]
const ipcRenderer={on(){},invoke:async(name,args)=>{calls.push([name,args]);return true}}
class Element{}
class KeyboardEvent{}
const button={dataset:{chatTicket:"abc"},getClientRects:()=>[1],contains:()=>true,removeAttribute(){delete this.dataset.chatTicket}}
const field={value:"hello",getClientRects:()=>[1]}
const box={querySelector:sel=>sel.startsWith("button")?button:field,closest:()=>null}
const target=Object.assign(new Element(),{closest:()=>box})
runInNewContext(preload.outputFiles[0].text,{require:name=>{assert.equal(name,"electron");return {ipcRenderer,contextBridge:{exposeInMainWorld:(_,v)=>api=v}}},
  Element,KeyboardEvent,setTimeout,window:{addEventListener:(name,fn)=>{if(name==="click"&&fn.name==="captureChat")listeners.push(fn)}},
  document:{hasFocus:()=>true,querySelectorAll:()=>[button]},performance})
assert.equal(listeners.length,1)
const click=()=>listeners[0]({isTrusted:true,target})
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
console.log("B2 bot host and preload boundaries passed")
