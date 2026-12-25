import type {PendingJournal,PendingOperation} from "../security/pendingOperation"
import {createHash,randomBytes} from "node:crypto"
import {stages,type DispatchAction} from "../../shared/agentConsole"
import {text,uiLocale,uiStatus} from "../../shared/uiLocale"
import type {Send} from "./consoleWatch"

export type NativeGate={
  action:"hold"|"release"; run_id:string; expected_revision:number; expected_gate_revision:number; guard:string
}
type Intent={space:string;id:string;gate:NativeGate;until:number;current:()=>boolean;review?:string}
type Decision={task_id:string;decided:number;held:boolean;gate_revision:number;state:string}
type Rejection={status:"rejected";challenge_id:string;request_digest:string}
type Inspection={controlled:boolean;title:string;stage:keyof typeof stages;dispatch?:NativeGate}
function sameGate(a:NativeGate|undefined,b:NativeGate){
  return !!a&&a.guard===b.guard&&a.run_id===b.run_id&&a.action===b.action&&
    a.expected_revision===b.expected_revision&&a.expected_gate_revision===b.expected_gate_revision
}
type Challenge={
  dispatch:NativeGate;title:string;detail:string;challenge_id:string;operation_id:string;request_digest:string
  scope_id:string;expires_at:number;explanation_version:number
}
const unknown=()=>Error("ERR_DISPATCH_UNKNOWN")
const short=(value:unknown)=>typeof value==="string"&&/^[a-f0-9]{32}$/.test(value)
function presentation(c:Challenge,action:string,label:string){
  const hash=createHash("sha256")
  for(const value of ["desktop-dispatch-presentation-v1",c.challenge_id,c.request_digest,c.operation_id,
    action,c.scope_id,"zh-CN","1",c.title,c.detail,label,"approve"]){
    const length=Buffer.alloc(4)
    length.writeUInt32BE(Buffer.byteLength(value))
    hash.update(length).update(value)
  }
  return hash.digest("hex")
}
const key=()=>randomBytes(16).toString("hex")
const hex=(v:unknown)=>typeof v==="string"&&/^[a-f0-9]{64}$/.test(v)
const positive=(v:number)=>Number.isSafeInteger(v)&&v>0
const stale=()=>Error("ERR_APPROVAL_STALE")
// Main-process preflight is the only source. A transport error with the same
// message after the write started is not evidence of non-submission.
export class DispatchNotSent extends Error{
  constructor(){super("ERR_APPROVAL_STALE")}
}

// Only this window can resolve an issued action. No native identities, run
// keys, revisions, permission epochs or operation keys come from the renderer.
export function dispatchController(send:Send,enabled:()=>boolean,
  confirm:(title:string,message:string,detail:string,action:string,cancel?:string)=>Promise<boolean>,journal:()=>PendingJournal|undefined){
  const pending=new Map<string,Intent>()
  // Avoid decrypting the journal on every progress event. This map is a UI
  // hint only. Every user action still checks the actual protected record.
  const unresolved=new Map<string,string>()
  const busy=new Set<string>()
  let epoch=0
  function clear(){pending.clear();epoch++}
  function issue(gate:NativeGate|null|undefined,space:string,id:string,current:()=>boolean):DispatchAction|undefined {
    if(!enabled()||!gate)return
    if(!hex(gate.run_id)||!hex(gate.guard)||!positive(gate.expected_revision)||!positive(gate.expected_gate_revision)||
        !["hold","release"].includes(gate.action))throw stale()
    const now=performance.now()
    for(const [token,prior] of pending)if(prior.until<=now||!prior.current())pending.delete(token)
    if(pending.size>=128)pending.delete(pending.keys().next().value!)
    const token=key()
    const review=unresolved.get(space+":"+id)
    pending.set(token,{space,id,gate,until:now+120000,current,review})
    return {token,action:gate.action,...review&&{review:true}}
  }
  const inflight=new Set<string>()
  async function timed<T>(command:object,slot?:string){
    let timer:ReturnType<typeof setTimeout>|undefined
    const response=send<T>(command)
    // A local timeout can precede the actual send (e.g. profile verification).
    // Do not offer to release a slot while its original call can still run.
    if(slot){
      inflight.add(slot)
      const done=()=>inflight.delete(slot)
      void response.then(done,done)
    }
    try{return await Promise.race([response,new Promise<never>((_,reject)=>{
      timer=setTimeout(()=>reject(Error("ERR_DISPATCH_UNKNOWN")),8000)
    })])}finally{clearTimeout(timer)}
  }
  function verified(result:Decision|Rejection|null,ref:string,action:string):result is Decision{
    return !!result&&typeof result==="object"&&!("status" in result)&&result.task_id===ref&&positive(result.decided)&&positive(result.gate_revision)&&
      result.gate_revision>=result.decided&&typeof result.held==="boolean"&&
      (result.gate_revision>result.decided||result.held===(action==="hold"))
  }
  const reading=new Map<string,Promise<boolean>>()
  const active=new Set<string>()
  async function lookup(store:PendingJournal,record:PendingOperation){
    const {scope_ref,action,op_key,request_digest,scope_id}=record
    const [space,id]=scope_ref.split(":")
    const slot=scope_id+op_key
    const prior=reading.get(slot)
    if(prior)return prior
    unresolved.set(scope_ref,slot)
    const read=timed<Decision|null>({op:"dispatch.receipt",space,action,op_key,request_digest}).then(result=>{
      if(!enabled()||store!==journal())throw stale()
      if(result===null)return false
      if(!verified(result,id,action))throw unknown()
      store.clear(record)
      if(unresolved.get(scope_ref)===slot)unresolved.delete(scope_ref)
      return true
    }).finally(()=>reading.delete(slot))
    reading.set(slot,read)
    return read
  }
  async function recover(){
    const store=journal()
    if(!enabled()||!store)return
    for(const record of store.list()){
      const slot=record.scope_id+record.op_key
      if(active.has(slot)||inflight.has(slot))continue
      await lookup(store,record).catch(()=>{})
    }
  }
  // Only an explicit action on this task opens a reconciliation prompt. A null
  // receipt alone proves nothing, and clearing local tracking is never a retry.
  async function reconcile(store:PendingJournal,record:PendingOperation,intent:Intent,live:()=>boolean){
    const {space,id,gate}=intent
    const slot=record.scope_id+record.op_key
    if(active.has(slot)||inflight.has(slot))throw unknown()
    active.add(slot)
    async function inspect(){
      const view=await timed<Inspection>({op:"dispatch.inspect",space,id})
      if(!live()||view?.controlled!==true||!sameGate(view.dispatch,gate)||!Object.hasOwn(stages,view.stage)||
        typeof view.title!=="string"||!view.title.trim()||view.title.includes("\0"))throw stale()
      return view
    }
    try{
      if(await lookup(store,record))return false
      const before=await inspect()
      // This local reminder is separate from the signed C2 v1 disclosure.
      const label=text(record.action==="hold"?"console.pause":"chat.resume")
      const details=[new Date(record.created_at).toLocaleString(uiLocale())+" · "+label,
        text("dispatch.revisions",{status:uiStatus(stages[before.stage]),task:String(gate.expected_revision),
          gate:String(gate.expected_gate_revision)}),text("dispatch.unknown")].join("\n\n")
      if(!await confirm(text("dispatch.review"),before.title,details,text("dispatch.dismiss"),text("common.cancel")))return false
      if(!live())throw stale()
      if(await lookup(store,record))return false
      const after=await inspect()
      if(after.stage!==before.stage||after.title!==before.title)throw stale()
      store.clear(record)
      if(unresolved.get(record.scope_ref)===slot)unresolved.delete(record.scope_ref)
      return false
    }finally{active.delete(slot)}
  }
  async function act(token:unknown){
    const store=journal()
    if(typeof token!=="string"||!enabled()||!store)throw stale()
    const intent=pending.get(token)
    pending.delete(token)
    if(!intent||!intent.current()||performance.now()>=intent.until)throw stale()
    const {gate,id,space}=intent
    const version=epoch,action=gate.action,label=action==="hold"?"暂停执行":"继续执行"
    const live=()=>version===epoch&&enabled()&&journal()===store&&intent.current()&&performance.now()<intent.until
    if(busy.has(gate.run_id))throw stale()
    busy.add(gate.run_id)
    try{
      const scope_ref=space+":"+id
      const original=store.list().find(p=>p.scope_ref===scope_ref&&(!intent.review||p.scope_id+p.op_key===intent.review))
      if(original)return await reconcile(store,original,intent,live)
      // A review button must never turn into a fresh write if a background
      // receipt lookup resolved its slot while the view was still open.
      if(intent.review){
        if(unresolved.get(scope_ref)===intent.review)unresolved.delete(scope_ref)
        return false
      }
      if(!live())throw stale()
      const op_key=key()
      const c=await timed<Challenge|{prior:Decision}>({op:"dispatch.prepare",space,id,action,op_key,
        run_id:gate.run_id,guard:gate.guard,expected_revision:gate.expected_revision,
        expected_gate_revision:gate.expected_gate_revision,explanation_version:1})
      if("prior" in c){
        if(!live()||!verified(c.prior,id,action)||c.prior.decided!==gate.expected_gate_revision+1)throw unknown()
        return true
      }
      const {dispatch:fresh,challenge_id,request_digest,scope_id}=c
      const valid=()=>live()&&Date.now()<c.expires_at
      // The Rust C2 v1 transcript is a frozen, complete zh-CN group. Never
      // interpolate the current preference or silently drop new risk fields.
      if(Object.keys(c).sort().join(",")!=="challenge_id,detail,dispatch,expires_at,explanation_version,operation_id,request_digest,scope_id,title"||
        !valid()||!fresh||Object.keys(fresh).sort().join(",")!=="action,expected_gate_revision,expected_revision,guard,run_id"||!sameGate(fresh,gate)||
        c.explanation_version!==1||!Number.isSafeInteger(c.expires_at)||c.expires_at>Date.now()+120000||
        !short(challenge_id)||!short(c.operation_id)||!hex(request_digest)||!hex(scope_id)||
        ![c.title,c.detail].every(s=>typeof s==="string"&&s.trim().length>0&&!s.includes("\0")))throw stale()
      const entry:PendingOperation={client_id:store.client_id,registration_ref:store.registration_ref,
        scope_id,scope_ref,op_key,request_digest,action,created_at:Date.now()}
      let published=false,sent=false,prior=false
      const slot=scope_id+op_key
      active.add(slot)
      try{
        published=store.record(entry)
        if(!published){
          prior=true
          const original=store.list().find(p=>p.scope_id===scope_id&&p.op_key===op_key)
          if(!original||!await lookup(store,original))throw unknown()
          return true
        }
        if(!valid())throw stale()
        const presentation_digest=presentation(c,action,label)
        if(!await confirm(label,c.title,c.detail,label))return false
        if(!valid())throw stale()
        sent=true
        let result:Decision|Rejection|null
        try{result=await timed<Decision|Rejection>({op:"dispatch."+action,challenge_id,request_digest,presentation_digest},slot)}
        catch(error){
          if(error instanceof DispatchNotSent){sent=false;throw error}
          result=null
        }
        if(result&&typeof result==="object"&&"status" in result&&result.status==="rejected"&&
          Object.keys(result).length===3&&result.challenge_id===challenge_id&&result.request_digest===request_digest){
          store.clear(entry)
          throw stale()
        }
        if(verified(result,id,action)&&result.decided===gate.expected_gate_revision+1)store.clear(entry)
        // A missing response is never grounds for another write. Check the
        // original key under the same registration, even after an app restart.
        else if(!enabled()||!await lookup(store,entry).catch(()=>false))throw unknown()
        return true
      }finally{
        active.delete(slot)
        if(!sent&&!prior){
          // The challenge cannot commit itself. No answer ever left this host.
          if(published)store.clear(entry)
          await timed<boolean>({op:"dispatch.cancel",challenge_id}).catch(()=>{})
        }
      }
    }finally{busy.delete(gate.run_id)}
  }
  return {issue,act,clear,recover}
}
