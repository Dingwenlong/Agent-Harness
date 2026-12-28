import {text as tr,uiLocale,uiStatus} from "../../../shared/uiLocale"
import React,{useEffect,useLayoutEffect,useRef,useState} from "react"
import {useOverlayTitle} from "../../shell/shell"
import {labels} from "../../shell/centaurus"
import {Activity,ArrowLeft,ArrowUpRight,CheckCircle2,ChevronLeft,ChevronRight,Circle,CircleAlert,Clock3,CodeXml,FileText,Folder,RefreshCw,Search,X} from "lucide-react"
import type {ConsoleDetail,ConsoleError,ConsoleFilter,ConsolePage,ConsoleRow,ConsoleStep} from "../../../shared/agentConsole"
import {outcomes,stages,stateText} from "../../../shared/agentConsole"
import type {Project,TaskDetail} from "../../../shared/projectTasks"
import {DispatchButton} from "./dispatch"
import {useBotActivity} from "../bots/botRail"
import {consoleWork} from "../bots/botStatus"
import "./agentConsole.css"

const api=window.harness.projects.console
const groups={all:"common.all",active:"console.active",attention:"console.attention",acceptance:"task.acceptance",ended:"task.ended"}
const messages:Record<ConsoleRow["stage"],string>={
  receipt:"模型请求已发出，等待原请求的回执。",running:"已记录执行开始，刷新可核对后续步骤。",queued:"任务已入队，尚未开始执行。",
  approval:"原授权已过期或需要重新确认。请在原任务核对授权范围。",editing:"目标正在编辑，下一步暂缓执行。",
  pausing:"已停止派发新步骤，正在等待本次执行回执。",paused:"已暂停派发，原授权时限仍在计算。",reconcile:"执行方或动作回执暂时无法确认。请核对原任务，避免重复提交。",
  awaiting_takeover:"原执行端已断开。需本人核对并接管后才能继续，解除暂停不会启动任务。",
  failed:"执行未完成。请查看失败步骤和剩余尝试次数。",blocked:"任务已受阻，请打开原任务核对原因。",
  invalidated:"上游成果已撤回或引用失效，暂时无法沿用。",acceptance:"成果已生成，请在原任务中核对并决定是否收下。",ended:"任务已结束。",
}
const errors:Record<ConsoleError,string>={
  changed:"快照已过期，请刷新当前项目。",denied:"无法确认项目或来源权限，已清空本次记录。",
  timeout:"读取超时，暂时无法确认进度。任务仍按原授权处理。",unavailable:"无法读取项目进度，请刷新或重新打开应用。",
}
const initial:ConsoleFilter={group:"all",mode:"all",query:""}
const clock=()=>new Intl.DateTimeFormat(uiLocale(),{month:"2-digit",day:"2-digit",hour:"2-digit",minute:"2-digit",second:"2-digit",hour12:false})
const stamp=(value:number)=>clock().format(value)
const label=(row:ConsoleRow)=>row.withdrawn?"验收已撤回":row.stage==="ended"?outcomes[row.outcome]:stages[row.stage]
const status=(row:ConsoleRow)=>row.failure??(row.invalidated?messages.invalidated:row.withdrawn?"已撤回验收，成果不可复用。":messages[row.stage])
function Step({step}:{step:ConsoleStep}){
  const Icon=step.state==="completed"?CheckCircle2:step.state==="failed"?CircleAlert:step.state==="queued"?Circle:Clock3
  return <li data-state={step.state}>
    <Icon size={17}/>
    <div><b>{step.name}</b>
      <span>第 {step.ordinal} 步{step.dependency?" · 依赖第 "+step.dependency+" 步":""}
        {step.version==="1.0.0"?" · v"+step.version:""}{step.verifiedOutput?" · 有输出摘要":""}</span>
    </div>
    <span>{stateText(step.state)}</span>
  </li>
}

function Inspection({row,detail,back,open,loading,recheck,confirming}:{
  confirming:React.RefObject<boolean>
  row:ConsoleRow;detail?:ConsoleDetail;recheck:()=>void;back:()=>void;open?:()=>void;loading:boolean
}){
  const usage=detail?.usage
  const close=useRef<HTMLButtonElement>(null)
  useEffect(()=>{close.current?.focus({preventScroll:true})},[])
  return <aside className="ac-detail" aria-label={tr("console.detail")} onKeyDown={e=>{if(e.key==="Escape")back()}}>
    <div className="ac-tools"><b>{tr("console.detail")}</b><span className="grow"/>
      <button ref={close} className="ct-minor" aria-label={tr("console.close")} onClick={back}><X size={16}/></button>
    </div>
    <h2>{row.title}</h2>
    <div className="ac-meta">任务修订 {row.revision} · 第 {row.attempt} 版 · 责任角色未提供</div>
    <div className="ac-note" data-group={row.group}>
      <b>{uiStatus(label(row))}</b>
      <p>{status(row)}</p>
      {detail?.dispatch&&<DispatchButton key={detail.dispatch.action} action={detail.dispatch} disabled={loading} confirming={confirming} recheck={recheck}/>}
    </div>
    {detail&&usage?<React.Fragment>
      <h3>执行过程</h3>
      {detail.steps.length?<ol>{detail.steps.map((step,i)=><Step key={i} step={step}/>)}</ol>:<p>未提供独立步骤记录。</p>}
      <h3>交付与证据</h3>
      {detail.evidence.length?detail.evidence.map((item,i)=><div className="ac-proof" key={i}>
        <FileText size={16}/><div><b>{item.kind} · v{item.version}</b>
          <span>第 {item.attempt} 版任务 · {item.complete?"已核对来源":"历史依据不全"}{item.usable?" · 可复用":""}</span>
          <code title={"SHA-256 "+item.digest}>SHA-256 {item.digest.slice(0,16)}…</code></div>
      </div>):<p>暂未记录可核对的交付版本。</p>}
      <dl><dt>验收结论</dt><dd>{row.withdrawn?"已撤回":outcomes[row.outcome]}</dd>
        {detail.decision>0&&<><dt>评价修订</dt><dd>{detail.decision}</dd></>}
        {detail.policy!=null&&<><dt>执行规则修订</dt><dd>{detail.policy}</dd></>}
      </dl>
      <h3>调用与用量</h3>
      <dl>
        {usage.attempts!=null&&<><dt>任务尝试</dt><dd>{usage.attempts} / {usage.limit??"未知"}</dd></>}
        {usage.reserved!=null&&<><dt>本机模型额度占用</dt><dd>{usage.reserved} / {usage.modelLimit??"未知"}</dd></>}
        {usage.requests!=null&&<><dt>套餐追加请求</dt><dd>{usage.requests} / {usage.modelLimit||"未知"}</dd>
          <dt>计划动作记录</dt><dd>{usage.actions}</dd></>}
        <dt>Token、费用与余额</dt><dd>未知</dd>
      </dl>
      {open?<button className="primary" onClick={open} disabled={loading}>打开原任务<ArrowUpRight size={15}/></button>:
        <p>返回执行页后可查看当前计划。</p>}
    </React.Fragment>:<p role="status">正在核对执行记录…</p>}
  </aside>
}

export function AgentConsole({project,projects,switchProject,busy,open,close}:{
  project:Project;projects:Project[];switchProject?:(space:string)=>Promise<boolean>;busy?:boolean
  open?:(task:TaskDetail)=>void;close?:()=>void
}){
  useOverlayTitle(close?labels.console:undefined)
  const [page,setPage]=useState<ConsolePage>()
  const [filter,setFilter]=useState<ConsoleFilter>(initial)
  const [query,setQuery]=useState("")
  const [position,select]=useState<number>()
  const selected=position===undefined?undefined:page?.rows[position]
  const [inspection,inspect]=useState<{row:ConsoleRow;detail:ConsoleDetail}>()
  const [pending,wait]=useState<"page"|"detail"|"switch"|"idle">("page")
  const loading=pending!=="idle"
  const [error,fail]=useState<ConsoleError>()
  const [changed,notify]=useState(false)
  const [stream,subscribed]=useState<string>()
  const [offline,disconnect]=useState(false)
  const blocked=offline||pending==="switch"
  const seq=useRef(0)
  // A refresh retires the previous subscription before React swaps its rows.
  // Its delayed subscribe ACK is not a reset of the replacement snapshot.
  const watchGeneration=useRef(0)
  const disconnected=useRef(false)
  const confirming=useRef(false)
  const origin=useRef<HTMLButtonElement|null>(null)
  const reset=()=>{
    seq.current++
    watchGeneration.current++
    select(undefined);inspect(undefined);setPage(undefined)
    origin.current=null
  }
  function clear(reason:ConsoleError){
    reset();fail(reason);wait("idle");notify(false)
    setFilter(initial);setQuery("")
    void api.close().catch(()=>{})
  }
  async function load(next:ConsoleFilter,cursor:string|null=null,restart=false,until=performance.now()+8000){
    if(disconnected.current)return
    watchGeneration.current++
    // Only the host-issued cursor for this page can preserve its rows and
    // detail. A stale snapshot must be cleared before requesting page one.
    if(!page||cursor!==page.current)reset()
    setFilter(next);wait("page");fail(undefined);notify(restart)
    const request=++seq.current
    try{
      const result=await api.snapshot({space:project.id,filter:next,cursor})
      if(request!==seq.current)return
      if("error" in result){
        // A worker can settle while a fresh snapshot is being assembled.
        // Retry only the read, and only while this request still owns the view.
        if(result.error==="changed"&&performance.now()<until){
          reset()
          const retry=seq.current
          await new Promise(resolve=>setTimeout(resolve,80))
          if(seq.current===retry)void load(next,null,true,until)
          return
        }
        clear(result.error);return
      }
      setPage(result.ok);wait("idle")
    }catch{if(request===seq.current)clear("unavailable")}
  }
  const refresh=()=>load(filter,page?.current)
  async function changeProject(space:string){
    if(!switchProject||blocked||busy||space===project.id)return
    reset();setQuery("");setFilter(initial);wait("switch");fail(undefined);notify(false)
    const request=seq.current
    void api.close().catch(()=>{})
    let switched=false
    try{switched=await switchProject(space)}
    catch{switched=false}
    finally{
      // On success the new keyed console mounts. A refused or failed change
      // leaves this instance responsible for reauthorizing the old project.
      if(!switched&&request===seq.current)void load(initial)
    }
  }
  function back(){
    if(pending==="detail"){seq.current++;wait("idle")}
    select(undefined);inspect(undefined)
    origin.current?.focus({preventScroll:true})
  }
  async function read(index:number,navigate=false){
    if(!page||disconnected.current||loading)return
    const request=++seq.current
    const target={snapshot:page.snapshot,ref:page.rows[index].ref}
    if(!navigate&&index!==position){select(index);inspect(undefined)}
    wait("detail")
    try{
      const result=navigate?await api.openTask(target):await api.detail(target)
      if(request!==seq.current)return
      if("error" in result){
        if(result.error==="changed"&&result.progress)return void load(filter,page.current)
        if(result.error==="changed")return void load(filter,null,true)
        clear(result.error);return
      }
      wait("idle")
      if("session" in result.ok){
        if(result.ok.space!==project.id){clear("denied");return}
        open?.(result.ok)
      }else inspect({row:page.rows[index],detail:result.ok})
    }catch{if(request===seq.current)clear("unavailable")}
  }
  const locale=uiLocale()
  useBotActivity(React.useMemo(()=>({
    space:project.id,scope:project.name+" · "+tr("bot.page"),unavailable:!page||offline||!!error,
    rows:page?.rows.map((row,i)=>consoleWork(row,loading?undefined:()=>void read(i)))??[],
  }),[project.id,project.name,page,offline,error,loading,position,locale]))
  const received=React.useEffectEvent((snapshot:string,resetPage:boolean)=>{
    if(disconnected.current||page?.snapshot!==snapshot||pending==="switch")return
    if(resetPage){
      // Invalidate immediately. Give a burst of commits one short read window
      // and suppress duplicate reset/ACK callbacks from the retired subscription.
      reset();wait("page")
      const request=seq.current
      setTimeout(()=>{if(request===seq.current)void load(filter,null,true)},65)
      return
    }
    if(pending==="page")return
    // Keep the last verified header and evidence together until the
    // replacement detail is ready. A real reset still clears both above.
    void load(filter,page.current)
  })
  const recheck=React.useEffectEvent(()=>{
    if(position!==undefined&&!loading&&page?.rows[position]&&
       inspection?.row.ref!==page.rows[position].ref)void read(position)
  })
  useLayoutEffect(()=>{
    if(!page?.live){if(page)recheck();return}
    let active=true
    const generation=watchGeneration.current
    void api.watch(page.snapshot).then(ok=>{
      if(!active||watchGeneration.current!==generation)return
      if(ok){subscribed(page.snapshot);recheck()}
      else received(page.snapshot,true)
    }).catch(()=>{if(active&&watchGeneration.current===generation)clear("unavailable")})
    return ()=>{active=false}
  },[page])
  const focus=React.useEffectEvent(()=>{if(!loading&&!confirming.current)void refresh()})
  useLayoutEffect(()=>{
    disconnected.current=false
    const updates=api.onUpdate(received)
    const off=api.onDisconnect(()=>{disconnected.current=true;clear("unavailable");disconnect(true)})
    window.addEventListener("focus",focus)
    void load(initial)
    return ()=>{
      seq.current++;off();updates();window.removeEventListener("focus",focus)
      void api.close().catch(()=>{})
    }
  },[project.id])
  useEffect(()=>{
    if(!page||page.live)return
    const timer=setTimeout(()=>clear("changed"),120000)
    return ()=>clearTimeout(timer)
  },[page])
  const update=(patch:Partial<ConsoleFilter>)=>void load({...filter,...patch,query:query.trim()})
  const empty=!!filter.query||filter.group!=="all"||filter.mode!=="all"
  return <section className="agent-console" aria-label={tr("console.progress")} data-selected={!!selected} aria-busy={loading}>
    <div className="ac-list">
      <div className="ac-head">
        <div className="ac-tools ac-context">
          {close&&<button className="outline" onClick={close}><ArrowLeft size={15}/>返回执行</button>}
          <Folder size={15}/>
          {switchProject?<select aria-label={tr("console.project")} value={project.id} disabled={blocked||busy}
            onChange={e=>void changeProject(e.target.value)}>
            {projects.map(p=><option value={p.id} key={p.id}>{p.name}</option>)}</select>:project.name}
          <span className="grow"/>
          <span role="status">{pending==="switch"?tr("console.switching"):pending==="page"?tr("console.refreshing"):page&&((stream===page.snapshot?tr("console.live"):"")+tr("console.checked",{time:stamp(page.at)}))}{changed&&!loading?" · "+tr("console.changed"):""}</span>
          <button className="outline" disabled={loading||offline} onClick={()=>void refresh()}><RefreshCw size={15}/>{tr("common.refresh")}</button>
        </div>
        <div className="ac-tabs" role="group" aria-label={tr("console.groups")}>
          {(Object.keys(groups) as ConsoleFilter["group"][]).map(k=>
            <button key={k} aria-pressed={filter.group===k} disabled={blocked} onClick={()=>update({group:k})}>
              {tr(groups[k])}{page&&<span>{page.counts[k]}</span>}
            </button>)}
        </div>
        <form className="ac-tools" onSubmit={e=>{e.preventDefault();update({})}}>
          <label className="ac-search"><Search size={16}/><input type="search" aria-label={tr("console.searchTitle")} placeholder={tr("console.placeholder")} maxLength={48}
            disabled={blocked} value={query} onChange={e=>{setQuery(e.target.value);if(!e.target.value&&filter.query)void load({...filter,query:""})}}/>
            <button type="submit" disabled={blocked}>{tr("console.search")}</button></label>
          <select aria-label={tr("console.mode")} value={filter.mode} disabled={blocked} onChange={e=>update({mode:e.target.value as ConsoleFilter["mode"]})}>
            <option value="all">{tr("console.modes")}</option><option value="work">{tr("task.work")}</option><option value="coding">{tr("task.coding")}</option>
          </select>
        </form>
      </div>
      {error?<div className="ac-empty" role="alert"><CircleAlert/>{offline?"本机服务已断开，已清空进度。请重新打开应用。":errors[error]}</div>:
      page&&<div className="ac-rows" key={page.offset}>
        {!page.rows.length?<div className="ac-empty"><Activity/><b>{empty?tr("console.none"):tr("console.empty")}</b>
          {empty?<button className="link" onClick={()=>{setQuery("");void load(initial)}}>{tr("task.clear")}</button>:<span>{tr("console.hint")}</span>}</div>:
        <><div className="ac-sort">{tr("console.sort")}</div>
          {page.rows.map((row,index)=>{
            const Icon=row.mode==="coding"?CodeXml:FileText
            return <button className="ac-row" key={index} aria-pressed={index===position}
              onClick={e=>{origin.current=e.currentTarget;void read(index)}} disabled={loading}>
              <span className="ac-icon"><Icon size={18}/></span>
              <span className="ac-name"><b className="ct-cut">{row.title}</b>
                <span className="ct-cut">{row.failure??(row.latest?row.latest.name+(row.latest.state==="completed"&&row.total!=null?"":" · "+uiStatus(stateText(row.latest.state))):messages[row.stage])}
                  {row.total!=null&&" · "+tr("console.done",{done:row.done!,total:row.total})}</span>
              </span>
              <span className="ac-end"><span className="ac-label" data-group={row.group} data-stage={row.stage}>{uiStatus(label(row))}</span>
                <time>{stamp(row.created)}</time></span>
              <ChevronRight size={15}/>
            </button>
          })}</>}
      </div>}
      {page&&(page.previous||page.next)&&<div className="ac-pages">
        <button disabled={!page.previous||loading} onClick={()=>void load(filter,page.previous)}><ChevronLeft size={15}/>{tr("console.previous")}</button>
        {page.offset+1}–{page.offset+page.rows.length} / {page.counts[filter.group]}
        <button disabled={!page.next||loading} onClick={()=>void load(filter,page.next)}>{tr("console.next")}<ChevronRight size={15}/></button>
      </div>}
    </div>
    {selected&&position!==undefined&&<Inspection key={position} confirming={confirming} row={inspection?.row??selected} detail={inspection?.detail} loading={loading} back={back} recheck={()=>{
        if(!page?.live)void refresh()
        else if(page?.rows[position])void read(position)
      }}
      open={open?()=>void read(position,true):undefined}/>}
  </section>
}
