import React,{useEffect,useRef,useState} from "react"
import {CheckCircle2,ChevronDown,ChevronRight,Circle,CircleAlert,Clock3,ListChecks,ScrollText} from "lucide-react"
import type {Execution,ExecutionPreview} from "../../../shared/conversation"
import type {SessionTurn,TaskRow} from "../../../shared/projectTasks"
import {outcomes,stages,stateText} from "../../../shared/agentConsole"
import {text as tr,uiLocale,uiNumber,uiStatus} from "../../../shared/uiLocale"
import {DispatchButton} from "./dispatch"
import {useBotActivity} from "../bots/botRail"
import {taskWork} from "../bots/botStatus"
import "./execution.css"

type Item={name:string;state:string;note?:string}
type Props={steps:Item[];status:string;active?:boolean;dynamic?:boolean;detail?:boolean;finished?:boolean
  controls?:React.ReactNode;expanded:boolean;toggle?:()=>void;children?:React.ReactNode}
export function ExecutionPanel({steps,status,active,dynamic,detail,finished,expanded,toggle,children,controls}:Props){
  const [collapsed,fold]=useState<boolean>()
  const folded=collapsed??(detail&&finished)
  const done=steps.filter(s=>s.state==="completed").length
  const checklist=!!steps.length&&<button type="button" className="exec-title" aria-expanded={!folded}
      onClick={()=>fold(!folded)}>
      <ListChecks size={16}/>{tr("workspace.checklist")}
      <span>{dynamic?tr("workspace.done",{done}):uiNumber(done)+" / "+uiNumber(steps.length)}</span>
      {!detail&&<span className="grow"/>}{folded?<ChevronRight size={15}/>:<ChevronDown size={15}/>}
    </button>
  const strip=<div className="exec-strip">
    <span className="project-loop-current" role="status" data-live={!!active}>
      {detail&&finished?<CheckCircle2 size={16}/>:<i aria-hidden="true"/>}{status}
    </span>
    {detail&&checklist}
    {controls}
    {toggle&&<button type="button" onClick={toggle} aria-expanded={expanded}>
      <ScrollText size={14}/>{tr("workspace.log")}{expanded?<ChevronDown size={14}/>:<ChevronRight size={14}/>}
    </button>}
  </div>
  return <section className="turn-execution" aria-label={tr("workspace.progress")} data-finished={finished}>
    {detail?strip:checklist}
    {!folded&&!!steps.length&&<ol className="exec-list">
      {steps.map(({name,state,note},i)=>{
        const Icon=state==="completed"?CheckCircle2:state==="queued"?Circle:
          state==="failed"||state==="blocked"?CircleAlert:Clock3
        return <li key={i} data-state={state}>
          <Icon size={15}/><span className="ct-cut">{name}</span>
          <small>{note??(state==="completed"?tr("workspace.stepDone"):uiStatus(stateText(state)))}</small>
        </li>
      })}
    </ol>}
    {!detail&&strip}
    {expanded&&<div className="exec-log">{children}</div>}
  </section>
}

export function ProposedExecution({plan}:{plan:ExecutionPreview}){
  return <ExecutionPanel steps={plan.steps.map(name=>({name,state:"queued"}))}
    status={tr(plan.submitted?"log.sent":"bot.confirm")} expanded={false}/>
}

const approval:Record<string,string>={approved:"log.granted",consumed:"log.consumed",denied:"task.denied",
  invalidated:"log.invalid",expired:"log.expired",pending:"task.auth"}
const api=window.harness.projects
export function TaskExecution({task,session,turn,history=false,pinned=false,onStage}:{onStage?:(stage?:Execution["stage"])=>void;task:TaskRow;session:string;turn?:SessionTurn;history?:boolean;pinned?:boolean}){
  const [opened,open]=useState(!history)
  const [expanded,expand]=useState(false)
  const [view,update]=useState<Execution & {records:boolean}>()
  const [failed,fail]=useState(false)
  const [retry,refresh]=useState(0)
  const confirming=useRef(false)
  useEffect(()=>{onStage?.(view?.stage)},[view?.stage,onStage])
  const {id,space,revision}=task
  const locale=uiLocale()
  useBotActivity(React.useMemo(()=>history||!opened?undefined:{
    space,rows:[taskWork(task,view&&view.revision>=revision?view:undefined,failed)]
  },[history,opened,space,task,view,revision,failed,locale]))
  const position=turn?.position,version=turn?.version
  useEffect(()=>{
    if(!opened)return
    let current=true,request=0,offline=false,observation:string|undefined
    let poll:ReturnType<typeof setTimeout>,limit:ReturnType<typeof setTimeout>
    function reset(){
      ++request;clearTimeout(poll);clearTimeout(limit)
      if(observation)void api.console.release(observation).catch(()=>{})
      observation=undefined
    }
    function lost(){
      reset()
      update(undefined);fail(true)
    }
    async function read(){
      if(!current||offline)return
      reset()
      const reading=request
      limit=setTimeout(lost,8000)
      try{
        const result=await api.execution({space,id,session,turn:position&&version?[position,version]:null,records:expanded})
        if(reading!==request){
          if(result.observation)void api.console.release(result.observation).catch(()=>{})
          return
        }
        clearTimeout(limit)
        observation=result.observation
        if(result.revision<revision){lost();return}
        update({...result,records:expanded});fail(false)
        if(observation){
          const ready=await api.console.watch(observation)
          if(reading===request&&!ready)poll=setTimeout(read,100)
        }else if(["running","queued","receipt","pausing","paused"].includes(result.stage))poll=setTimeout(read,850)
      }catch{if(reading===request)lost()}
    }
    const updates=api.console.onUpdate(ref=>{
      // Keep local checklist state until the bound read succeeds or lost()
      // clears it. An invalidation can come from another task in this project.
      if(ref===observation)void read()
    })
    const off=api.console.onDisconnect(()=>{offline=true;lost()})
    const focus=()=>{if(!confirming.current)void read()}
    window.addEventListener("focus",focus)
    void read()
    return ()=>{current=false;reset();updates();off();window.removeEventListener("focus",focus)}
  },[id,space,session,position,version,revision,expanded,opened,retry])
  if(!opened)return <button className="ct-minor" onClick={()=>open(true)}><ListChecks size={15}/>{tr("workspace.showRun")}</button>
  if(failed)return <button className="ct-minor" onClick={()=>refresh(v=>v+1)}>{tr("workspace.refreshRun")}</button>
  if(!view||view.revision<revision)return <small className="exec-reading">{tr("workspace.checking")}</small>
  const active=view.stage==="running"
  const current=view.steps.find(s=>s.state==="running"||s.state==="dispatched")
  const status=view.withdrawn?tr("workspace.withdrawn"):view.invalidated?tr("task.invalidated"):
    uiStatus(view.stage==="ended"?outcomes[view.outcome]:stages[view.stage])
  const finished=task.state==="completed"&&!task.paused&&!view.invalidated&&!view.withdrawn
  const label=!turn&&finished?tr("workspace.finished"):[pinned&&turn?tr("workspace.round",{round:turn.position}):null,status,
    view.failure??(active?current?.name:undefined)].filter(Boolean).join(" · ")
  const steps=view.steps.map(s=>({...s,note:s.state==="running"&&!active?status:
    s.state==="queued"&&view.stage==="approval"?tr("task.auth"):undefined}))
  return <ExecutionPanel steps={view.dynamic?steps.filter(s=>!s.model):steps} detail={!turn} finished={finished}
    controls={view.dispatch&&<DispatchButton confirming={confirming} key={view.dispatch.action} action={view.dispatch} recheck={()=>refresh(n=>n+1)}/>}
    status={label} active={active} dynamic={view.dynamic}
    expanded={expanded} toggle={()=>{
      if(!expanded)update(previous=>previous&&{...previous,records:false})
      expand(v=>!v)
    }}>
    {!view.records?<p role="status">{tr("log.read")}</p>:<>
      {view.attempts.map(a=><p key={a.attempt}>
        <b>{tr("log.attempt",{n:a.attempt})}</b><span>{tr("log.message",{version:String(a.version),
          approval:tr(Object.hasOwn(approval,a.approval)?approval[a.approval]:"log.unverified")})}</span>
        <span>{a.state==="completed"&&a.result?tr("log.result"):uiStatus(stateText(a.state))}</span>
      </p>)}
      {steps.map((s,i)=><p key={"step"+i}>
        <b>{tr("log.step",{n:s.ordinal})}</b><span>{s.name}{s.dependency!=null?" · "+tr("log.dependency",{n:s.dependency}):""}</span>
        <span>{s.verifiedOutput?tr("log.summary"):s.note??uiStatus(stateText(s.state))}</span>
      </p>)}
      {!steps.length&&!view.attempts.length&&<p>{tr("log.empty")}</p>}
    </>}
  </ExecutionPanel>
}
