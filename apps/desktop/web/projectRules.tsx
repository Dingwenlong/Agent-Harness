import {useEffect,useRef,useState} from "react"
import {CheckCircle2,ChevronRight,Code2,FileSearch,FileText,LayoutTemplate,Settings2,ShieldCheck} from "lucide-react"
import type {Profile,Project,TaskDetail} from "../projectTasks"
import {Sheet} from "./centaurus"
import "./projectRules.css"

const api=window.harness.projects
const sampleCase='[{"symbol":"price","args":[],"expected":0,"keep":true}]'

const toolRows=[
  {
    key:"inspector" as const,
    icon:FileSearch,
    title:"资料检查 · 内置插件",
    desc:"输入「资料查重」可找出多份资料中的重复内容",
  },
  {
    key:"poster" as const,
    icon:LayoutTemplate,
    title:"排版海报 · 内置插件",
    desc:"输入「海报」加标题即可制作文字海报",
  },
  {
    key:"skill" as const,
    icon:FileText,
    title:"逐份摘要 · 内置技能",
    desc:"输入「逐份摘要」可快速提取每份文件开头要点",
  },
]

export function ProjectRules({project,open,onClose}:{project:Project;open?:boolean;onClose?:()=>void}){
  const [view,show]=useState<Profile|null>()
  const [busy,wait]=useState(false)
  const [error,warn]=useState("")
  const [cases,edit]=useState("")
  const [advOpen,setAdvOpen]=useState(false)
  const initial=useRef("")
  async function load(){
    warn(""); wait(true)
    try{
      const next=await api.profile({space:project.id,action:"get"})
      const rawCases=next?.settings.cases.length?JSON.stringify(next.settings.cases,null,2):""
      initial.current=next?JSON.stringify({...next.settings,cases:rawCases}):""
      show(next)
      edit(rawCases)
      setAdvOpen(Boolean(rawCases.trim()))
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
  const dirty=!!settings&&JSON.stringify({...settings,cases})!==initial.current
  return <>
    {open===undefined&&<button className="ct-minor" onClick={load} disabled={busy}><Settings2 size={15}/>项目规则</button>}
    {!view&&error&&<span role="alert">{error}</span>}
    {view&&settings&&<Sheet title={"项目设置 · "+project.name} close={dismiss}>
      <div className="project-rules">
        <div className="pr-lead">
          <span>仅影响「{project.name}」，所有规则保存在这台电脑。</span>
          <span className="pr-ver">规则 v{view.revision}</span>
        </div>

        <section className={"pr-card pr-privacy"+(settings.no_model?" is-locked":"")} aria-label="联网与隐私">
          <label className="pr-switch-row">
            <span className="pr-icon"><ShieldCheck size={17}/></span>
            <span className="pr-copy">
              <strong>
                本项目禁止联网调用 AI 模型
                <em className={"pr-pill"+(settings.no_model?" is-on":"")}>{settings.no_model?"纯本机模式":"允许联网"}</em>
              </strong>
              <small>{settings.no_model?"已开启：本项目的对话与资料绝不发送给云端模型。":"关闭状态：可按需选择云端模型，每次发送前仍需你逐字确认。"}</small>
            </span>
            <span className="pr-toggle">
              <input type="checkbox" disabled={busy} checked={settings.no_model}
                onChange={e=>show({...view,settings:{...settings,no_model:e.target.checked}})}/>
              <span className="pr-track" aria-hidden="true"/>
            </span>
          </label>
        </section>

        <section className="pr-card" aria-label="内置任务能力">
          <div className="pr-section-head">
            <h3>内置任务能力</h3>
            <small>仅在本项目可选，每次执行仍需确认</small>
          </div>
          <div className="pr-list">
            {toolRows.map(({key,icon:Icon,title,desc})=>(
              <label key={key} className="pr-switch-row">
                <span className="pr-icon"><Icon size={16}/></span>
                <span className="pr-copy">
                  <strong>{title}</strong>
                  <small>{desc}</small>
                </span>
                <span className="pr-toggle">
                  <input type="checkbox" disabled={busy} checked={settings[key]}
                    onChange={e=>show({...view,settings:{...settings,[key]:e.target.checked}})}/>
                  <span className="pr-track" aria-hidden="true"/>
                </span>
              </label>
            ))}
          </div>
        </section>

        <section className="pr-card" aria-label="交付检查">
          <label className="pr-field-label">
            <span className="pr-field-head">
              <CheckCircle2 size={15}/>
              <strong>成果里必须包含的文字</strong>
              <small>可选</small>
              {settings.required.length>0&&<span className="pr-count">{settings.required.length} / 120</span>}
            </span>
            <input className="field" disabled={busy} value={settings.required} maxLength={120}
              placeholder="例如固定落款、免责声明或关键词，缺少时不会交付"
              onChange={e=>show({...view,settings:{...settings,required:e.target.value}})}/>
          </label>
        </section>

        <details className="pr-advanced" open={advOpen} onToggle={e=>setAdvOpen(e.currentTarget.open)}>
          <summary>
            <ChevronRight size={15} className="pr-chevron"/>
            <Code2 size={15}/>
            <span>高级：代码自动验证用例</span>
            <small>开发者用 · 最多 4 组</small>
          </summary>
          <div className="pr-advanced-body">
            <div className="pr-advanced-note">
              <span>用于「对比版本并验证」时自动检查函数返回结果。<code>keep: true</code> 表示旧版也需通过，全部在本机运行。</span>
              <span className="pr-advanced-tools">
                {!cases.trim()&&<button type="button" className="pr-mini-link" disabled={busy} onClick={()=>edit(JSON.stringify(JSON.parse(sampleCase),null,2))}>填入示例</button>}
                {cases.trim()&&<button type="button" className="pr-mini-link" disabled={busy} onClick={()=>edit("")}>清空</button>}
              </span>
            </div>
            <textarea aria-label="隔离验证用例" className="field" disabled={busy} rows={4} value={cases} onChange={e=>edit(e.target.value)}
              placeholder={sampleCase}/>
          </div>
        </details>

        {error&&<p className="pr-error" role="alert">{error}</p>}

        <footer className="pr-footer">
          <span className={"pr-dirty"+(dirty?" is-dirty":"")}>{dirty?"有未保存修改":"保存前将再次核对变更"}</span>
          <div className="pr-footer-actions">
            <button type="button" className="outline" disabled={busy} onClick={dismiss}>取消</button>
            <button type="button" className="primary" disabled={busy} onClick={save}>{busy?"保存中…":"核对并保存"}</button>
          </div>
        </footer>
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
