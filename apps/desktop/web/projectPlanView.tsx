import React, {useState} from "react"
import {ArrowLeft, ArrowRight, ArrowUpDown, FileText, Paperclip, ShieldCheck, Sparkles, X} from "lucide-react"
import {parseProjectPlan} from "../projectPlan"
import {localLabels, type PlanRow, type ProjectSource, type TaskDetail} from "../projectTasks"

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

export function ProjectPlanView({plan,back,run,refresh,delivered}:{
  plan:PlanRow;back:()=>void;run:(fn:()=>Promise<void>)=>Promise<void>
  refresh:()=>Promise<void>;delivered:(task:TaskDetail)=>void
}){
  const api=window.harness.projects
  const ref={id:plan.id,space:plan.space}
  const parsed=parseProjectPlan(plan.answer)
  const [sources,setSources]=useState<ProjectSource[]>([])
  const [cancelled,setCancelled]=useState(false)
  const patch=plan.action==="patch"
  const max=plan.action==="checklist"?0:patch?2:8
  const ready=!plan.blocked&&parsed&&parsed.action===plan.action&&(!max||(patch?sources.length===2:!!sources.length))
  const select=()=>run(async()=>{
    const added=await api.selectPlan(ref)
    if(!added.length)return
    if(added.length+sources.length>max)throw Error("本次最多选择 "+max+" 份文件。")
    setCancelled(false)
    setSources([...sources,...added])
  })
  const submit=()=>run(async()=>{
    setCancelled(false)
    try{
      const task=await api.runPlan(ref,sources)
      if(!task){setCancelled(true);return}
      delivered(task)
    }finally{await refresh()}
  })
  return <section className="ct-start">
    <article className="project-plan">
      <div className="row spread">
        <button className="ct-minor" onClick={back}><ArrowLeft size={16}/>返回任务中心</button>
        <span className="project-path">个人项目 · 计划已保存</span>
      </div>
      <p className="row project-plan-origin"><Sparkles size={16}/>ChatGPT 规划</p>
      <h1>{plan.title}</h1>
      <p className="project-plan-goal">{plan.goal}</p>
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
        <span className="row"><ShieldCheck size={16}/>本机执行，文件和成果不会发给 ChatGPT</span>
        <span className="grow"/>
        <button className="primary" disabled={!ready} onClick={submit}>预览并执行<ArrowRight size={16}/></button>
      </div>
      {plan.blocked?<p role="alert">执行未完成，已暂停这份计划以免重复执行。请在任务中心核对记录。</p>:
        cancelled&&<p role="status">已取消执行。计划仍在任务中心，可稍后继续。</p>}
    </article>
  </section>
}
