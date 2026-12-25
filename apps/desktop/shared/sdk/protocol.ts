import type {HistoryQuery} from "../history"
import type {RuntimeEvidence,RuntimePage} from "../runtime"

export const sdkVersion="0.2.1-r2"
export const protocol={name:"centaurus.runtime",min:1,max:1} as const

export const reads=["project.open","task.get","artifact.get","conversation.find"] as const
export const events=["project.snapshot","events.next","events.cancel"] as const
export const checklist=["input.stage","task.prepare","task.submit","operation.get"] as const
export type Capability=(typeof reads|typeof events|typeof checklist)[number]

const codes=["protocol_incompatible","pairing_required","revoked","denied","capability_unavailable",
  "confirmation_required","quota_exceeded","busy","timeout","stale","invalid_response","disconnected",
  "cancelled","idempotency_conflict","not_committed","pending","unknown"] as const
export type Failure=typeof codes[number]
export class HarnessError extends Error{
  readonly correlation=crypto.randomUUID()
  constructor(readonly code:Failure){super(code)}
}
export function failure(error:unknown){
  const code=record(error)?error.code:undefined
  // Never propagate raw transport failures, inputs, native paths or stack text.
  if(code==="access_denied")return new HarnessError("denied")
  return new HarnessError(codes.find(c=>c===code)??"disconnected")
}

// A transport is one authenticated logical connection. Host projections use
// opaque page tokens, never raw registration secrets or native approval IPC.
export interface HarnessTransport{
  describe():Promise<unknown>
  onLost(listener:(reason:"revoked"|"disconnected")=>void):()=>void
  open(request:{project?:string;next?:true}):Promise<unknown>
  evidence?(row:string):Promise<unknown>
  find?(project:string,query:HistoryQuery):Promise<unknown>
  events?:{
    snapshot(project:string):Promise<unknown>
    next(project:string,cursor:string,wait_ms:number):Promise<unknown>
    cancel(project:string,cursor:string):Promise<unknown>
  }
  checklist?:ChecklistHost
}

export type Pending=Readonly<{op_key:string;request_digest:string}>
export type Preview=Readonly<{intent_ref:string;request_digest:string}>
// A trusted adapter pins intent_summary, resolves project tokens and scopes its
// durable slot to registration + workspace + project + task.submit. reserve
// atomically fails on an occupied slot; settle matches both key and digest.
export interface ChecklistHost{
  pending(project:string):Promise<Pending|null>
  prepare(project:string,text:string,op_key:string,session_ref?:string):Promise<unknown>
  reserve(project:string,operation:Pending):Promise<void>
  submit(project:string,operation:Pending,intent_ref:string):Promise<unknown>
  lookup(project:string,operation:Pending):Promise<unknown>
  settle(project:string,operation:Pending):Promise<void>
}

export function record(v:unknown):v is Record<string,unknown>{
  return !!v&&typeof v==="object"&&!Array.isArray(v)
}
export const hex=(v:unknown,n:number):v is string=>typeof v==="string"&&v.length===n&&/^[0-9a-f]+$/.test(v)
export function check(ok:unknown):asserts ok{if(!ok)throw new HarnessError("invalid_response")}
function text(v:unknown):v is string{return typeof v==="string"&&v.length<=65535}
function token(v:unknown):v is string{return typeof v==="string"&&/^[a-zA-Z0-9_-]{1,128}$/.test(v)}

export function projectPage(v:unknown):RuntimePage{
  check(record(v)&&Array.isArray(v.projects)&&v.projects.length<=64&&token(v.project)&&Array.isArray(v.rows)&&
    v.rows.length<=8&&typeof v.more==="boolean")
  const projects=v.projects.map(p=>{
    check(record(p)&&token(p.token)&&text(p.name)&&p.name)
    return {token:p.token,name:p.name}
  })
  const rows=v.rows.map(r=>{
    check(record(r)&&token(r.row)&&text(r.title)&&text(r.state))
    return {row:r.row,title:r.title,state:r.state}
  })
  check(projects.some(p=>p.token===v.project)&&new Set(projects.map(p=>p.token)).size===projects.length&&
    new Set(rows.map(r=>r.row)).size===rows.length)
  return {project:v.project,projects,rows,more:v.more}
}

export function evidence(v:unknown):RuntimeEvidence{
  check(record(v)&&text(v.title)&&text(v.goal)&&text(v.criterion)&&text(v.state))
  const result:RuntimeEvidence={title:v.title,state:v.state,goal:v.goal,criterion:v.criterion}
  if(v.version!==undefined||v.hash!==undefined||v.output!==undefined||v.evidence!==undefined||v.reviewable){
    check(v.version===1&&hex(v.hash,64)&&text(v.output)&&text(v.evidence))
    Object.assign(result,{version:1,hash:v.hash,output:v.output,evidence:v.evidence})
    if(v.reviewable===true)result.reviewable=true
  }
  return result
}
