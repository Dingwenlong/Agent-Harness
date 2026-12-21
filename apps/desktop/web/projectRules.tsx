import {useEffect,useState} from "react"
import {Settings2} from "lucide-react"
import type {Profile,Project,TaskDetail} from "../projectTasks"
import {Sheet} from "./centaurus"
import "./projectRules.css"

const api=window.harness.projects
export function ProjectRules({project,open,onClose}:{project:Project;open?:boolean;onClose?:()=>void}){
  const [view,show]=useState<Profile|null>()
  const [busy,wait]=useState(false)
  const [error,warn]=useState("")
  const [cases,edit]=useState("")
  async function load(){
    warn(""); wait(true)
    try{
      const next=await api.profile({space:project.id,action:"get"})
      show(next)
      edit(next?.settings.cases.length?JSON.stringify(next.settings.cases,null,2):"")
    }catch{warn("无法读取本项目的权限，请核对项目状态。")}
    finally{wait(false)}
  }
  useEffect(()=>{
    if(open)void load()
    else if(open===false)show(undefined)
  },[open])
  function dismiss(){
    if(busy)return
    show(undefined)
    onClose?.()
  }
  async function save(){
    if(!view||busy)return
    warn("");wait(true)
    try{
      const examples=cases.trim()?JSON.parse(cases):[]
      if(!Array.isArray(examples)||examples.length>4)throw Error("最多设置四组验证用例。")
      const result=await api.profile({action:"set",space:project.id,revision:view.revision,settings:{...view.settings,model:"off",cases:examples}})
      if(result){show(undefined);onClose?.()}
    }catch(e){warn(e instanceof SyntaxError?"请核对验证用例的 JSON 格式。":String(e).split("Error: ").at(-1)??"保存失败")}
    finally{wait(false)}
  }
  const settings=view?.settings
  return <>
    {open===undefined&&<button className="ct-minor" onClick={load} disabled={busy}><Settings2 size={15}/>项目规则</button>}
    {!view&&error&&<span role="alert">{error}</span>}
    {view&&settings&&<Sheet title={"项目设置 · "+project.name} close={dismiss}>
      <div className="project-rules">
        <p>设置「{project.name}」的联网隐私锁、必含文字与项目小工具。仅影响当前项目，规则留在这台电脑上。<small>（v{view.revision}）</small></p>
        <label>成果里必须包含的文字<input className="field" value={settings.required} maxLength={120} placeholder="可选，比如固定落款或关键词，缺少时不会交付"
          onChange={e=>show({...view,settings:{...settings,required:e.target.value}})}/></label>
        <label><input type="checkbox" checked={settings.inspector} onChange={e=>show({...view,settings:{...settings,inspector:e.target.checked}})}/>
          资料检查工具 · 输入「资料查重」可找出重复内容</label>
        <label><input type="checkbox" checked={settings.poster} onChange={e=>show({...view,settings:{...settings,poster:e.target.checked}})}/>
          排版海报工具 · 输入「海报」加标题即可制作文字海报</label>
        <label><input type="checkbox" checked={settings.skill} onChange={e=>show({...view,settings:{...settings,skill:e.target.checked}})}/>
          逐份摘要工具 · 输入「逐份摘要」可快速提取每份文件开头</label>
        <label><input type="checkbox" checked={settings.no_model} onChange={e=>show({...view,settings:{...settings,no_model:e.target.checked}})}/>
          本项目禁止联网调用 AI 模型（纯本机模式）</label>
        <details><summary>高级：代码自动验证用例（开发者用，最多四组）</summary>
          <p>用于「对比版本并验证」时自动检查代码函数结果。keep 为 true 表示旧版也要通过，全部在本机运行。</p>
          <textarea aria-label="隔离验证用例" className="field" rows={6} value={cases} onChange={e=>edit(e.target.value)}
            placeholder={'[{"symbol":"price","args":[],"expected":0,"keep":true}]'}/>
        </details>
        {error&&<p role="alert">{error}</p>}
        <div className="row"><span className="grow"/><button className="primary" disabled={busy} onClick={save}>核对并保存</button></div>
      </div>
    </Sheet>}
  </>
}
const state:Record<string,string>={running:"执行中",completed:"完成",queued:"排队中",failed:"失败",blocked:"受阻",cancelled:"已取消"}
export function UnitResults({task}:{task:TaskDetail}){
  const r=task.routing
  if(!r)return null
  return <details className="project-units">
    <summary>执行步骤 · {r.units.length} · 授权版本 {r.revision}</summary>
    {!!task.modelLimit&&<p>本任务累计预留模型调用 {task.modelSpent??0} / {task.modelLimit} 次，包含返工</p>}
    {r.required&&<p>必含文字 · {r.required}</p>}
    {r.units.map((u,i)=>{
      const s=task.units?.[i]
      return <div key={i}><strong>{i+1} · {u.mode==="work"?"文档与整理":"代码检查"} · {s&&state[s.state]}</strong>
        <p>{u.criterion}</p>{u.dependency&&<small>依赖步骤 {u.dependency} · </small>}
        <small>模型调用 {s?.used??0} / {u.maxCalls}</small>
        {s?.evidence&&<p>{s.evidence}</p>}
        {s?.outputHash&&<code>{s.outputHash}</code>}
      </div>
    })}
  </details>
}
