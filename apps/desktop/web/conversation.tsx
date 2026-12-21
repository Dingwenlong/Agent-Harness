import {useEffect,useLayoutEffect,useRef,useState} from "react"
import {ArrowUp,Check,ChevronDown,Folder,Monitor,Pencil,Plus,Sparkles,X} from "lucide-react"
import type {Board} from "../shared"
import type {LocalAction,ProjectSource} from "../projectTasks"
import "./conversation.css"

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
  text:string; busy?:boolean
  pause?:(paused:boolean)=>Promise<void>
  separate?:(next:string)=>Promise<void>
  apply?:(next:string)=>Promise<void>|void
}
// Editing never submits the composer or mutates a committed task record.
export function GoalBubble({text,busy,pause,apply,separate}:EditProps){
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
      try{await pause(true)}catch(e){held.current=undefined;throw e}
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
    await apply(value.trim())
    held.current=undefined
    change(undefined)
  })
  return <div className="goal-turn">
    {value===undefined?<div className="goal-message">
      <div className="goal-body">{text}</div>
      {apply&&<button className="goal-pen" aria-label="编辑消息" title="编辑消息" onClick={begin} disabled={busy||waiting}><Pencil size={15}/></button>}
    </div>:<div className="goal-body goal-editor">
      <textarea ref={area} autoFocus aria-label="编辑最后一条消息" value={value}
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
          await separate(value.trim());held.current=undefined;change(undefined)
        })}>另建关联任务</button>}
        <button aria-label="取消编辑" title="取消编辑 (Esc)" onClick={cancel} disabled={waiting}><X size={15}/></button>
        <button className="goal-check" aria-label="提交修改并重新执行" title="提交并重新执行 (Ctrl + Enter)" onClick={save} disabled={!value.trim()||waiting}><Check size={17}/></button>
      </div>
    </div>}
    {waiting&&value===undefined&&pause&&<small role="status">正在核对并暂停后续步骤…</small>}
    {error&&<p role="alert" className="project-error">{error}</p>}
  </div>
}
const routes={auto:"自动选模型",local:"本机工具",chatgpt:"ChatGPT"}
export function Composer({draft,change,send,board,boards,canvasAllowed,choose,load,initialize,add,files,busy,project,openProject,custom}:{
  draft:RequestDraft; change:(d:RequestDraft)=>void;send:(goal:string)=>void
  board?:Board;boards:Board[];canvasAllowed:boolean;choose:(id?:number)=>void;load:()=>Promise<void>;initialize:()=>void;add:()=>void
  files:string[];busy:boolean;project:string;openProject:()=>void;custom:()=>void
}){
  const [menu,toggle]=useState<"boards"|"models">()
  const box=useRef<HTMLDivElement>(null)
  const input=useRef<HTMLTextAreaElement>(null)
  useEffect(()=>{
    if(!menu)return
    function outside(e:PointerEvent){if(!box.current?.contains(e.target as Node))toggle(undefined)}
    function escape(e:KeyboardEvent){if(e.key==="Escape")toggle(undefined)}
    document.addEventListener("pointerdown",outside)
    document.addEventListener("keydown",escape)
    return ()=>{document.removeEventListener("pointerdown",outside);document.removeEventListener("keydown",escape)}
  },[menu])
  const close=()=>{toggle(undefined);input.current?.focus()}
  const update=(changes:Partial<RequestDraft>)=>change({...draft,ticket:undefined,...changes})
  const submit=()=>{if(!busy&&draft.goal.trim()){close();send(draft.goal.trim())}}
  return <div className="ct-composer unified" ref={box} inert={busy}>
    {!!files.length&&<div className="ct-attachments">
      {files.map((f,i)=><button key={i} title={"移除 "+f} onClick={()=>update(board?
        {ids:draft.ids.filter((_,k)=>k!==i)}:{sources:draft.sources.filter((_,k)=>k!==i)})}>
        <span className="ct-cut">{draft.sourceKind==="patch"?(i?"候选版 · ":"原版 · "):""}{f}</span><X size={14}/></button>)}
    </div>}
    <textarea ref={input} disabled={busy} aria-label={draft.sent?"继续对话":"任务目标"} value={draft.goal}
      placeholder={draft.sent?"继续对话…":"描述你想完成的任务…"}
      onFocus={()=>toggle(undefined)} onChange={e=>update({goal:e.target.value})}
      onKeyDown={e=>{if(e.key==="Enter"&&!e.shiftKey&&!e.nativeEvent.isComposing&&e.keyCode!==229){e.preventDefault();submit()}}}/>
    <div className="row ct-tools">
      {!draft.sent&&<div className="choice">
        <button aria-label="选择画布" aria-expanded={menu==="boards"} title={board?.name??"不关联画布 · "+project}
          onClick={()=>{if(menu==="boards")close();else{toggle("boards");void load()}}}>
          <Folder size={16}/><span className="ct-cut">{board?.name??"选择画布"}</span><ChevronDown size={13}/>
        </button>
        {menu==="boards"&&<div className="choice-menu">
          <button aria-pressed={!board} onClick={()=>{close();choose()}}>不关联画布<span className="grow"/>{!board&&<Check size={15}/>}</button>
          <button aria-label="选择项目" onClick={()=>{close();openProject()}} className="project-choose"><span className="ct-cut">项目 · {project}</span><ChevronDown size={13}/></button>
          {!canvasAllowed&&<small>画布仅支持个人项目</small>}
          {canvasAllowed&&!boards.length&&<button onClick={()=>{close();initialize()}}><Plus size={15}/>启用画布</button>}
          {canvasAllowed&&boards.map(b=><button key={b.id} aria-pressed={board?.id===b.id} onClick={()=>{close();choose(b.id)}}>
            <span className="ct-cut">{b.name}</span><span className="grow"/>{board?.id===b.id&&<Check size={15}/>}</button>)}
        </div>}
      </div>}
      <button className="add-source" title="添加资料" aria-label="添加资料" onClick={()=>{close();add()}}><Plus size={19}/></button>
      <span className="grow"/>
      <div className="choice">
        <button aria-label="选择模型" aria-expanded={menu==="models"} onClick={()=>toggle(menu==="models"?undefined:"models")}>
          {routes[draft.model]}<ChevronDown size={13}/></button>
        {menu==="models"&&<div className="choice-menu model-choices">
          {(Object.keys(routes) as Route[]).map(r=><button key={r} aria-label={routes[r]} aria-pressed={r===draft.model}
            onClick={()=>{close();update({model:r})}}>{r==="local"?<Monitor size={15}/>:<Sparkles size={15}/>}
            <span>{routes[r]}<small>{r==="auto"?"优先本机工具，不自动外发":r==="local"?"只用项目获准的本机工具":"套餐 · 发送前核对模型和文字"}</small></span>
            <span className="grow"/>{r===draft.model&&<Check size={14}/>}</button>)}
          <button aria-label="自定义模型" onClick={()=>{close();custom()}}><Sparkles size={15}/>
            <span>自定义模型<small>Claude、Gemini、DeepSeek · 单独核对文字</small></span></button>
        </div>}
      </div>
      <button className="ct-send" aria-label="发送" disabled={!draft.goal.trim()||busy} onClick={submit}><ArrowUp size={20}/></button>
    </div>
  </div>
}
