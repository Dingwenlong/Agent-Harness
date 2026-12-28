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
const actions=["bot.pause","bot.create","bot.list","assignment.request","operation.get"]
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
    const assignment={action:"assignment.request",bot_id:row.bot_id}
    const apply=()=>on.invoke(true,space,assignment,current)
    await assert.rejects(on.invoke(true,null,assignment,current))
    await assert.rejects(on.invoke(true,space,{...assignment,bot_id:member},current))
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
