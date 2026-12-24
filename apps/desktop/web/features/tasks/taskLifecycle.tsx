import React,{useRef,useState} from "react"
import {ArrowRight,ChevronDown,MessageSquare,RefreshCw,Square} from "lucide-react"
import {taskStatus,type SessionPage,type TaskAction,type TaskDetail,type TaskRow} from "../../../shared/projectTasks"
import {GoalBubble,inferGoal} from "../chat/conversation"

const api=window.harness.projects
type Changed=(t:TaskDetail)=>Promise<void>
const ref=(t:TaskRow)=>({space:t.space,id:t.id,revision:t.revision})

// Use the revision acknowledged by pause, not the one that was rendered before it.
export function TaskGoal({task,changed,fallback,disabled=false,heading=false}:{
  heading?:boolean
  task:TaskRow;changed:Changed;fallback:(text:string,separate?:boolean)=>Promise<void>;disabled?:boolean
}){
  const lease=useRef<TaskDetail|undefined>(undefined)
  const open=!!task.managed&&task.outcome==="pending"
  const pause=async(paused:boolean)=>{
    if(paused){
      const held=await api.control({...ref(task),action:"pause"})
      if(!held?.paused)throw Error("暂停未获确认，请刷新进度。")
      lease.current=held
    }else if(lease.current){
      const previous=lease.current
      lease.current=undefined
      const result=await api.control({...ref(previous),action:"resume"})
      if(result)await changed(result)
    }
  }
  const separate=async(text:string)=>{
    await pause(false)
    await fallback(text,true)
  }
  const apply=async(text:string)=>{
    const held=lease.current
    if(!held)throw Error("未能核对暂停记录。")
    const intent=inferGoal(text,held.sources.map(s=>s.name))
    const sameExecutor=(intent==="write"&&held.routing?.executor==="write")||
      (intent==="code"&&held.routing?.executor==="repair")
    if(!sameExecutor&&intent!==held.action&&!(intent==="brief"&&held.action==="report")&&intent!=="clarify")
      throw Error("工作类型已改变，请使用「另建关联任务」。")
    if(text.trim()===held.goal)throw Error("请修改目标，或取消编辑以保留本次结果。")
    const updated=await api.control({...ref(held),action:"amend",goal:text.trim()})
    if(!updated)throw Error("已取消执行。可继续编辑，或取消编辑以解除暂停。")
    lease.current=undefined
    await changed(updated)
  }
  const editable=!disabled&&(!task.paused||!!lease.current)&&task.state!=="needs_review"&&
    (!open||(task.attempt??0)<4)
  return <GoalBubble heading={heading} text={task.goal} separate={open&&editable&&task.state==="completed"?separate:undefined} pause={editable&&open?pause:undefined} apply={editable?(open?apply:fallback):undefined}/>
}

const stepName:Record<string,string>={checklist:"生成清单",report:"整理资料",review:"源码检查",patch:"对比版本",model:"模型请求",
  inspect:"核对输入",measure:"统计规模",dedupe:"合并重复内容",prepare:"生成成果",verify:"验证结果",finish:"交付",stop:"停止",run_code:"脚本"}
const stage:Record<string,string>={planned:"排队中",pending_approval:"待执行",dispatched:"已派发",suspended:"暂停",
  completed:"完成",partial:"部分完成",denied:"拒绝",expired:"过期",interrupted:"中断",needs_review:"待核对",failed:"失败",cancelled:"已取消"}

export function Attempts({task,open}:{task:TaskDetail;open:(row:TaskRow)=>void}){
  const {runs,steps,children}=task
  return <>
    {!!runs?.length&&<>
      <h3>执行记录</h3><p>已执行 {task.spent} 次，最多 {task.limit} 次</p>
      {runs.map(r=><details key={r.attempt}>
        <summary>第 {r.attempt} 次 · {stage[r.state]??r.state} · 消息版本 {r.version}</summary>
        <p>{r.goal}</p><p>{r.criterion}</p>{r.evidence&&<p>{r.evidence}</p>}{r.hash&&<code>{r.hash}</code>}
      </details>)}
    </>}
    {!!steps?.length&&<details><summary>执行步骤 · {steps.length}</summary>
      {steps.map((s,i)=><p key={i}>{s.step}{s.ordinal!=null?"."+s.ordinal:""} · {stepName[s.name]??"受控工具"} · {stage[s.state]??s.state}</p>)}
    </details>}
    {!!children?.length&&<details><summary>子任务 · {children.length}</summary>
      {children.map(t=><button key={t.id} className="ct-minor" onClick={()=>open(t)}>{t.goal} · {taskStatus(t)}<ArrowRight size={13}/></button>)}
    </details>}
  </>
}

export function TaskActions({task,changed,resume,run,stage}:{
  stage?:import("../../../shared/conversation").Execution["stage"]
  task:TaskDetail;changed:Changed;resume:()=>void;run:(f:()=>Promise<void>)=>Promise<void>
}){
  const [list,setList]=useState<SessionPage>()
  const act=(action:TaskAction,goal?:string)=>run(async()=>{
    const result=await api.control({...ref(task),action,...(goal?{goal}:{})})
    if(result){setList(undefined);await changed(result)}
  })
  const more=async()=>{
    const page=await api.sessions(task.space,false,list?.before)
    setList({...page,entries:[...list?.entries??[],...page.entries].filter(s=>s.id!==task.session)})
  }
  const unknown=task.state==="needs_review"
  const stopped=task.state==="cancelled"
  const done=task.state==="completed"
  const awaiting=task.state==="waiting_approval"
  const exhausted=(task.spent??0)>=(task.limit??4)||
    (task.state!=="waiting_approval"&&task.state!=="queued"&&(task.attempt??0)>=(task.limit??4))
  return <div className="task-controls">
    {stage==="awaiting_takeover"?<p>原执行端已断开。请在原任务核对并接管，刷新不会启动任务。</p>:
      unknown?<p>上次执行的结果尚未核实。请核对执行步骤，刷新只读取记录，不会重新派发。</p>:
      task.paused?<p>编辑已暂停后续工作。解除暂停不会自动重发。</p>:
      stage==="paused"||stage==="pausing"?<p>暂停期间原授权时限仍在计算。</p>:
      task.state==="running"?<p>正在执行。编辑目标会暂停后续步骤与交付。</p>:
      exhausted&&task.outcome==="pending"?<p>本次任务已达到执行上限。请核对最后一次结果和未通过的验收条件。</p>:
      task.state==="blocked"?<p>原计划已停止，无法重放。请核对已完成的步骤。</p>:
      task.state==="failed"?<p>可在「核对依据」中检查目标和输入快照。</p>:
      awaiting&&<p>上次授权已过期，需要重新确认。</p>}
    <div className="row">
      {!done&&<button className="ct-minor" onClick={()=>run(async()=>changed(await api.detail({space:task.space,id:task.id})))}>
        <RefreshCw size={14}/>刷新进度</button>}
      {!!task.managed&&!unknown&&!stopped&&(!task.paused?<>
        {task.state==="queued"&&stage==="queued"&&<button className="outline" onClick={()=>act("advance")}>启动任务</button>}
        {task.state==="failed"&&!exhausted&&task.canCorrect&&
          <button className="outline" onClick={()=>act("correct")}>选择修正版并复验</button>}
        {awaiting&&!exhausted&&<button className="outline" onClick={()=>act("renew")}>重新授权</button>}
        {!done&&<button className="outline" onClick={()=>act("stop")}><Square size={13}/>停止任务</button>}
      </>:<button className="outline" onClick={()=>act("resume")}>解除暂停</button>)}
      <button className="ct-minor" onClick={resume}><MessageSquare size={14}/>继续对话</button>
      {!unknown&&<button className="ct-minor" onClick={()=>list?setList(undefined):run(more)}>引用到会话<ChevronDown size={14}/></button>}
    </div>
    {list&&<div className="task-link-list">
      {!list.entries.length&&<small>本项目暂无其他可用会话</small>}
      {list.entries.map(s=><button key={s.id} onClick={()=>act("link",s.id)}>{s.title||"首个会话"}</button>)}
      {list.before&&<button onClick={()=>run(more)}>加载更多</button>}
    </div>}
  </div>
}
