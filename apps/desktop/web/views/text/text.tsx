import {text as tr,uiLocale,applyLocale,isLocale,listenLocale} from "../../../shared/uiLocale"
import {textSurfaceLocale} from "../../../shared/textSurfaceLocale"
import React,{useEffect,useRef,useState} from "react"
import {createRoot} from "react-dom/client"
import {parseWorkPlan,planningGoal,planningInput,type WorkPlan} from "../../../shared/workPlan"
import {isProjectInput,parseProjectPlan,projectGoal,projectInput,type ProjectPlan} from "../../../shared/projectPlan"
import type {WorkSurface} from "../../../shared/desktop"
import {isReflection,reflectionTitle,reflectionInput,parseReflection} from "../../../shared/reflection"
import {CustomModels} from "../../features/models/customModels"
import {CriteriaFields,LocalChecks,emptyCriteria,invalidLength,type Criteria} from "../../components/localChecks"
import {BotRail} from "../../features/bots/botRail"
import {modelWork,type Work} from "../../features/bots/botStatus"
import "./text.css"

type Run={id:string,partial:string,stopping:boolean}
type Delivery={ticket:string;name:string;session:string;granted:boolean;instructions:string}
type State={delivery?:Delivery|null;deliveryError?:string;teamError?:string|null,next?:{id:string;step:number}|null,account:string|null,auth:string,model:string|null,model_name?:string|null,models?:{display_name:string;slug:string}[],config:number,quota:string,run:Run|null}
type ResponseInfo={
  status:number,content_types:string[],fields:number,body:string,
  encoding:string,transfer:string,length:number|null,protocol:string
}
type TeamStep={step:number;model:string;status:string;total:number|null;passed?:boolean;candidate?:string;
  verification?:{ok:boolean;detail:string};checks?:{id:number;pass:boolean;reason:string;fix:string|null}[]}
type TeamGoal={text:string;required:string;source:string;cases:unknown[];max_repairs:number}
type Item={
  team?:{criteria:string[];steps:TeamStep[];limit?:number}
  id:string,text:string,model:string,account:string,answer:string|null,created_at_ms:number,
  status:"running"|"completed"|"failed"|"interrupted"|"stopped",outcome:string,error:string|null,
  input:number|null,output:number|null,total:number|null
  response_info?:ResponseInfo|null
}
declare global{
  interface Window{personalText:{
    readonly surface:WorkSurface
    request:(method:string,p?:object)=>Promise<any>
  }}
}
const surface=window.personalText.surface
const project=surface==="project"
const reflecting=surface==="reflect"
// Keep transient messages as keys so an open task changes language without
// sending another request. Never display an arbitrary service error string.
function errorKey(error:unknown){
  if(error==="ERR_PLAN_CANCELLED")return "work.cancelled"
  if(error==="ERR_PLAN_EXPIRED")return "work.expired"
  if(error==="ERR_INVALID_REQUEST")return "work.invalid"
  if(typeof error!=="string"||!error.startsWith("ERR_"))return "surface.failed"
  const key="surface."+error
  return Object.hasOwn(textSurfaceLocale,key)?key:"surface.failed"
}
const describe=(error:unknown)=>tr(errorKey(error))
const title=(i:Item)=>tr(i.status==="completed"?(i.outcome==="accepted"?"task.saved":i.outcome==="rejected"?"task.notSaved":"task.pending"):
  ({running:"task.generating",stopped:"task.stopped",failed:"task.failed",interrupted:"task.interrupted"}[i.status]))
// These examples are literal task input. Only their controls are localized.
const sample="将周五例会改为线上，写一条简短通知。"
const planSample="把我选的资料整理成项目进展报告，再根据报告写一段例会发言稿。"
const projectSamples=[
  ["surface.exampleGoal","下周要办一场 20 人的产品体验会，帮我把筹备工作拆成待办清单。"],
  ["surface.exampleSources","整理我稍后选择的会议纪要，生成逐份摘录的资料覆盖报告。"],
  ["surface.exampleCode","检查我选的源码，找出未解决的 TODO 和合并冲突。"],
  ["surface.exampleVersions","把两份代码快照的改动整理成补丁，保留原文件。"],
]
function historyLabel(item:Item){
  if(isReflection(item.text))return tr("surface.reflected")+" · "+reflectionTitle(item.text)
  if(item.team)return tr("surface.collab")+" · "+item.text
  if(isProjectInput(item.text))return tr("surface.project")+" · "+(projectGoal(item.text)??tr("surface.noGoal"))
  const goal=planningGoal(item.text)
  return goal?tr("surface.plan")+" · "+goal:item.text
}
function ProjectPreview({plan,answer}:{plan:ProjectPlan;answer:string}){
  const tool=tr("surface.tools."+plan.action)
  return <section className="plan-preview" aria-label={tr("surface.steps")}>
    <small>{tr("surface.tool")} · {tool}</small>
    <h3><bdi>{plan.title}</bdi></h3>
    {plan.action==="checklist"?<>
      <ol>{plan.items.map(item=><li key={item}><bdi>{item}</bdi></li>)}</ol>
      <p>{tr("surface.checklist")}</p>
    </>:<ol>
      <li>{plan.action==="patch"?tr("surface.pickPatch"):
        plan.action==="review"?tr("surface.pickCode"):tr("surface.pickText")}</li>
      <li>{plan.action==="patch"?tr("surface.patch"):
        plan.action==="review"?tr("surface.code"):tr("surface.text")}</li>
    </ol>}
    <small>{tr("surface.consent")}</small>
    <details className="plan-raw"><summary>{tr("surface.original")}</summary><pre>{answer}</pre></details>
  </section>
}
function PlanPreview({plan,answer}:{plan:WorkPlan;answer:string}){
  const {materials,knowledge,action}=plan
  return <section className="plan-preview" aria-label={tr("surface.steps")}>
    <small>{tr("surface.suggested")}</small>
    <h3><bdi>{plan.title}</bdi></h3>
    <ol>
      <li>{materials==="*"?tr("surface.manual"):<>{tr("surface.source")}{tr("surface.quoteOpen")}<bdi>{materials}</bdi>{tr("surface.quoteClose")}</>}</li>
      {knowledge!==null&&<li>{knowledge==="*"?tr("surface.manualKnowledge"):<>{tr("surface.knowledge")}{tr("surface.quoteOpen")}<bdi>{knowledge}</bdi>{tr("surface.quoteClose")}</>}</li>}
      <li>{action==="report"?tr("surface.report"):tr("surface.inspect")}</li>
      {plan.draft&&<li>{tr("surface.draft")}<bdi className="draft-goal">{plan.draft}</bdi></li>}
    </ol>
    {plan.draft&&<p className="draft-consent">
      {tr("surface.draftConsent")}
    </p>}
    <small>{tr("surface.saveConsent")}</small>
    <details className="plan-raw"><summary>{tr("surface.original")}</summary><pre>{answer}</pre></details>
  </section>
}
async function request<T>(method:string,p?:object):Promise<T>{
  const result=await window.personalText.request(method,p).catch(()=>{throw "ERR_SERVICE_CLOSED"})
  if(result?.error)throw result.error
  return result
}

const bodyLabel=(format:string)=>{
  if(format==="json"||format==="html")return format.toUpperCase()
  const key="surface.body."+format
  return tr(Object.hasOwn(textSurfaceLocale,key)?key:"surface.unknown")
}
const fieldLabel=(value:string)=>value==="absent"?tr("surface.unavailable"):value
function ResponseDetails({info}:{info:ResponseInfo}){
  const types=info.content_types
  const same=types.length>1&&types.every(v=>v===types[0])
  const media=same?types[0]+" × "+types.length:types.join(" / ")||tr("surface.unavailable")
  return <details className="response-info">
    <summary>{tr("surface.network")}</summary>
    <dl>
      <dt>{tr("surface.http")}</dt><dd>{info.status}</dd>
      <dt>{tr("surface.format")}</dt><dd><bdi>{media}</bdi> · {bodyLabel(info.body)}</dd>
      <dt>{tr("surface.protocol")}</dt><dd>{info.protocol}</dd>
      <dt>{tr("surface.fields")}</dt><dd>{info.fields}</dd>
      <dt>Content-Encoding</dt><dd>{fieldLabel(info.encoding)}</dd>
      <dt>Transfer-Encoding</dt><dd>{fieldLabel(info.transfer)}</dd>
      <dt>Content-Length</dt><dd>{info.length==null?tr("surface.unavailable"):tr("surface.bytes",{count:info.length})}</dd>
    </dl>
  </details>
}

function TeamTrace({team}:{team:NonNullable<Item["team"]>}){
  return <section className="plan-preview" aria-label={tr("surface.trace")}>
    <h3>{tr("surface.trace")} · {tr("surface.stepsCount",{count:team.steps.length,limit:team.limit??9})}</h3>
    {team.steps.map(s=><details key={s.step} open={s.step===team.steps.length}>
      <summary>{s.step===1?tr("surface.plan"):tr("surface.round",{count:Math.floor(s.step/2)})+" · "+tr(s.step%2?"surface.review":s.step===2?"surface.execute":"surface.revise")} · {s.model}
        {s.passed!=null&&<> · {tr(s.passed?"surface.approved":"surface.fail")}</>}</summary>
      {s.step===1&&<ol>{team.criteria.map(c=><li key={c}>{c}</li>)}</ol>}
      {s.candidate&&<p>{tr("surface.candidate")} v{Math.floor(s.step/2)} · <code title={s.candidate}>{s.candidate.slice(0,12)}</code></p>}
      {s.verification&&<p>{tr("surface.verification")} · {s.verification.detail}</p>}
      {s.checks?.map(c=><p key={c.id}>{c.id}. {team.criteria[c.id-1]} · {c.pass?tr("surface.pass"):tr("surface.fail")}<br/>
        {c.reason}{c.fix&&<><br/>{tr("surface.fix")} · {c.fix}</>}</p>)}
      <small>{s.total==null?tr("surface.unknown"):s.total.toLocaleString(uiLocale())} Token</small>
    </details>)}
  </section>
}

function TextWork(){
  const locale=uiLocale()
  const [state,setState]=useState<State>()
  const [items,setItems]=useState<Item[]>([])
  const [id,select]=useState<string>()
  const [text,edit]=useState("")
  const [planning,setPlanning]=useState(false)
  const [teamMode,teamModeSet]=useState(false)
  const [repairs,setRepairs]=useState(2)
  const [required,requireText]=useState("")
  const [source,setSource]=useState("")
  const [examples,setExamples]=useState("")
  const activeTeam=useRef<string|undefined>(undefined)
  function switchTeam(value:boolean){
    if(value!==teamMode){edit("");requireText("");setSource("");setExamples("");setCriteria(emptyCriteria)}
    teamModeSet(value)
  }
  const [notice,note]=useState("")
  const [busy,lock]=useState("loading")
  const [criteria,setCriteria]=useState(emptyCriteria)
  // Never add local checks to the IPC payload, history, or saved material.
  const [checks,setChecks]=useState(()=>new Map<string,Criteria>())
  const [saved,setSaved]=useState(()=>new Set<string>())
  const [saveNote,setSaveNote]=useState("")
  const firstLoad=useRef(true)
  const gate=useRef(false)
  const queuedStop=useRef<string|undefined>(undefined)
  const input=useRef<HTMLTextAreaElement>(null)
  const article=useRef<HTMLElement>(null)
  const run=state?.run
  const entry=items.find(i=>i.id===id)
  const restricted=state?.quota==="unavailable"?"ERR_PLAN_UNAVAILABLE":null
  const ready=state?.auth==="authorized"&&state.model&&!restricted
  const goal=project?text.trim():""
  const outgoing=reflecting?reflectionInput(text):project?projectInput(goal):planning?planningInput(text):text
  const invalidGoal=project&&!!goal&&!projectGoal(outgoing)
  const example=planning?planSample:sample
  const bytes=new TextEncoder().encode(outgoing).length
  const projectRequest=!!entry&&!entry.team&&isProjectInput(entry.text)
  const requestedPlan=entry&&!entry.team&&(projectRequest?projectGoal(entry.text):planningGoal(entry.text))
  const planningAnswer=requestedPlan&&!run&&entry?.status==="completed"&&entry.answer
  const plan=!projectRequest&&planningAnswer?parseWorkPlan(planningAnswer,entry?.text):undefined
  const proposal=projectRequest&&planningAnswer?parseProjectPlan(planningAnswer):undefined
  const invalidLimit=invalidLength(criteria)
  const plain=!project&&!reflecting&&!planning&&!teamMode
  const delivery=plain?state?.delivery:undefined
  const canSend=delivery!==null&&!state?.next&&!!ready&&!busy&&!run&&!invalidLimit&&!invalidGoal&&bytes<=(teamMode?4000:16384)&&!!text.trim()
  const rules=entry&&checks.get(entry.id)
  const suggestion=reflecting&&isReflection(entry?.text)?parseReflection(entry?.answer):undefined
  const canSave=(!reflecting||!!suggestion)&&entry?.status==="completed"&&entry.outcome==="accepted"&&!!entry.answer&&
    (!projectRequest||!!proposal)
  const alreadySaved=!!entry&&saved.has(entry.id)

  async function sync(action:string,p?:{id?:string;text?:string;expected_config_revision?:number;accept?:boolean;goal?:TeamGoal;slug?:string}){
    if(gate.current){
      if(action==="stop")queuedStop.current=run?.id??state?.next?.id
      return
    }
    if(action==="back"&&(busy||run||state?.next))return
    if(action==="stop")activeTeam.current=undefined
    if(action==="save"&&(!canSave||alreadySaved||busy||run||!entry))return
    gate.current=true
    if(action!=="status"){lock(action);note("");setSaveNote("")}
    let reading=false
    try{
      if(action==="back"){
        await request("back")
        return
      }
      if(action==="save"&&entry){
        const result=await request<{saved?:boolean;cancelled?:boolean}>(reflecting?"adoptReflection":projectRequest?"saveProject":"save",{id:entry.id})
        if(result.saved===true){
          setSaved(prev=>new Set(prev).add(entry.id))
        }
        else if(result.cancelled===true)setSaveNote("surface.cancelSave")
        else throw "ERR_SERVICE_CLOSED"
        return
      }
      const next=await (action==="send"&&delivery?
        request<State>("send_plain",{...p,ticket:delivery.ticket}):request<State>(action,p))
      if(action==="usage")return
      // Publish the history and its matching state together. A send can
      // finish before the first refresh, especially on a quota error.
      if(firstLoad.current||action!=="status"||(!next.run&&(!next.next||next.next.step!==state?.next?.step))){
        reading=true
        const history=await request<{items:Item[]}>("history")
        const visible=reflecting?history.items.filter(item=>!item.team&&isReflection(item.text)):project?history.items.filter(item=>!item.team&&isProjectInput(item.text)):history.items
        if(project&&next.run&&!visible.some(item=>item.id===next.run?.id))throw "ERR_SCOPE_INVALID"
        if((action==="send"||action==="team_start")&&p?.id){
          if((next.run&&next.run.id!==p.id)||!visible.some(i=>i.id===p.id))throw "ERR_SCOPE_INVALID"
          const retained=new Map<string,Criteria>()
          for(const item of visible){
            const value=item.id===p.id?criteria:checks.get(item.id)
            if(value)retained.set(item.id,value)
          }
          setChecks(retained)
          if(action==="team_start"){activeTeam.current=p.id;switchTeam(false)}
          setCriteria(emptyCriteria)
          setPlanning(false)
          edit("")
          select(p.id)
        }else if(firstLoad.current){
          if(next.run)select(next.run.id)
          else if(surface==="history"){
            const pending=visible.find(i=>i.status==="completed"&&i.outcome==="pending")
            select((pending??visible[0])?.id)
          }
        }
        firstLoad.current=false
        setItems(visible)
      }
      if(next.teamError)note(errorKey(next.teamError))
      setState(next)
    }catch(e){
      if(action==="team_start"||action==="status"){
        const root=activeTeam.current
        activeTeam.current=undefined
        if(root){
          try{
            const stopped=await request<State>("stop",{id:root})
            const history=await request<{items:Item[]}>("history")
            setItems(history.items)
            setState(stopped)
          }catch{setState(undefined)}
        }
      }
      // A rejected gesture consumes its disclosure. Re-read only the
      // current state so a corrected draft can be sent without replay.
      if(action==="send"&&delivery&&!reading&&["ERR_INVALID_REQUEST","ERR_PLAN_CANCELLED"].includes(String(e))){
        try{setState(await request<State>("status"))}catch{reading=true}
      }
      const invalid=reading||action==="status"||[
        "ERR_SERVICE_CLOSED","ERR_PLAN_VAULT","ERR_STORAGE_UNAVAILABLE","ERR_SCOPE_INVALID",
        "ERR_POLICY_CHANGED","ERR_PROFILE_UNBOUND","ERR_PLAN_REAUTH_REQUIRED","ERR_PLAN_CONSENT_REQUIRED"
      ].includes(String(e))
      if(invalid){
        queuedStop.current=undefined
        setState(undefined);setItems([]);select(undefined);edit("");setPlanning(false)
        setCriteria(emptyCriteria);setChecks(new Map());setSaved(new Set());setSaveNote("")
      }
      if(!invalid&&action==="save")setSaveNote(reflecting?"surface.reflectError":projectRequest?"surface.projectError":"surface.saveError")
      else note(errorKey(e))
    }finally{
      gate.current=false
      lock("")
      const stop=queuedStop.current
      if(stop){queuedStop.current=undefined;void sync("stop",{id:stop})}
    }
  }
  useEffect(()=>{void sync("status")},[])
  useEffect(()=>{article.current?.scrollTo(0,0)},[id])
  useEffect(()=>{
    if(!run&&!state?.next)return
    // The daemon owns turn scheduling. Reading progress never sends a turn.
    const timer=setInterval(()=>void sync("status"),220)
    return ()=>clearInterval(timer)
  },[run?.id,state?.next?.id,state?.next?.step])
  function send(){
    if(!canSend||!state)return
    if(teamMode&&surface==="work"){
      let cases:unknown[]=[]
      try{
        if(examples.trim())cases=JSON.parse(examples)
        if(!Array.isArray(cases)||cases.length>4||!!source.trim()!==!!cases.length)throw Error()
      }catch{note("surface.casesInvalid");return}
      const encode=(v:string)=>new TextEncoder().encode(v).length
      if(encode(text)>4000||encode(source)>4000||encode(required)>400){note("surface.sizeInvalid");return}
      void sync("team_start",{id:crypto.randomUUID().replaceAll("-",""),goal:{text,required,source,cases,max_repairs:repairs},expected_config_revision:state.config})
      return
    }
    void sync("send",{id:crypto.randomUUID().replaceAll("-",""),text:outgoing,expected_config_revision:state.config})
  }
  const activity=React.useMemo<Work[]>(()=>{
    const item=run?items.find(i=>i.id===run.id):entry
    const plan=project||!!item&&!item.team&&(isProjectInput(item.text)||!!planningGoal(item.text))
    const slot=item?.team?0:plan?1:2
    const name=tr(item?.team?"surface.team":plan?"surface.planning":reflecting?"surface.reflection":"work.text")
    if(run)return [{slot,id:run.id,title:name,status:"running",note:run.stopping?tr("surface.stopping"):item?.team?
      tr("surface.progress",{count:item.team.steps.length}):tr("surface.generating")}]
    if(state?.next)return [{slot:0,id:state.next.id,title:tr("surface.team"),status:"review",note:tr("surface.pending",{step:state.next.step})}]
    return item?[modelWork(item,slot,name,title(item))]:[]
  },[run,entry,items,state?.next,locale])
  function open(id?:string){
    if(run||busy||state?.next)return
    activeTeam.current=undefined
    if(!id){edit("");requireText("");setSource("");setExamples("")}
    select(id);note("");setSaveNote("")
    if(!id)requestAnimationFrame(()=>input.current?.focus())
  }
  return <>
    <nav>
      <button className="back" disabled={!!run||!!busy} onClick={()=>sync("back")}>{tr("work.exit")}</button>
      {surface!=="history"&&<button className="new" disabled={!!run||!!busy||!state} onClick={()=>open()}>{tr("work.new")}</button>}
      <small>{reflecting?tr("work.reflections"):project?tr("work.plans"):tr("work.recent")} · {tr("work.local")}</small>
      <section>
        {items.length===0&&<p>{tr("work.empty")}</p>}
        {items.map(i=><button key={i.id} aria-current={i.id===id} disabled={!!run||!!busy} onClick={()=>open(i.id)}>
          <span>{historyLabel(i)}</span><small>{title(i)} · {new Date(i.created_at_ms).toLocaleDateString(locale)}</small>
        </button>)}
      </section>
      <small>{reflecting?tr("work.latestReviews"):project?tr("work.latestPlans"):tr("work.latest")}<br/>{tr("work.fresh")}</small>
    </nav>
    <main>
      <header>
        <div className="header-model">
          {entry?.team||teamMode?<b>{tr("work.team")}</b>:state?.models&&state.models.length>1?<select className="model-switch" aria-label={tr("work.switch")}
            disabled={!!busy||!!run||!!state.next} value={state.model??""}
            onChange={e=>{if(e.target.value&&e.target.value!==state.model)void sync("switch_model",{expected_config_revision:state.config,slug:e.target.value})}}>
            {state.models.map(m=><option key={m.slug} value={m.slug}>{m.display_name} ({m.slug})</option>)}
          </select>:<b>{state?.model_name??state?.model??tr("work.title")}</b>}
          <small>{state?.account??tr("nav.profile")} · {tr("work.plan")}</small>
        </div>
        <button disabled={!!busy||!!run||!state} onClick={()=>sync("usage")}>{tr("work.manage")}</button>
      </header>
      <article ref={article}>
        {notice&&<p role="alert">{tr(notice)}</p>}
        {restricted&&<p role="alert">{describe(restricted)}</p>}
        {surface==="history"&&!entry&&!run?<p>{busy?tr("work.read"):tr("work.noHistory")}</p>:!entry&&!run?<section className="compose">
          {reflecting?<small>{tr("work.reflect")}</small>:project?<small>{tr("work.project")}</small>:<div className="task-kind" role="group" aria-label={tr("work.type")}>
            <button disabled={!!busy} aria-pressed={!planning&&!teamMode} onClick={()=>{switchTeam(false);setPlanning(false)}}>{tr("work.text")}</button>
            <button disabled={!!busy} aria-pressed={planning} onClick={()=>{switchTeam(false);setPlanning(true)}}>{tr("work.planning")}</button>
            {surface==="work"&&<button disabled={!!busy} aria-pressed={teamMode} onClick={()=>{switchTeam(true);setPlanning(false)}}>{tr("work.collaborating")}</button>}
          </div>}
          <h1>{reflecting?tr("work.reflectGoal"):teamMode?tr("work.teamGoal"):project||planning?tr("work.planGoal"):tr("work.write")}</h1>
          <p>{tr(reflecting?"surface.reflectHelp":teamMode?"surface.teamHelp":project?"surface.projectHelp":
            planning?"surface.planHelp":"work.plain")} {tr("work.noPaste")}</p>
          {delivery&&<div className="delivery">
            <div><strong><bdi>{delivery.name}</bdi></strong> · {tr("surface.session",{id:delivery.session})} · {tr(delivery.granted?"surface.granted":"surface.firstSend")}</div>
            <details open={delivery.instructions.includes("\n")}>
              <summary>{tr("work.instructions")}</summary>
              <div>{delivery.instructions}</div>
            </details>
          </div>}
          {delivery===null&&ready&&<p role="alert">{describe(state?.deliveryError)}</p>}
          {teamMode&&<div className="team-limit">
            <label>{tr("surface.repairs")} <select aria-label={tr("surface.repairLabel")} value={repairs} disabled={!!busy} onChange={e=>setRepairs(Number(e.target.value))}>
              {[0,1,2].map(n=><option key={n} value={n}>{tr("surface.repairCount",{count:n})}</option>)}
            </select></label>
            <small>{tr("surface.repairBudget",{rounds:repairs+1,requests:3+repairs*2})}</small>
          </div>}
          {state&&!ready&&!restricted&&<p role="alert">{tr("surface.signIn")}</p>}
          <div className="box">
            <textarea aria-label={tr("work.input")} data-plain-input={delivery?"":undefined} ref={input} autoFocus rows={5} spellCheck={false} disabled={!!busy||!ready}
              placeholder={tr(reflecting?"surface.reflectPlaceholder":project?"surface.projectHint":planning?"surface.planHint":
                delivery?(delivery.granted?"surface.sendHint":"surface.grantHint"):"surface.reviewHint")} value={text}
              aria-invalid={invalidGoal}
              onChange={e=>edit(e.target.value)}
              onKeyDown={e=>{
                if(e.key==="Enter"&&(e.ctrlKey||e.metaKey)&&!e.nativeEvent.isComposing){e.preventDefault();if(!e.repeat)send()}
              }}/>
            <footer><small className={invalidGoal||bytes>(teamMode?4000:16384)?"warn":""}>
              {project?tr("surface.chars",{used:Array.from(goal).length,limit:500}):tr("surface.size",{used:bytes,limit:teamMode?4000:16384})}
            </small>
              <button className="primary" data-plain-ticket={delivery?.ticket} disabled={!canSend} onClick={send}>
                {tr(delivery!==undefined?busy==="send"?"surface.sending":delivery&&!delivery.granted?"surface.grantSend":"chat.send":
                  busy==="send"||busy==="team_start"?"work.wait":teamMode?"work.startTeam":"work.send")}
              </button></footer>
          </div>
          {invalidGoal&&<p role="alert">{tr("surface.invalidGoal")}</p>}
          {project&&<div className="project-examples" role="group" aria-label={tr("surface.examples")}>
            <small>{tr("surface.fill")}</small>
            {projectSamples.map(([label,goal])=><button key={label} disabled={!ready||!!busy||!!text}
              onClick={()=>{edit(goal);input.current?.focus()}}>{tr(label)}</button>)}
          </div>}
          {(planning||project||reflecting)&&<details className="plan-raw">
            <summary>{tr(reflecting?"surface.reviewRequest":"surface.reviewPlan")}</summary>
            <pre>{outgoing}</pre>
            <small>{tr(reflecting?"surface.reflectConsent":project?"surface.projectConsent":"surface.planConsent")}</small>
          </details>}
          {teamMode&&<details className="criteria"><summary>{tr("surface.teamCases")}</summary>
            <p>{tr("surface.testHelp")}</p>
            <fieldset disabled={!!busy||!ready}>
              <label>{tr("surface.required")}<input value={required} onChange={e=>requireText(e.target.value)}/></label>
              <label>{tr("surface.sourceCode")}<textarea rows={3} value={source} spellCheck={false} onChange={e=>setSource(e.target.value)} placeholder="export function price(x?: number) { return x ?? 0 }"/></label>
              <label>{tr("surface.cases")}<textarea rows={4} value={examples} spellCheck={false} onChange={e=>setExamples(e.target.value)}
                placeholder={'[{"symbol":"price","args":[],"expected":0,"keep":true},{"symbol":"price","args":[3],"expected":6,"keep":false}]'}/></label>
            </fieldset></details>}
          {!project&&!teamMode&&!reflecting&&<>
            <CriteriaFields criteria={criteria} setCriteria={setCriteria} disabled={!!busy||!ready} planning={planning}/>
          </>}
          {!project&&!reflecting&&<button className="example" disabled={!ready||!!busy||!!text} onClick={()=>{edit(example);input.current?.focus()}}>{tr("surface.try")}　{example}</button>}
        </section>:<section className="result" key={id}>
          {reflecting&&entry?.status==="completed"&&(suggestion?<section className="plan-preview">
            <h3>{tr("surface.suggestion")}</h3><p>{suggestion.cause}</p><p>{tr("surface.preference")} · {suggestion.preference}</p>
            <ol>{suggestion.checks.map(k=><li key={k}>{tr("surface.check."+k)}</li>)}</ol>
          </section>:<p role="alert">{tr("surface.invalidReflection")}</p>)}
          {requestedPlan&&entry?<><small>{tr("surface.goal")}</small><pre className="question">{requestedPlan}</pre>
            <details className="plan-raw"><summary>{tr("surface.planInput")}</summary><pre>{entry.text}</pre></details></>:
            <><small>{tr("work.input")}</small><pre className="question">{entry?.text}</pre></>}
          {entry?.team&&<TeamTrace team={entry.team}/>}
          <h2>{entry?.model??state?.model} · {entry?.account??state?.account}</h2>
          {run?<><small role="status">{run.stopping?tr("surface.stopping")+"…":tr("surface.waiting")}</small>
            <pre>{run.partial}</pre></>:entry&&<>
            {state?.next?<p role="status">{tr("surface.next")}</p>:entry.status==="completed"?(
              proposal&&entry.answer?<ProjectPreview plan={proposal} answer={entry.answer}/>:
              plan&&entry.answer?<PlanPreview plan={plan} answer={entry.answer}/>:<>
                {projectRequest?<p role="alert">{tr("surface.noProjectPlan")}</p>:
                  requestedPlan&&<p role="alert">{tr("surface.noPlan")}</p>}
                <pre>{entry.answer}</pre>
              </>
            ):<p>{entry.status==="stopped"?tr("surface.stopped"):describe(entry.error)} {tr("surface.noRetry")}</p>}
            {rules&&entry.status==="completed"&&entry.answer&&<LocalChecks criteria={rules} answer={entry.answer}/>}
            {entry.status==="failed"&&entry.error&&errorKey(entry.error)!=="surface.failed"&&<small>{tr("surface.diagnostic")}　{entry.error}</small>}
            <div className="usage">{tr("surface.usage",{attempts:entry.team?.steps.length??1,
              input:entry.input??tr("surface.unknown"),output:entry.output??tr("surface.unknown"),total:entry.total??tr("surface.unknown")})}<br/>
              {tr("surface.cost")}</div>
            {entry.response_info&&<ResponseDetails key={entry.id} info={entry.response_info}/>}
          </>}
        </section>}
      </article>
      {run?<footer><small>{tr("surface.stopCost")}</small><button disabled={!!busy||run.stopping} onClick={()=>sync("stop",{id:run.id})}>{tr("chat.stop")}</button></footer>:
        state?.next?<footer><small>{tr("surface.pending",{step:state.next.step})}</small><button disabled={!!busy} onClick={()=>sync("stop",{id:state.next!.id})}>{tr("work.stop")}</button></footer>:
        entry?<footer><div className="decision">
          <b>{title(entry)}</b>
          {canSave&&(reflecting?<small role="status">{saveNote?tr(saveNote):tr("surface.returnHelp")}</small>:projectRequest?<small role="status">{saveNote?tr(saveNote):(alreadySaved?tr("surface.projectSaved"):tr("surface.projectSave"))}</small>:
            alreadySaved?<small role="status">{plan?tr("surface.planSaved"):tr("surface.saved")}</small>:
            <small role="status">{saveNote?tr(saveNote):(plan?tr("surface.planSave"):tr("surface.save"))}</small>)}
        </div>
          {entry.status==="completed"&&entry.outcome==="pending"?<div>
            <button disabled={!!busy} onClick={()=>sync("review",{id:entry.id,accept:false})}>{tr("surface.reject")}</button>
            {projectRequest&&!proposal?surface!=="history"&&<button className="primary" disabled={!!busy} onClick={()=>open()}>{tr("work.start")}</button>:
              <button className="primary" disabled={!!busy} onClick={()=>sync("review",{id:entry.id,accept:true})}>{tr("surface.accept")}</button>}
          </div>:<div>
            {surface!=="history"&&<button disabled={!!busy} onClick={()=>open()}>{tr("work.start")}</button>}
            {canSave&&<button className="primary" disabled={!!busy||alreadySaved} onClick={()=>sync("save")}>
              {busy==="save"?tr("surface.saving"):reflecting?tr("surface.return"):projectRequest?(alreadySaved?tr("surface.savedProject"):tr("surface.saveProject")):
                alreadySaved?tr("surface.savedLibrary"):tr("surface.saveLibrary")}
            </button>}
          </div>}</footer>:
        <div className="privacy">{tr("work.privacy")}</div>}
    </main>
    <BotRail names={[tr("bot.collab"),tr("bot.planner"),tr("bot.text")]} scope={tr("bot.scope")} rows={activity} unavailable={!state}/>
  </>
}
function language(){
  const value=document.documentElement.lang
  if(isLocale(value))applyLocale(value)
}
new MutationObserver(language).observe(document.documentElement,{attributes:true,attributeFilter:["lang"]})
language()
function TextApp(){
  const locale=React.useSyncExternalStore(listenLocale,uiLocale)
  useEffect(()=>{if(surface!=="custom")document.title="Centaurus · "+tr("work.title")},[locale])
  return surface==="custom"?<CustomModels/>:<TextWork/>
}
createRoot(document.getElementById("root")!).render(<TextApp/>)
