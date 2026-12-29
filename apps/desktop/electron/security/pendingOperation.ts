import {createHash,randomBytes} from "node:crypto"
import {closeSync,fsyncSync,linkSync,lstatSync,mkdirSync,openSync,readdirSync,readFileSync,unlinkSync,writeFileSync} from "node:fs"
import {join} from "node:path"

export type DPAPI=Pick<Electron.SafeStorage,"encryptString"|"decryptString"|"isEncryptionAvailable">
export type Client={client_id:string;registration_ref:string}
export type Operation<Action extends string>=Client & {
  scope_id:string;op_key:string;scope_ref:string;action:Action;request_digest:string;created_at:number
}
export type PendingOperation=Operation<"hold"|"release">
export type ContextOperation=Operation<"policy"|"send">
export const workspaceActions=["bot.create","bot.revision.save","bot.revision.publish","bot.pause","bot.resume","bot.archive","bot.restore"] as const
export const projectActions=["bot.trial","bot.binding.enable","bot.binding.pause","bot.binding.resume","bot.binding.revoke","assignment.request"] as const
const botActions=[...workspaceActions,...projectActions] as const
export type BotAction=typeof botActions[number]
export type BotOperation=Operation<BotAction>&{subject?:string}
export type BotJournal=ReturnType<typeof botJournal>
export function botScope(client:Client,workspace:string,space:string|null){
  check(hex(workspace)&&hex(client.registration_ref)&&hex(client.client_id)&&(space===null||hex(space,32)))
  const scope_ref=space===null?"w:"+workspace:"p:"+workspace+":"+space
  const scope_id=digest(JSON.stringify(["centaurus.desktop.bot.scope.v1",workspace,client.client_id,space,client.registration_ref]))
  return {scope_id,scope_ref}
}
export type ContextJournal=ReturnType<typeof contextJournal>
export type PendingJournal=ReturnType<typeof pendingJournal>
const digest=(s:string)=>createHash("sha256").update(s).digest("hex")
const hex=(s:unknown,n=64)=>typeof s==="string"&&s.length===n&&/^[a-f0-9]+$/.test(s)
function check(ok:unknown):asserts ok{if(!ok)throw Error("ERR_DISPATCH_UNKNOWN")}
function encodeRecord<Action extends string>(p:Operation<Action>,purpose:string,actions:readonly Action[]){
  const {client_id,scope_id,op_key,registration_ref,scope_ref,action,request_digest,created_at}=p
  check(hex(client_id)&&hex(scope_id)&&hex(op_key,32)&&hex(registration_ref)&&/^[a-f0-9]{32}:[a-f0-9]{32}$/.test(scope_ref)&&
    actions.includes(action)&&hex(request_digest)&&Number.isSafeInteger(created_at)&&created_at>0)
  // Whitelist fields, canonical order and bind the purpose inside the DPAPI ciphertext.
  return JSON.stringify({purpose,client_id,scope_id,op_key,registration_ref,scope_ref,action,request_digest,created_at})
}
function folder(path:string,create=false){
  if(create){
    try{mkdirSync(path,{mode:0o700})}catch(e){if((e as NodeJS.ErrnoException).code!=="EEXIST")throw e}
  }
  const dir=lstatSync(path,{throwIfNoEntry:false})
  if(!dir)return false
  check(dir.isDirectory()&&!dir.isSymbolicLink())
  return true
}

// The parent directory is the daemon-verified private profile directory.
// Do not use a global fallback, an OS temp directory or a plaintext backend.
export function pendingJournal(parent:string,client:Client,storage:DPAPI){
  return journal(parent,client,storage,"pending-v1","centaurus.desktop.dispatch.pending.v1",["hold","release"] as const)
}
export function contextJournal(parent:string,client:Client,storage:DPAPI){
  return journal(parent,client,storage,"pending-context-v1","centaurus.desktop.context.pending.v1",["policy","send"] as const)
}
export function botJournal(parent:string,client:Client,storage:DPAPI,workspace:string){
  const purpose="centaurus.desktop.bot.pending.v1"
  check(hex(workspace))
  return journal(parent,client,storage,"pending-bot-v1",purpose,botActions,p=>{
    const {client_id,scope_id,op_key,registration_ref,scope_ref,action,request_digest,created_at}=p
    const project=projectActions.some(a=>a===action)
    check(typeof scope_ref==="string" && scope_ref.length===(project?99:66)&&botActions.includes(action))
    const expected=botScope(p,workspace,project?scope_ref.slice(67):null)
    check(expected.scope_id===scope_id&&expected.scope_ref===scope_ref&&hex(op_key,32)&&hex(request_digest)&&
      Number.isSafeInteger(created_at)&&created_at>0)
    const subject=(p as BotOperation).subject
    check(subject===undefined||hex(subject,32))
    return JSON.stringify({purpose,client_id,scope_id,op_key,registration_ref,scope_ref,action,request_digest,created_at,subject})
  })
}
export function journal<Action extends string>(parent:string,client:Client,storage:DPAPI,
  folderName:"pending-v1"|"pending-context-v1"|"pending-bot-v1"|"pending-learning-v1",purpose:string,actions:readonly Action[],
  codec?:(op:Operation<Action>)=>string,workspace?:string){
  type PendingOperation=Operation<Action>
  const encode=codec??((op:PendingOperation)=>encodeRecord(op,purpose,actions))
  const {client_id,registration_ref}=client
  check(hex(client_id)&&hex(registration_ref))
  check(["pending-v1","pending-context-v1","pending-bot-v1","pending-learning-v1"].includes(folderName))
  check(folderName==="pending-learning-v1"?hex(workspace):workspace===undefined)
  const root=join(parent,folderName),prefix=workspace?join(root,workspace):root,base=join(prefix,client_id)
  function ready(create=false){
    check(process.platform==="win32"&&storage.isEncryptionAvailable()&&folder(parent))
    return folder(root,create)&&(!workspace||folder(prefix,create))&&folder(base,create)
  }
  function read(path:string,scope_id:string,slot:string){
    const stat=lstatSync(path)
    check(stat.isFile()&&stat.nlink===1&&stat.size>0&&stat.size<=8192)
    const raw=storage.decryptString(readFileSync(path))
    const record=JSON.parse(raw) as PendingOperation
    check(encode(record)===raw&&record.client_id===client_id&&record.scope_id===scope_id&&digest(record.op_key)===slot)
    return record
  }
  function list(){
    const out:PendingOperation[]=[]
    if(!ready())return out
    for(const scope of readdirSync(base)){
      check(hex(scope))
      const dir=join(base,scope)
      check(folder(dir))
      for(const slot of readdirSync(dir)){
        if(!hex(slot)){
          if(workspace)check(/^[0-9a-f]{32}\.tmp$/.test(slot))
          continue // unpublished temporary name
        }
        const record=read(join(dir,slot),scope,slot)
        if(record.registration_ref===registration_ref)out.push(record)
      }
    }
    return out
  }
  function record(p:PendingOperation){
    const raw=encode(p)
    check(p.client_id===client_id&&p.registration_ref===registration_ref&&ready(true))
    const dir=join(base,p.scope_id),slot=digest(p.op_key)
    check(folder(dir,true))
    const path=join(dir,slot),tmp=join(dir,randomBytes(16).toString("hex")+".tmp")
    const encrypted=storage.encryptString(raw)
    check(encrypted.length>0&&encrypted.length<=8192)
    let fresh=true
    const fd=openSync(tmp,"wx",0o600)
    try{
      try{writeFileSync(fd,encrypted);fsyncSync(fd)}finally{closeSync(fd)}
      // rename() overwrites its destination. A same-directory NTFS link
      // instead publishes the flushed bytes only if the slot is still free.
      try{linkSync(tmp,path)}catch(e){
        if((e as NodeJS.ErrnoException).code!=="EEXIST")throw e
        fresh=false
      }
    }finally{unlinkSync(tmp)}
    const saved=read(path,p.scope_id,slot)
    check(encode(saved)===encode({...p,created_at:fresh?p.created_at:saved.created_at}))
    return fresh
  }
  function clear(p:PendingOperation){
    const raw=encode(p)
    check(p.client_id===client_id&&p.registration_ref===registration_ref&&ready())
    const dir=join(base,p.scope_id),slot=digest(p.op_key),path=join(dir,slot)
    check(folder(dir)&&raw===encode(read(path,p.scope_id,slot)))
    unlinkSync(path)
  }
  return {client_id,registration_ref,record,clear,list}
}
