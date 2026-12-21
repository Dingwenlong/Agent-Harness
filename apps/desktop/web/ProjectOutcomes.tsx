import { useEffect, useMemo, useState } from "react"
import { ArrowUpRight, CheckCircle2, FileText, Files, MessageSquareText, RefreshCw, Search } from "lucide-react"
import type { OutcomeDetail, OutcomeEntry, OutcomeKey, ReuseTarget } from "../outcomes"
import type { TaskDetail, TaskRef } from "../projectTasks"
import {useListPage} from "./ListPage"
import "./projectOutcomes.css"

const api=window.harness.projects
const labels={pending:"待验收",accepted:"已验收",rejected:"未采用",withdrawn:"已撤回",superseded:"历史候选"}
const statusOf=(item:OutcomeEntry)=>item.invalidated&&item.status!=="withdrawn"?
  item.status==="accepted"?"引用失效（原已验收）":"引用失效":labels[item.status]
const address=({space,artifact,version,hash,decision}:OutcomeKey)=>({space,artifact,version,hash,decision})
const versionKey=(e:OutcomeEntry)=>[e.space,e.artifact,e.version].join("/")
const identity=(e:OutcomeEntry)=>[e.space,e.artifact,e.version,e.decision,e.hash].join("/")
const title=(e:OutcomeEntry)=>e.filename||"文字成果"
type Reuse=(target:ReuseTarget)=>Promise<void>|void
type Change=()=>Promise<void>|void

function Status({item}:{item:OutcomeEntry}){
  if(item.invalidated&&item.status!=="withdrawn")return <span className="ao-status">{statusOf(item)}</span>
  return <span className={"ao-status "+item.status}>
    {item.status==="accepted"&&<CheckCircle2 aria-hidden size={13}/>}{labels[item.status]}
  </span>
}

function Preview({item,open,reuse,changed,latest,compact=false}:{
  item:OutcomeEntry;open?:(ref:TaskRef)=>void;reuse?:Reuse;changed:Change;latest?:number;compact?:boolean
}){
  const [detail,setDetail]=useState<OutcomeDetail>()
  const [problem,warn]=useState("")
  const [busy,lock]=useState(false)
  const [purpose,choose]=useState<ReuseTarget["action"]>("report")
  useEffect(()=>{
    let live=true
    setDetail(undefined)
    warn("")
    void api.outcome({action:"read",...address(item)}).then(result=>{
      if(!live)return
      if(result&&"output" in result&&identity(result)===identity(item))setDetail(result)
      else warn("这个版本已更新或无权读取，请刷新后核对。")
    }).catch(()=>{if(live)warn("暂时无法读取这个版本，请刷新后核对权限和验收状态。")})
    return ()=>{live=false}
  },[item])
  async function run(action:Change){
    if(busy)return
    lock(true)
    warn("")
    try {await action()}
    catch {warn("操作未完成。请先刷新并核对这个版本的状态。")}
    finally {lock(false)}
  }
  const withdraw=()=>run(async()=>{
    const result=await api.outcome({...address(item),action:"withdraw"})
    if(!result)return
    if(!("output" in result)||result.status!=="withdrawn")throw Error()
    setDetail(result)
    await changed()
  })
  const start=(target:"input"|"revise")=>run(()=>reuse?.({...address(item),purpose:target,action:target==="revise"?"report":purpose}))
  const canRevise=latest===item.version&&["changes-report.md","report.md"].includes(item.filename)
  if(!detail)return <p role="status">{problem||"正在读取版本…"}</p>
  return <div className={"ao-preview"+(compact?" compact":"")} aria-busy={busy}>
    <div className="row ao-wrap">
      <Status item={detail}/><small>第 {detail.attempt} 次交付 · 仅在本机</small><span className="grow"/>
      {open&&<button className="ct-minor" onClick={()=>open({space:item.space,id:item.task})}>
        查看任务<ArrowUpRight size={14}/>
      </button>}
    </div>
    <pre aria-label="成果正文" tabIndex={0}>{detail.output}</pre>
    <details className="ao-proof">
      <summary>来源与验收依据</summary>
      <b>验收条件</b><p>{detail.criterion}</p>
      <b>执行证据</b><p>{detail.evidence}</p>
      {detail.sources.map((s,i)=><div key={i}><b>{s.name}</b><code>{s.hash}</code></div>)}
      <b>成果 SHA-256</b><code>{detail.hash}</code>
      {detail.run&&<><b>执行记录</b><code>{detail.run}</code></>}
      <b>学习依据</b>
      <p>{detail.learningEligible?"已登记为本机候选证据，尚未修改记忆或技能。":"该版本当前不参与学习。"}</p>
    </details>
    {!detail.complete?<p>旧记录缺少完整执行证据，保留查阅。</p>:
      detail.status==="withdrawn"?<p>此次验收已撤回，后续任务无法再使用该版本。</p>:
      detail.invalidated||detail.status==="accepted"&&!detail.usable?<p>上游成果已失效，当前版本暂不可复用。</p>:null}
    {detail.usable&&reuse&&<div className="row ao-wrap ao-reuse">
      <select value={purpose} disabled={busy} aria-label="后续任务用途"
        onChange={event=>choose(event.target.value as ReuseTarget["action"])}>
        <option value="report">资料覆盖报告</option>
        <option value="review">源码检查</option>
        <option value="patch">两版对比补丁</option>
      </select>
      <button className="primary" disabled={busy} onClick={()=>start("input")}>用于新任务</button>
      {canRevise&&<button className="outline" disabled={busy} onClick={()=>start("revise")}>修订报告</button>}
    </div>}
    {detail.complete&&detail.status==="accepted"&&<div className="ao-withdraw">
      <button className="ct-minor" disabled={busy} onClick={withdraw}>撤回验收</button>
    </div>}
    {problem&&<p role="alert">{problem}</p>}
  </div>
}

type TaskProps={
  task:TaskDetail;changed:(task:TaskDetail)=>Promise<void>|void;reuse?:Reuse
}
export function TaskOutcomes(props:TaskProps){
  const {space,id,revision}=props.task
  return <Bundle key={[space,id,revision].join("/")} {...props}/>
}

function Bundle({task,changed,reuse}:TaskProps){
  const [selected,select]=useState("")
  const [history,setHistory]=useState<OutcomeEntry[]>([])
  const [error,warn]=useState("")
  const items=task.artifacts??[]
  if(!items.length)return null
  const reload=async()=>{
    setHistory([])
    await changed(await api.detail({space:task.space,id:task.id}))
  }
  const versions=async()=>{
    warn("")
    if(history.length){setHistory([]);return}
    try{
      const result=await api.outcome({action:"list",space:task.space})
      if(!result||!("entries" in result))throw Error()
      const previous=result.entries.filter(prior=>items.some(i=>i.artifact===prior.artifact&&i.version>prior.version))
      setHistory(previous)
      if(!previous.length)warn("没有可以查看的历史版本。")
    }catch{warn("暂时无法读取历史版本。")}
  }
  return <div className="ao-group" role="group" aria-label="本次交付">
    <div className="row spread"><h3>本次交付 · {items.length} 项</h3>
      {items.some(item=>item.version>1)&&<button className="ct-minor" aria-expanded={!!history.length}
        onClick={versions}>{history.length?"收起历史":"历史版本"}</button>}
    </div>
    {error&&<p role="alert">{error}</p>}
    {[...items,...history].map((item,index)=>{
      const id=identity(item)
      const Icon=item.kind==="message"?MessageSquareText:FileText
      return <div key={id}>
        {index===items.length&&<p>历史版本 · 仅本次交付参与当前验收</p>}
        <button className="ao-delivery" aria-expanded={selected===id} onClick={()=>select(selected===id?"":id)}>
          <Icon size={16}/><span className="ct-cut">{title(item)}</span><small>v{item.version}</small>
          <span className="grow"/><Status item={item}/>
        </button>
        {selected===id&&<Preview item={item} changed={reload} reuse={reuse} compact/>}
      </div>
    })}
  </div>
}

type Props={
  space:string; project:string; open:(ref:TaskRef)=>void; reuse:Reuse; changed?:Change
}

export function ProjectOutcomes(props:Props){
  return <section className="ct-start"><Library key={props.space} {...props}/></section>
}

function Library({space,project,open,reuse,changed}:Props){
  const [entries,setEntries]=useState<OutcomeEntry[]>()
  const [problem,warn]=useState("")
  const [revision,refresh]=useState(0)
  const [query,search]=useState("")
  const [selected,select]=useState("")
  useEffect(()=>{
    let live=true
    setEntries(undefined)
    warn("")
    void api.outcome({action:"list",space}).then(result=>{
      if(!live)return
      if(result&&"entries" in result)setEntries(result.entries)
      else warn("当前项目的成果暂不可用。")
    }).catch(()=>{if(live)warn("无法读取成果，请确认仍有权访问这个项目。")})
    return ()=>{live=false}
  },[space,revision])
  const reload=async()=>{refresh(n=>n+1);await changed?.()}
  const groups=useMemo(()=>{
    const result=new Map<string,OutcomeEntry[]>()
    for(const item of entries??[]){
      const versions=result.get(item.artifact)??[]
      versions.push(item)
      result.set(item.artifact,versions)
    }
    const term=query.trim().toLowerCase()
    return Array.from(result.values()).map(v=>v.sort((a,b)=>b.version-a.version)).filter(
      v=>v.some(i=>[title(i),i.goal,statusOf(i)].some(s=>s.toLowerCase().includes(term)))
    )
  },[entries,query])
  // Refresh the decision while keeping the version the user was inspecting.
  const catalog=useListPage(groups,space+":"+query,16)
  const versions=catalog.visible.find(v=>v.some(i=>versionKey(i)===selected))??catalog.visible[0]
  const item=versions?.find(i=>versionKey(i)===selected)??versions?.[0]
  return <div className="ao-library">
    <div className="row ao-wrap">
      <h1>我的成果</h1><span className="ct-cut ao-project">{project}</span><span className="grow"/>
      <button className="ct-minor" onClick={()=>refresh(n=>n+1)}><RefreshCw size={14}/>刷新成果</button>
    </div>
    {problem?<p role="alert">{problem}</p>:!entries?<p role="status">正在读取成果…</p>:
      !entries.length?<div className="ao-empty"><Files size={26}/><h2>还没有成果</h2>
        <p>本项目的任务交付后，可在这里查看正文、版本和验收记录。</p></div>:
      <div className="ao-layout">
        <div className="ao-catalog">
          <label><Search size={15}/><input placeholder="搜索成果或任务" aria-label="搜索成果或任务"
            value={query} onChange={e=>search(e.target.value)}/></label>
          {catalog.controls}
          <div role="group" aria-label="项目成果">
            {catalog.visible.map(v=>{
              const head=v[0]
              const Icon=head.kind==="message"?MessageSquareText:FileText
              return <button key={head.artifact} aria-pressed={head.artifact===item?.artifact}
                onClick={()=>select(versionKey(head))}>
                <span className="row"><Icon size={16}/><b className="ct-cut">{title(head)}</b><small>v{head.version}</small></span>
                <span className="ct-cut" title={head.goal}>{head.goal}</span>
                <Status item={head}/>
              </button>
            })}
            {!groups.length&&<p>没有匹配的成果。</p>}
          </div>
        </div>
        {item&&<div className="ao-current">
          <div className="row ao-wrap">
            <h2 className="ct-cut">{title(item)}</h2><span className="grow"/>
            <select aria-label="成果版本" value={versionKey(item)} onChange={e=>select(e.target.value)}>
              {versions.map(v=><option key={v.version} value={versionKey(v)}>v{v.version} · {statusOf(v)}</option>)}
            </select>
          </div>
          <p className="ao-goal">{item.goal}</p>
          <Preview key={identity(item)} item={item} changed={reload} reuse={reuse} open={open} latest={versions[0].version}/>
        </div>}
      </div>}
  </div>
}
