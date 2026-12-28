import {text as tr,uiLocale,uiStatus} from "../../../shared/uiLocale"
import {stages,type ConsoleRow} from "../../../shared/agentConsole"
import type {Execution,ExecutionPreview} from "../../../shared/conversation"
import type {LocalAction,ProjectState,TaskRow} from "../../../shared/projectTasks"
import type {CenterPage,CenterRow} from "../../../shared/taskCenter"

// These slots group visible work. They confer neither a Bot identity nor a grant.
export type Slot=0|1|2
export const statusLabels={
  review:"等你确认",blocked:"受阻",running:"运行中",queued:"排队中",paused:"已暂停",unknown:"待核对",done:"已完成",idle:"空闲",
}
export type BotState=keyof typeof statusLabels
export type Work={
  id:string;slot:Slot;status:BotState;title:string;note:string;view?:()=>void
}
export type MemberWork={label:string;work:Work[]}
export type Observation={space:string;rows:Work[];scope?:string;unavailable?:boolean;center?:boolean;members?:MemberWork[]}
export type Preview=ExecutionPreview & {action:LocalAction}
const rank:Record<BotState,number>={review:0,blocked:1,unknown:2,running:3,queued:4,paused:5,done:6,idle:7}
export function centerWork(row:CenterRow,note:string,view?:()=>void):Work{
  return {id:row.ref,slot:row.kind==="plan"?1:row.mode==="coding"?0:2,title:row.title,view,note,
    status:row.group==="ended"?"idle":row.group==="acceptance"?"review":
      row.group==="active"?(row.stage==="queued"?"queued":"running"):
      ["editing","pausing","paused"].includes(row.stage)?"paused":
      ["plan","approval","awaiting_takeover"].includes(row.stage)?"review":
      ["stale","invalidated","blocked","failed","run_failed"].includes(row.stage)?"blocked":"unknown"}
}
// Group only the row aliases the host approved together. Names are not identities.
export function memberWork(page:CenterPage,note:(row:CenterRow)=>string,view?:(row:CenterRow)=>void):MemberWork[]|undefined{
  if(page.coverage!=="full"||!page.memberGroups)return
  const byRef=new Map(page.rows.map(row=>[row.ref,row]))
  const members:MemberWork[]=[],seen=new Set<string>()
  const priority=(w:Work)=>w.status==="paused"?2:rank[w.status]
  for(const group of page.memberGroups){
    const work:Work[]=[]
    let label=""
    for(const ref of group){
      const row=byRef.get(ref)
      if(!row?.botLabel||!row.botRef||row.kind!=="task"||seen.has(ref)||label&&label!==row.botLabel)return
      seen.add(ref)
      label=row.botLabel
      work.push(centerWork(row,note(row),view?()=>view(row):undefined))
    }
    if(!work.length)return
    work.sort((a,b)=>priority(a)-priority(b))
    members.push({label,work})
  }
  if(seen.size!==page.rows.filter(r=>r.botRef||r.botLabel).length)return
  return members.sort((a,b)=>priority(a.work[0])-priority(b.work[0]))
}
export function groupWork(rows:Work[]){
  const slots:Work[][]=[[],[],[]]
  for(const row of rows)if(row.status!=="idle")slots[row.slot].push(row)
  for(const slot of slots)slot.sort((a,b)=>rank[a.status]-rank[b.status])
  return slots
}
type Stage=ConsoleRow["stage"]
function signal(stage:Stage,accepted:boolean):BotState{
  switch(stage){
    case "approval":case "acceptance":case "awaiting_takeover":case "reconcile":return "review"
    case "failed":case "blocked":case "invalidated":return "blocked"
    case "editing":case "pausing":case "paused":return "paused"
    case "ended":return accepted?"done":"idle"
    case "queued":return "queued"
    case "running":case "receipt":return "running"
  }
}
function stageOf(t:TaskRow):Stage{
  if(t.state==="needs_review")return "reconcile"
  if(t.withdrawn||t.outcome!=="pending"||t.state==="cancelled")return "ended"
  if(t.invalidated)return "invalidated"
  if(t.paused)return t.planTask?"paused":"editing"
  if(t.state==="waiting_approval")return "approval"
  if(t.state==="completed")return t.hash?"acceptance":"reconcile"
  if(t.awaitingReceipt)return "receipt"
  return t.state
}
const slotOf=(mode:TaskRow["mode"]):Slot=>mode==="coding"?0:2
const created=()=>new Intl.DateTimeFormat(uiLocale(),{month:"2-digit",day:"2-digit",hour:"2-digit",minute:"2-digit"})
function progress(stage:Stage,done:number,total:number|null,step?:string){
  const count=total?tr("bot.steps",{done,total}):done?tr("bot.completed",{done}):""
  return [uiStatus(stages[stage]),step,count].filter(Boolean).join(" · ")
}
export function consoleWork(row:ConsoleRow,view?:()=>void):Work{
  return {id:row.ref,slot:slotOf(row.mode),status:signal(row.stage,false),title:row.title,view,
    note:progress(row.stage,row.done,row.total,row.failure??row.latest?.name)}
}
export function taskWork(task:TaskRow,view?:Execution,failed=false):Work{
  const stage=view?.stage??stageOf(task)
  const accepted=(view?.outcome??task.outcome)==="accepted"&&!task.withdrawn&&!task.invalidated&&!view?.withdrawn&&!view?.invalidated
  const steps=view?.steps??[]
  const current=steps.find(s=>s.state==="running"||s.state==="dispatched")
  return {id:task.id,slot:slotOf(task.mode),status:failed?"unknown":signal(stage,accepted),
    title:tr("workspace.action."+task.action)+(task.created?" · "+created().format(task.created):""),
    note:failed?tr("bot.progressFailed"):stage==="ended"&&accepted?tr("bot.accepted"):
      progress(stage,steps.filter(s=>s.state==="completed").length,view?.dynamic?null:steps.length,current?.name)}
}
export function projectWork(data:ProjectState,space:string,preview?:Preview){
  const rows:Work[]=[]
  const plans=new Set<string>()
  for(const p of data.plans){
    if(p.space!==space||p.delivered)continue
    plans.add(p.id)
    if(p.interruption==="cancelled"||p.interruption==="declined")continue
    rows.push({id:p.id,slot:1,title:tr("bot.plan",{action:tr("workspace.action."+p.action)}),
      status:p.background?"unknown":p.blocked?"blocked":"review",
      note:tr(p.background?"bot.background":p.blocked?"bot.blockedPlan":"bot.saved")})
  }
  for(const task of data.tasks){
    if(task.space!==space||plans.has(task.id)||task.parent)continue
    if(task.outcome!=="pending"&&task.outcome!=="accepted"&&task.state!=="needs_review")continue
    rows.push(taskWork(task))
  }
  if(preview?.space===space&&!rows.some(row=>row.id===preview.id))rows.unshift({
    id:preview.id,slot:preview.action==="review"||preview.action==="patch"?0:2,title:tr("workspace.action."+preview.action),
    status:preview.submitted?"queued":"review",note:tr(preview.submitted?"bot.submitted":"bot.confirm"),
  })
  return rows
}

// Embedded model views have their own privacy boundary. Only a confirmed
// run or the selected receipt is eligible, never the input or response.
export function modelWork(record:{id:string;status:string;outcome:string},slot:Slot,title:string,note:string):Work{
  const status=record.status==="completed"?(record.outcome==="pending"?"review":record.outcome==="accepted"?"done":"idle"):
    record.status==="running"?"running":record.status==="failed"?"blocked":record.status==="stopped"?"idle":"unknown"
  return {id:record.id,slot,status,title,note}
}
