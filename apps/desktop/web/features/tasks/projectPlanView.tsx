import React, {useEffect, useRef, useState} from "react"
import {ArrowLeft, ArrowRight, ArrowUpDown, FileText, Paperclip, ShieldCheck, Sparkles, Square, X} from "lucide-react"
import {GoalBubble} from "../chat/conversation"
import {ExecutionPanel} from "./execution"
import {useBotActivity} from "../bots/botRail"
import type {Observation} from "../bots/botStatus"
import {parseProjectPlan} from "../../../shared/projectPlan"
import {text as tr} from "../../../shared/uiLocale"
import {localLabels, projectTools, type LoopProgress, type PlanRow, type ProjectSource, type TaskDetail, type ToolFact} from "../../../shared/projectTasks"

const scope = {
  checklist:"按建议的顺序生成 Markdown 清单。清单中的事项仍需你逐项处理。",
  report:"逐份生成资料覆盖报告，摘录每份正文的前 320 个字符。",
  review:"静态查找合并冲突、TODO、FIXME 和行尾格式问题。不会运行代码。",
  patch:"将原版与候选版对比，生成统一差异补丁。不会修改原件。",
}

export function PlanEvidence({plan}:{plan:PlanRow}){
  const parsed=parseProjectPlan(plan.answer)
  return <details>
    <summary>ChatGPT 计划 · {plan.title}</summary>
    <p>{localLabels[plan.action]} · 已采纳</p>
    {parsed?.items&&<ol>{parsed.items.map(item=><li key={item}>{item}</li>)}</ol>}
    <pre>{plan.answer}</pre><code>{plan.hash}</code>
  </details>
}

function statistics(f:ToolFact,checklist:boolean){
  const {count,extra}=f
  switch(f.action){
    case "inspect":return checklist?count+" 项待办":count+" 份材料，重复 "+extra+" 份"
    case "measure":return (f.index?"第 "+f.index+" 份 · ":"")+count+(checklist?" 项":" 行")+"，"+extra+" 字符"
    case "dedupe":return "保留 "+count+" 份正文，合并 "+extra+" 份"
    case "prepare":return count+" 行，"+extra+" 字符"
    case "verify":return "已覆盖 "+count+" / "+extra
  }
}

function Running({plan,replace,settled,observe,center}:{center?:boolean;plan:PlanRow;replace:(text:string)=>Promise<void>;settled?:()=>Promise<void>;observe?:()=>void}){
  const api=window.harness.projects
  const [state,set]=useState<LoopProgress>({stage:"authorizing",facts:[]})
  const [records,expand]=useState(false)
  const [error,fail]=useState(false)
  const {id,space}=plan
  const [editing,setEditing]=useState(false)
  const [holding,setHolding]=useState(false)
  const paused=state.stage==="paused"||state.stage==="pausing"
  const canHold=!error&&!holding&&(!state.controlled||!!state.dispatch)&&(state.stage==="planning"||state.stage==="executing"||paused)
  async function hold(paused:boolean){
    setHolding(true)
    try{
      if(state.controlled){
        if(!state.dispatch||state.dispatch.action!==(paused?"hold":"release"))
          throw Error("暂停状态未更改。")
        const confirmed=await api.dispatch(state.dispatch.token)
        const next=await api.loopStatus({space,id})
        if(next)set(next)
        return confirmed
      }else if(!await api.holdLoop({id,space},paused))throw Error("暂时无法切换暂停状态，请核对当前进度。")
      return true
    }finally{setHolding(false)}
  }
  const finished=useRef(settled)
  finished.current=settled
  useEffect(()=>{
    let live=true, timer:ReturnType<typeof setTimeout>
    async function update(){
      try{
        const next=await api.loopStatus({id,space})
        if(live&&next){set(next);fail(false)}
        if(live&&!next&&finished.current){await finished.current();return}
      }catch{if(live)fail(true)}
      if(live)timer=setTimeout(update,250)
    }
    void update()
    return ()=>{live=false;clearTimeout(timer)}
  },[api,id,space])
  const message={
    authorizing:"等待本次授权", planning:"ChatGPT 正在选择下一步",
    executing:state.tool?projectTools[state.tool]:"执行本机工具",
    pausing:"暂停中，等待本次请求回执",paused:editing?"已暂停，等待修改":"已暂停",saving:"正在保存待验收成果",stopping:"正在停止执行",
  }[state.stage]
  useBotActivity(React.useMemo<Observation>(()=>({space,rows:[{
    id,slot:1,title:localLabels[plan.action]+"计划",
    status:error?"unknown":paused?"paused":state.stage==="authorizing"?"review":"running",
    note:error?"进度待核对":message+" · 已完成 "+state.facts.length+" 步",
  }]}),[space,id,plan.action,error,paused,state.stage,message,state.facts.length]))
  return <section className="ct-start"><article className="project-plan">
    <p className="row project-plan-origin"><Sparkles size={16}/>ChatGPT · 多步自主执行</p>
    <GoalBubble text={plan.goal} busy={!!plan.background||!canHold||paused||!!state.dispatch?.review}
      pause={async paused=>{
        // Cancelling an edit may restore the legacy edit lease. It cannot
        // release a persistent dispatch hold on unmount or navigation.
        if((paused||!state.controlled)&&!await hold(paused))return false
        setEditing(paused)
      }} apply={replace}/>
    {editing&&<p className="ct-note">提交修改会停止旧计划。新目标需要在 ChatGPT 任务页重新规划和授权，已发送的请求仍可能消耗额度。{state.controlled&&"取消编辑后仍保持暂停，可手动继续。"}</p>}
    {error?<p role="alert">进度待核对，请查看任务记录。</p>:<ExecutionPanel dynamic
      steps={[...state.facts.map(f=>({name:projectTools[f.action],state:"completed"})),
        ...state.stage==="executing"&&state.tool?[{name:projectTools[state.tool],state:"running"}]:[]]}
      status={message+(state.stage==="planning"?" · 第 "+(state.facts.length+1)+" / 6 轮":"")}
      active={state.stage==="planning"||state.stage==="executing"} expanded={records} toggle={()=>expand(v=>!v)}>
      {state.facts.map((f,i)=><p key={i}>{i+1} · {projectTools[f.action]} · {statistics(f,plan.action==="checklist")}</p>)}
      {!state.facts.length&&<p>暂无工具回执。</p>}
    </ExecutionPanel>}
    <div className="row project-plan-footer">
      <span>限时 10 分钟 · 停止后不会重跑，已发出的请求可能消耗额度</span><span className="grow"/>
      {observe&&!editing&&<button className="ct-minor" onClick={observe}>{center?tr("center.title"):"查看 Agent 控制台"}</button>}
      {!editing&&(!state.controlled||state.dispatch)&&<button className="outline" disabled={!canHold}
        onClick={()=>void hold(!paused).catch(()=>fail(true))}>
        {holding?"核对中…":state.dispatch?.review?tr("console.recheck"):paused?"继续执行":"暂停执行"}</button>}
      <button className="outline" disabled={editing||state.stage==="saving"||state.stage==="stopping"}
        onClick={()=>void api.stopLoop({id,space}).then(ok=>{if(!ok)fail(true)}).catch(()=>fail(true))}><Square size={14}/>停止执行</button>
    </div>
  </article></section>
}

export function ProjectPlanView({plan,project,back,run,refresh,delivered,busy,revise,observe,center,onObservation}:{
  center?:boolean;onObservation?:(active:boolean)=>void
  observe?:(close:()=>void)=>React.ReactNode
  plan:PlanRow;project:string;back:()=>void;run:(fn:()=>Promise<void>)=>Promise<void>;busy:boolean
  revise:(text:string)=>void;refresh:()=>Promise<void>;delivered:(task:TaskDetail)=>void
}){
  const api=window.harness.projects
  const ref={id:plan.id,space:plan.space}
  const parsed=parseProjectPlan(plan.answer)
  const [sources,setSources]=useState<ProjectSource[]>([])
  const [cancelled,setCancelled]=useState(false)
  const [multi,setMulti]=useState(false)
  const [running,setRunning]=useState(false)
  const [observing,showConsole]=useState(false)
  const watching=!!(observing&&observe&&(running||plan.background))
  React.useLayoutEffect(()=>{
    if(!watching)return
    onObservation?.(true)
    return ()=>onObservation?.(false)
  },[watching,onObservation])
  const replacement=useRef<string|undefined>(undefined)
  const replace=async(text:string)=>{
    replacement.current=text
    if(!await api.stopLoop(ref).catch(()=>false)){
      replacement.current=undefined
      throw Error("无法确认旧计划停止，未发送新目标。")
    }
  }
  const switchMode=(next:boolean)=>{
    if(multi===next)return
    setMulti(next);setSources([]);setCancelled(false)
  }
  const patch=plan.action==="patch"
  const max=plan.action==="checklist"?0:patch?2:8
  const ready=!plan.blocked&&parsed&&parsed.action===plan.action&&(!max||(patch?sources.length===2:!!sources.length))
  const select=()=>run(async()=>{
    const added=await (multi?api.selectLoop(ref):api.selectPlan(ref))
    if(!added.length)return
    if(added.length+sources.length>max)throw Error("本次最多选择 "+max+" 份文件。")
    setCancelled(false)
    setSources([...sources,...added])
  })
  const submit=()=>run(async()=>{
    replacement.current=undefined
    setCancelled(false)
    try{
      setRunning(multi)
      const task=await (multi?api.runLoop(ref,sources):api.runPlan(ref,sources))
      if(!task){
        if(replacement.current){
          const old=(await api.list()).plans.find(p=>p.id===ref.id&&p.space===ref.space)
          if(!old?.blocked||old.delivered||old.interruption!=="cancelled")throw Error("原计划状态待核对，未重新发起请求。")
          revise(replacement.current)
        }else setCancelled(true)
        return
      }
      delivered(task)
    }finally{
      try{await refresh()}finally{setRunning(false);showConsole(false)}
    }
  })
  if((running||plan.background)&&observing&&observe)return observe(()=>showConsole(false))
  const inspect=observe?()=>showConsole(true):undefined
  if(running)return <Running center={center} plan={plan} replace={replace} observe={inspect}/>
  if(plan.background)return <Running center={center} plan={plan} replace={replace} observe={inspect} settled={async()=>{
    const saved=(await api.list()).plans.find(p=>p.id===ref.id&&p.space===ref.space&&p.session===plan.session)
    if(saved?.background)throw Error("正在核对后台任务")
    if(saved?.delivered)delivered(await api.detail(ref))
    await refresh()
  }}/>
  return <section className="ct-start">
    <article className="project-plan" inert={busy}>
      <div className="row spread">
        <button className="ct-minor" onClick={back}><ArrowLeft size={16}/>{center?tr("center.return"):"返回任务中心"}</button>
        <span className="project-path">{project} · 计划已保存</span>
      </div>
      <p className="row project-plan-origin"><Sparkles size={16}/>ChatGPT 规划</p>
      <h1>{plan.title}</h1>
      <GoalBubble text={plan.goal} apply={revise}/>
      {!plan.blocked&&<>
        <div className="row project-actions project-mode" role="group" aria-label="执行方式">
          <button aria-pressed={!multi} onClick={()=>switchMode(false)}>本机单步执行</button>
          <button aria-pressed={multi} onClick={()=>switchMode(true)}><Sparkles size={15}/>多步自主执行</button>
        </div>
        {multi&&<p className="project-loop-note">ChatGPT 根据每步结果决定下一步，可在核验前补充统计或合并重复资料。
          最多追加 6 次套餐请求，限时 10 分钟。{max>0&&"切换模式后需重新选择文件。"}退出时可选择后台继续，再打开应用到任务中心查看。停止后不能重跑此计划。</p>}
      </>}
      <div className="project-plan-body">
        <h2>{localLabels[plan.action]}</h2>
        <p>{scope[plan.action]}</p>
        {parsed?.items&&<ol>{parsed.items.map(item=><li key={item}>{item}</li>)}</ol>}
        {max>0&&!plan.blocked&&<>
          <div className="row project-plan-tools">
            <button className="outline" disabled={sources.length===max} onClick={select}>
              <Paperclip size={15}/>选择文件
            </button>
            <span>{patch?"先选原版，再选候选版":"1 至 8 份"} · UTF-8 文本 · 每份不超过 128 KiB</span>
          </div>
          {sources.map((s,i)=><div className="row project-plan-source" key={s.snapshot}>
            <FileText size={16}/>
            <span className="ct-cut">{patch?(i?"候选版 · ":"原版 · "):""}{s.name}</span>
            <span className="grow"/>
            <button title={"移除 "+s.name} onClick={()=>setSources(sources.filter(v=>v!==s))}><X size={15}/></button>
          </div>)}
          {patch&&sources.length===2&&<button className="ct-minor" onClick={()=>setSources([...sources].reverse())}>
            <ArrowUpDown size={14}/>交换顺序</button>}
        </>}
      </div>
      <div className="row project-plan-footer">
        <span className="row"><ShieldCheck size={16}/>{multi||plan.interruption?"文件及成果正文留在本机。多步请求含原目标、类型、固定说明、可选操作和步骤统计。":"本机执行，文件和成果不会发给 ChatGPT"}</span>
        <span className="grow"/>
        {!plan.blocked&&<button className="primary" disabled={!ready} onClick={submit}>{multi?"授权并开始":"预览并执行"}<ArrowRight size={16}/></button>}
      </div>
      {plan.blocked?<p role="alert">{plan.interruption==="cancelled"?"已停止执行。":plan.interruption==="declined"?
        "ChatGPT 选择停止，未提交成果。":plan.interruption==="failed"?"执行失败。":"执行中断。"}
        {plan.lastTool&&"最后完成的步骤为「"+projectTools[plan.lastTool]+"」。"}为避免重复执行，此计划已停用。需要重试时请重新发起规划。</p>:
        cancelled&&<p role="status">已取消执行。计划仍在任务中心，可稍后继续。</p>}
    </article>
  </section>
}
