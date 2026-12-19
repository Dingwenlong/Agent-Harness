import { createHash } from "node:crypto"
import { projectGoal, parseProjectPlan } from "../projectPlan"
import { localLabels, type PlanRow } from "../projectTasks"
import type { LoopChannel } from "./projectLoop"

type PersonalCopy = {origin:string; text:string; answer:string}
export type PlanCopy = {origin:string; goal:string; answer:string}
export type ProjectBridge = {
  bindLoop:(channel:LoopChannel)=>void
  home:()=>Promise<string>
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
  const home=await bridge.home()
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
    "将本次目标和已采纳的计划保存到本机的个人项目。断开账号后仍保留。保存不会执行工具或发送新的请求。",
    "计划 SHA-256  "+digest,
  ].filter(Boolean).join("\n\n")
  if(!await confirm(summary))return
  if(!live())throw stale
  const current=await read()
  if(!live()||current.origin!==origin||current.text!==text||current.answer!==answer)throw stale
  const saved=await bridge.save(home,{origin,goal,answer},live)
  if(!live()||saved.space!==home||saved.hash!==digest||saved.answer!==answer||
     saved.goal!==goal||saved.action!==plan.action||saved.title!==plan.title)throw stale
  return saved.id
}
