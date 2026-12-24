import type {PendingJournal,PendingOperation} from "../security/pendingOperation"
import {createHash,randomBytes} from "node:crypto"
import type {DispatchAction} from "../../shared/agentConsole"
import type {Send} from "./consoleWatch"

export type NativeGate={
  action:"hold"|"release"; run_id:string; expected_revision:number; expected_gate_revision:number; guard:string
}
type Intent={space:string;id:string;gate:NativeGate;until:number;current:()=>boolean}
type Decision={task_id:string;decided:number;held:boolean;gate_revision:number;state:string}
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

// Only this window can resolve an issued action. No native identities, run
// keys, revisions, permission epochs or operation keys come from the renderer.
export function dispatchController(send:Send,enabled:()=>boolean,
  confirm:(title:string,message:string,detail:string,action:string)=>Promise<boolean>,journal:()=>PendingJournal|undefined){
  const pending=new Map<string,Intent>()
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
    pending.set(token,{space,id,gate,until:now+120000,current})
    return {token,action:gate.action}
  }
  async function timed<T>(command:object){
    let timer:ReturnType<typeof setTimeout>|undefined
    try{return await Promise.race([send<T>(command),new Promise<never>((_,reject)=>{
      timer=setTimeout(()=>reject(Error("ERR_DISPATCH_UNKNOWN")),8000)
    })])}finally{clearTimeout(timer)}
  }
  function verified(result:Decision|null,ref:string,action:string):result is Decision{
    return !!result&&result.task_id===ref&&positive(result.decided)&&positive(result.gate_revision)&&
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
    const read=timed<Decision|null>({op:"dispatch.receipt",space,action,op_key,request_digest}).then(result=>{
      if(!enabled()||store!==journal()||!verified(result,id,action))return false
      store.clear(record)
      return true
    }).finally(()=>reading.delete(slot))
    reading.set(slot,read)
    return read
  }
  async function recover(ref?:string,action?:string){
    const store=journal()
    if(!enabled()||!store)return
    let resolved=false
    for(const record of store.list()){
      if(ref&&(ref!==record.scope_ref||action!==record.action))continue
      if(active.has(record.scope_id+record.op_key))continue
      const found=await lookup(store,record).catch(()=>false)
      if(!found&&ref)throw unknown()
      resolved||=found
    }
    return resolved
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
      if(await recover(scope_ref,action))return true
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
        !valid()||!fresh||Object.keys(fresh).sort().join(",")!=="action,expected_gate_revision,expected_revision,guard,run_id"||fresh.guard!==gate.guard||fresh.action!==action||fresh.run_id!==gate.run_id||
        fresh.expected_gate_revision!==gate.expected_gate_revision||fresh.expected_revision!==gate.expected_revision||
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
        let result:Decision|null
        try{result=await timed<Decision>({op:"dispatch."+action,challenge_id,request_digest,presentation_digest})}
        catch{result=null}
        if(verified(result,id,action)&&result.decided===gate.expected_gate_revision+1)store.clear(entry)
        // A missing response is never grounds for another write. Check the
        // original key under the same registration, even after an app restart.
        else if(!enabled()||!await lookup(store,entry).catch(()=>false))throw unknown()
        return true
      }finally{
        active.delete(slot)
        if(!sent&&!prior){
          const cancelled=await timed<boolean>({op:"dispatch.cancel",challenge_id}).catch(()=>false)
          if(cancelled===true&&published)store.clear(entry)
        }
      }
    }finally{busy.delete(gate.run_id)}
  }
  return {issue,act,clear,recover}
}
