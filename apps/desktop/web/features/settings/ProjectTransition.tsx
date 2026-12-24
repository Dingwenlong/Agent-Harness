import {useEffect, useState} from "react"
import {ChevronLeft, ChevronRight, ClipboardCheck, RefreshCw} from "lucide-react"
import type {Project} from "../../../shared/projectTasks"
import type {TransitionAPI, TransitionCatalog, TransitionItem, TransitionKind,
  TransitionRequest, TransitionSource, TransitionStatus} from "../../../shared/transition"
import {Sheet} from "../../shell/centaurus"
import "./projectTransition.css"

type Props={project:Project;command:TransitionAPI;open?:boolean;onClose?:()=>void}
const kinds:Record<TransitionSource,TransitionKind[]>={
  project:["task","plan","message","delivery","execution"],
  studio:["asset","board","job","mode","run"],
}
const labels:Record<TransitionKind,string>={
  task:"项目任务",plan:"已保存计划",message:"消息版本",delivery:"交付版本",execution:"执行记录",
  asset:"画布资料",board:"画布版本",job:"旧作业",mode:"旧模式任务",run:"旧模型执行",
}
const totals:Record<keyof TransitionStatus["counts"],string>={
  tasks:"任务",versions:"交付版本",messages:"消息",executions:"执行",
  approvals:"审批",pending:"待核对",budgets:"预算记录",imports:"已关联",
}
const states:Record<string,string>={
  sample:"示例",import:"已导入",note:"笔记",output:"成果",saved:"已保存",view:"视图",
  queued:"排队中",running:"执行中",needs_review:"待核对",completed:"已完成",failed:"失败",
  accepted:"已验收",pending:"待验收",rejected:"未采用",cancelled:"已取消",partial:"部分通过",
  interrupted:"中断",blocked:"受阻",stale:"已失效",revoked:"已撤回",dispatched:"已派发",
  pending_approval:"待授权",waiting_approval:"待授权",ready:"可查看",invalidated:"已失效",
  planning:"规划中",delivered:"已交付",planned:"已规划",stopping:"停止中",suspended:"暂停中",
}

export function ProjectTransition({project,command,open,onClose}:Props) {
  const [target,setTarget]=useState<string>()
  const visible=open!==undefined?open:target===project.id
  return <>
    {open===undefined&&<button className="ct-minor" onClick={()=>setTarget(project.id)}>
      <ClipboardCheck size={15}/>项目核对
    </button>}
    {visible&&<ModalPanel key={project.id} project={project} command={command} close={()=>{setTarget(undefined);onClose?.()}}/>}
  </>
}
function ModalPanel({project,command,close}:Props & {close:()=>void}){
  const [writing,setWriting]=useState(false)
  return <Sheet title="项目核对" close={()=>{if(!writing)close()}}>
    <ProjectTransitionPanel project={project} command={command} onWriting={setWriting}/>
  </Sheet>
}
export function ProjectTransitionPanel({project,command,onWriting}:Props & {onWriting?:(busy:boolean)=>void}){
  const space=project.id
  const [source,setSource]=useState<TransitionSource>("project")
  const [kind,setKind]=useState<TransitionKind>("task")
  const [offset,setOffset]=useState(0)
  const [revision,refresh]=useState(0)
  const [status,setStatus]=useState<TransitionStatus>()
  const [page,setPage]=useState<TransitionCatalog>()
  const [loading,setLoading]=useState(true)
  const [writing,setWriting]=useState(false)
  const [error,setError]=useState("")
  const [note,setNote]=useState("")
  const busy=writing||loading
  useEffect(()=>{
    let current=true
    setLoading(true)
    setPage(undefined)
    setError("")
    void (async()=>{
      try{
        const summary=await command({action:"status",space})
        if(!current)return
        if(!summary||!("counts" in summary)||summary.space!==space)throw Error()
        setStatus(summary)
        const entries=await command({action:"catalog",space,source,kind,offset})
        if(!current)return
        if(!entries||!("entries" in entries)||entries.entries.some(row=>row.source!==source||row.kind!==kind))throw Error()
        setPage(entries)
      }catch{
        if(current)setError(source==="studio"?"无法核实旧画布库。请确认此电脑上有可访问的旧记录。":"无法核实当前项目，请刷新后重试。")
      }finally{if(current)setLoading(false)}
    })()
    return ()=>{current=false}
  },[command,space,source,kind,offset,revision])

  const request=async(input:TransitionRequest)=>{
    if(busy)return
    setWriting(true);onWriting?.(true)
    setNote("")
    try{
      const result=await command(input)
      if(!result)setNote("已取消，项目保持原状。")
      else if("counts" in result)setNote(result.enabled?"已恢复新任务提交。":"已暂停新任务提交，历史记录和验收仍可用。")
      else if("mapped" in result&&result.mapped)setNote("已关联此版本。执行新任务需另行选材和确认。")
    }catch{
      setNote("未能确认结果，请核对刷新后的记录。")
    }finally{
      setWriting(false);onWriting?.(false)
      refresh(n=>n+1)
    }
  }
  const link=(item:TransitionItem)=>request({action:"import",space,source,kind,id:item.id,version:item.version,receipt:item.receipt})
  return <div className="project-reconcile" aria-busy={busy}>
      <div className="row spread">
        <strong>{project.name}</strong>
        <button className="ct-minor" disabled={busy} onClick={()=>{setNote("");refresh(n=>n+1)}}><RefreshCw size={14}/>刷新</button>
      </div>
      <p>这里是本机任务与旧版记录的核对账本，日常使用通常不需要手动操作。</p>
      {status&&<>
        <dl className="reconcile-totals">{(Object.keys(totals) as (keyof typeof totals)[]).map(k=>
          <div key={k}><dt>{totals[k]}</dt><dd>{status.counts[k]}</dd></div>
        )}</dl>
        <div className="row spread">
          <details><summary>账本摘要 · 第 {status.generation} 代</summary><code>{status.digest}</code></details>
          <button className="outline" disabled={busy} onClick={()=>request({
            action:"gate",space,enabled:!status.enabled,generation:status.generation,
          })}>{status.enabled?"暂停新提交":"恢复新提交"}</button>
        </div>
        {!status.enabled&&<p>项目已暂停新提交。已派发的任务可以收尾，未决操作可继续核对。</p>}
      </>}
      <div className="row reconcile-filters">
        <select aria-label="记录来源" value={source} disabled={busy} onChange={e=>{
          const next=e.target.value as TransitionSource
          setSource(next);setKind(kinds[next][0]);setOffset(0);setNote("")
        }}><option value="project">当前项目</option><option value="studio">旧画布库</option></select>
        <select aria-label="记录类型" value={kind} disabled={busy} onChange={e=>{
          setKind(e.target.value as TransitionKind);setOffset(0);setNote("")
        }}>{kinds[source].map(key=><option key={key} value={key}>{labels[key]}</option>)}</select>
      </div>
      <p>只在本机关联来源和版本。不会执行任务、转移审批或复制账号权限。</p>
      {note&&<p role="status">{note}</p>}
      {error&&<p role="alert">{error}</p>}
      {loading&&<p>正在核对…</p>}
      {page&&!page.entries.length&&<p>暂无这类记录。</p>}
      {page?.entries.map(row=><div className="reconcile-entry row" key={row.receipt}>
        <details>
          <summary>{row.name} · v{row.version} · {states[row.state]??row.state}</summary>
          <div>原记录 <code>{row.id}</code></div>
          <div>摘要 <code>{row.hash}</code></div>
          {row.mapped&&<div>关联回执 <code>{row.receipt}</code></div>}
        </details>
        {!row.eligible?<small>仅可查看</small>:row.mapped?<small>已关联</small>:
          <button className="ct-minor" disabled={busy||!status?.enabled}
            aria-label={"关联 "+row.name+" v"+row.version} onClick={()=>link(row)}>关联版本</button>}
      </div>)}
      {(offset>0||page?.more)&&<div className="row spread">
        <button disabled={busy||!offset} onClick={()=>setOffset(offset-20)}><ChevronLeft size={14}/>上一页</button>
        <small>第 {offset/20+1} 页</small>
        <button disabled={busy||!page?.more} onClick={()=>setOffset(offset+20)}>下一页<ChevronRight size={14}/></button>
      </div>}
    </div>
}
