import React,{useEffect,useLayoutEffect,useMemo,useRef,useState} from "react"
import {ArrowLeft,ArrowRight,ChevronLeft,ChevronRight,FileText,ListChecks,MonitorCog,RefreshCw,Search,X} from "lucide-react"
import {text as tr,uiLocale,uiNumber} from "../../../shared/uiLocale"
import type {ConsoleError} from "../../../shared/agentConsole"
import type {Project} from "../../../shared/projectTasks"
import type {CenterPage,CenterQuery,CenterRow,CenterTarget} from "../../../shared/taskCenter"
import {useOverlayTitle} from "../../shell/shell"
import {useBotActivity} from "../bots/botRail"
import {centerWork,memberWork} from "../bots/botStatus"
import "./taskCenter.css"
import {DispatchButton} from "./dispatch"

export type CenterPosition={query:CenterQuery;scroll:number}
type Props={
  project:Project
  back?:()=>void
  open?:(target:CenterTarget)=>Promise<void>
  badge?:(count:number)=>void
  restore:React.MutableRefObject<CenterPosition|undefined>
}
const api=window.harness.projects.center
const subscriptions=window.harness.projects.console
const groups={all:"common.all",attention:"console.attention",acceptance:"task.acceptance",active:"console.active",ended:"task.ended"}
// A compatibility filter describes the original record, independently of
// today's group or stage. Keep this mapping exhaustive as old statuses evolve.
const legacyLabels:Record<NonNullable<CenterQuery["legacyStatus"]>,string>={
  pending:"task.pending",accepted:"task.finished",rejected:"task.rejected",revoked:"task.revoked",
  partial:"task.failedReview",blocked:"task.stuck",stale:"task.reconcile",invalidated:"task.invalidated",
  processing:"task.wait",closed:"task.closed",run_running:"task.progress",run_stopping:"task.stopping",
  run_delivered:"task.modelApproved",run_failed:"task.halted",run_interrupted:"task.unexpected",
  run_cancelled:"task.stopped",run_rejected:"task.reviewFailed",withdrawn:"task.revoked",needs_review:"task.needsReview",
  paused:"task.paused",receipt:"task.receipt",cancelled:"task.cancelled",queued:"task.scheduled",
  running:"task.running",waiting_approval:"task.auth",failed:"task.error",plan:"center.plan",
}
const stages:Record<string,string>={
  receipt:"task.receipt",running:"task.running",queued:"task.scheduled",approval:"task.auth",editing:"task.editing",
  pausing:"task.pausing",paused:"task.paused",awaiting_takeover:"task.takeover",reconcile:"task.needsReview",
  failed:"task.error",invalidated:"task.invalidated",acceptance:"task.acceptance",ended:"task.ended",
  needs_review:"task.needsReview",plan:"center.plan",pending:"task.acceptance",accepted:"task.finished",
  rejected:"task.rejected",revoked:"task.revoked",partial:"task.partial",stale:"task.reconcile",closed:"task.closed",
  processing:"task.wait",run_failed:"task.halted",run_interrupted:"task.unexpected",run_cancelled:"task.stopped",
  run_rejected:"task.reviewFailed",run_stopping:"task.stopping",
}
const decisions:Record<string,string>={
  accepted:"task.passed",partial:"task.failedReview",rejected:"task.rejected",inconclusive:"task.unclear",cancelled:"task.cancelled",
}
function status(row:CenterRow){
  if(row.withdrawn)return tr("task.revoked")
  if(row.stage==="blocked")return tr(row.kind==="mode"?"task.blocked":"task.stuck")
  if(row.stage==="ended")return tr(decisions[row.outcome]??"task.ended")
  return tr(stages[row.stage]??"task.needsReview")
}
function subtitle(row:CenterRow){
  const steps=row.group==="active"&&row.done!=null?
    row.total?tr("bot.steps",{done:row.done,total:row.total}):row.done?tr("bot.completed",{done:row.done}):"":null
  const source=row.removed?tr("task.removed"):row.sourceLabel
  const member=row.botRef&&/^[0-9a-f]{32}$/.test(row.botRef)&&row.botLabel?.trim()&&
    [...row.botLabel].length<=64&&!/[\p{Cc}\p{Cs}]/u.test(row.botLabel)?
    tr("center.assigned",{name:row.botLabel}):tr("center.assignee")
  return [row.projectLabel,source,steps,row.invalidated&&row.stage!=="invalidated"?tr("task.stale"):null,member].filter(Boolean).join(" · ")
}
const segment=(row:CenterRow)=>row.group==="active"||row.group==="ended"?row.group:"handle"
function Row({row,open,busy}:{row:CenterRow;open?:()=>void;busy:boolean}){
  const Icon=row.kind==="plan"?ListChecks:row.mode==="coding"?MonitorCog:FileText
  const passed=row.outcome==="accepted"&&!row.invalidated&&!row.withdrawn
  const when=row.created!==null&&Number.isFinite(new Date(row.created).getTime())?
    new Intl.DateTimeFormat(uiLocale(),{month:"2-digit",day:"2-digit",hour:"2-digit",minute:"2-digit",hour12:false}).format(row.created):
    tr("center.unknownTime")
  const next=row.group==="active"?"center.progress":row.group==="acceptance"?"center.results":
    row.stage==="plan"||row.stage==="approval"?"center.checkPlan":"center.check"
  const sub=subtitle(row)
  return <button type="button" className="tc-line" data-kind={row.kind} data-group={row.group} data-stage={row.stage}
    data-passed={passed} aria-disabled={!open||busy} onClick={busy?undefined:open}>
    <span className="tc-icon"><Icon size={17} aria-hidden="true"/></span>
    <span className="tc-info"><b title={row.title}>{row.title}</b><small title={sub}>{sub}</small></span>
    <span className="tc-state">{status(row)}</span>
    {row.group==="ended"||!open?
      <time className="tc-extra" title={tr("center.created",{time:when})}>{when}</time>:
      <span className="tc-extra">{tr(next)}</span>}
    {open&&<ArrowRight size={15} aria-hidden="true"/>}
  </button>
}

function scopeParts(scope:string,scopes:CenterPage["scopes"]){
  if(scope==="conversation"||scope==="removed")return {project:"all",source:scope}
  const board=scopes.find(s=>s.kind==="board"&&s.ref===scope)
  if(board)return {project:board.projectRef,source:board.ref}
  const [project,source="all"]=scope.split("/")
  return {project,source}
}
function filters(scope:string):CenterQuery{
  return {scope,mode:"all",query:"",group:"all",legacyStatus:null,cursor:null}
}

export function TaskCenter({project,back,open,badge,restore}:Props){
  useOverlayTitle(back?tr("center.title"):undefined)
  const start=back?project.centerRef??"":"all"
  const [query,setQuery]=useState(()=>filters(start))
  const [text,setText]=useState("")
  const [composing,setComposing]=useState(false)
  const [page,setPage]=useState<CenterPage>()
  const [model,setModel]=useState<{ref:string;target:CenterTarget}>()
  const confirming=useRef(false)
  const [live,stream]=useState<string>()
  const [error,fail]=useState<ConsoleError|"offline">()
  const [changed,note]=useState(false)
  const [busy,wait]=useState(true)
  const content=useRef<HTMLDivElement>(null)
  const request=useRef(0)
  const current=useRef<CenterPage|undefined>(undefined)
  const reading=useRef(false)
  const queued=useRef(false)
  const lastReset=useRef(-Infinity)
  const position=useRef<CenterPosition|undefined>(undefined)
  const mounted=useRef(false)
  const locale=uiLocale()

  function retire(){
    const prior=current.current
    if(prior)void api.close(prior.snapshot).catch(()=>{})
    current.current=undefined
    setModel(undefined)
    setPage(undefined)
    stream(undefined)
  }
  function clear(reason:ConsoleError|"offline"){
    request.current++
    reading.current=false
    queued.current=false
    position.current=restore.current=undefined
    retire()
    wait(false);fail(reason);note(false)
    const sensitive=reason==="denied"||reason==="offline"
    if(sensitive)setText("")
    setQuery(old=>({...old,cursor:null,query:sensitive?"":old.query}))
  }
  async function load(input:CenterQuery,soft=false,restart=false,retried=false){
    if(!mounted.current||reading.current)return
    if(!input.scope||back&&input.scope!==project.centerRef){
      setQuery(filters(""))
      clear("denied")
      return
    }
    const seq=++request.current
    if(!soft)setModel(undefined)
    reading.current=true
    queued.current=false
    wait(true);fail(undefined);note(restart);setQuery(input)
    if(!soft){
      // A cursor is valid only inside the current binding. Release the watch,
      // keeping the cursor usable until the host installs the next page.
      const prior=current.current
      if(prior)void api.release(prior.snapshot).catch(()=>{})
      setPage(undefined);stream(undefined)
    }
    try{
      const result=await api.page(input)
      if(seq!==request.current){
        if("ok" in result)void api.close(result.ok.snapshot).catch(()=>{})
        return
      }
      reading.current=false
      if("error" in result){
        // A second approval may expire during the first reset read. Give
        // that read the same single fresh-snapshot retry as a stale cursor.
        if(result.error==="changed"&&!retried){
          retire()
          void load({...input,cursor:null},false,true,true)
        }else clear(result.error)
        return
      }
      const next=result.ok
      current.current=next
      setModel(undefined)
      setQuery({...input,cursor:next.current})
      setPage(next);wait(false)
      // Only an authoritative bookmark can carry an open receipt across a
      // refresh. Never reuse a row offset, previous receipt or previous gate.
      if(soft&&model&&next.focus){
        const row=next.rows.find(r=>r.ref===next.focus&&r.kind==="bot_model")
        if(row)void visit(row,next)
      }
      if(!soft&&!position.current&&content.current)content.current.scrollTop=0
    }catch{if(seq===request.current)clear("unavailable")}
  }
  async function visit(row:CenterRow,source=page){
    if(!open||!source||reading.current||source!==current.current)return
    if(source===page&&model?.ref===row.ref){setModel(undefined);return}
    const seq=++request.current
    reading.current=true;wait(true)
    try{
      const result=await api.resolve(source.snapshot,row.ref)
      if(seq!==request.current)return
      if("error" in result){
        if(result.error==="changed"){
          reading.current=false;retire()
          void load({...query,cursor:null},false,true)
        }else clear(result.error)
        return
      }
      if(row.kind==="bot_model"){
        if(result.ok.kind!=="bot_model"||!result.ok.receipt){clear("denied");return}
        setModel({ref:row.ref,target:result.ok})
      }else{
        restore.current={query,scroll:content.current?.scrollTop??0}
        await open(result.ok)
      }
      if(seq===request.current){
        reading.current=false;wait(false)
        if(queued.current)void load(query,true)
      }
    }catch{if(seq===request.current)clear("unavailable")}
  }

  const refresh=React.useEffectEvent((snapshot:string,hard:boolean)=>{
    if(!mounted.current||current.current?.snapshot!==snapshot||!page)return
    if(!hard){
      if(reading.current)queued.current=true
      else void load(query,true)
      return
    }
    // Reset immediately; a failed re-subscribe must not spin indefinitely.
    if(performance.now()-lastReset.current<1000){clear("changed");return}
    lastReset.current=performance.now()
    request.current++;reading.current=false;retire()
    void load({...query,cursor:null},false,true)
  })
  const focus=React.useEffectEvent(()=>{
    if(!reading.current&&page&&!confirming.current)void load(query,true)
  })
  useLayoutEffect(()=>{
    mounted.current=true
    const updates=subscriptions.onUpdate(refresh)
    const off=subscriptions.onDisconnect(()=>clear("offline"))
    window.addEventListener("focus",focus)
    position.current=back?undefined:restore.current
    const initial=position.current?.query??filters(start)
    setText(initial.query)
    void load(initial)
    return ()=>{
      mounted.current=false
      request.current++;reading.current=false
      off();updates();window.removeEventListener("focus",focus)
      const latest=current.current
      if(latest)void api.close(latest.snapshot).catch(()=>{})
      current.current=undefined
    }
  },[project.id,start])
  useLayoutEffect(()=>{
    if(!page)return
    if(position.current){
      const row=page.focus?Array.from(content.current?.querySelectorAll<HTMLButtonElement>(".tc-line")??[])
        [page.rows.findIndex(r=>r.ref===page.focus)]:undefined
      if(content.current)content.current.scrollTop=row?position.current.scroll:0
      const fallback=content.current?.querySelector<HTMLButtonElement>('.tc-tabs [aria-pressed="true"]')
      ;(row??fallback)?.focus({preventScroll:true})
      position.current=restore.current=undefined
    }
    if(queued.current){
      queued.current=false
      void load(query,true)
      return
    }
    let active=true
    if(page.live)void api.watch(page.snapshot).then(ok=>{
      if(!active)return
      if(ok){
        lastReset.current=-Infinity
        stream(page.snapshot)
      }
      else refresh(page.snapshot,true)
    }).catch(()=>{if(active)refresh(page.snapshot,true)})
    // The host's live expiry and Chromium's timer can arrive in either
    // order. Retire the matching grant and recheck it exactly once. Passive
    // cross-project pages still expire without scheduling another read.
    const timer=setTimeout(()=>{
      if(!active||current.current!==page)return
      if(page.live)refresh(page.snapshot,true)
      else clear("changed")
    },120000)
    return ()=>{active=false;clearTimeout(timer)}
  },[page])

  function select(patch:Partial<CenterQuery>){
    void load({...query,cursor:null,query:text.trim(),...patch})
  }
  useEffect(()=>{
    if(composing||busy||error||text.trim()===query.query)return
    const timer=setTimeout(()=>select({}),250)
    return ()=>clearTimeout(timer)
  },[text,composing,busy,error,query])

  const parts=scopeParts(query.scope,page?.scopes??[])
  const filtered=query.scope!==start||query.group!=="all"||query.mode!=="all"||!!query.query||query.legacyStatus!==null
  const count=!back&&!filtered&&page?.coverage==="full"?page.counts?.acceptance??0:0
  const publish=React.useEffectEvent((value:number)=>badge?.(value))
  useLayoutEffect(()=>{publish(count);return ()=>publish(0)},[count])
  const allowed=page?.coverage==="full"&&parts.project===project.centerRef&&
    ["all","conversation","removed"].includes(parts.source)
  useBotActivity(useMemo(()=>({
    center:true,space:project.id,scope:project.name+" · "+tr("center.page"),unavailable:!allowed,
    rows:allowed&&page&&!page.memberGroups?page.rows.map(row=>centerWork(row,status(row),busy||!open?undefined:()=>void visit(row))):[],
    members:allowed&&page?memberWork(page,status,busy||!open?undefined:row=>void visit(row)):undefined,
  }),[page,allowed,project.id,project.name,busy,locale,!!open]))

  const scopes=page?.scopes??[]
  const boards=scopes.filter(s=>s.kind==="board"&&(parts.project==="all"||s.projectRef===parts.project))
  const disabled=busy||!!error
  const legacy=query.legacyStatus&&tr(legacyLabels[query.legacyStatus])
  function clearFilters(){setText("");void load(filters(start))}
  if(!query.scope&&error)return <section className="task-center" aria-label={tr("center.title")} aria-busy={false}>
    <div className="tc-content">
      {back&&<button type="button" className="tc-back" onClick={back}><ArrowLeft size={15}/>{tr("center.back")}</button>}
      <div className="tc-empty" role="alert">{tr("center.denied")}</div>
    </div>
  </section>
  return <section className="task-center" aria-label={tr("center.title")} aria-busy={busy}>
    <div className="tc-scroll" ref={content}>
      <div className="tc-content">
        <form className="tc-title" onSubmit={event=>{event.preventDefault();if(!composing&&!disabled)select({})}}>
          {back?<button type="button" className="tc-back" onClick={back}><ArrowLeft size={15}/>{tr("center.back")}</button>:
            <select className="tc-scope" value={parts.project} disabled={disabled} aria-label={tr("center.project")}
              onChange={e=>select({scope:e.target.value})}>
              <option value="all">{tr("center.all")}</option>
              {scopes.filter(s=>s.kind==="project").map(s=><option key={s.ref} value={s.ref}>{s.label}</option>)}
            </select>}
          {back?<b>{project.name}</b>:
            <select className="tc-source" value={parts.source} disabled={disabled} aria-label={tr("task.scope")}
              onChange={e=>{
                const source=e.target.value
                select({scope:source==="all"?parts.project:parts.project!=="all"&&["conversation","removed"].includes(source)?
                  parts.project+"/"+source:source})
              }}>
              <option value="all">{tr("center.sources")}</option>
              <option value="conversation">{tr("task.chats")}</option>
              <option value="removed">{tr("task.removed")}</option>
              {!!boards.length&&<optgroup label={tr("center.canvas")}>
                {boards.map(s=><option key={s.ref} value={s.ref}>{s.label}</option>)}
              </optgroup>}
            </select>}
          <label className="tc-search">
            <Search size={16} aria-hidden="true"/>
            <input type="search" aria-label={tr("console.searchTitle")} placeholder={tr("console.searchTitle")}
              disabled={!!error} value={text} onCompositionStart={()=>setComposing(true)} onCompositionEnd={()=>setComposing(false)}
              onChange={e=>setText(Array.from(e.target.value.replace(/[\p{Cc}\p{Cf}\p{Cs}]/gu,"")).slice(0,48).join(""))}/>
          </label>
          <select className="tc-mode" aria-label={tr("task.mode")} disabled={disabled}
            value={query.mode} onChange={e=>select({mode:e.target.value as CenterQuery["mode"]})}>
            <option value="all">{tr("task.types")}</option>
            <option value="work">{tr("task.work")}</option>
            <option value="coding">{tr("task.coding")}</option>
          </select>
          <button type="button" className="tc-refresh" aria-label={tr("common.refresh")} title={tr("common.refresh")}
            disabled={disabled} onClick={()=>void load(query,true)}><RefreshCw size={15}/></button>
        </form>
        <div className="tc-filter">
          <div className="tc-tabs" role="group" aria-label={tr("task.filters")}>
            {(Object.keys(groups) as CenterQuery["group"][]).map(group=>
              <button key={group} data-group={group} aria-pressed={query.group===group}
                aria-disabled={disabled} onClick={()=>{if(!disabled)select({group})}}>
                {tr(groups[group])}{page?.counts&&<span>{uiNumber(page.counts[group])}</span>}
              </button>)}
          </div>
          {legacy&&!error&&<button type="button" className="tc-legacy outline"
            aria-label={tr("center.clearLegacy",{status:legacy})} title={tr("center.clearLegacy",{status:legacy})}
            disabled={busy} onClick={()=>select({legacyStatus:null})}>
            {tr("center.legacy",{status:legacy})}<X size={14} aria-hidden="true"/>
          </button>}
          {filtered&&error!=="offline"&&<button className="tc-clear" disabled={busy} onClick={clearFilters}>{tr("task.clear")}</button>}
        </div>
        <div className="tc-reading" role="status">
          {busy?tr("console.refreshing"):page?<>{live===page.snapshot&&tr("console.live")}
            {tr("console.checked",{time:new Date(page.at).toLocaleTimeString(locale)})}
            {changed&&<span>{tr("console.changed")}</span>}
            {back&&<span>{tr("center.observing")}</span>}</>:null}
        </div>
        {error&&<div className="tc-empty" role="alert">
          <span>{tr("center."+error)}</span>
          {error!=="offline"&&<button className="outline tc-retry" disabled={busy} onClick={()=>void load({...query,cursor:null})}>
            <RefreshCw size={15}/>{tr("common.retry")}
          </button>}
        </div>}
        {page?.coverage==="partial"&&<div className="tc-partial" role="status">{tr("center.partial")}</div>}
        {page&&page.rows.length===0&&<div className="tc-empty">
          <ListChecks size={29}/>
          <strong>{tr(page.coverage==="partial"?"center.noVerified":filtered?"console.none":"center.empty")}</strong>
          {!filtered&&page.coverage==="full"&&tr("console.hint")}
        </div>}
        {page?.rows.map((row,i)=>{
          const group=segment(row)
          const target=model?.ref===row.ref?model.target:undefined
          const receipt=target?.receipt
          return <React.Fragment key={row.ref}>
            {query.group==="all"&&(!i||segment(page.rows[i-1])!==group)&&
              <h2>{tr(group==="handle"?"center.handle":groups[group])}</h2>}
            <Row row={row} busy={busy} open={open?()=>void visit(row):undefined}/>
            {receipt&&<section className="tc-model" aria-label={tr("bm.modelRecord")}>
              <b>{receipt.model}</b>
              <span>{receipt.provider} · {tr(receipt.billing==="chatgpt_plan"?"bm.planBilling":"bm.apiBilling")}</span>
              <span>{tr("bm.modelCalls",{version:receipt.version,count:receipt.attempts})}</span>
              {target?.dispatch&&<DispatchButton key={target.dispatch.action} action={target.dispatch} disabled={busy}
                confirming={confirming} recheck={()=>void load(query,true)}/>}
              <button aria-label={tr("common.close")} onClick={()=>setModel(undefined)}><X size={15}/></button>
            </section>}
          </React.Fragment>
        })}
        {page&&(page.previous||page.next)&&<div className="tc-pages">
          <button className="tc-previous" disabled={busy||!page.previous} onClick={()=>select({cursor:page.previous})}>
            <ChevronLeft size={15}/>{tr("console.previous")}
          </button>
          <span>{tr("center.range",{first:page.offset+1,last:page.offset+page.rows.length})}</span>
          <button className="tc-next" disabled={busy||!page.next} onClick={()=>select({cursor:page.next})}>
            {tr("console.next")}<ChevronRight size={15}/>
          </button>
        </div>}
      </div>
    </div>
  </section>
}
