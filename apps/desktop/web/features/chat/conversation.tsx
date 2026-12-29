import {text as tr} from "../../../shared/uiLocale"
import {isLearnCommand} from "../../../shared/learning"
import {useEffect,useLayoutEffect,useRef,useState,type ReactNode} from "react"
import {ArrowUp,Check,ChevronDown,ChevronRight,Folder,Info,PanelsTopLeft,Pencil,Plus,RefreshCw,SlidersHorizontal,X} from "lucide-react"
import type {Board,ConfiguredModels,CustomProviderId} from "../../../shared/desktop"
import type {LocalAction,Project,ProjectSource} from "../../../shared/projectTasks"
import type {FileOffer} from "../../../shared/conversation"
import {usePlanCatalog} from "../models/planCatalog"
import {SessionProject} from "./sessionStatus"
import "./conversation.css"

type Effort="low"|"medium"|"high"|"xhigh"
const effortOptions:[Effort,string][]=[["low","低"],["medium","中"],["high","高"],["xhigh","极高"]]
const effortLabel:Record<Effort,string>={get low(){return tr("chat.levelLow")},get medium(){return tr("chat.levelMedium")},get high(){return tr("chat.levelHigh")},get xhigh(){return tr("chat.levelMax")}}
const EFFORT_STORAGE_KEY="centaurus.modelEffort"
function loadEfforts():Record<string,Effort>{
  try{
    const raw=localStorage.getItem(EFFORT_STORAGE_KEY)
    if(!raw)return {}
    const parsed=JSON.parse(raw)
    if(!parsed||typeof parsed!=="object")return {}
    const out:Record<string,Effort>={}
    for(const [k,v] of Object.entries(parsed))if(v==="low"||v==="medium"||v==="high"||v==="xhigh")out[k]=v
    return out
  }catch{return {}}
}
function saveEfforts(map:Record<string,Effort>){
  try{localStorage.setItem(EFFORT_STORAGE_KEY,JSON.stringify(map))}catch{}
}
function formatModelTitle(provider:CustomProviderId,model:string){
  const m=model.trim()
  if(!m)return provider
  if(/^claude-/i.test(m)){
    return "Claude "+m.slice(7).split("-").map(s=>/^[a-z]/.test(s)?s[0].toUpperCase()+s.slice(1):s).join(" ").replace(/(\d) (\d)/g,"$1.$2")
  }
  if(/^gemini-/i.test(m)){
    return "Gemini "+m.slice(7).split("-").map(s=>/^[a-z]/.test(s)?s[0].toUpperCase()+s.slice(1):s).join(" ")
  }
  if(/^deepseek-/i.test(m)){
    return "DeepSeek "+m.slice(9).split("-").map(s=>/^[a-z]/.test(s)?s[0].toUpperCase()+s.slice(1):s).join(" ")
  }
  if(provider==="OpenAI"&&/^gpt-/i.test(m))return "GPT-"+m.slice(4)
  return provider+" · "+m
}
export function ProviderGlyph({provider}:{provider:CustomProviderId}){
  if(provider==="Gemini")return <svg className="provider-glyph" viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
    <defs><linearGradient id="g-gem" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stopColor="#4285f4"/><stop offset="55%" stopColor="#9b72cb"/><stop offset="100%" stopColor="#d96570"/></linearGradient></defs>
    <path fill="url(#g-gem)" d="M8 1c.5 3.6 3.4 6.5 7 7-3.6.5-6.5 3.4-7 7-.5-3.6-3.4-6.5-7-7 3.6-.5 6.5-3.4 7-7z"/>
  </svg>
  if(provider==="Claude")return <svg className="provider-glyph" viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
    <g stroke="#d97757" strokeWidth="1.45" strokeLinecap="round">
      <line x1="8" y1="1.8" x2="8" y2="14.2"/><line x1="1.8" y1="8" x2="14.2" y2="8"/>
      <line x1="3.6" y1="3.6" x2="12.4" y2="12.4"/><line x1="12.4" y1="3.6" x2="3.6" y2="12.4"/>
    </g>
  </svg>
  if(provider==="DeepSeek")return <svg className="provider-glyph" viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
    <circle cx="8" cy="8" r="5.5" fill="none" stroke="#4d6bfe" strokeWidth="1.6"/>
    <path d="M5.2 8.8c1.1-2 3.2-2.6 5.6-1.4-.9 2-3 2.8-5.6 1.4z" fill="#4d6bfe"/>
  </svg>
  return <svg className="provider-glyph" viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
    <g fill="none" stroke="#10a37f" strokeWidth="1.35">
      <circle cx="8" cy="8" r="5.6"/><circle cx="8" cy="8" r="2.1"/>
      <path d="M8 2.4v3.5M12.8 5.2l-3 1.75M12.8 10.8l-3-1.75M8 13.6v-3.5M3.2 10.8l3-1.75M3.2 5.2l3 1.75"/>
    </g>
  </svg>
}

export type Route="auto"|"local"|"chatgpt"
export type RequestDraft={
  goal:string; ids:number[]; sources:ProjectSource[]; sourceKind?:LocalAction; model:Route
  ticket?:string; sent?:string; invalidated?:boolean
}
export const fresh=():RequestDraft=>({goal:"",ids:[],sources:[],model:"auto"})
export type Intent=LocalAction|"write"|"code"|"brief"|"index"|"clarify"
// File count is a readiness check, never a reason to change a picker grant.
export function inferGoal(text:string,files:string[]=[],model:Route="auto"):Intent{
  if(/^(制作|排版|生成)?海报/.test(text))return files.length?"report":"checklist"
  const code=/源码|代码|函数|接口|\bbug\b|单元测试|仓库|程序|脚本|\bTODO\b|合并冲突/i.test(text)||
    files.some(s=>/\.(ts|tsx|js|jsx|rs|py|go|java|cpp|cs)$/i.test(s))
  if(/(?:查找|索引|浏览|打开|查看|扫描).*(?:工程目录|项目目录|仓库|项目工作区)/.test(text))return "index"
  if(/补丁|对比.*版本|对比.*快照|统一差异|\bdiff\b/i.test(text))return "patch"
  const compatibility=/兼容|旧版|旧接口|留空|可选|非必填|不必填|为空|可省略|不传|未传|缺省|省略参数|无需传/.test(text)
  if(model==="auto"&&(code||/参数|调用方/.test(text))&&/修复|修改/.test(text)&&compatibility)return "patch"
  if(/查重|重复分组|检查重复|资料检查|摘要技能|逐份摘要/.test(text))return "report"
  if(/检查遗留事项/.test(text))return "review"
  if(/检查|审查|检视|审阅|查找|排查|核查|review/i.test(text)&&code&&!/修复|增加|修改|实现|重构|补充测试/.test(text))return "review"
  if(/待办|任务清单|列.*清单|提醒我|整理清单/.test(text)||(!code&&/[;；\n]/.test(text)&&!/写|撰写|总结|报告|邮件|通知/.test(text)))return "checklist"
  if(/覆盖报告|摘录|资料报告|资料覆盖|核对.*资料|提取.*要点/.test(text))return "report"
  if(/简报|摘要|汇总资料|汇总文件/.test(text))return "brief"
  if(code&&/修改|改为|改成|修复|增加|校验|编写|重构|开发|测试|实现|调整|新增/.test(text))return "code"
  if(/写|通知|文案|邮件|报告|总结|起草|说明|整理|翻译|解释|分析|周报|拟定|回答|介绍|生成/.test(text))return "write"
  return "clarify"
}

type EditProps={
  text:string; busy?:boolean;heading?:boolean
  pause?:(paused:boolean)=>Promise<void|boolean>
  separate?:(next:string)=>Promise<void>
  apply?:(next:string)=>Promise<void>|void
}
// Editing never submits the composer or mutates a committed task record.
export function GoalBubble({text,busy,pause,apply,separate,heading}:EditProps){
  const [value,change]=useState<string>()
  const [waiting,wait]=useState(false)
  const [error,fail]=useState("")
  const area=useRef<HTMLTextAreaElement>(null)
  const locked=useRef(false)
  const held=useRef<EditProps["pause"]>(undefined)
  useEffect(()=>()=>{void held.current?.(false).catch(()=>{})},[])
  useLayoutEffect(()=>{
    const el=area.current
    if(!el)return
    el.style.height="auto"
    el.style.height=el.scrollHeight+"px"
  },[value])
  const perform=async(fn:()=>Promise<void>)=>{
    if(locked.current)return
    locked.current=true;wait(true);fail("")
    try{await fn()}catch(e){fail(String(e).split("Error: ").at(-1)||"操作失败")}
    finally{locked.current=false;wait(false)}
  }
  const begin=()=>perform(async()=>{
    if(pause){
      held.current=pause
      try{
        if(await pause(true)===false){held.current=undefined;return}
      }catch(e){held.current=undefined;throw e}
    }
    change(text)
  })
  const cancel=()=>perform(async()=>{
    await held.current?.(false)
    held.current=undefined
    change(undefined)
  })
  const save=()=>perform(async()=>{
    if(!value?.trim()||!apply)return
    if(isLearnCommand(value))throw Error(tr("ll.reserved"))
    await apply(value.trim())
    held.current=undefined
    change(undefined)
  })
  return <div className="goal-turn">
    {value===undefined?<div className="goal-message">
      {heading?<h1 className="goal-body" data-long={text.length>60||text.includes("\n")}>{text}</h1>:<div className="goal-body">{text}</div>}
      {apply&&<button className="goal-pen" aria-label={tr("chat.edit")} title={tr("chat.edit")} onClick={begin} disabled={busy||waiting}><Pencil size={15}/></button>}
    </div>:<div className="goal-body goal-editor">
      <textarea ref={area} autoFocus aria-label={tr("chat.last")} value={value}
        onChange={e=>change(e.target.value)} readOnly={waiting}
        onKeyDown={e=>{
          if(e.nativeEvent.isComposing)return
          if(e.key==="Escape"){e.preventDefault();e.stopPropagation();void cancel()}
          if(e.key==="Enter"&&(e.ctrlKey||e.metaKey)){e.preventDefault();void save()}
        }}/>
      <div className="row">
        {held.current&&<small role="status">已暂停后续步骤</small>}
        <span className="grow"/>
        {separate&&<button className="ct-minor" disabled={waiting||!value.trim()} onClick={()=>perform(async()=>{
          if(isLearnCommand(value))throw Error(tr("ll.reserved"))
          await separate(value.trim());held.current=undefined;change(undefined)
        })}>另建关联任务</button>}
        <button aria-label={tr("chat.cancel")} title="取消编辑 (Esc)" onClick={cancel} disabled={waiting}><X size={15}/></button>
        <button className="goal-check" aria-label={tr("chat.compare")} title="提交并重新执行 (Ctrl + Enter)" onClick={save} disabled={!value.trim()||waiting}><Check size={17}/></button>
      </div>
    </div>}
    {waiting&&value===undefined&&pause&&<small role="status">正在核对并暂停后续步骤…</small>}
    {error&&<p role="alert" className="project-error">{error}</p>}
  </div>
}
export type CustomSelection={id:CustomProviderId;model:string}
export function Composer({draft,change,send,project,projects,switchProject,board,boards,choose,load,initialize,add,files,busy,models,customChoice,selectCustom,manageModels,refreshModels,choosePlan,trailing,chatTicket,recipient}:{
  draft:RequestDraft; change:(d:RequestDraft)=>void;send:(goal:string)=>void
  project?:Project;projects:Project[];switchProject?:(space:string)=>void
  board?:Board;boards:Board[];choose:(id?:number)=>void;load:()=>Promise<void>;initialize:()=>void;add:(offer?:FileOffer)=>Promise<void>
  files:string[];busy:boolean;models:ConfiguredModels;customChoice?:CustomSelection
  selectCustom:(choice?:CustomSelection)=>void;manageModels:()=>void;refreshModels:()=>Promise<void>;choosePlan:(target?:{ticket?:string;slug?:string})=>Promise<void>
  trailing?:ReactNode;chatTicket?:string;recipient?:ReactNode
}){
  const [menu,toggle]=useState<"projects"|"boards"|"models">()
  const [efforts,setEfforts]=useState<Record<string,Effort>>(loadEfforts)
  const [hoveredKey,setHoveredKey]=useState<string>()
  const [flipSub,setFlipSub]=useState(false)
  const [spinning,setSpinning]=useState(false)
  const box=useRef<HTMLDivElement>(null)
  const input=useRef<HTMLTextAreaElement>(null)
  const [dragging,drag]=useState(false)
  const receive=useRef(add)
  receive.current=add
  useEffect(()=>{
    const cancel=()=>drag(false)
    const escape=(e:KeyboardEvent)=>{if(e.key==="Escape")cancel()}
    const stop=window.harness.projects.onFiles(offer=>{
      cancel()
      const area=input.current
      if(!area||area.disabled||area.closest("[inert]"))return
      const {selectionStart,selectionEnd,selectionDirection}=area
      toggle(undefined)
      void receive.current(offer).finally(()=>requestAnimationFrame(()=>{
        if(input.current!==area||area.disabled||area.closest("[inert]"))return
        area.focus({preventScroll:true})
        area.setSelectionRange(selectionStart,selectionEnd,selectionDirection)
      }))
    })
    window.addEventListener("blur",cancel)
    window.addEventListener("drop",cancel,true)
    window.addEventListener("dragend",cancel)
    window.addEventListener("keydown",escape,true)
    return ()=>{
      stop()
      window.removeEventListener("blur",cancel)
      window.removeEventListener("drop",cancel,true)
      window.removeEventListener("dragend",cancel)
      window.removeEventListener("keydown",escape,true)
    }
  },[])
  useEffect(()=>{if(busy)drag(false)},[busy])
  useEffect(()=>{if(menu==="projects"&&!switchProject)toggle(undefined)},[menu,switchProject])
  function hoverFiles(event:React.DragEvent<HTMLDivElement>){
    if(!event.dataTransfer.types.includes("Files"))return
    event.preventDefault()
    const enabled=!busy&&!event.currentTarget.closest("[inert]")
    event.dataTransfer.dropEffect=enabled?"copy":"none"
    drag(enabled)
  }
  const modelMenuRef=useRef<HTMLDivElement>(null)
  const plan=models.plan
  const options=usePlanCatalog(plan?.catalog)
  useEffect(()=>{
    if(!menu){setHoveredKey(undefined);return}
    function outside(e:PointerEvent){if(!box.current?.contains(e.target as Node))toggle(undefined)}
    function escape(e:KeyboardEvent){if(e.key==="Escape")toggle(undefined)}
    document.addEventListener("pointerdown",outside)
    document.addEventListener("keydown",escape)
    return ()=>{document.removeEventListener("pointerdown",outside);document.removeEventListener("keydown",escape)}
  },[menu])
  useLayoutEffect(()=>{
    if(menu!=="models"||!modelMenuRef.current)return
    const panel=modelMenuRef.current
    const place=()=>{
      const trigger=panel.parentElement!.getBoundingClientRect()
      const above=trigger.top,below=window.innerHeight-trigger.bottom
      const dockedUp=Boolean(panel.closest(".turn-page"))
      const up=dockedUp||(below<Math.min(410,panel.scrollHeight+16)&&above>below)
      panel.dataset.up=String(up)
      panel.style.setProperty("--model-list-height",Math.max(68,(up?above:below)-112)+"px")
      setFlipSub(panel.getBoundingClientRect().right+184>window.innerWidth-16)
    }
    place()
    window.addEventListener("resize",place)
    return ()=>window.removeEventListener("resize",place)
  },[menu,options,models])
  const close=()=>{toggle(undefined);setHoveredKey(undefined);input.current?.focus()}
  const update=(changes:Partial<RequestDraft>)=>change({...draft,ticket:undefined,...changes})
  const submit=()=>{if(!busy&&chatTicket!==""&&draft.goal.trim()){close();send(draft.goal.trim())}}
  const savedPlanModels=plan?.models?.length?plan.models:(plan?.selected?[plan.selected]:[])
  const choices=savedPlanModels.length?savedPlanModels:(options??[])
  const modelEntries=[
    ...choices.map(m=>{
      const saved=savedPlanModels.some(s=>s.slug===m.slug)
      const isCurrent=m.slug===plan?.selected?.slug
      const ticket="ticket" in m&&typeof m.ticket==="string"?m.ticket:undefined
      return {
        key:"plan:"+m.slug,
        provider:"OpenAI" as CustomProviderId,
        title:m.display_name,
        slug:m.slug,
        badge:"Token Plan",
        active:!customChoice&&draft.model==="chatgpt"&&isCurrent,
        select:()=>{
          if(!isCurrent){
            if(saved)return choosePlan({slug:m.slug})
            if(ticket)return choosePlan({ticket})
          }
          selectCustom(undefined)
          update({model:"chatgpt"})
        },
      }
    }),
    ...models.custom.map(item=>({
      key:"api:"+item.id+":"+item.model,
      provider:item.id,
      title:formatModelTitle(item.id,item.model),
      slug:item.model,
      badge:item.id==="OpenAI"?"API Key":undefined,
      active:customChoice?.id===item.id&&customChoice?.model===item.model,
      select:()=>{update({model:"auto"});selectCustom({id:item.id,model:item.model})},
    })),
  ]
  const selectedEntry=modelEntries.find(e=>e.active)
  // Keep the existing local effort preference separate from account-specific model IDs.
  const effortKey=(key:string)=>key.startsWith("plan:")?"chatgpt":key
  const effortOf=(key:string):Effort=>efforts[effortKey(key)]??"medium"
  const pickEffort=(entry:typeof modelEntries[number],level:Effort)=>{
    const next={...efforts,[effortKey(entry.key)]:level}
    setEfforts(next)
    saveEfforts(next)
    void entry.select()
    close()
  }
  const activeHover=modelEntries.find(e=>e.key===hoveredKey)
  const triggerRefresh=async()=>{
    setHoveredKey(undefined)
    setSpinning(true)
    try{
      if(plan&&!savedPlanModels.length)await choosePlan()
      else await refreshModels()
    }finally{setSpinning(false)}
  }
  return <div className="composer-stage" ref={box} inert={busy}>
    <div className="ct-composer unified" data-drag={dragging&&!busy} onDragEnter={hoverFiles} onDragOver={hoverFiles}
      onDragLeave={e=>{if(!e.currentTarget.contains(e.relatedTarget as Node|null))drag(false)}}>
      {dragging&&!busy&&<div className="attachment-drop" role="status">松开以添加文件</div>}
      {!!files.length&&<div className="ct-attachments">
        {files.map((f,i)=><button key={i} title={"移除 "+f} onClick={()=>update(board?
          {ids:draft.ids.filter((_,k)=>k!==i)}:{sources:draft.sources.filter((_,k)=>k!==i)})}>
          <span className="ct-cut">{draft.sourceKind==="patch"?(i?"候选版 · ":"原版 · "):""}{f}</span><X size={14}/></button>)}
      </div>}
      <textarea ref={input} disabled={busy} aria-label={draft.sent?tr("chat.follow"):tr("chat.placeholder")} value={draft.goal}
        placeholder={draft.sent?tr("chat.continue"):""}
        onFocus={()=>toggle(undefined)} onChange={e=>update({goal:e.target.value})}
        onKeyDown={e=>{if(e.key==="Enter"&&!e.shiftKey&&!e.nativeEvent.isComposing&&e.keyCode!==229){e.preventDefault();if(!e.repeat)submit()}}}/>
      <div className="row ct-tools">
        {recipient??<>
        <button className="add-source" title={tr("chat.attach")} aria-label={tr("chat.attach")} onClick={()=>{close();add()}}><Plus size={18}/></button>
        <span className="grow"/>
        <div className="choice">
          <button className="model-trigger" aria-label={tr("chat.model")} aria-expanded={menu==="models"}
            onClick={()=>{if(menu==="models")close();else{toggle("models");void refreshModels()}}}>
            {selectedEntry?<>
              <ProviderGlyph provider={selectedEntry.provider}/>
              <span className="ct-cut" title={selectedEntry.slug??selectedEntry.title}>{selectedEntry.title}</span>
              {customChoice&&selectedEntry.badge&&<span className="model-row-badge">{selectedEntry.badge}</span>}
              <small className="model-pill-effort">{effortLabel[effortOf(selectedEntry.key)]}</small>
            </>:<span>{tr("chat.model")}</span>}
            <ChevronDown size={13}/>
          </button>
          {menu==="models"&&<div className="choice-menu model-choices" ref={modelMenuRef} onMouseLeave={()=>setHoveredKey(undefined)}>
            <div className="model-menu-head">
              <span>{modelEntries.length?tr("chat.models")+" · "+modelEntries.length:tr("chat.models")}</span>
              <button type="button" className={"model-refresh"+(spinning?" spinning":"")} aria-label={tr("chat.refreshModels")} title={plan&&!savedPlanModels.length?"从 OpenAI 读取当前套餐模型":"刷新已关联模型列表"} disabled={spinning} onClick={triggerRefresh}>
                <RefreshCw size={13}/>
              </button>
            </div>
            <div className="model-list">
              {plan&&!savedPlanModels.length&&!options&&<button type="button" className="plan-read" disabled={spinning} onMouseEnter={()=>setHoveredKey(undefined)} onClick={triggerRefresh}>
                <RefreshCw size={14}/>{spinning?tr("runtime.reading"):tr("chat.readModels")}
              </button>}
              {!plan&&!modelEntries.length&&<p className="choice-empty">{tr("chat.noModels")}</p>}
              {modelEntries.map(entry=><button key={entry.key} type="button"
                className={"model-row"+(entry.active?" is-selected":"")+(hoveredKey===entry.key?" is-hovered":"")}
                aria-pressed={entry.active}
                onMouseEnter={()=>setHoveredKey(entry.key)}
                onFocus={()=>setHoveredKey(entry.key)}
                title={entry.slug?entry.title+" · "+entry.slug:entry.title}
                onClick={()=>{void entry.select();close()}}>
                <ProviderGlyph provider={entry.provider}/>
                <span className="model-row-name"><bdi className="ct-cut">{entry.title}</bdi>{entry.slug&&<small className="ct-cut">{entry.slug}</small>}</span>
                <span className="grow"/>
                <span className="model-row-effort">{effortLabel[effortOf(entry.key)]}</span>
                {entry.badge&&<span className="model-row-badge">{entry.badge}</span>}
                <ChevronRight size={14} className="model-row-arrow"/>
              </button>)}
            </div>
            {(draft.model==="chatgpt"||customChoice)&&<button type="button" className="model-manage-row"
              onClick={()=>{selectCustom(undefined);update({model:"auto"});close()}}>仅用本机处理</button>}
            <div className="choice-sep"/>
            <button type="button" className="model-manage-row" aria-label={tr("chat.manage")} onMouseEnter={()=>setHoveredKey(undefined)} onClick={()=>{close();manageModels()}}>
              <SlidersHorizontal size={14}/><span>{tr("chat.manage")}</span><span className="grow"/><ChevronRight size={14}/>
            </button>
            {activeHover&&<div className={"effort-submenu"+(flipSub?" flip-left":"")} role="menu" aria-label={tr("chat.reasoning")}>
              <div className="effort-head">
                <span>{tr("chat.reasoning")}</span>
                <span className="effort-info" title="思考深度偏好保存在本机；当前各厂商接口按模型默认深度运行"><Info size={13}/></span>
              </div>
              {effortOptions.map(([level,label])=>{
                const checked=effortOf(activeHover.key)===level
                return <button key={level} type="button" role="menuitemradio" aria-checked={checked}
                  className={"effort-item"+(checked?" is-checked":"")}
                  onClick={()=>pickEffort(activeHover,level)}>
                  <span>{label}</span><span className="grow"/>{checked&&<Check size={14}/>}
                </button>
              })}
            </div>}
          </div>}
        </div>
        </>}
        <button className="ct-send" aria-label={tr("chat.send")} data-chat-ticket={chatTicket||undefined}
          disabled={!draft.goal.trim()||busy||chatTicket===""} onClick={submit}><ArrowUp size={20}/></button>
      </div>
    </div>
    {project&&!draft.sent&&<div className="composer-meta">
      <div className="composer-scope">
        {switchProject?<div className="choice">
          <button type="button" className="meta-pill" aria-label={tr("chat.project")} aria-expanded={menu==="projects"}
            title={tr("chat.location",{name:project.name})}
            onClick={()=>toggle(menu==="projects"?undefined:"projects")}>
            <Folder size={14}/><span className="ct-cut">{project.name}</span><ChevronDown size={12}/>
          </button>
          {menu==="projects"&&<div className="choice-menu">
            {projects.map(s=><button key={s.id} aria-pressed={s.id===project.id}
              onClick={()=>{close();if(s.id!==project.id)switchProject(s.id)}}>
              <Folder size={14}/><span className="ct-cut">{s.name}</span><span className="grow"/>{s.id===project.id&&<Check size={15}/>}
            </button>)}
          </div>}
        </div>:<SessionProject project={project}/>}
        <span className="composer-meta-sep" aria-hidden="true"/>
        <div className="choice">
          <button type="button" className={"meta-pill"+(board?" choice-active":"")} aria-label={tr("chat.canvas")} aria-expanded={menu==="boards"}
            title={board?tr("chat.canvasLink",{name:board.name}):tr("chat.canvasTitle")}
            onClick={()=>{if(menu==="boards")close();else{toggle("boards");void load()}}}>
            <PanelsTopLeft size={14}/><span className="ct-cut">{board?.name??tr("chat.noCanvas")}</span><ChevronDown size={12}/>
          </button>
          {menu==="boards"&&<div className="choice-menu">
            <button aria-pressed={!board} onClick={()=>{close();choose()}}>{tr("chat.noCanvas")}<span className="grow"/>{!board&&<Check size={15}/>}</button>
            {!boards.length&&<button onClick={()=>{close();initialize()}}><Plus size={15}/>{tr("nav.boardOn")}</button>}
            {boards.map(b=><button key={b.id} aria-pressed={board?.id===b.id} onClick={()=>{close();choose(b.id)}}>
              <PanelsTopLeft size={14}/><span className="ct-cut">{b.name}</span><span className="grow"/>{board?.id===b.id&&<Check size={15}/>}</button>)}
          </div>}
        </div>
      </div>
      <span className="grow"/>
      {trailing}
    </div>}
  </div>
}
