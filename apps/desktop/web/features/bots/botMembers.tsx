import React,{useCallback,useEffect,useId,useLayoutEffect,useRef,useState} from "react"
import {Bot,CheckCircle2,ChevronRight,FileText,Plus,RefreshCw,X} from "lucide-react"
import type {BotApi,BotLaunch,BotPick,BotTool} from "../../../shared/bots"
import {MemberProgress,ToolScope,TrialRoute} from "./modelMember"
import {text as tr,uiLocale} from "../../../shared/uiLocale"
import "./botMembers.css"
import {LocalLearning} from "../learning/localLearning"
import type {Method as Skill,MethodList} from "../../../shared/learning"
import {MethodPanel,MethodDiff,AdoptMethods} from "./methodPanel"

type Binding={
  binding_rev:number|null;version:number|null;control_epoch:number;change_rev:number
  status:"new"|"pending"|"applied_unverified"|"verified"|"paused"|"revoked"|"failed"
  checked_ms:number;stage:number;phase:string
}
type Member={
  bot_id:string;label:string;head_version:number;control_epoch:number;status:"active"|"paused"|"archived"
  profile_ref?:string;binding?:Binding;available?:boolean;model_member?:boolean
}
type Role={role:string;instructions:string;deliverable:string;requirements:string[]
  boundary?:{location:string;tools?:BotTool[]}}
type Draft={draft_id:string;draft_rev:number;base_version:number;role:Role}
type Trial={trial_id:string;draft_ref?:string;draft_rev:number;expires_ms:number;verdict:string;current:boolean;method_digests?:string[]}
type Work={task_id:string;state:string;version:number;outcome:string;kind?:"bot_model"}
const phases:Record<string,string>={queued:"scheduled",running:"running",waiting_approval:"auth",blocked:"stuck",
  failed:"error",cancelled:"cancelled",needs_review:"needsReview"}
const outcomes:Record<string,string>={pending:"pending",accepted:"finished",rejected:"rejected",
  partial:"failedReview",inconclusive:"needsReview",cancelled:"cancelled"}
const workStatus=(w:Work)=>tr("task."+((w.state==="completed"?outcomes[w.outcome]:phases[w.state])??"needsReview"))
type Details={
  member:Member;draft?:Draft;published?:Draft;bound?:Draft;trials:Trial[];work:Work[]
  options:Skill[];skills:Skill[];catalog?:MethodList;catalogError?:boolean;origin?:string
}
type Props={
  space:string;name:string;session?:string;origin?:string;onPick?:(p:BotPick)=>void;onOpen?:(id:string)=>void;onClose:()=>void
}
type Write=(space:string|null,request:Record<string,unknown>,launch?:BotLaunch)=>Promise<boolean>
type Mode={enabled:boolean;maintenance:boolean;model?:boolean;session?:string}
const tabs=["chat","role","memory","skills","routines","work"] as const
type Tab=typeof tabs[number]

function status(member:Member){
  if(member.status!=="active")return member.status
  if(member.available||member.model_member)return "verified"
  const state=member.binding?.status
  if(!state||state==="new")return "unbound"
  return ["paused","revoked","failed"].includes(state)?state:"check"
}

// Project and workspace reads have different rights. A failed project lookup
// must never produce an apparently enabled roster from a workspace fallback.
async function load(api:BotApi,space:string,id?:string,origin?:string,page=0){
  const mode=await api.available()
  const workspace=await api.read(null,{action:"bot.list"}) as {items:Member[]}
  const local=await api.read(space,{action:"bot.binding.list"}) as {items:Member[];skills?:Skill[]}
  // The main process attaches a correlation only when both independent
  // scopes have disclosed this identity. Never join on display names.
  const profiles=new Set(workspace.items.map(row=>row.bot_id))
  if(local.items.some(row=>!row.profile_ref||!profiles.has(row.profile_ref)))throw Error("ERR_BOT_CHANGED")
  const byId=new Map(local.items.map(row=>[row.profile_ref,row]))
  const members=workspace.items.map(row=>byId.get(row.bot_id)??row)
  const selected=id?members.find(row=>row.bot_id===id||row.profile_ref===id):members[0]
  if(id&&!selected)throw Error("ERR_BOT_CHANGED")
  if(!selected)return {members,mode}
  const bot_id=selected.bot_id
  const workspaceId=selected.profile_ref??bot_id
  const profile=await api.read(null,{action:"bot.get",bot_id:workspaceId}) as Member&{drafts:Draft[]}
  const revision=async(version:number)=>await api.read(null,{action:"bot.revision.get",bot_id:workspaceId,version}) as Draft
  const published=profile.head_version?await revision(profile.head_version):undefined
  const project=selected.binding?await api.read(space,{action:"bot.binding.get",bot_id}) as Member&{trials:Trial[];skills?:Skill[]}:undefined
  if(profile.bot_id!==workspaceId||profile.head_version!==selected.head_version||profile.control_epoch!==selected.control_epoch||
      project&&(project.bot_id!==bot_id||project.profile_ref!==workspaceId||
        project.binding?.control_epoch!==selected.binding?.control_epoch))throw Error("ERR_BOT_CHANGED")
  const member=project??profile
  const bound=member.binding?.version?(member.binding.version===member.head_version?published:await revision(member.binding.version)):undefined
  const draft=profile.drafts.find(row=>row.base_version===member.head_version)
  const records=project?await api.read(space,{action:"assignment.list",bot_id}) as {items:Work[]}:undefined
  const details:Details={member,draft,published,bound,origin,trials:project?.trials??[],work:records?.items??[],
    options:local.skills??[],skills:project?.skills??[]}
  const learning=window.harness.learning
  if(learning&&mode.enabled&&(await learning.available()).handoff){
    try{
      details.catalog=await learning.read(space,{action:"learning.list",domain:"project",recipient:bot_id,...origin&&{origin},...page&&{page}})
      details.catalog.page=page
      details.options=details.catalog.methods.filter(m=>m.granted&&!m.disabled&&!m.retired)
      if(origin)details.catalog={...details.catalog,methods:details.catalog.methods.filter(m=>m.fromTask),history:[]}
    }catch{
      details.catalogError=true
      details.options=[]
      details.skills=[]
    }
  }
  if(origin&&!details.catalog)throw Error("ERR_BOT_CHANGED")
  return {members,mode,details}
}

export function BotMembers(props:Props){
  return <MemberDialog key={props.space} {...props}/>
}

function MemberDialog({space,name,session,origin,onClose,onPick,onOpen}:Props){
  const panel=useRef<HTMLDialogElement>(null)
  const [data,setData]=useState<Awaited<ReturnType<typeof load>>>()
  const handoff=!onPick
  const [tab,show]=useState<Tab>(handoff?"skills":"chat")
  const [creating,create]=useState(false)
  const [label,rename]=useState("")
  const [busy,wait]=useState<"load"|"busy"|"model"|undefined>("load")
  const [error,fail]=useState("")
  const [receipt,report]=useState("")
  const [unsaved,keep]=useState<{id:string;body:string}>()
  const serial=useRef(0)
  const lock=useRef(false)
  const [methodBusy,hold]=useState(false)
  const title=useId()
  const refresh=useCallback(async(id?:string,page=0)=>{
    const seq=++serial.current
    wait("load")
    report("")
    fail("")
    try{
      const value=await load(window.harness.bots!,space,id,origin,page)
      if(seq===serial.current)setData(value)
    }catch{
      if(seq===serial.current){setData(undefined);fail("error")}
    }finally{
      if(seq===serial.current)wait(undefined)
    }
  },[space,origin])
  useLayoutEffect(()=>{
    const dialog=panel.current!
    const origin=document.activeElement
    dialog.showModal()
    void refresh()
    const stop=window.harness.projects.console?.onDisconnect(()=>{
      serial.current++
      setData(undefined)
      keep(undefined)
      wait(undefined)
      fail("error")
    })
    return ()=>{
      serial.current++
      stop?.()
      dialog.close()
      if(origin instanceof HTMLElement&&origin.isConnected)origin.focus({preventScroll:true})
    }
  },[refresh])
  const write:Write=async(scope,request,launch)=>{
    if(lock.current||busy)return false
    lock.current=true
    const seq=++serial.current
    wait(launch?"model":"busy")
    report("")
    fail("")
    try{
      const result=await window.harness.bots!.apply(scope,request,launch) as {bot_id:string;status:string}
      if(seq!==serial.current)return false
      if(result?.status!=="accepted"||!result.bot_id)throw Error("ERR_BOT_UNKNOWN")
      if(request.action==="bot.revision.save")keep(undefined)
      if(request.action==="bot.create"){create(false);rename("");show("role")}
      await refresh(result.bot_id)
      return true
    }catch(e){
      if(seq===serial.current){
        const code=String(e)
        if(!code.includes("ERR_BOT_CANCELLED")){
          // Re-read the original member before showing the submitted text.
          // Never rebase a stale save on a newer draft or submit it again.
          if(request.action==="bot.revision.save"&&typeof request.bot_id==="string"){
            keep({id:request.bot_id,body:[request.role,request.instructions,request.deliverable,
              ...(request.requirements as string[])].join("\n")})
            if(!code.includes("ERR_BOT_UNKNOWN")){
              await refresh(request.bot_id)
              return false
            }
          }
          setData(undefined)
          fail(code.includes("ERR_BOT_UNKNOWN")?"unknown":code.includes("ERR_PLAN_CONSENT_REQUIRED")?"consent":
            launch?"modelError":"error")
        }
        wait(undefined)
      }
      return false
    }finally{lock.current=false}
  }
  const recover=async()=>{
    const api=window.harness.bots
    if(!api?.recover||busy||lock.current)return
    lock.current=true
    const seq=++serial.current
    wait("busy")
    report("")
    try{
      const result=await api.recover(space)
      if(seq!==serial.current)return
      // Reading the current roster is the only follow-up, including when the
      // user explicitly clears an unknown slot. It never repeats a write.
      await refresh()
      if(seq+1===serial.current)report(result)
    }catch{
      if(seq===serial.current){wait(undefined);fail("unknown");setData(undefined)}
    }finally{lock.current=false}
  }
  const details=data?.details
  const enabled=data?.mode.enabled
  useEffect(()=>{
    if(!details?.catalog||busy||methodBusy)return
    const timer=setTimeout(()=>{setData(undefined);fail("error")},119_000)
    return ()=>clearTimeout(timer)
  },[details,busy,methodBusy])
  return <dialog ref={panel} className="bm-dialog" aria-labelledby={title}
    onCancel={e=>{e.preventDefault();if(!lock.current&&!methodBusy)onClose()}}>
    <header className="bm-header">
      <h2 id={title}>{tr("bm.title")}</h2>
      <span title={name}>{name}</span>
      {window.harness.bots?.recover&&<button disabled={!!busy||methodBusy} className="bm-recover" onClick={()=>void recover()}>{tr("bm.recover")}</button>}
      <button aria-label={tr("bm.reload")} title={tr("bm.reload")} disabled={!!busy||methodBusy}
        onClick={()=>void refresh(details?.member.bot_id)}><RefreshCw/></button>
      <button aria-label={tr("bm.close")} disabled={busy==="busy"||busy==="model"||methodBusy} onClick={onClose}><X/></button>
    </header>
    {receipt&&<div className="bm-receipt" role="status">{tr("bm.result."+receipt)}</div>}
    <div className="bm-layout" inert={!!busy||methodBusy}>
      <aside className="bm-roster" aria-label={tr("bm.all")}>
        {enabled&&!handoff&&<button className="bm-add" onClick={()=>create(true)}><Plus/>{tr("bm.new")}</button>}
        {data?.members.map(row=><button key={row.bot_id} className="bm-row"
          aria-current={!creating&&row.bot_id===details?.member.bot_id?"true":undefined}
          onClick={()=>{create(false);show(handoff?"skills":"chat");void refresh(row.bot_id)}}>
          <Bot/><span>{row.label}<small>{tr("bm."+status(row))}</small></span>
        </button>)}
      </aside>
      <section className="bm-body">
        {!error&&enabled&&!creating&&tab==="role"&&unsaved&&details&&(details.member.profile_ref??details.member.bot_id)===unsaved.id&&
          details.member.status!=="archived"&&<div className="bm-unsaved" role="alert">
            <label>{tr("bm.submitted")}<textarea rows={4} readOnly value={unsaved.body}/></label>
            <button onClick={()=>keep(undefined)}>{tr("bm.dismiss")}</button>
          </div>}
        {error?<p role="alert">{tr("bm."+error)}</p>:!data?null:
          creating&&enabled?<form onSubmit={e=>{e.preventDefault();void write(null,{action:"bot.create",label:label.trim()})}}>
            <h3>{tr("bm.new")}</h3><p>{tr("bm.intro")}</p>
            <label>{tr("bm.name")}<input required autoFocus maxLength={64} value={label} onChange={e=>rename(e.target.value)}/></label>
            <div className="bm-actions"><button className="bm-primary" disabled={!label.trim()}>{tr("bm.create")}</button>
              <button type="button" onClick={()=>create(false)}>{tr("bm.cancel")}</button></div>
          </form>:details?<MemberView key={details.member.bot_id} details={details} space={space}
            tab={tab} show={t=>{show(t);if(tab==="memory"&&t!=="memory")void refresh(details.member.bot_id)}}
            mode={{...data.mode,model:data.mode.model&&!handoff,session}} write={write}
            hold={hold} reload={page=>refresh(details.member.bot_id,page)} onOpen={onOpen} onPick={onPick}/>:
            <><h3>{tr("bm.empty")}</h3><p>{tr(enabled?"bm.intro":data.mode.maintenance?"bm.restricted":"bm.readOnly")}</p></>}
      </section>
    </div>
    {busy==="model"?<MemberProgress/>:busy&&<div className="bm-wait" role="status">{tr("bm."+busy)}</div>}
  </dialog>
}

function MemberView({details,tab,show,mode,write,space,onPick,onOpen,hold,reload}:{
  hold:(value:boolean)=>void;reload:(page?:number)=>Promise<void>
  details:Details;tab:Tab;show:(tab:Tab)=>void;mode:Mode;write:Write;space:string
  onPick:Props["onPick"];onOpen:Props["onOpen"]
}){
  const row=details.member
  const b=row.binding
  const network=row.model_member||(!details.bound&&(details.draft??details.published)?.role.boundary?.location==="model")
  const allowed=mode.model&&mode.session
  const prefix=useId()
  const active=tabs.indexOf(tab)
  return <>
    <div className="bm-summary"><Bot/><h3>{row.label}</h3><span>{tr("bm."+status(row))}</span></div>
    <div className="bm-tabs" role="tablist" aria-label={tr("bm.tabs")} onKeyDown={e=>{
      const next=e.key==="ArrowLeft"?(active+tabs.length-1)%tabs.length:e.key==="ArrowRight"?(active+1)%tabs.length:
        e.key==="Home"?0:e.key==="End"?tabs.length-1:-1
      if(next<0)return
      e.preventDefault()
      show(tabs[next])
      document.getElementById(prefix+tabs[next])?.focus()
    }}>
      {tabs.map(t=><button role="tab" key={t} id={prefix+t} aria-controls={prefix+"panel"} aria-selected={tab===t}
        tabIndex={tab===t?0:-1} onClick={()=>show(t)}>{tr("bm."+t)}</button>)}
    </div>
    <div role="tabpanel" id={prefix+"panel"} aria-labelledby={prefix+tab}>
      {!mode.enabled&&<p>{tr(mode.maintenance?"bm.restricted":"bm.readOnly")}</p>}
      {tab==="chat"&&<>
        <p>{details.bound?.role.role??details.published?.role.role??details.draft?.role.role}</p>
        <p>{tr(network?(!mode.model?"bm.modelPending":!mode.session?"bm.session":"bm.modelBoundary"):"bm.boundary")}</p>
        {row.model_member&&!allowed?null:onPick&&!details.catalogError&&(row.model_member?allowed:row.available)&&mode.enabled&&b?.version&&b.binding_rev?
          <AdoptMethods key={b.binding_rev} methods={details.skills} pick={adopt=>onPick({bot_id:row.bot_id,label:row.label,
            version:b.version!,expected:b.binding_rev!,...row.model_member&&{model:true},...adopt.length&&{adopt}})}/>:
          <button onClick={()=>show("role")}>{tr("bm.setup")}<ChevronRight/></button>}
      </>}
      {tab==="role"&&<RolePanel key={details.options.map(m=>m.slug).join(":")} details={details} mode={mode} write={write} space={space}/>}
      {tab==="memory"&&(row.available||row.model_member?<LocalLearning space={space} bot={row.bot_id}/>:<p>{tr("bm.noMemory")}</p>)}
      {tab==="skills"&&(network?<><p>{tr("bm.toolLimit")}</p>
        <ToolScope tools={(details.bound??details.draft??details.published)?.role.boundary?.tools??[]}/></>:<><p>{tr("bm.boundary")}</p>
        {details.catalogError&&<p role="alert">{tr("ll.error")}</p>}
        {details.origin&&<p>{tr("lh.thisSource")}</p>}
        {details.catalog&&<MethodPanel key={row.bot_id+":"+details.catalog.page} catalog={details.catalog} space={space} bot={row.bot_id}
          hold={hold} reload={reload} setup={()=>show("role")}/>}
        {details.skills.length?<ol>{details.skills.map(s=><li key={s.slug}>{skillLabel(s)}</li>)}</ol>:
          <p>{tr(row.available?"bm.noSkills":"bm.missing")}</p>}
      </>)}
      {tab==="routines"&&<p>{tr("bm.noRoutines")}</p>}
      {tab==="work"&&(details.work.length?details.work.map(w=>w.kind==="bot_model"||!onOpen?
        <div className="bm-record" key={w.task_id}><FileText/><span>{tr(w.kind==="bot_model"?"bm.modelRecord":"bm.work")} · v{w.version}</span>{workStatus(w)}</div>:
        <button className="bm-record" key={w.task_id} onClick={()=>onOpen(w.task_id)}>
        <FileText/><span>{tr("bm.open")} · v{w.version}</span>{workStatus(w)}<ChevronRight/>
      </button>):<p>{tr("bm.noWork")}</p>)}
    </div>
  </>
}

function skillLabel(skill:Skill){
  return skill.name+" · v"+skill.version+" · "+(skill.checks.map(check=>tr("bm."+check)).join(" / ")||tr("lh.guide"))
}

function RolePanel({details,space,mode,write}:{details:Details;space:string;mode:Mode;write:Write}){
  const {member:row,draft,published,trials}=details
  const bot_id=row.bot_id
  const workspaceId=row.profile_ref??bot_id
  const b=row.binding
  const expected=b?.control_epoch??0
  const [edit,editing]=useState(false)
  const [sample,fill]=useState(()=>tr("bm.example"))
  const [repeat,retest]=useState(false)
  const [chosen,choose]=useState<Skill[]>(()=>details.catalog?details.skills.flatMap(
    active=>details.options.filter(m=>m.digest===active.digest)) : [])
  const [now,tick]=useState(()=>Date.now())
  const candidate=draft??published
  const network=candidate?.role.boundary?.location==="model"
  const evidence=trials.find(t=>t.draft_ref===candidate?.draft_id&&t.draft_rev===candidate?.draft_rev)
  const expires=evidence?.expires_ms??0
  useEffect(()=>{
    tick(Date.now())
    if(!expires)return
    const timer=setTimeout(()=>tick(Date.now()),Math.max(0,expires-Date.now()+1))
    return ()=>clearTimeout(timer)
  },[expires])
  const sourceOk=!details.origin||details.options.some(m=>m.fromTask)
  const editAllowed=mode.enabled&&sourceOk&&row.status!=="archived"&&(!network||mode.model)
  const trialAllowed=mode.enabled&&sourceOk&&!details.catalogError&&(!network||mode.model)&&row.status==="active"&&
    !["paused","pending","applied_unverified"].includes(b?.status??"")
  const eligible=!repeat&&evidence?.verdict==="verified"&&evidence.current&&expires>now&&
    (!details.origin||details.options.some(m=>m.fromTask&&evidence.method_digests?.includes(m.digest)))
  const needTrial=!!draft||!(row.available||row.model_member)||b?.version!==row.head_version||repeat||eligible
  const runTrial=async(d:Draft)=>{
    if(await write(space,{action:"bot.trial",bot_id,draft_id:d.draft_id,draft_rev:d.draft_rev,expected,
      sample:sample.trim(),skills:chosen.map(({slug,version,digest})=>({slug,version,digest}))}))retest(false)
  }
  const control=(action:string)=>action.startsWith("bot.binding.")?
    write(space,{action,bot_id,expected}):write(null,{action,bot_id:workspaceId,expected:row.control_epoch})
  return <>
    {b?.version&&<div className="bm-version"><strong>{tr("bm.projectVersion",{version:b.version})}</strong>
      {b.phase==="verified"&&<>
        <small><CheckCircle2/>{tr("bm.verifiedAt",{date:new Date(b.checked_ms).toLocaleString(uiLocale())})}</small>
        {b.stage===4&&<p>{tr("bm.reverted")}</p>}
      </>}
    </div>}
    {!sourceOk&&<p className="bm-warn">{tr("lh.thisSource")}</p>}
    {editAllowed&&(edit||!candidate)?
      <RoleEditor key={candidate?.draft_id??"initial"} initial={candidate?.role} models={mode.model}
        save={async role=>{
          const saved=await write(null,{action:"bot.revision.save",bot_id:workspaceId,expected:draft?.draft_rev??0,
            base_version:row.head_version,...(draft?{draft_id:draft.draft_id}:{}),...role})
          if(saved)editing(false)
        }}
        cancel={candidate?()=>editing(false):undefined}/>:
      candidate&&<>
        <div className="bm-actions"><strong>{tr(draft?"bm.draft":"bm.original")} · v{draft?row.head_version+1:row.head_version}</strong>
          {editAllowed&&<button onClick={()=>editing(true)}>{tr("bm.edit")}</button>}
        </div>
        <dl>
          <dt>{tr("bm.execution")}</dt><dd>{tr(network?"bm.network":"bm.device")}</dd>
          <dt>{tr("bm.job")}</dt><dd>{candidate.role.role}</dd>
          <dt>{tr("bm.instructions")}</dt><dd>{candidate.role.instructions}</dd>
          <dt>{tr("bm.deliverable")}</dt><dd>{candidate.role.deliverable}</dd>
          <dt>{tr("bm.criteria")}</dt><dd>{candidate.role.requirements.join("\n")}</dd>
        </dl>
        {network&&<ToolScope tools={candidate.role.boundary?.tools??[]}/>}
        {!network&&details.catalog&&needTrial&&<MethodDiff bound={details.skills} choices={details.options}
          oldRole={details.bound?.role} role={candidate.role} selected={eligible?evidence?.method_digests:chosen.map(m=>m.digest)}/>}
        {network&&!mode.model&&<p>{tr("bm.modelPending")}</p>}
        {trialAllowed&&!needTrial&&(network||!!details.options.length)&&<button onClick={()=>retest(true)}>{tr(network?"bm.repeat":"bm.recheck")}</button>}
        {trialAllowed&&needTrial&&<>
          {eligible?<p>{tr(network?"bm.modelSaved":"bm.savedTrial")}</p>:network?
            <TrialRoute key={candidate.draft_id+candidate.draft_rev} session={mode.session} apiOnly={!!candidate.role.boundary?.tools?.length}
              start={route=>void write(space,{action:"bot.trial",bot_id,draft_id:candidate.draft_id,
                draft_rev:candidate.draft_rev,expected},{session:mode.session!,route}).then(ok=>{if(ok)retest(false)})}/>:<>
            <label>{tr("bm.sample")}<textarea rows={2} maxLength={500} value={sample} onChange={e=>fill(e.target.value)}/></label>
            {!!details.options.length&&<fieldset><legend>{tr("bm.method")}</legend>
              {details.options.map(s=>{
                const order=chosen.findIndex(o=>o.slug===s.slug)
                return <label className="bm-choice" key={s.slug}><input type="checkbox" checked={order>=0} disabled={order<0&&chosen.length>=8}
                  onChange={()=>choose(order>=0?chosen.filter(o=>o.slug!==s.slug):[...chosen,s])}/>
                  {order>=0?(order+1)+" · ":""}{skillLabel(s)} {s.fromTask&&tr("ll.source")}</label>
              })}
            </fieldset>}
            <p>{tr("bm.trialNote")}</p>
          </>}
          {evidence&&!repeat&&<p className={eligible?"bm-pass":"bm-warn"}>{tr(eligible?(network?"bm.modelPass":"bm.pass"):expires<=now?"bm.expired":
            evidence.verdict==="failed"?"bm.failed":"bm.stale")}</p>}
          <div className="bm-actions">
            {eligible?<button onClick={()=>retest(true)}>{tr("bm.repeat")}</button>:network?null:
              <button disabled={!sample.trim()||!!details.origin&&!chosen.some(m=>m.fromTask)}
                className="bm-primary" onClick={()=>void runTrial(candidate)}>{tr("bm.trial")}</button>}
            {eligible&&evidence&&(draft?
              <button className="bm-primary" onClick={()=>void write(null,{action:"bot.revision.publish",space,bot_id:workspaceId,
                trial_id:evidence.trial_id,expected:row.head_version})}>{tr("bm.publish",{version:row.head_version+1})}</button>:
              <button className="bm-primary" onClick={()=>void write(space,{action:"bot.binding.enable",bot_id,
                trial_id:evidence.trial_id,expected,version:row.head_version})}>{tr("bm.enable",{version:row.head_version})}</button>)}
          </div>
        </>}
      </>}
    {(mode.enabled||mode.maintenance)&&<details className="bm-controls">
      <summary>{tr("bm.control")}</summary>
      <div className="bm-actions">
        {mode.maintenance&&row.status==="active"&&<button onClick={()=>void control("bot.pause")}>{tr("bm.pause")}</button>}
        {mode.enabled&&row.status==="paused"&&<button onClick={()=>void control("bot.resume")}>{tr("bm.resume")}</button>}
        {mode.enabled&&row.status==="archived"&&<button onClick={()=>void control("bot.restore")}>{tr("bm.restore")}</button>}
        {mode.enabled&&row.status!=="archived"&&<button onClick={()=>void control("bot.archive")}>{tr("bm.archive")}</button>}
      </div>
      {b&&b.status!=="new"&&b.status!=="revoked"&&<div className="bm-actions">
        {mode.maintenance&&b.status!=="paused"&&<button onClick={()=>void control("bot.binding.pause")}>{tr("bm.localPause")}</button>}
        {mode.enabled&&b.status==="paused"&&!!b.binding_rev&&<button onClick={()=>void control("bot.binding.resume")}>{tr("bm.localResume")}</button>}
        {mode.maintenance&&<button onClick={()=>void control("bot.binding.revoke")}>{tr("bm.revoke")}</button>}
      </div>}
    </details>}
  </>
}

function RoleEditor({initial,save,cancel,models}:{initial?:Role;save:(role:Role&{model?:boolean;tools?:BotTool[]})=>Promise<void>;cancel?:()=>void;models?:boolean}){
  const [network,select]=useState(initial?.boundary?.location==="model")
  const [tools,choose]=useState<BotTool[]>(initial?.boundary?.tools??[])
  const [role,setRole]=useState(initial?.role??"")
  const [instructions,setInstructions]=useState(initial?.instructions??"")
  const [deliverable,setDeliverable]=useState(initial?.deliverable??"")
  const [criteria,setCriteria]=useState(initial?.requirements.join("\n")??"")
  const requirements=criteria.split("\n").map(r=>r.trim()).filter(Boolean)
  const valid=role.trim()&&instructions.trim()&&deliverable.trim()&&requirements.length>=1&&
    requirements.length<=8&&requirements.every(r=>r.length<=200)
  return <form onSubmit={e=>{
    e.preventDefault()
    if(valid)void save({role:role.trim(),instructions:instructions.trim(),deliverable:deliverable.trim(),requirements,
      ...network&&{model:true,tools}})
  }}>
    {models&&<label>{tr("bm.execution")}
      <select value={network?"model":"local"} onChange={e=>select(e.target.value==="model")}>
        <option value="local">{tr("bm.device")}</option>
        <option value="model">{tr("bm.network")}</option>
      </select>
    </label>}
    <p>{tr(network?"bm.modelBoundary":"bm.boundary")}</p>
    {network&&<ToolScope tools={tools} choose={choose}/>}
    <label>{tr("bm.job")}<input required value={role} maxLength={128} onChange={e=>setRole(e.target.value)}/></label>
    <label>{tr("bm.instructions")}<textarea required rows={3} value={instructions} maxLength={2000} onChange={e=>setInstructions(e.target.value)}/></label>
    <label>{tr("bm.deliverable")}<input required value={deliverable} maxLength={200} onChange={e=>setDeliverable(e.target.value)}/></label>
    <label>{tr("bm.criteria")}<textarea required rows={2} value={criteria} maxLength={1607} onChange={e=>setCriteria(e.target.value)}/></label>
    <div className="bm-actions">
      <button disabled={!valid} className="bm-primary">{tr("bm.save")}</button>
      {cancel&&<button type="button" onClick={cancel}>{tr("bm.cancel")}</button>}
    </div>
  </form>
}
