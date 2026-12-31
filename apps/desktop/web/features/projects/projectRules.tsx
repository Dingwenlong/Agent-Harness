import {useEffect,useRef,useState} from "react"
import {CheckCircle2,ChevronRight,Code2,FileSearch,FileText,LayoutTemplate,Settings2,ShieldCheck} from "lucide-react"
import {validKnowledgeLimit,type Profile,type Project,type TaskDetail} from "../../../shared/projectTasks"
import {text as tr} from "../../../shared/uiLocale"
import {Sheet} from "../../shell/centaurus"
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
  const [capacity,size]=useState("")
  const [saved,mark]=useState(false)
  const [advOpen,setAdvOpen]=useState(false)
  const initial=useRef<Profile["settings"]|undefined>(undefined)
  const request=useRef(0)
  async function load(){
    const id=++request.current
    warn(""); wait(true)
    try{
      const next=await api.profile({space:project.id,action:"get"})
      if(request.current!==id)return
      const rawCases=next?.settings.cases.length?JSON.stringify(next.settings.cases,null,2):""
      initial.current=next?.settings
      size(String(next?.knowledgeCapacity?.bytes??""));mark(false)
      show(next)
      edit(rawCases)
      setAdvOpen(Boolean(rawCases.trim()))
    }catch{if(request.current===id)warn("无法读取本项目的权限，请核对项目状态。")}
    finally{if(request.current===id)wait(false)}
  }
  useEffect(()=>{
    if(open)void load()
    else {show(undefined);wait(false)}
    return ()=>{request.current++}
  },[open,project.id])
  function dismiss(){
    if(busy)return
    show(undefined)
    onClose?.()
  }
  async function save(){
    if(!view||busy||view.space!==project.id||!dirty||pending)return
    const id=request.current
    warn("");wait(true)
    try{
      const examples=cases.trim()?JSON.parse(cases):[]
      if(!Array.isArray(examples)||examples.length>4)throw Error("最多设置四组验证用例。")
      const result=await api.profile({action:"save",space:project.id,revision:view.revision})
      if(request.current===id&&result){show(undefined);onClose?.()}
    }catch(e){if(request.current===id)warn(e instanceof SyntaxError?"请核对验证用例的 JSON 格式。":String(e).split("Error: ").at(-1)??"保存失败")}
    finally{if(request.current===id)wait(false)}
  }
  const valid=validKnowledgeLimit(capacity)
  const pending=view?.knowledgeCapacity&&String(view.knowledgeCapacity.bytes)!==capacity
  async function saveCapacity(){
    if(busy||!pending||!valid||view?.space!==project.id||!view.knowledgeCapacity)return
    const id=request.current
    warn("");wait(true);mark(false)
    try{
      const update=await api.profile({action:"saveCapacity",space:view.space,revision:view.knowledgeCapacity.revision})
      if(request.current!==id)return
      if(!update?.knowledgeCapacity||update.space!==view.space||update.knowledgeCapacity.bytes!==Number(capacity))
        throw Error()
      // A capacity CAS must not replace the user's unsaved rule edits or
      // silently advance the separate revision they were editing against.
      show({...view,knowledgeCapacity:update.knowledgeCapacity});mark(true)
    }catch{if(request.current===id)warn(tr("kp.changed"))}
    finally{if(request.current===id)wait(false)}
  }
  const settings=view?.space===project.id?view.settings:undefined
  const before=initial.current
  const changes:string[]=[]
  if(settings&&before){
    if(settings.no_model!==before.no_model)changes.push(settings.no_model?"禁止联网调用模型":"允许按需联网")
    for(const {key,title} of toolRows){
      if(settings[key]!==before[key])changes.push((settings[key]?"启用":"关闭")+title.split(" · ")[0])
    }
    if(settings.required!==before.required)changes.push(settings.required?"更新必含文字":"清除必含文字")
    try{
      if(JSON.stringify(cases.trim()?JSON.parse(cases):[])!==JSON.stringify(before.cases))
        changes.push(cases.trim()?"更新验证用例":"清除验证用例")
    }catch{changes.push("验证用例格式有误")}
  }
  const dirty=changes.length>0
  return <>
    {open===undefined&&<button className="ct-minor" onClick={load} disabled={busy}><Settings2 size={15}/>项目规则</button>}
    {!view&&error&&<span role="alert">{error}</span>}
    {view&&settings&&<Sheet title={"项目设置 · "+project.name} close={dismiss}>
      <div className="project-rules" data-space={view.space} data-revision={view.revision}>
        <div className="pr-lead">
          <span>仅对「{project.name}」生效，规则保存在本机。</span>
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
              <small>{settings.no_model?"本项目不再向云端模型发送新请求。":"可按需使用云端模型。ChatGPT 首次发送时需授权当前会话。"}</small>
            </span>
            <span className="pr-toggle">
              <input type="checkbox" name="no_model" disabled={busy} checked={settings.no_model}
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
                  <input type="checkbox" name={key} disabled={busy} checked={settings[key]}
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
            <input className="field" name="required" disabled={busy} value={settings.required} maxLength={120}
              placeholder="例如固定落款、免责声明或关键词，缺少时不会交付"
              onChange={e=>show({...view,settings:{...settings,required:e.target.value}})}/>
          </label>
        </section>

        {view.knowledgeCapacity&&<section className="pr-card pr-capacity" aria-label={tr("kp.limit")}>
          <label>
            <strong>{tr("kp.limit")}</strong>
            <input className="field" inputMode="numeric" name="knowledgeCapacity" value={capacity}
              aria-invalid={!valid} data-revision={view.knowledgeCapacity.revision} disabled={busy}
              onChange={e=>{size(e.target.value);mark(false)}}/>
          </label>
          <button type="button" data-save-capacity className="outline" disabled={busy||!valid||!pending}
            onClick={saveCapacity}>{tr("kp.save")}</button>
          <small>{tr("kp.help")} <span role="status">{pending?tr("kp.dirty"):saved?tr("kp.saved"):""}</span></small>
        </section>}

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
            <textarea aria-label="隔离验证用例" name="cases" className="field" disabled={busy} rows={4} value={cases} onChange={e=>edit(e.target.value)}
              placeholder={sampleCase}/>
          </div>
        </details>

        {error&&<p className="pr-error" role="alert">{error}</p>}

        <footer className="pr-footer">
          <div className="pr-dirty" role="status">
            {dirty?<><strong>{changes.join("、")}</strong><span>保存后，已预览的任务需重新核对。</span></>:pending?tr("kp.dirty"):"没有待保存的更改"}
          </div>
          <div className="pr-footer-actions">
            <button type="button" className="outline" disabled={busy} onClick={dismiss}>取消</button>
            <button type="button" className="primary" data-save-rules disabled={busy||!dirty||pending} onClick={save}>{busy?"保存中…":"保存规则"}</button>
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
