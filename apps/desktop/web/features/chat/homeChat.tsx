import React,{useEffect,useRef,useState} from "react"
import {Check,Square} from "lucide-react"
import {chatError,chatKind,kindLabel,teamGoal,emptyTeam,type ChatDelivery,type ChatReply,type ChatResult,type CommittedTurn,type HistoryOptions} from "../../../shared/homeChat"
import {text as tr,uiNumber} from "../../../shared/uiLocale"
import {ContextLine} from "./messageContext"
import {CriteriaFields,LocalChecks,emptyCriteria,invalidLength,type Criteria} from "../../components/localChecks"
import type {PlanModels} from "../../../shared/desktop"
import {projectGoal,projectInput} from "../../../shared/projectPlan"
import {useBotActivity} from "../bots/botRail"
import {modelWork} from "../bots/botStatus"
import "./homeChat.css"

const api=window.harness
const delay=(ms:number)=>new Promise<void>(done=>setTimeout(done,ms))
type Pending={body:string;partial?:string;step?:number;stopping?:boolean}
type Receipt={key:string;ticket:string;reply:ChatReply;saved?:boolean;criteria?:Criteria}
type Prepared={key:string;delivery?:ChatDelivery;error?:string}

export function useHomeChat(space:string,session:string,plan:PlanModels|undefined,enabled:boolean,body:string,generation=0){
  const [prepared,prepare]=useState<Prepared>()
  const [nonce,reload]=useState(0)
  const [choices,choose]=useState<HistoryOptions>({})
  const openPicker=useRef<()=>void>(null)
  const [historyKey,allow]=useState("")
  const [receipt,record]=useState<Receipt>()
  const [pending,show]=useState<Pending>()
  const [criteria,setCriteria]=useState(emptyCriteria)
  const [extra,setExtra]=useState(emptyTeam)
  const [expanded,expand]=useState(false)
  const kind=chatKind(body)
  const fields=kind==="team"&&Object.values(extra).some(Boolean)?extra:undefined
  const invalid=inputError(body)||(fields&&!expanded?tr("home.expand"):
    fields&&!teamGoal(body,fields)?tr("home.invalidTeam"):
    kind!=="team"&&invalidLength(criteria)?tr("home.invalidLength"):undefined)
  const clear=()=>{setCriteria(emptyCriteria);setExtra(emptyTeam);expand(false)}
  useEffect(clear,[space,session,kind])
  const cancel=useRef(false)
  const model=plan?.selected?.slug,config=plan?.config_revision
  const identity=JSON.stringify([space,session,model,config])
  useEffect(()=>{choose({})},[space,session,model,config])
  // On return to the same session, wait for its fresh history handshake.
  // Editing the current draft can keep the existing receipt link in place.
  useEffect(()=>{allow("")},[identity,enabled])
  const key=enabled&&model&&config&&!pending?JSON.stringify([space,session,model,config,nonce,generation,body,choices]):undefined
  useEffect(()=>{
    prepare(undefined)
    if(!key||!model||!config)return
    let active=true
    let expires:ReturnType<typeof setTimeout>|undefined
    // A just-created local session can still be flushing its initial draft.
    async function open(){
      if(body)await delay(130)
      for(let attempt=0;active;attempt++){
        const response:ChatResult=await api.homeChat({action:"prepare",space,session,model:model!,config:config!,body,options:choices})
          .catch(()=>({error:"ERR_SERVICE_CLOSED"}))
        if(!active)return
        if(attempt<5&&["ERR_PLAN_BUSY","ERR_SCOPE_INVALID","ERR_APPROVAL_STALE"].includes(response.error??"")){
          await delay(140)
          continue
        }
        prepare({key:key!,...response})
        if(response.delivery?.history)allow(identity)
        if(response.delivery?.history)expires=setTimeout(()=>reload(n=>n+1),110_000)
        return
      }
    }
    void open()
    return ()=>{active=false;clearTimeout(expires)}
  },[key])
  useEffect(()=>api.projects.console.onDisconnect(()=>{prepare(undefined);allow("");reload(n=>n+1)}),[])
  useEffect(()=>{record(undefined)},[space,session])
  const refresh=()=>reload(n=>n+1)
  const ready=prepared?.key===key?prepared:undefined
  useEffect(()=>{
    if(!ready?.delivery?.history)return
    // A foreground return may follow a change in another client. A native
    // permission window performs its own status re-read on completion.
    const focus=()=>{if(!document.querySelector(".ctx-reader,.history-reader"))refresh()}
    window.addEventListener("focus",focus)
    return ()=>window.removeEventListener("focus",focus)
  },[ready?.delivery?.ticket])
  async function execute(ticket:string,body:string,submit:()=>Promise<ChatResult>,save:(response:string,committed?:CommittedTurn)=>Promise<string>){
    cancel.current=false
    show({body})
    try{
      let state=await submit()
      if(state.error)throw Error(chatError(state.error))
      record(undefined)
      let stopped=false
      while(state.running){
        show({body,partial:state.partial,step:state.step,stopping:cancel.current})
        await delay(320)
        const stop:boolean=cancel.current&&!stopped
        const result=await api.homeChat({action:stop?"stop":"poll",ticket})
        if(result.error==="ERR_PLAN_BUSY")continue
        state=result
        if(state.error)throw Error(chatError(state.error))
        stopped||=stop
      }
      if(!state.result)throw Error(chatError("ERR_SERVICE_CLOSED"))
      if(state.unbound)throw Error(state.result.status==="completed"?tr("ctx.unbound"):state.result.body)
      const reply=state.result
      const key=await save(reply.body,state.committed)
      choose({})
      record({key,ticket,reply,criteria:kind==="team"?undefined:criteria})
      clear()
    }finally{
      show(undefined)
      refresh()
    }
  }
  async function decide(action:"save"|"review",accept:boolean){
    if(!receipt)return
    const ticket=receipt.ticket
    const result=await api.homeChat(action==="review"?{action,ticket,accept}:{action,ticket})
    if(result.error)throw Error(chatError(result.error))
    if(result.result)record({...receipt,reply:result.result})
    if(result.asset!==undefined||result.projectPlan)record({...receipt,saved:true})
    return result
  }
  function stop(){cancel.current=true;show(old=>old&&{...old,stopping:true})}
  // Preparing the next message and reviewing this reply share one host channel.
  // A failed preparation is settled too. Keep the previous receipt actionable.
  const history=ready?.delivery?.history
  const context={space,session,blank:!generation,choices,choose,delivery:ready?.delivery,refresh,openPicker,available:enabled&&historyKey===identity}
  return {ready,preparing:!!key&&!ready,refresh,execute,receipt,pending,decide,stop,fields,context,
    invalid:invalid||history?.error||history?.pending,
    options:{kind,extra,setExtra,criteria,setCriteria,invalid,expanded,expand,context}}
}

function inputError(body:string){
  const kind=chatKind(body)
  if(kind==="plan"&&body&&!projectGoal(projectInput(body)))return tr("home.planLimit",{limit:500})
  const limit=kind==="team"?4000:16384
  if(new TextEncoder().encode(body).length>limit)
    return tr(kind==="team"?"home.teamLimit":"home.inputLimit",{limit})
}

export function ChatHint({body,ready,problem,rules,retry,options}:{body:string;ready?:Prepared;problem?:string;rules:()=>void;retry:()=>void;options:ReturnType<typeof useHomeChat>["options"]}){
  const {kind,extra,setExtra,criteria,setCriteria,invalid,expanded,expand}=options
  const hasExtra=kind==="team"&&Object.values(extra).some(Boolean)
  const error=problem||(ready?.error&&chatError(ready.error))
  const delivery=ready?.delivery
  if(!body&&!error)return null
  return <div className="home-chat-hint">
    <ContextLine context={options.context} issue={ready?.error}/>
    {error?<span role="alert">{error} {ready?.error==="ERR_PROJECT_RULE"?
      <button onClick={rules}>{tr("home.rules")}</button>:ready?.error&&<button onClick={retry}>{tr("console.recheck")}</button>}</span>:
      !delivery?<span>{tr("home.checking")}</span>:
      <details open={expanded} onToggle={e=>expand(e.currentTarget.open)}>
        <summary>{[tr("home.auto",{kind:kindLabel(kind)}),!delivery.granted&&tr("home.authorize"),
          kind==="team"&&tr("home.team"),hasExtra&&tr("home.extra")].filter(Boolean).join(" ")}</summary>
        <div>{delivery.name} · {delivery.session} · {tr("home.usage")} {tr(delivery.history?.items.length?"home.localFiles":"home.local")}</div>
        {kind==="text"?<div>{tr("home.instructions")}{"\n"}{delivery.instructions}</div>:kind==="plan"?
          <details><summary>{tr("home.plan")}</summary><div>{projectInput(body)}</div></details>:
          <>
            <div>{tr("home.roles")}</div>
            <fieldset className="home-team-fields">
              <legend>{tr("home.optional")}</legend>
              {hasExtra&&<button onClick={()=>setExtra(emptyTeam)}>{tr("home.clear")}</button>}
              <label>{tr("checks.required")}<input maxLength={400} value={extra.required} onChange={e=>setExtra({...extra,required:e.target.value})}/></label>
              <label>{tr("surface.sourceCode")}<textarea rows={2} maxLength={4000} spellCheck={false} value={extra.source}
                onChange={e=>setExtra({...extra,source:e.target.value})} placeholder={tr("home.source")}/></label>
              <label>{tr("surface.cases")}<textarea rows={2} maxLength={8192} spellCheck={false} value={extra.examples}
                onChange={e=>setExtra({...extra,examples:e.target.value})} placeholder={tr("home.cases")}/></label>
            </fieldset>
          </>}
        {kind!=="team"&&<CriteriaFields criteria={criteria} setCriteria={setCriteria}/>}
      </details>}
    {!error&&invalid&&<span role="alert">{invalid}</span>}
  </div>
}

export function ChatProgress({active,space,stop}:{active:Pending;space:string;stop:()=>void}){
  const kind=chatKind(active.body)
  const note=active.stopping?tr("home.stopping"):kind==="plan"?tr("home.planning"):kind==="team"?
    active.step?tr("home.step",{step:active.step}):tr("home.reviewing"):tr("home.generating")
  const label=kindLabel(kind)
  const observation=React.useMemo(()=>({space,rows:[modelWork({id:"home-chat",status:"running",outcome:"pending"},
    kind==="team"?0:kind==="plan"?1:2,"ChatGPT · "+label,note)]}),[space,kind,label,note])
  useBotActivity(observation)
  return <div className="home-chat-progress">
    {active.partial&&<p className="chat-reply-note">{active.partial}</p>}
    <div className="row"><small role="status">{note}</small>
      <button disabled={active.stopping} onClick={stop}><Square size={12}/>{tr("chat.stop")}</button></div>
  </div>
}

export function ChatReceipt({entry,act,busy}:{entry:Receipt;act:(action:"review"|"save",accept?:boolean)=>void;busy:boolean}){
  const {reply,saved}=entry
  return <div className="home-chat-receipt">
    <small>{kindLabel(reply.kind)} · {reply.model} · {reply.total===undefined?tr("home.usageUnknown"):uiNumber(reply.total)+" Token"}</small>
    {entry.criteria&&reply.status==="completed"&&<LocalChecks criteria={entry.criteria} answer={reply.body}/>}
    {reply.steps&&<details><summary>{tr("home.steps",{count:reply.steps.length})}</summary>
      {reply.steps.map(s=><div key={s.step}>{uiNumber(s.step)} · {tr(s.step===1?"surface.plan":s.step%2?"home.review":"surface.execute")} · {s.model} · {tr(s.status==="completed"?"task.finished":"task.failed")}</div>)}</details>}
    {reply.canSave&&(reply.outcome==="pending"?<>
      <button disabled={busy} onClick={()=>act("review",false)}>{tr("surface.reject")}</button>
      <button disabled={busy} className="outline" onClick={()=>act("review",true)}><Check size={14}/>{tr("surface.accept")}</button>
    </>:reply.outcome==="accepted"?saved?<small>{tr("home.saved")}</small>:
      <button disabled={busy} className="outline" onClick={()=>act("save")}>{tr(reply.kind==="plan"?"home.savePlan":"surface.saveLibrary")}</button>:<small>{tr("task.notSaved")}</small>)}
  </div>
}
