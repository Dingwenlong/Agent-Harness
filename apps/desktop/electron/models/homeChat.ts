import {randomUUID} from "node:crypto"
import {isDeepStrictEqual} from "node:util"
import {chatError,chatKind,teamGoal,type ChatReply,type TeamFields} from "../../shared/homeChat"
import {isReflection} from "../../shared/reflection"
import {parseProjectPlan,projectGoal,projectInput} from "../../shared/projectPlan"
import {localLabels} from "../../shared/projectTasks"
import {offerPlain} from "../approval/plainText"

const stale="ERR_POLICY_CHANGED"
export function homeOffer(d:any,state:any){
  if(state?.auth!=="authorized"||state.run||state.next)throw stale
  const offer=offerPlain(d,state)
  function bind(ticket:string,body:string,fields?:TeamFields){
    if(ticket!==offer.preview.ticket||typeof body!=="string"||!body||body!==body.trim()||
      isReflection(body)||/^Centaurus (Work|Project) Plan /.test(body)||Buffer.byteLength(body)>16384)
      throw "ERR_INVALID_REQUEST"
    const kind=chatKind(body)
    const id=randomUUID().replaceAll("-","")
    const config={id,expected_config_revision:d.config}
    const text=kind==="plan"?projectInput(body):body
    if(kind==="plan"&&!projectGoal(text))throw "ERR_INVALID_REQUEST"
    const goal=kind==="team"?teamGoal(body,fields):undefined
    if(kind==="team"?!goal:fields!==undefined)throw "ERR_INVALID_REQUEST"
    const fixed=d.fixed??d.instructions
    const decide=offer.begin({...config,ticket,text},kind==="text"?d.instructions:fixed)
    const team=d.team
    let stage=kind==="team"?"catalog":d.granted?"send":"project_access"
    let step=1
    const expires=performance.now()+15_000
    // A single foreground gesture covers only this root's service-generated
    // workflow. The original brief, roles and alternating steps stay fixed.
    function confirm(name:string,details:any):boolean{
      if(kind!=="team")return decide(name,details)
      if(!team||name!==stage||step===1&&performance.now()>=expires)return false
      if(name==="catalog"){
        stage=d.granted?"send":"project_access"
        return isDeepStrictEqual(details,{account:d.account,selection:d.model})
      }
      if(name==="project_access"){
        stage="send"
        return isDeepStrictEqual(details,{name:d.name,session:d.session})
      }
      if(step>1&&(details?.id!==id||details.step!==step))return false
      const review=step===1?details:details.review
      const expected=step===1?team.brief:step%2===0?team.propose:team.review
      const model=step%2===0?team.executor:team.planner
      if(typeof expected!=="string"||!model||typeof review?.text!=="string"||
         !review.text.startsWith(expected+"\n")||!isDeepStrictEqual(review,{
           text:review.text,instructions:fixed,account:d.account,model,seconds:d.seconds,maxBytes:d.maxBytes
         }))return false
      try{
        const data=JSON.parse(review.text.slice(expected.length+1))
        if(!isDeepStrictEqual(step===1?data:data.goal,goal))return false
        if(step>1&&(Object.keys(data).sort().join(",")!=="candidate,criteria,feedback,goal,verification"||
           !Array.isArray(data.criteria)||step%2===1&&data.feedback!==null))return false
      }catch{return false}
      stage="team_send"
      step++
      return true
    }
    return {kind,id,text,confirm,method:kind==="team"?"text.team_start":"text.send",
      params:kind==="team"?{...config,goal}:{...config,text}}
  }
  return {...offer,bind}
}
export type HomeRequest=ReturnType<ReturnType<typeof homeOffer>["bind"]>

// Return one matching answer. No raw account, transport headers, private
// ledger IDs, hidden model instructions or other history leave the host.
export function homeReply(sent:HomeRequest,items:any[],teamError?:string):ChatReply{
  const rows=items.filter(item=>item.id===sent.id)
  const item=rows[0]
  if(rows.length!==1||item.text!==sent.text||!!item.team!==(sent.kind==="team")||
    typeof item.model!=="string"||item.status==="running")throw stale
  const status=item.status==="completed"?"completed":item.status==="stopped"?"stopped":"failed"
  const answer=typeof item.answer==="string"?item.answer:""
  if(status==="completed"&&(!answer||Buffer.byteLength(answer)>65536))throw stale
  const plan=sent.kind==="plan"?parseProjectPlan(answer):undefined
  // This body may be persisted. Keep the existing transcript independent of the UI locale.
  const body=status==="stopped"?"已停止生成。":status==="failed"?chatError(teamError??item.error,"zh-CN"):
    sent.kind!=="plan"?answer:plan?[plan.title,...(plan.items?.map((s,i)=>(i+1)+". "+s)??[localLabels[plan.action]+" · 保存后选择本机资料。"])].join("\n"):
      "未生成可执行的项目计划。请明确需要整理的清单、资料检查或版本对比。"
  return {kind:sent.kind,body,status,model:item.model,total:Number.isSafeInteger(item.total)?item.total:undefined,
    canSave:status==="completed"&&(sent.kind!=="plan"||!!plan),
    outcome:item.outcome==="accepted"?"accepted":item.outcome==="pending"?"pending":"rejected",
    steps:item.team?.steps?.map(({step,model,status}:any)=>({step,model,status}))}
}
