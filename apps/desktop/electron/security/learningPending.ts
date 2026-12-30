import {createHash,randomBytes} from "node:crypto"
import {isAbsolute} from "node:path"
import {journal,type Client,type DPAPI,type Operation} from "./pendingOperation"

const actions=["memory.correct","memory.revoke","learning.propose","learning.withdraw","history.correct","history.withdraw"] as const
export type LearningAction=typeof actions[number]
export type LearningOperation=Operation<LearningAction>
export type LearningJournal=ReturnType<typeof learningJournal>
type Fields=Record<string,unknown>
type Rpc=<T>(cmd:unknown)=>Promise<T>
type Confirm=(action:string,scope:string,summary:string,digest:string)=>Promise<boolean>
type Current=()=>boolean
type Space=string|null
const purpose="centaurus.desktop.learning.pending.v1"
const unknown="ERR_LEARNING_UNKNOWN", changed="ERR_LEARNING_CHANGED"
const hex=(v:unknown,n=64):v is string=>typeof v==="string"&&v.length===n&&/^[a-f0-9]+$/.test(v)
const validAction=(v:unknown):v is LearningAction=>actions.some(a=>a===v)
const number=(n:unknown,min=1):n is number=>typeof n==="number"&&Number.isSafeInteger(n)&&n>=min
function check(ok:unknown,code=unknown):asserts ok{if(!ok)throw Error(code)}
function local<T>(fn:()=>T):T{
  try{return fn()}catch{throw Error(unknown)} // never propagate filenames or plaintext
}

export function learningScope(client:Client,workspace:string,space:Space){
  check(hex(workspace)&&hex(client.client_id)&&hex(client.registration_ref)&&(space===null||hex(space,32)))
  const scope_ref=space===null?"w:"+workspace:"p:"+workspace+":"+space
  const data=["centaurus.desktop.learning.scope.v1",workspace,client.client_id,space,client.registration_ref]
  return {scope_ref,scope_id:createHash("sha256").update(JSON.stringify(data)).digest("hex")}
}

export function learningJournal(parent:string,client:Client,storage:DPAPI,workspace:string){
  check(isAbsolute(parent)&&hex(workspace))
  const slots=local(()=>journal(parent,client,storage,"pending-learning-v1",purpose,actions,p=>{
    const {client_id,scope_id,op_key,registration_ref,scope_ref,action,request_digest,created_at}=p
    check(typeof scope_ref==="string"&&validAction(action)&&hex(op_key,32)&&hex(request_digest)&&number(created_at))
    const space=scope_ref.startsWith("p:")?scope_ref.slice(67):null
    const expected=learningScope(p,workspace,space)
    check(scope_ref===expected.scope_ref&&scope_id===expected.scope_id&&(space!==null||action.startsWith("memory.")))
    return JSON.stringify({purpose,client_id,scope_id,op_key,registration_ref,scope_ref,action,request_digest,created_at})
  },workspace))
  return {workspace,client_id:slots.client_id,registration_ref:slots.registration_ref,
    list:()=>local(slots.list),record:(p:LearningOperation)=>local(()=>slots.record(p)),
    clear:(p:LearningOperation)=>local(()=>slots.clear(p))}
}

// A second Electron window or a new controller for the same registration
// cannot race a local dismissal against a live submit in this process.
const busy=new Set<string>()
export function learningPending(slots:LearningJournal,send:Rpc){
  async function exclusive<T>(space:Space,current:Current,run:(prior?:LearningOperation)=>Promise<T>){
    const scope=learningScope(slots,slots.workspace,space)
    check(current(),changed)
    check(!busy.has(scope.scope_id))
    busy.add(scope.scope_id)
    try{return await run(slots.list().find(p=>p.scope_id===scope.scope_id))}
    finally{busy.delete(scope.scope_id)}
  }
  const project=(space:Space)=>space===null?{}:{space}
  function original(space:Space,p:LearningOperation){
    const scope=learningScope(slots,slots.workspace,space)
    check(p.client_id===slots.client_id&&p.registration_ref===slots.registration_ref&&
      p.scope_id===scope.scope_id&&p.scope_ref===scope.scope_ref)
    return {...project(space),action:p.action,op_key:p.op_key,request_digest:p.request_digest}
  }
  function accepted(p:LearningOperation,row:Fields){
    check(row?.status==="accepted"&&row.request_digest===p.request_digest&&
      hex(row.target)&&hex(row.result_digest)&&number(row.revision)&&number(row.accepted_ms))
    slots.clear(p)
    return {status:"accepted" as const,target:row.target,revision:row.revision}
  }
  async function lookup(space:Space,p:LearningOperation,current:Current){
    check(current(),changed)
    const row=await send<Fields>({op:"operation.get",...original(space,p)}).catch(()=>{throw Error(unknown)})
    check(current()&&row?.request_digest===p.request_digest)
    if(row.status==="accepted")return accepted(p,row).status
    check(row.status==="pending"||row.status==="unknown")
    return row.status
  }
  async function submit(space:Space,input:Fields,current:Current,bound:Current=current){
    const request={...input}, {action,domain}=request
    check(validAction(action)&&(domain==="personal"||domain==="project"||domain==="session"||domain==="bot")&&
      (domain==="personal")===(space===null)&&(space!==null||action.startsWith("memory."))&&
      (!action.startsWith("history.")||domain==="project"),changed)
    return exclusive(space,current,async prior=>{
      // A late terminal receipt consumes this gesture. A retry must come
      // from an explicit new review after the caller refreshes its state.
      if(prior)throw Error(await lookup(space,prior,current)==="accepted"?changed:unknown)
      const op_key=randomBytes(16).toString("hex")
      const preview=await send<Fields>({op:"bot.prepare",...project(space),request,op_key})
      const {request_digest,intent_ref,expires_ms}=preview??{}
      check(hex(request_digest)&&hex(intent_ref,32),changed)
      const p:LearningOperation={client_id:slots.client_id,registration_ref:slots.registration_ref,
        ...learningScope(slots,slots.workspace,space),action,op_key,request_digest,created_at:Date.now()}
      const ticket={...original(space,p),intent_ref}
      let published=false
      try{
        check(current()&&number(expires_ms)&&Date.now()<expires_ms,changed)
        check(slots.record(p))
        published=true
        check(current()&&Date.now()<expires_ms,changed)
      }catch(error){
        const cancelled=await send<Fields>({op:"bot.cancel",...ticket}).catch(()=>undefined)
        if(published&&bound()&&cancelled?.status==="cancelled"&&cancelled.request_digest===request_digest)
          slots.clear(p)
        throw error
      }
      const row=await send<Fields>({op:"bot.commit",...ticket}).catch(()=>{throw Error(unknown)})
      // A dispatched ticket consumes its display references. Only the live
      // authority, registration and exact request digest govern settlement.
      check(bound()&&row?.request_digest===request_digest)
      if(row.status==="rejected"&&typeof row.code==="string"&&
        (row.code==="cancelled"||(/^ERR_[A-Z0-9_]+$/.test(row.code)&&!row.code.endsWith("_UNKNOWN")))){
        slots.clear(p)
        throw Error(row.code==="cancelled"?"ERR_LEARNING_CANCELLED":changed)
      }
      return accepted(p,row)
    })
  }

  async function recover(space:Space,current:Current,confirm:Confirm){
    return exclusive(space,current,async p=>{
      if(!p)return "none" as const
      const first=await lookup(space,p,current)
      if(first!=="unknown")return first
      const snapshot=async()=>{
        check(current(),changed)
        const row=await send<Fields>({op:"bot.read",...project(space),request:{action:"learning.status"}})
        check(current()&&number(row?.revision,0)&&hex(row.digest))
        return "#"+row.revision+" · "+row.digest
      }
      const before=await snapshot()
      if(!await confirm(p.action,space??"Workspace",before,p.request_digest))return "pending" as const
      check(current()&&await snapshot()===before,changed)
      const final=await lookup(space,p,current)
      if(final!=="unknown")return final
      slots.clear(p)
      return "cleared" as const
    })
  }
  return {submit,recover}
}
