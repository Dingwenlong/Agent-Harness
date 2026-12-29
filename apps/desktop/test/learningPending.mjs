// Isolated protocol and on-disk journal tests. The SafeStorage test double
// issues random opaque handles and keeps the synthetic plaintext in memory.
import assert from "node:assert/strict"
import {createHash,randomBytes} from "node:crypto"
import {linkSync,mkdirSync,mkdtempSync,readFileSync,readdirSync,rmSync,symlinkSync,unlinkSync,writeFileSync} from "node:fs"
import {tmpdir} from "node:os"
import {basename,dirname,join,resolve} from "node:path"
import {build} from "esbuild"

const bundle=await build({entryPoints:["electron/security/learningPending.ts"],bundle:true,write:false,format:"esm",platform:"node"})
const {learningJournal,learningScope,learningPending}=await import("data:text/javascript;base64,"+Buffer.from(bundle.outputFiles[0].contents).toString("base64"))
const hash=s=>createHash("sha256").update(s).digest("hex")
const client={client_id:"1".repeat(64),registration_ref:"2".repeat(64)}
const workspace="a".repeat(64),space="b".repeat(32),key="c".repeat(32),digest="d".repeat(64)
const available=()=>true
const items=new Map()
const storage={isEncryptionAvailable:available,
  encryptString(raw){const token=randomBytes(32);items.set(token.toString("hex"),raw);return token},
  decryptString(token){return items.get(token.toString("hex"))}}
const root=mkdtempSync(join(tmpdir(),"learning-ledger-"))
const scope=learningScope(client,workspace,space)
const saved={...client,...scope,action:"learning.propose",request_digest:digest,op_key:key,created_at:1}
const current=()=>learningJournal(root,client,storage,workspace)
const journal=current()
const request={action:"memory.correct",domain:"project",expected:0,content:"synthetic private note"}
const unknown=/ERR_LEARNING_UNKNOWN/,changed=/ERR_LEARNING_CHANGED/
const confirm=async()=>true,never=()=>assert.fail("unexpected confirmation")
const accepted={status:"accepted",request_digest:digest,result_digest:"3".repeat(64),target:"4".repeat(64),revision:1,accepted_ms:7}
const status={revision:3,digest:"5".repeat(64)}
const lost={status:"unknown",request_digest:digest}
const pending={status:"pending",request_digest:digest}
const preview={intent_ref:"6".repeat(32),request_digest:digest,expires_ms:Date.now()+60000}

function disk(){
  assert.deepEqual(scope,{scope_ref:"p:"+workspace+":"+space,scope_id:hash(JSON.stringify([
    "centaurus.desktop.learning.scope.v1",workspace,client.client_id,space,client.registration_ref]))})
  assert.equal(learningScope(client,workspace,null).scope_ref,"w:"+workspace)
  assert.deepEqual(journal.list(),[])
  assert.deepEqual(readdirSync(root),[])
  assert.throws(()=>learningScope(client,workspace.toUpperCase(),space),unknown)
  assert.throws(()=>learningJournal(".",client,storage,workspace),unknown)
  const dir=join(root,"pending-learning-v1",workspace,client.client_id,scope.scope_id)
  const path=join(dir,hash(key))
  assert.throws(()=>learningJournal(root,client,{...storage,isEncryptionAvailable:()=>false},workspace).record(saved),unknown)
  assert.throws(()=>learningJournal(root,client,{...storage,encryptString:()=>Buffer.alloc(8193)},workspace).record(saved),unknown)
  assert.deepEqual(journal.list(),[])
  assert.equal(journal.record({...saved,body:"wrong",intent_ref:"wrong",credential:"wrong"}),true)
  const token=readFileSync(path)
  const raw=storage.decryptString(token)
  const body=JSON.parse(raw)
  assert.deepEqual(body,{purpose:"centaurus.desktop.learning.pending.v1",...saved})
  assert.deepEqual(current().list(),[body])
  assert.equal(journal.record({...saved,created_at:2}),false)
  assert.throws(()=>journal.record({...saved,request_digest:"0".repeat(64)}),unknown)
  assert.throws(()=>journal.clear({...saved,created_at:2}),unknown)
  assert.deepEqual(token,readFileSync(path))
  assert.deepEqual(learningJournal(root,client,storage,"0".repeat(64)).list(),[])
  const other=learningJournal(root,{...client,registration_ref:"0".repeat(64)},storage,workspace)
  assert.deepEqual(other.list(),[])
  assert.throws(()=>other.clear(saved),unknown)
  for(const patch of [{purpose:"centaurus.desktop.bot.pending.v1"},{registration_ref:"0".repeat(64)},
    {scope_id:"f".repeat(64)},{scope_ref:"w:"+workspace},{action:"skill.publish"},{op_key:"f".repeat(32)},
    {request_digest:""},{secret:"extra"}]){
    writeFileSync(path,storage.encryptString(JSON.stringify({...body,...patch})))
    assert.throws(()=>journal.list(),unknown)
  }
  writeFileSync(path,token)
  const alias=join(dir,"e".repeat(64))
  linkSync(path,alias)
  assert.throws(()=>journal.list(),unknown)
  unlinkSync(alias)
  writeFileSync(alias,token)
  assert.throws(()=>journal.list(),unknown)
  unlinkSync(alias)
  assert.throws(()=>journal.record({...saved,...learningScope(client,workspace,null)}),unknown)
  assert.throws(()=>journal.record({...saved,action:"bot.pause"}),unknown)
  assert.throws(()=>journal.record({...saved,action:"skill.publish"}),unknown)
  assert.throws(()=>journal.record({...saved,action:"memory.list"}),unknown)
  assert.throws(()=>journal.record({...saved,action:"learning.preview"}),unknown)
  assert.throws(()=>journal.record({...saved,scope_ref:"p:"+workspace+":"+"f".repeat(32)}),unknown)
  journal.clear(saved)
  const target=join(root,"empty")
  mkdirSync(target)
  const prefix=join(root,"pending-learning-v1","f".repeat(64))
  symlinkSync(target,prefix,"junction")
  const redirected=learningJournal(root,client,storage,"f".repeat(64))
  assert.throws(()=>redirected.list(),unknown)
  assert.deepEqual(readdirSync(target),[])
}

async function protocol(){
  const messages=[]
  let commit=accepted,receipt=lost,snapshot=status
  const calls=()=>messages.map(m=>m.op)
  async function send(m){
    messages.push(m)
    if(m.op==="bot.prepare")return preview
    if(m.op==="bot.cancel")return {}
    if(m.op==="bot.commit"){
      const [p]=journal.list()
      assert.equal(p.op_key,m.op_key)
      assert.equal(p.request_digest,m.request_digest)
      assert.equal(m.intent_ref,preview.intent_ref)
      if(commit instanceof Error)throw commit
      return commit
    }
    if(m.op==="operation.get"){
      assert.deepEqual(Object.keys(m).sort(),["action","op","op_key","request_digest","space"])
      assert.equal(m.op_key,journal.list()[0].op_key)
      return receipt
    }
    assert.deepEqual(m,{op:"bot.read",space,request:{action:"learning.status"}})
    return snapshot
  }
  const run=()=>learningPending(current(),send)
  const submit=()=>run().submit(space,request,available)
  const recover=confirm=>run().recover(space,available,confirm)
  assert.equal(await recover(never),"none")
  await assert.rejects(run().submit(null,request,available),changed)
  await assert.rejects(run().submit(space,{...request,domain:"personal"},available),changed)
  await assert.rejects(run().submit(space,{...request,action:"skill.publish"},available),changed)
  assert.deepEqual(messages,[])
  const noRead={...storage,decryptString(){throw Error("bad slot")}}
  const failed=learningPending(learningJournal(root,client,noRead,workspace),send)
  await assert.rejects(failed.submit(space,request,available),unknown)
  assert.deepEqual(calls(),["bot.prepare","bot.cancel"])
  journal.clear(journal.list()[0])
  messages.length=0
  const ok=await run().submit(null,{...request,domain:"personal"},available)
  assert.deepEqual(ok,{status:"accepted",target:accepted.target,revision:1})
  assert(messages.every(m=>!("space" in m)))
  for(const code of ["cancelled","ERR_APPROVAL_STALE"]){
    commit={status:"rejected",request_digest:digest,code}
    await assert.rejects(submit(),code==="cancelled"?/ERR_LEARNING_CANCELLED/:changed)
    assert.deepEqual(journal.list(),[])
  }
  for(commit of [Error("offline"),{...accepted,revision:0},{...accepted,result_digest:"bad"},
    {status:"rejected",request_digest:"0".repeat(64),code:"cancelled"},pending,lost,
    {status:"rejected",request_digest:digest,code:"ERR_LEARNING_UNKNOWN"}]){
    await assert.rejects(submit(),unknown)
    assert.equal(journal.list().length,1)
    messages.length=0
    receipt=accepted
    await assert.rejects(submit(),changed)
    assert.deepEqual(calls(),["operation.get"])
    assert.deepEqual(journal.list(),[])
  }
  journal.record(saved)
  receipt={...accepted,request_digest:"8".repeat(64)}
  await assert.rejects(recover(never),unknown)
  receipt=pending
  assert.equal(await recover(never),"pending")
  messages.length=0
  await assert.rejects(submit(),unknown)
  assert.deepEqual(calls(),["operation.get"])
  receipt=lost
  assert.equal(await recover(async()=>false),"pending")
  await assert.rejects(recover(async()=>{snapshot={...status,revision:4};return true}),changed)
  snapshot=status
  await assert.rejects(recover(async()=>{snapshot={...status,digest:"0".repeat(64)};return true}),changed)
  snapshot=status
  assert.equal(await recover(async()=>{receipt=pending;return true}),"pending")
  assert.equal(journal.list().length,1)
  receipt=lost
  assert.equal(await recover(async()=>{receipt=accepted;return true}),"accepted")
  assert.deepEqual(journal.list(),[])
  journal.record(saved)
  receipt=lost
  messages.length=0
  assert.equal(await recover(async(action,scope,summary,hash)=>{
    assert.deepEqual([action,scope,summary,hash],[saved.action,space,"#3 · "+status.digest,digest])
    await assert.rejects(submit(),unknown)
    await assert.rejects(recover(confirm),unknown)
    return true
  }),"cleared")
  assert.deepEqual(calls(),["operation.get","bot.read","bot.read","operation.get"])
  assert.deepEqual(journal.list(),[])
  commit=accepted
  await submit()
  let active=true
  const stale=learningPending(current(),async m=>{
    const response=await send(m)
    if(m.op==="bot.commit")active=false
    return response
  })
  await assert.rejects(stale.submit(space,request,()=>active),unknown)
  assert.equal(journal.list().length,1)
  receipt=accepted
  assert.equal(await recover(never),"accepted")
  assert.deepEqual(journal.list(),[])
}
try{
  disk()
  await protocol()
  console.log("learning pending: scope, publication, readback, receipt, rejection, manual recovery and concurrent requests passed")
}finally{
  assert.equal(dirname(resolve(root)),resolve(tmpdir()))
  assert(basename(root).startsWith("learning-ledger-"))
  rmSync(root,{recursive:true,force:true})
}
