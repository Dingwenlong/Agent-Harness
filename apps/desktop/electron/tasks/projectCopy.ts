import { createHash } from "node:crypto"
import { projectGoal, parseProjectPlan } from "../../shared/projectPlan"
import { localLabels, type PlanRow } from "../../shared/projectTasks"
import type { LoopChannel } from "./projectLoop"

type PersonalCopy = {origin:string; text:string; answer:string}
export type ProjectScope = {space:string;session:string}
export type MemberRpc=(method:"member.prepare"|"member.commit"|"member.cancel",params:object)=>Promise<Record<string,unknown>>
export type MemberChannel={
  available:()=>boolean
  run:(scope:ProjectScope,signal:AbortSignal,current:()=>boolean,permit:()=>Promise<boolean>,
    perform:(rpc:MemberRpc)=>Promise<unknown>)=>Promise<unknown>
}
export type PlanCopy = {origin:string; goal:string; answer:string}
export type ProjectBridge = {
  onContextReset?:(reset:()=>void)=>void
  bindMember?:(channel:MemberChannel)=>void
  recipient?:(enabled:boolean)=>void
  contextJournal?:()=>import("../security/pendingOperation").ContextJournal|undefined
  bindLoop:(channel:LoopChannel)=>void
  scope:()=>Promise<ProjectScope|undefined>
  target:()=>Promise<{space:string;home:string;name:string;session?:string}>
  planningPermit:()=>Promise<string>
  save:(home:string,plan:PlanCopy,live:()=>boolean)=>Promise<PlanRow>
}
const stale="ERR_POLICY_CHANGED"
const hash=(s:string)=>createHash("sha256").update(s).digest("hex")

// Only called from an isolated text window. Neither renderer gets a transfer
// token, the personal root key, or an interface for inserting plan bodies.
export async function copyProjectAnswer(
  read:()=>Promise<PersonalCopy>, bridge:ProjectBridge,
  live:()=>boolean, confirm:(summary:string)=>Promise<boolean>,
):Promise<string|undefined>{
  if(!live())throw stale
  const {space,name,session}=await bridge.target()
  const {origin,text,answer}=await read()
  if(!live()||typeof origin!=="string"||!/^[a-f0-9]{64}$/.test(origin)||
    typeof text!=="string"||typeof answer!=="string")throw stale
  const goal=projectGoal(text)
  const plan=parseProjectPlan(answer)
  if(!goal||!plan)throw "ERR_INVALID_REQUEST"
  const digest=hash(answer)
  const summary=[
    goal,
    localLabels[plan.action]+" · "+plan.title,
    plan.items?.map((value,i)=>(i+1)+". "+value).join("\n"),
    "保存到 "+name+(session?" · 会话 "+session.slice(0,8):" · 首个会话")+"。断开账号后仍保留。保存不会执行工具或发送新的请求。",
    "计划 SHA-256  "+digest,
  ].filter(Boolean).join("\n\n")
  if(!await confirm(summary))return
  if(!live())throw stale
  const current=await read()
  if(!live()||current.origin!==origin||current.text!==text||current.answer!==answer)throw stale
  const saved=await bridge.save(space,{origin,goal,answer},live)
  if(!live()||saved.space!==space||(session&&saved.session!==session)||saved.hash!==digest||saved.answer!==answer||
     saved.goal!==goal||saved.action!==plan.action||saved.title!==plan.title)throw stale
  return saved.id
}
