import {text as tr} from "../../../shared/uiLocale"
import {useEffect,useLayoutEffect,useRef,useState} from "react"
import {ArrowLeft,Check,ChevronRight,Cloud,Layers,Monitor,Search,Sparkles,Undo2,X} from "lucide-react"
import {checkLabels,type CheckId,type Reflection} from "../../../shared/reflection"
import type {TaskRow} from "../../../shared/projectTasks"
import {Sheet} from "../../shell/centaurus"
import {useOpenWork} from "../../shell/shell"
import "./projectLearning.css"
import {LocalLearning} from "./localLearning"

type Entry={id:string;label:string;origin:string;state:string;quality:string;count:number;value:string
  pending?:boolean;confirmed?:boolean;restorable?:boolean;sources?:string[]}
type Target="preference"|"skill"
type Prompt={source:string;version:number;prefix:string;state?:"draft"|"approved"|"expired";id?:string;text?:string}
type Suggestions={enabled:boolean;skills:{skill:Skill;tasks:string[]}[]
  decisions:{task:string;review:string;vote:boolean|null;skill:Skill|null;flagged:boolean;corrected:boolean}[]}
type Memory={revision:number;mode:string;items:Entry[];summary:string;cache:string;local:string[];personal:string[];remote:string[];remoteAllowed:boolean;prompts:Partial<Record<Target,Prompt>>;suggestions?:Suggestions}
type Skill={slug:string;version:number;name:string;digest:string;scripts:false}
type Turn={memory:Memory;skill:(Skill&{body:string})|null}
type Source={id:string;title:string}
export type LearningScope={space:string;session:string;project:string;task?:Source;tab:"memory"|"learn";title?:string;personalNote?:string;handoff?:"existing"|"new_member"|"routine"}
export const canLearn=(t:TaskRow)=>t.state==="completed"&&t.outcome==="accepted"&&!!t.hash&&
  !t.invalidated&&!t.withdrawn&&!t.paused&&!t.parent

const preferences=[
  ["concise","简洁回答，先给结论","先给结论"],
  ["detailed","详细说明步骤与依据","详细说明"],
  ["list","优先整理为清单","清单"],
  ["report","优先整理为报告","报告"],
  ["code","优先给出代码示例","代码示例"],
] as const

function PersonalDefaults({values}:{values?:string[]}){
  const active=preferences.filter(([v])=>values?.includes(v)).map(([, ,label])=>label)
  return active.length?<p className="learning-defaults">沿用个人偏好 · {active.join("、")}（仅本机）</p>:null
}

function inferred(m:Entry){
  return m.pending===true&&m.origin==="inferred_ref"&&m.state==="current"&&m.quality==="active"&&m.count>=2
}

function validText(s:string){
  return !!s.trim()&&[...s.trim()].length<=240&&new TextEncoder().encode(s.trim()).length<=720
}

type Save=(input:object,message:string)=>void

function StyleChoices({items,save,disabled=false}:{items:Entry[];save:Save;disabled?:boolean}){
  return <div className="learning-style-groups">
    {["详略","形式"].map((label,i)=><div className="learning-pills" key={label} role="group" aria-label={label}>
      <small>{label}</small>
      {(i?preferences.slice(2):preferences.slice(0,2)).map(([v,text,short])=>{
        const active=items.find(m=>m.value===v)
        return <button type="button" key={v} disabled={disabled} aria-pressed={!!active} title={text} aria-label={text}
          onClick={()=>save(active?{action:"undo",id:active.id}:{action:"set",value:v,remote:false},
            active?"已撤销这项偏好":"已应用到当前会话")}>
          {active&&<Check size={12}/>}{short}
        </button>
      })}
    </div>)}
  </div>
}

function CloudPrompt({target,card,allowed,save,draft,onDraft}:{
  target:Target;card:Prompt;allowed:boolean;save:Save;draft?:string;onDraft:(value:string|undefined)=>void
}){
  // Never prefill a sendable field from a local note, skill or task.
  const value=draft??card.text??""
  const updated=value.trim()!==(card.text??"")
  const name=target==="skill"?"技能提示":"偏好提示"
  return <section className="learning-card learning-prompt">
    <strong>云端{name} · v{card.version}</strong>
    <small>{allowed?"如希望云端模型也参考这项习惯，请手写一句不含隐私的简要提示，核对授权后才会随请求发送。":
      "当前项目未开启外部云端模型。你可以先保存草稿，项目允许后再核对授权。"}</small>
    <p>{card.state==="approved"?"已授权给当前会话的云端模型。":card.state==="draft"?"草稿已保存，尚未授权。":
      card.state==="expired"?"已随版本变更自动失效，如需继续请重新核对。":"尚未填写云端提示。"}</p>
    <form onSubmit={e=>{e.preventDefault();if(validText(value))save({action:"draft_prompt",target,source:card.source,text:value.trim()},"云端提示草稿已保存，尚未授权发送。")}}>
      <label>发给云端的简短{name}（不含原文与隐私）<input className="field" autoComplete="off" value={value} onChange={e=>onDraft(e.target.value)}
        placeholder="用简短通用的话写一条规则，不要包含原文、密钥或路径"/></label>
      <div className="row learning-form-foot"><small>保存修改会撤销旧授权。前缀为「{card.prefix}」</small>
        <button className="outline" disabled={!validText(value)||!updated}>保存提示草稿</button></div>
    </form>
    <div className="row learning-form-foot">
      {card.state==="draft"&&card.id&&<button type="button" className="outline" disabled={!allowed||updated}
        onClick={()=>save({action:"review_prompt",target,draft:card.id},"云端提示已授权。")}>核对并授权</button>}
      {card.id&&<button type="button" className="ct-minor"
        onClick={()=>save({action:"revoke_prompt",target},"已清除提示，后续请求不会使用。")}>
        {card.state==="approved"?"撤销云端授权":"丢弃草稿"}</button>}
    </div>
  </section>
}

// The banner and the popover must reflect the same revision. A turn refreshes
// local evidence, so read once per bound session/change, never per keystroke.
export function useLearningPreview(space:string,session:string,bound:boolean){
  const [revision,reload]=useState(0)
  const [snapshot,store]=useState<{key:string;turn:Turn|null}>()
  const key=bound?space+"/"+session+"/"+revision:""
  useEffect(()=>{
    if(!key){store(undefined);return}
    let live=true
    void window.harness.projects.learning({space,session,kind:"turn",input:{}}).then((turn:Turn)=>{
      if(live)store({key,turn})
    }).catch(()=>{if(live)store({key,turn:null})})
    return ()=>{live=false}
  },[space,session,key])
  const turn=key===snapshot?.key?snapshot.turn:undefined
  return {turn,insights:turn?.memory.items.filter(inferred).length??0,refresh:()=>reload(n=>n+1)}
}

type Preview=ReturnType<typeof useLearningPreview>

export function LearningEntry({space,session,bound,preview,ensureSession,openManager}:{
  space:string;session:string;bound:boolean;preview:Preview
  ensureSession:()=>Promise<string>;openManager:(tab:LearningScope["tab"])=>void
}){
  const [open,setOpen]=useState(false)
  const {turn,refresh}=preview
  const [skills,setSkills]=useState<Skill[]|null>()
  const [busy,setBusy]=useState(false)
  const [note,setNote]=useState("")
  const hostRef=useRef<HTMLDivElement>(null)
  const trigger=useRef<HTMLButtonElement>(null)
  const panel=useRef<HTMLDivElement>(null)
  const lock=useRef(false)

  // Use the top layer so a scrolling composer cannot clip the panel.
  useLayoutEffect(()=>{
    const el=panel.current,button=trigger.current
    if(!open||!el||!button)return
    el.showPopover()
    const position=()=>{
      const box=button.getBoundingClientRect()
      const below=innerHeight-box.bottom-20,above=box.top-60
      const up=below<el.scrollHeight+2&&above>below
      el.style.maxHeight=Math.max(120,up?above:below)+"px"
      const preferredLeft=button.closest(".session-status")?box.left:box.right-el.offsetWidth
      el.style.left=Math.max(12,Math.min(preferredLeft,innerWidth-el.offsetWidth-12))+"px"
      el.style.top=(up?box.top-el.offsetHeight-8:box.bottom+8)+"px"
    }
    position()
    const observer=new ResizeObserver(position)
    observer.observe(el)
    observer.observe(button)
    const outside=(e:Event)=>{if(!hostRef.current?.contains(e.target as Node))setOpen(false)}
    const esc=(e:KeyboardEvent)=>{
      if(e.key==="Escape"){e.preventDefault();setOpen(false);button.focus({preventScroll:true})}
    }
    document.addEventListener("pointerdown",outside)
    document.addEventListener("focusin",outside)
    document.addEventListener("keydown",esc)
    window.addEventListener("resize",position)
    window.addEventListener("scroll",position,true)
    return ()=>{
      observer.disconnect()
      document.removeEventListener("pointerdown",outside)
      document.removeEventListener("focusin",outside)
      document.removeEventListener("keydown",esc)
      window.removeEventListener("resize",position)
      window.removeEventListener("scroll",position,true)
      if(el.matches(":popover-open"))el.hidePopover()
    }
  },[open])

  useEffect(()=>{
    if(!open||!bound)return
    setSkills(undefined)
    let current=true
    void window.harness.projects.learning({space,session,kind:"learn",input:{op:"search",query:""}}).then((r:{items:Skill[]})=>{
      if(current)setSkills(r.items.filter(s=>s.scripts===false))
    }).catch(()=>{if(current)setSkills(null)})
    return ()=>{current=false}
  },[open,bound,space,session])

  async function mutate(kind:"memory"|"learn",input:object,doneMsg:string){
    if(lock.current)return
    lock.current=true;setBusy(true);setNote("")
    try{
      const activeSession=bound?session:await ensureSession()
      if(activeSession!==session)throw Error("session changed")
      const currentTurn:Turn=turn??await window.harness.projects.learning({space,session:activeSession,kind:"turn",input:{}})
      const payload=kind==="memory"?{...input,revision:currentTurn.memory.revision}:input
      const res=await window.harness.projects.learning({space,session:activeSession,kind,input:payload})
      refresh()
      setNote(res?.cancelled?"已取消变更":doneMsg)
    }catch{
      refresh()
      setNote("暂时无法更新，请进入管理页重试")
    }finally{lock.current=false;setBusy(false)}
  }

  const activeItems=(turn?.memory.items??[]).filter(m=>!m.pending&&m.state==="current"&&m.quality==="active")
  const auto=preview.insights>0
  const disabled=busy||(bound&&!turn)
  const count=(turn?.memory.local.length??0)+(turn?.memory.personal?.length??0)+(turn?.skill?1:0)
  const loaded=turn?.skill
  return <div className="learning-anchor" ref={hostRef}>
    <button type="button" ref={trigger} className="ct-minor learning-trigger" aria-label={tr("chat.preferences")} aria-haspopup="dialog" aria-expanded={open}
      onClick={()=>{setOpen(v=>!v);setNote("")}} title="调整当前会话的偏好与技能">
      <Sparkles size={14}/>{tr("chat.preferences")}
      {count>0&&<span className="learning-count">{count}</span>}
      {auto&&<span className="learning-dot" aria-hidden="true"/>}
    </button>
    {open&&<div className="learning-popover" ref={panel} popover="manual" role="dialog" aria-label={tr("chat.prefTitle")}>
      <div className="row spread learning-pop-head">
        <strong>{tr("chat.prefTitle")}</strong>
        <button type="button" className="learning-pop-close" aria-label={tr("common.close")} onClick={()=>setOpen(false)}><X size={15}/></button>
      </div>
      {turn===null&&<p className="learning-pop-status" role="alert">读取失败，请在管理页重试。</p>}
      {note&&<p className="learning-pop-status" role="status">{note}</p>}
      <section className="learning-pop-section">
        <div className="row spread"><small>回答风格 · 对后续任务生效</small>
          {!!turn?.memory.local.length&&<small className="learning-pop-meta">已启用 {turn.memory.local.length} 项</small>}</div>
        {bound?<PersonalDefaults values={turn?.memory.personal}/>:<p className="learning-defaults">未单独设置的选项沿用个人偏好。</p>}
        <StyleChoices items={activeItems} disabled={disabled} save={(input,msg)=>void mutate("memory",input,msg)}/>
        {activeItems.filter(m=>m.value==="instruction").map(m=><div key={m.id} className="row learning-pop-custom">
          <span className="ct-cut grow">自定义：{m.label}</span>
          <button type="button" className="ct-minor" disabled={disabled} onClick={()=>void mutate("memory",{action:"undo",id:m.id},"已取消自定义要求")}>撤销</button>
        </div>)}
      </section>
      <section className="learning-pop-section">
        <div className="row spread"><small>常用模板</small>
          {loaded&&<button type="button" className="link" disabled={disabled} onClick={()=>void mutate("learn",{op:"unload"},"已停用当前模板")}>取消启用</button>}
        </div>
        {loaded?<div className="row learning-pop-skill active">
          <Layers size={14}/><span className="ct-cut grow">{loaded.name} · v{loaded.version}</span>
          <span className="learning-badge ok">使用中</span>
        </div>:skills?.length?<div className="learning-pop-skills">
          {skills.slice(0,4).map(s=><button type="button" key={s.digest} className="row learning-pop-skill" disabled={disabled}
            onClick={()=>void mutate("learn",{op:"load",slug:s.slug,version:s.version,digest:s.digest},"已启用模板「"+s.name+"」")}>
            <Layers size={14}/><span className="ct-cut grow">{s.name}</span><small>启用</small>
          </button>)}
        </div>:!bound?<button type="button" className="link learning-pick" disabled={busy} onClick={()=>{setOpen(false);openManager("learn")}}>
          <Layers size={15}/>选择常用模板<ChevronRight size={14}/>
        </button>:<p className="learning-pop-empty">{skills===null?"读取失败，请在管理页重试。":!skills?"正在查找模板…":"确认任务结果后，可以把满意的做法存成常用模板。"}</p>}
      </section>
      <div className="row spread learning-pop-foot">
        <small className="row">{turn?.memory.remote.length?<><Cloud size={13}/>含 {turn.memory.remote.length} 条云端提示</>:<><Monitor size={13}/>默认仅本机</>}</small>
        <button type="button" className="link learning-pop-manage" disabled={busy} onClick={()=>{setOpen(false);openManager("memory")}}>
          管理本会话<ChevronRight size={14}/>
        </button>
      </div>
    </div>}
  </div>
}

// Gentle inline prompt in an active conversation when AI notices a repeated preference.
export function DiscoveryBanner({space,session,preview}:{
  space:string;session:string;preview:Preview
}){
  const {turn,refresh}=preview
  const [busy,setBusy]=useState(false)
  const candidate=turn?.memory.items.find(inferred)
  if(!turn||!candidate)return null

  async function act(keep:boolean){
    if(busy||!turn||!candidate)return
    setBusy(true)
    try{
      const input=keep
        ?{action:"adopt_reference",id:candidate.id}
        :{action:"undo",id:candidate.id}
      const res=await window.harness.projects.learning({space,session,kind:"memory",input:{...input,revision:turn.memory.revision}})
      if(!res?.cancelled)refresh()
    }catch{
      refresh()
    }finally{setBusy(false)}
  }

  return <div className="learning-discovery inline" role="status">
    <Sparkles size={15}/>
    <span className="grow">根据 {candidate.count} 次任务的验收记录，建议「<b>{candidate.label}</b>」。仅在你采纳后生效。</span>
    <button type="button" className="outline" disabled={busy} onClick={()=>void act(true)}>采纳建议</button>
    <button type="button" className="ct-minor" disabled={busy} onClick={()=>void act(false)}>不再参考</button>
  </div>
}

// Shared management core used by both the dedicated "记忆与技能" page and the
// in-context task drawer (LearningSheet).
function LearningWorkbench({scope,mode,onBusy}:{scope:LearningScope;mode:"page"|"drawer";onBusy:(busy:boolean)=>void}){
  const openWork=useOpenWork()
  const {space,session}=scope
  const [tab,select]=useState(scope.tab)
  const [turn,setTurn]=useState<Turn>()
  const [tasks,setTasks]=useState<Source[]>(scope.task?[scope.task]:[])
  const [task,pick]=useState(scope.task?.id)
  const [title,rename]=useState(scope.title??"")
  const [query,find]=useState("")
  const [skills,list]=useState<Skill[]>()
  const [revision,refresh]=useState(0)
  const [instruction,write]=useState(scope.personalNote??"")
  const [proposal,suggest]=useState<Reflection>()
  const [checks,setChecks]=useState<CheckId[]>([])
  const [botMethods,allowMethods]=useState(false)
  const [correction,correct]=useState("")
  const [promptDrafts,setPromptDrafts]=useState<Record<string,string>>({})
  const [advancedOpen,setAdvancedOpen]=useState(false)
  const [busy,wait]=useState(true)
  const [error,warn]=useState("")
  const [notice,tell]=useState("")
  const lock=useRef(false)
  const memory=turn?.memory, loaded=turn?.skill
  const call=(kind:"turn"|"learn"|"memory",input:object)=>window.harness.projects.learning({space,session,kind,input})
  const read=():Promise<Turn>=>call("turn",memory?{cache:memory.cache}:{})
  const search=async(text:string):Promise<Skill[]>=>{
    const result=await call("learn",{op:"search",query:text.trim()})
    return result.items.filter((entry:Skill)=>entry.scripts===false)
  }

  useEffect(()=>{
    let current=true
    wait(true);warn("");tell("")
    allowMethods(false)
    void window.harness.learning?.available().then(state=>{
      if(current)allowMethods(!!state.handoff&&state.bots)
    }).catch(()=>{})
    if(!scope.task){
      void call("learn",{op:"sources"}).then(({items}:{items:Source[]})=>{
        if(current){setTasks(items);pick(items[0]?.id)}
      }).catch(()=>{if(current)warn("无法读取最近验收记录，请从任务详情提炼技能。")})
    }
    void read().then(result=>{if(current)setTurn(result)})
      .catch(()=>{if(current)warn("无法读取会话记忆，请重新打开此会话。")})
      .finally(()=>{if(current)wait(false)})
    return ()=>{current=false}
  },[space,session])

  useEffect(()=>{
    if(proposal)setAdvancedOpen(true)
  },[proposal])

  useEffect(()=>{
    if(tab!=="learn")return
    let current=true
    list(undefined)
    const timer=setTimeout(()=>{
      void search(query).then(result=>{if(current)list(result)})
        .catch(()=>{if(current){list([]);warn("读取本机技能失败，请重新查询。")}})
    },query?200:0)
    return ()=>{current=false;clearTimeout(timer)}
  },[tab,query,revision,space,session])

  async function reflect(){
    if(!memory||lock.current||busy)return
    lock.current=true;onBusy(true);wait(true);warn("");tell("")
    try{
      const response=await openWork("reflect")
      if(response.status!=="closed"){
        warn(response.status==="setup"?"请先在设置中连接 ChatGPT 套餐并选择模型。":"无法打开复盘，请先核对当前会话。")
        return
      }
      if(!response.reflection)return
      // Recheck the original active session before displaying any suggestion.
      setTurn(await read())
      suggest(response.reflection)
      setChecks([])
      tell("复盘建议已带回。可选择写入草稿或为技能增加核对项，尚未保存。")
    }catch{warn("会话已变化，请重新打开记忆与技能。")}
    finally{lock.current=false;onBusy(false);wait(false)}
  }

  async function update(kind:"learn"|"memory",input:object,message:string){
    if(!memory||busy||lock.current)return
    lock.current=true;onBusy(true);wait(true);warn("");tell("")
    try{
      const result=await call(kind,kind==="memory"?{...input,revision:memory.revision}:input)
      if(result.cancelled){
        setTurn(await read())
        tell(kind==="learn"&&"op" in input&&input.op==="draft"?"已取消发布。若重新提炼了当前技能，请重新核对云端提示。":"已取消，本次设置未变更。")
        return
      }
      if(kind==="memory"){
        if("action" in input&&input.action==="note")write("")
        if("action" in input&&input.action==="correct")correct("")
        if("action" in input&&(input.action==="draft_prompt"||input.action==="revoke_prompt")&&"target" in input){
          const prefix=String(input.target)+":"
          setPromptDrafts(prev=>Object.fromEntries(Object.entries(prev).filter(([k])=>!k.startsWith(prefix))))
        }
      }
      if(kind==="learn"&&"op" in input&&input.op==="draft"){
        rename("");find("");setChecks([])
      }
      if(kind==="learn")refresh(n=>n+1)
      setTurn(await read())
      tell(message)
    }catch{
      warn("action" in input&&input.action==="draft_prompt"?"提示未保存。请另写至少 4 个字，不要包含原文、密钥、链接或文件路径。":"请核对会话权限、验收状态和当前版本，再重试。")
      try{setTurn(await read())}catch{setTurn(undefined)}
    }finally{lock.current=false;onBusy(false);wait(false)}
  }

  const save=(input:object,message:string)=>void update("memory",input,message)
  const learn=(input:object,message:string)=>void update("learn",input,message)
  const name=title.trim()
  const valid=/^[\p{L}\p{N} _·（）()-]{0,48}$/u.test(name)
  const prompt=(target:Target)=>{
    const card=memory?.prompts?.[target]
    if(!card)return null
    const key=target+":"+card.source+":"+(card.id??"")
    return <CloudPrompt key={key} target={target} card={card} allowed={!!memory?.remoteAllowed} save={save}
      draft={promptDrafts[key]} onDraft={next=>setPromptDrafts(prev=>{
        if(next===undefined){const copy={...prev};delete copy[key];return copy}
        return {...prev,[key]:next}
      })}/>
  }
  const source=task&&<label>已验收的任务<select className="field" value={task} onChange={e=>{pick(e.target.value);correct("");setChecks([])}}>
    {tasks.map(t=><option key={t.id} value={t.id}>{t.title}</option>)}
  </select></label>

  const activeItems=(memory?.items??[]).filter(m=>!m.pending&&m.state==="current"&&m.quality==="active")
  const inactiveItems=(memory?.items??[]).filter(m=>m.confirmed===true&&(m.state!=="current"||m.quality!=="active"))
  const discovered=(memory?.items??[]).filter(inferred)
  const suggestions=memory?.suggestions
  const decision=suggestions?.decisions.find(d=>d.task===task)
  const proof=(ids:string[])=><details className="learning-history">
    <summary>查看验收依据 · {ids.length} 项</summary>
    {ids.map(id=><p key={id}>{tasks.find(t=>t.id===id)?.title??"已验收任务"} · {id.slice(0,8)}
      <small className="learning-meta">验收记录 {suggestions?.decisions.find(d=>d.task===id)?.review.slice(0,12)}</small>
    </p>)}
  </details>

  const supported:CheckId[]=["order","coverage","duplicates"]
  const checklist=Array.from(new Set([...(proposal?.checks??[]),...botMethods?supported:[]]))
  const skillDraftForm=source&&<form className="learning-card" onSubmit={e=>{
    e.preventDefault()
    if(valid)learn({op:"draft",task,...(name?{name}:{}),...(checks.length?{checks}:{})},"技能已发布。可从已保存的技能中加载。")
  }}>
    <strong>把满意的做法存成常用模板（技能）</strong>
    {source}
    {!!checklist.length&&<div className="learning-checks">
      <strong>{botMethods?tr("lh.checklist"):"复盘建议 · 额外核对项"}</strong>
      <small>{botMethods?tr("lh.checkHint"):"仅将勾选项加入这份模板草案。"}</small>
      {checklist.map(key=><label key={key}><input type="checkbox" checked={checks.includes(key)}
        disabled={!checks.includes(key)&&checks.length>=4}
        onChange={e=>setChecks(e.target.checked?checklist.filter(k=>k===key||checks.includes(k)):checks.filter(k=>k!==key))}/>
        {botMethods&&supported.includes(key)?tr("bm."+key):checkLabels[key]}</label>)}
    </div>}
    <label>模板名称<input className="field" value={title} maxLength={48} onChange={e=>rename(e.target.value)}
      placeholder="起个好记的名字（留空则自动起名）"/></label>
    {!valid&&<p role="alert">名称最多 48 字，可用文字、数字、空格和 - _ · （ ）</p>}
    <div className="row learning-form-foot"><small className="grow">同名保留旧版。保存后启用才会用于当前对话。</small>
      <button className="primary" disabled={!valid}><Sparkles size={15}/>保存为模板</button>
    </div>
  </form>

  const skillListCard=!query&&skills?.length===0&&!error&&!loaded?
    <div className="learning-card learning-empty-card">
      <span><Layers size={24}/></span>
      <strong>把你满意的做法存成「常用模板」</strong>
      <p>{source?"挑一项已完成的任务，把操作步骤存下来，以后一键套用。":"任务确认完成后，点「存为常用模板」即可保存这套做法。"}</p>
      <p>下次遇到同类任务，在「会话偏好」里点一下就能套用。</p>
    </div>:<div className="learning-card learning-list">
    <div className="row spread">
      <strong>已保存的常用模板</strong>
      {loaded&&<button type="button" className="ct-minor" onClick={()=>learn({op:"unload"},"本会话已停用模板。")}>停用当前模板</button>}
    </div>
    <label className="learning-search"><Search size={15}/><input aria-label="查找常用模板" className="field" type="search" value={query} maxLength={64}
      onChange={e=>{warn("");find(e.target.value)}} placeholder="按名称查找常用模板"/></label>
    {skills?.map(({slug,version,digest,name})=><div className="row learning-line" key={digest}>
      <span className="grow learning-item-title">{name} · v{version}</span>
      {digest===loaded?.digest?<span className="learning-badge ok">使用中</span>:
        <button className="outline" onClick={()=>learn({op:"load",slug,version,digest},"已启用到当前对话。")}>套用</button>}
    </div>)}
    {!skills?.length&&<p className="learning-muted">{skills?(query.trim()?"没有找到匹配的模板":"还没有保存的常用模板"):"正在查找…"}</p>}
    <small>模板只保存在这台电脑里作为步骤参考，不会自动运行程序或上传云端。</small>
  </div>

  return <div className={"learning-sheet"+(mode==="page"?" learning-sheet-page":"")} aria-busy={busy}>
    {mode==="drawer"&&<div className="learning-context"><small>{scope.project} · 当前会话 · 默认仅在本机生效</small></div>}
    <div className="row learning-switch">
      {(["memory","learn"] as const).map(k=><button key={k} disabled={busy} aria-pressed={tab===k}
        onClick={()=>{select(k);warn("");tell("")}}>{k==="memory"?"会话记忆":"常用模板"}</button>)}
    </div>
    {error&&<p className="ct-ref-warning" role="alert">{error}</p>}
    {notice&&<p role="status">{notice}</p>}
    <LocalLearning space={space} session={session} project={scope.project} task={task} handoffTo={scope.handoff}/>
    {!turn&&busy&&<p className="learning-muted">正在读取本机记忆与技能…</p>}
    {memory&&<fieldset disabled={busy}>
      {tab==="memory"?<>
        {!!memory.remote.length&&<details className="learning-history">
          <summary>已授权的云端提示 · {memory.remote.length} 条</summary>
          <pre>{memory.remote.join("\n")}</pre>
        </details>}
        {suggestions&&<div className="row spread">
          <strong>改进建议</strong>
          <button type="button" className="ct-minor" onClick={()=>save({action:"suggestions",enabled:!suggestions.enabled},
            suggestions.enabled?"已关闭建议，原有反馈和已采纳的偏好保留。":"已开启本会话建议。")}>
            {suggestions.enabled?"关闭建议":"开启建议"}</button>
        </div>}
        {suggestions?.enabled&&!discovered.length&&!suggestions.skills.length&&
          <small>暂无待审核建议。不同任务中重复的纠正和同版技能反馈会在这里汇总。</small>}
        {!!discovered.length&&<div className="learning-discovery">
          <strong><Sparkles size={15}/> 待审核偏好</strong>
          {discovered.map(m=><div className="row learning-line" key={m.id}>
            <div className="grow"><b>{m.label}</b>{proof(m.sources??[])}</div>
            <button type="button" className="primary" onClick={()=>save({action:"adopt_reference",id:m.id},
              "已采纳，仅在当前会话本机参考。")}>采纳建议</button>
            <button type="button" className="ct-minor" onClick={()=>save({action:"undo",id:m.id},"已撤销，不会自动恢复。")}>不再参考</button>
          </div>)}
        </div>}
        {suggestions?.skills.map(({skill,tasks:ids})=><div className="learning-discovery" key={skill.digest}>
          <strong>建议复核技能 · {skill.name} v{skill.version}</strong>
          <span>{ids.length} 个已验收任务标记了这个版本。技能和授权保持不变。</span>
          <small title={skill.digest}>版本摘要 {skill.digest.slice(0,12)}</small>
          {proof(ids)}
          {ids.some(id=>tasks.some(t=>t.id===id))&&<button type="button" className="outline" onClick={()=>{
            pick(ids.find(id=>tasks.some(t=>t.id===id)));rename(skill.name);correct("");setChecks([]);select("learn")
            tell("请核对来源和名称。新版本需要单独确认发布。")
          }}>查看提炼选项</button>}
        </div>)}

        <section className="learning-card learning-list">
          <div className="row spread">
            <strong>正在生效的习惯</strong>
            <small>{memory.remote.length?"含 "+memory.remote.length+" 条云端授权":"仅在本机生效"}</small>
          </div>
          <PersonalDefaults values={memory.personal}/>
          {activeItems.length?activeItems.map(m=>{
            const tone=memory.remote.includes(m.label)?"accent":"ok"
            const status=memory.remote.includes(m.label)?"云端可用":"仅本机"
            return <div className="row learning-line" key={m.id}>
              <span className="grow">
                <span className="learning-item-title">{m.label}</span>
                <small className="learning-meta">
                  <span>{m.origin==="explicit_default"?"我指定的":"已采纳 · "+m.count+" 次验收"}</span>
                  <span className={"learning-badge "+tone}>{status}</span>
                </small>
              </span>
              {memory.remoteAllowed&&m.origin==="explicit_default"&&m.value!=="instruction"&&
                <button type="button" className="ct-minor" onClick={()=>save({action:"set",value:m.value,remote:!memory.remote.includes(m.label)},
                  memory.remote.includes(m.label)?"已改为仅在本机使用。":"已允许当前会话的云端模型参考。")}>
                  {memory.remote.includes(m.label)?"改为仅本机":"允许云端参考"}
                </button>}
              {m.value==="instruction"&&<button className="ct-minor" onClick={()=>write(m.label)}>{m.origin==="explicit_default"?"编辑":"采纳编辑"}</button>}
              <button className="ct-minor" onClick={()=>save({action:"undo",id:m.id},"已撤销，不会自动恢复。")}><Undo2 size={14}/>撤销</button>
            </div>
          }):!memory.personal?.length&&<p className="learning-muted">这个会话还没有单独设置偏好。</p>}
          {loaded?.scripts===false&&<div className="row learning-active-skill">
            <Layers size={14}/><span>当前会话已启用技能：<b>{loaded.name}</b> v{loaded.version}</span>
          </div>}
        </section>

        <div className="learning-card">
          <strong>快捷风格与补充要求</strong>
          <small className="learning-card-hint">每组最多选一项，再次点击可撤销。</small>
          <StyleChoices items={activeItems} save={save}/>
          <form className="learning-note-form" onSubmit={e=>{e.preventDefault()
            if(validText(instruction))save({action:"note",text:instruction.trim()},"偏好已保存，仅在本机使用。")
          }}>
            {scope.personalNote&&instruction===scope.personalNote&&<small>来自个人记忆。保存后仅更新本会话的本机偏好，个人空间原文保持不变。</small>}
            <label>本机偏好<input className="field" autoFocus={!!scope.personalNote} value={instruction} autoComplete="off" onChange={e=>write(e.target.value)}
              placeholder="比如：先用一句话给结论，再按步骤写清楚"/></label>
            <div className="row learning-form-foot"><small className="grow">{instruction.trim()&&!validText(instruction)?"内容过长，请缩短到 240 字、720 字节以内。":"最多 240 字，会替换上一条自定义要求。"}</small>
              <button className="primary" disabled={!validText(instruction)}>保存本机偏好</button></div>
          </form>
        </div>

        {source&&<div className="learning-card">
          <strong>告诉 AI 下次怎么改进</strong>
          {source}
          <div className="row learning-form-foot">
            <small className="grow">这次结果对不对胃口？</small>
            {[true,false].map(positive=><button key={String(positive)} className="outline" aria-pressed={decision?.vote===positive}
              onClick={()=>save({action:"feedback",task,positive},"已记录反馈。")}>{positive?"👍 挺好用":"👎 需改进"}</button>)}
            {decision?.vote!=null&&<button type="button" className="ct-minor" onClick={()=>save({action:"withdraw_feedback",task},"已撤回结果反馈。")}>撤回反馈</button>}
          </div>
          {decision?.skill&&<div className="row learning-form-foot">
            <small className="grow">本次使用 · {decision.skill.name} v{decision.skill.version}</small>
            <button type="button" className="outline" onClick={()=>save({action:"skill_feedback",task,
              digest:decision.skill!.digest,flagged:!decision.flagged},decision.flagged?"已撤回技能反馈。":"已记录此版本的复核建议。")}>
              {decision.flagged?"撤回技能反馈":"此版本需要复核"}</button>
          </div>}
          <form className="learning-correction" onSubmit={e=>{e.preventDefault()
            if(validText(correction))save({action:"correct",task,text:correction.trim()},"已记录纠正。重复要求将生成待审核建议。")
          }}>
            <label>下次应该怎么做？<input className="field" autoComplete="off" value={correction} onChange={e=>correct(e.target.value)}
              placeholder="比如：先按日期排序，再把延期事项标出来"/></label>
            <small>{decision?.corrected?"此任务已有纠正，再次记录将替换原意见。":"每个任务只计一次。"}采纳后才在本会话本机参考。</small>
            <div className="row learning-form-foot">
              <button type="button" className="ct-minor" onClick={()=>save({action:"correct",task,text:""},"已撤回这项任务的纠正。")}>撤回纠正</button>
              <button className="outline" disabled={!validText(correction)||[...correction.trim()].length<4}>记录纠正</button>
            </div>
          </form>
        </div>}

        {!!inactiveItems.length&&<details className="learning-history">
          <summary>已撤销或暂停的习惯 · {inactiveItems.length} 条</summary>
          <div className="learning-history-body">
            {inactiveItems.map(m=>{
              const active=m.state==="current"
              const status=!active?(m.state==="suppressed"?"已撤销":"已失效"):m.quality==="quarantined"?"暂停使用":"已降权"
              return <div className="row learning-line" key={m.id}>
                <span className="grow">
                  <span className="learning-item-title">{m.label}</span>
                  <small className="learning-meta"><span className={"learning-badge "+(active?"warn":"muted")}>{status}</span></small>
                </span>
                {m.restorable===true&&<button className="ct-minor" onClick={()=>save({action:"restore",id:m.id},"已恢复为本机偏好。")}>恢复</button>}
              </div>
            })}
          </div>
        </details>}
      </>:<>
        {scope.task||scope.title!==undefined?<>{skillDraftForm}{skillListCard}</>:<>{skillListCard}{skillDraftForm}</>}
        {loaded&&<details className="learning-history"><summary>当前技能 · {loaded.name} v{loaded.version}</summary><pre>{loaded.body}</pre></details>}
      </>}

      <details className="learning-advanced" open={advancedOpen} onToggle={e=>setAdvancedOpen(e.currentTarget.open)}>
        <summary>{tab==="memory"?"学习方式与 AI 复盘":"AI 复盘"}{memory.prompts[tab==="memory"?"preference":"skill"]&&" · 云端提示"}</summary>
        <div className="learning-advanced-body">
          {prompt(tab==="memory"?"preference":"skill")}
          <section className="learning-card learning-reflect">
            <div className="row spread"><strong>AI 复盘</strong>
              <button type="button" className="outline" onClick={()=>void reflect()}><Sparkles size={14}/>用 ChatGPT 复盘</button>
            </div>
            <small>手写一段脱敏案例让 ChatGPT 帮忙找规律，原文与本地记录不上传。</small>
            {proposal&&<>
              <p>{proposal.cause}</p>
              <p className="learning-review">{proposal.preference}</p>
              <div className="row learning-form-foot">
                <button type="button" className="outline" disabled={!!instruction.trim()&&instruction!==proposal.preference}
                  onClick={()=>{write(proposal.preference);select("memory");tell("请核对上方本机偏好，保存后才会生效。")}}>填入本机偏好</button>
                <button type="button" className="ct-minor" onClick={()=>{select("learn");tell("")}}>查看技能核对项</button>
                <button type="button" className="ct-minor" onClick={()=>{suggest(undefined);setChecks([]);tell("")}}>收起建议</button>
              </div>
            </>}
          </section>
          {tab==="memory"&&<div className="learning-card">
            <label>学习方式<select className="field" value={memory.mode}
              onChange={e=>save({action:"mode",mode:e.target.value},"学习方式已更新。")}>
              <option value="hybrid">自动记住常见习惯</option>
              <option value="deep_dialectic">多次确认后再记住（更谨慎）</option>
            </select></label>
          </div>}
          {!!memory.summary?.trim()&&<details className="learning-summary-raw">
            <summary>查看近期任务摘要</summary>
            <pre>{memory.summary}</pre>
          </details>}
        </div>
      </details>
    </fieldset>}
  </div>
}

export function LearningPage({scope,back,onBusy}:{scope:LearningScope;back:()=>void;onBusy:(busy:boolean)=>void}){
  return <section className="ct-start">
    <div className="learning-page">
      <button className="ct-minor learning-back" onClick={back}><ArrowLeft size={15}/>返回当前会话</button>
      <div className="row spread learning-page-head">
        <p className="learning-page-sub">这里的调整只用于当前会话。个人默认值在左下角「个人空间」管理。</p>
        <span className="learning-scope-pill">{scope.project} · 当前会话</span>
      </div>
      <LearningWorkbench scope={scope} mode="page" onBusy={onBusy}/>
    </div>
  </section>
}

export function LearningSheet({scope,close}:{scope:LearningScope;close:()=>void}){
  const saving=useRef(false)
  return <Sheet title="记忆与技能" variant="drawer" close={()=>{if(!saving.current)close()}}>
    <LearningWorkbench scope={scope} mode="drawer" onBusy={active=>{saving.current=active}}/>
  </Sheet>
}
