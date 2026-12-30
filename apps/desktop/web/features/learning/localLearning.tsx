import {useCallback,useEffect,useLayoutEffect,useRef,useState} from "react"
import {BookOpenCheck,ChevronRight,RefreshCw} from "lucide-react"
import {memoryBody,type LearningApi,type LearningItem,type LearningPreview,type MemoryExplanation,type MethodAuthorizations} from "../../../shared/learning"
import {text as tr} from "../../../shared/uiLocale"
import "./localLearning.css"
import {Handoff} from "./handoff"
import {Workflow} from "./workflow"

type Props={space:string;session?:string;task?:string;bot?:string;project?:string;handoffTo?:"existing"|"new_member"|"routine"}
type Mode=Awaited<ReturnType<LearningApi["available"]>>
type Domain="personal"|"project"|"session"|"bot"

// A new recipient remounts the entire editor. Even an already-issued click
// cannot put the old list, evidence or draft in another project.
export function LocalLearning(props:Props){
  const api=window.harness.learning
  const [mode,set]=useState<Mode>()
  const [open,toggle]=useState(!!props.bot||!!props.handoffTo)
  const [domain,select]=useState<Domain>(props.bot?"bot":"project")
  const [offline,lost]=useState(false)
  const [inFlight,lock]=useState(false)
  // Scope remounts must not turn a disconnected panel back into an editor.
  useLayoutEffect(()=>window.harness.projects.console?.onDisconnect(()=>lost(true)),[])
  useEffect(()=>{
    let current=true
    void api?.available().then(m=>{if(current)set(m)}).catch(()=>{})
    return ()=>{current=false}
  },[api])
  if(!api||!mode||!(mode.enabled||mode.maintenance||mode.lookupOnly)||props.bot&&!mode.bots)
    return props.bot?<p>{tr("bm.noMemory")}</p>:null
  return <section className="ll-panel">
    {!props.bot&&<button className="ll-head" aria-expanded={open} disabled={offline||inFlight} onClick={()=>toggle(!open)}>
      <BookOpenCheck size={16}/>{tr("ll.title")}<ChevronRight size={14}/></button>}
    {open&&<>
      {!props.bot&&<div className="ll-tabs" role="group" aria-label={tr("ll.title")}>
        {(["personal","project","session"] as const).map(d=><button key={d} aria-pressed={domain===d} disabled={offline||inFlight}
          onClick={()=>select(d)}>{tr("ll."+d)}</button>)}
      </div>}
      <LocalScope key={JSON.stringify([props.space,props.session,props.bot,props.task,domain])}
        {...props} domain={domain} api={api} enabled={mode.enabled} lookupOnly={!!mode.lookupOnly} layers={!!mode.layers}
        handoff={!!mode.handoff} authorizations={!!mode.authorizations} bots={mode.bots} offline={offline} inFlight={inFlight} lock={lock}/>
    </>}
  </section>
}

function LocalScope({api,space,session,bot,task,project,handoffTo,domain,enabled,lookupOnly,handoff,authorizations,bots,offline,inFlight,lock,layers}:Props&{
  handoff:boolean;bots:boolean;layers:boolean
  authorizations:boolean
  api:LearningApi;domain:Domain;enabled:boolean;lookupOnly:boolean;offline:boolean;inFlight:boolean;lock:(value:boolean)=>void
}){
  const owner=domain==="personal"?null:space
  const scope={domain,...domain==="session"&&{session},...bot&&{bot_id:bot}}
  const [entries,list]=useState<LearningItem[]>([])
  const [draft,edit]=useState("")
  const validDraft=memoryBody(draft)
  const [selected,pick]=useState<LearningItem>()
  const [preview,show]=useState<LearningPreview>()
  const [detail,inspect]=useState<{target:string;level:number;data:MemoryExplanation}>()
  const [message,tell]=useState("")
  const [busy,setBusy]=useState(false)
  const [revision,reload]=useState(0)
  const [loaded,mark]=useState<"empty"|"ready"|"restricted">("empty")
  const generation=useRef(0)
  const writing=useRef(false)
  // Each child releases only its own hold, including on an interrupted unmount.
  const nested=useRef(0)
  const childLock=useCallback(()=>{
    nested.current++
    lock(true)
    return ()=>{nested.current--;lock(nested.current>0||writing.current)}
  },[lock])
  const refresh=()=>reload(n=>n+1)
  // onClose runs before the roster releases its own hold. Do not discard
  // another open demonstration or an outstanding import when it closes.
  const afterRoster=()=>{if(nested.current===1)refresh()}
  const clear=()=>{list([]);show(undefined);inspect(undefined);pick(undefined);edit("");mark("empty")}
  useLayoutEffect(()=>{
    const seq=++generation.current
    clear()
    if(offline){setBusy(false);tell("offline");return}
    setBusy(true)
    if(lookupOnly)setBusy(false)
    else void api.read(owner,{...scope,action:"memory.list"}).then(async result=>{
      if(seq!==generation.current)return
      const proof=handoffTo&&domain==="project"&&task&&handoff?await api.read(space,{...scope,action:"learning.preview",task}):undefined
      if(seq===generation.current){list(result.items);mark("ready");show(proof)}
    }).catch(()=>{if(seq===generation.current){mark("restricted");tell("error")}})
      .finally(()=>{if(seq===generation.current)setBusy(false)})
    const expiry=setTimeout(()=>{
      // Never destroy an open roster, template exchange or teaching session.
      // Expired selections still fail the independent host check on use.
      if(lookupOnly||generation.current!==seq)return
      // Expanded evidence has its own read lifetime. Discard it even if
      // an import or review still owns the surrounding form.
      inspect(undefined)
      if(writing.current||nested.current)return
      clear();setBusy(false);tell("error");generation.current++
    },119000)
    return ()=>{
      clearTimeout(expiry)
      generation.current++
      void api.clear().catch(()=>{})
    }
  },[revision,offline])
  function explain(item:LearningItem,level:number){
    if(!layers||!enabled||offline||busy||nested.current||writing.current)return
    const seq=generation.current
    inspect(undefined);tell("");setBusy(true)
    void api.read(owner,{...scope,action:"memory.explain",target:item.target,expected:item.revision,level})
      .then(data=>{if(seq===generation.current)inspect({target:item.target,level,data})})
      .catch((e:unknown)=>{
        if(seq!==generation.current)return
        clear()
        tell(String(e).includes("required_context_unavailable")?"required":"error")
      }).finally(()=>{if(seq===generation.current)setBusy(false)})
  }
  function act(action:string,fields:Record<string,unknown>={}){
    if(busy||offline||writing.current||nested.current)return
    const seq=generation.current
    inspect(undefined);tell("");setBusy(true);writing.current=true;lock(true)
    const work=action==="recover"?api.recover(owner):
      action==="learning.preview"?api.read(owner,{...scope,action,task}):
      api.apply(owner,{...scope,action,...fields})
    void work.then(result=>{
      if(generation.current!==seq)return
      if(typeof result==="object"&&"preview" in result){show(result);return}
      tell(result==="pending"?"pending":result==="none"?"nothing":result==="cleared"?"cleared":"done")
      refresh()
    }).catch((e:unknown)=>{
      if(seq!==generation.current)return
      if(String(e).includes("ERR_LEARNING_CANCELLED"))return
      clear()
      tell(String(e).includes("ERR_LEARNING_UNKNOWN")?"pending":"error")
    }).finally(()=>{
      writing.current=false;lock(nested.current>0)
      if(seq===generation.current)setBusy(false)
    })
  }
  const save=(source?:LearningItem)=>act("memory.correct",source?
    {expected:0,content:tr("ll.detail"),usage:"detail",source:source.target,source_rev:source.revision}:
    {expected:selected?.revision??0,content:draft.trim(),...selected&&{target:selected.target}})
  return <fieldset className="ll-body" disabled={offline||busy} aria-busy={busy}>
    <div className="ll-tools">
      <small>{tr(lookupOnly?"ll.lookupOnly":enabled?"ll.hint":"ll.locked")}</small>
      <button type="button" disabled={inFlight} title={tr("ll.reload")} aria-label={tr("ll.reload")} onClick={()=>{tell("");refresh()}}><RefreshCw size={14}/></button>
      <button type="button" data-learning-action="recover" onClick={()=>act("recover")}>{tr("ll.recover")}</button>
    </div>
    {message&&<small role="status">{tr("ll."+message)}</small>}
    {enabled&&task&&owner&&<div className="ll-row">
      {preview?<><strong>{preview.title}</strong><small>{tr("ll.group",{count:preview.count})}</small>
        {!preview.expected&&<button type="button" data-learning-action="learning.propose"
          onClick={()=>act("learning.propose",{preview:preview.preview,expected:preview.expected})}>{tr("ll.accept")}</button>}</>:
        <button type="button" onClick={()=>act("learning.preview")}>{tr("ll.approve")}</button>}
    </div>}
    {domain==="project"&&enabled&&bots&&handoff&&!handoffTo&&loaded==="ready"&&!offline&&
      <Workflow key={revision} api={api} space={space} act={act} locked={inFlight||busy}/>}
    {/* A project may disallow content reads and still permit revocation. */}
    {domain==="project"&&authorizations&&loaded!=="empty"&&!offline&&!handoffTo&&<MethodAccess api={api} space={space}
      revoke={(authorization,usage)=>act("learning.propose",{kind:"method",expected:0,authorization,usage})}/>}
    {domain==="project"&&loaded==="ready"&&!offline&&<Handoff space={space} task={task} project={project} entries={entries}
      handoffTo={handoffTo} matching={preview?.source}
      enabled={enabled&&handoff} bots={bots} act={act} lock={childLock} refresh={afterRoster}/>}
    {entries.filter(item=>item.kind==="memory"||item.kind==="attribution").map((item,index)=>{
      const fromTask=item.kind==="attribution"
      const revoke=fromTask?"learning.withdraw":"memory.revoke"
      const current=detail?.target===item.target?detail:undefined
      const next=current?current.level+1:0
      return <div className="ll-row" key={item.target}>
        <small>{tr(fromTask?"ll.source":"ll."+domain)} · {index+1} · v{item.revision}</small>
        {item.content&&!current&&<p>{item.content}</p>}
        {current&&<Explanation data={current.data} level={current.level}/>}
        <div className="ll-actions">
          {enabled&&layers&&next<=3&&<button type="button" data-memory-layer={next} disabled={inFlight}
            onClick={()=>explain(item,next)}>{tr("ll.layer"+next)}</button>}
          {current&&<button type="button" onClick={()=>inspect(undefined)}>{tr("ll.collapse")}</button>}
          {enabled&&fromTask&&!bot&&<button type="button" data-learning-action="memory.correct" title={tr("ll.detailHelp")} onClick={()=>save(item)}>{tr("ll.adopt")}</button>}
          {enabled&&!fromTask&&item.usage==="note"&&<button type="button" onClick={()=>{pick(item);edit(item.content)}}>{tr("ll.edit")}</button>}
          <button type="button" data-learning-action={revoke} onClick={()=>act(revoke,{target:item.target,expected:item.revision})}>{tr(fromTask?"ll.withdraw":"ll.revoke")}</button>
        </div>
        {enabled&&fromTask&&!bot&&<small>{tr("ll.detailHelp")}</small>}
      </div>
    })}
    {enabled&&<>
      <textarea rows={2} value={draft} placeholder={tr("ll.placeholder")} aria-label={tr("ll.title")}
        aria-invalid={!!draft&&!validDraft} onChange={e=>edit(e.target.value)}/>
      {draft&&!validDraft&&<small role="status">{tr("ll.noteFormat")}</small>}
      <div className="ll-actions">
        {selected&&<button type="button" onClick={()=>{edit("");pick(undefined)}}>{tr("ll.cancel")}</button>}
        <button type="button" disabled={!validDraft} data-learning-action="memory.correct" onClick={()=>save()}>{tr("ll.review")}</button>
      </div>
    </>}
  </fieldset>
}

function Explanation({data,level}:{data:MemoryExplanation;level:number}){
  const {method,steps,condition,except,original,evidence}=data
  return <div className="ll-explanation">
    <small>{tr("ll.coverage",{level,bytes:data.bytes})}</small>
    {(!method||steps)&&<p>{data.hint}{data.shortened?"…":""}</p>}
    {method&&!original&&<p>{method}{steps?.length?" · "+steps.join(" → "):""}</p>}
    {condition&&except&&<p>{tr("ll."+condition)} {tr("ll."+except)}</p>}
    {original&&<p>{original}</p>}
    {evidence&&<>
      <small>{tr("ll.receipt",{count:evidence.count,acceptance:evidence.acceptance,evaluation:evidence.evaluation})}</small>
      <p>{evidence.goal}</p><p>{evidence.receipt}</p>
    </>}
  </div>
}

function MethodAccess({api,space,revoke}:{
  api:LearningApi;space:string;revoke:(token:string,usage:"remove"|"disable")=>void
}){
  const [page,select]=useState<number>()
  const [data,show]=useState<MethodAuthorizations|null>()
  useLayoutEffect(()=>{
    show(undefined)
    if(page===undefined)return
    let current=true
    void api.read(space,{action:"learning.authorizations",domain:"project",page})
      .then(result=>{if(current)show(result)}).catch(()=>{if(current)show(null)})
    return ()=>{current=false}
  },[api,space,page])
  return <details className="ll-row lh-handoff" onToggle={e=>select(e.currentTarget.open?0:undefined)}>
    <summary>{tr("lh.scope")}</summary>
    <small>{tr("lh.accessHint")}</small>
    {data===null&&<small role="alert">{tr("ll.error")}</small>}
    {data&&!data.items.length&&<small>{tr("lh.noAccess")}</small>}
    {data?.items.map(row=><div className="ll-actions" key={row.token}>
      <span>{row.name} · v{row.version} · {tr("lh.scope."+row.usage)}{row.label&&" · "+row.label}</span>
      <button type="button" data-learning-action="learning.propose" onClick={()=>revoke(row.token,row.label?"remove":"disable")}>
        {tr(row.label?"lh.remove":"lh.disable")}</button>
    </div>)}
    <div className="ll-actions">
      {!!page&&<button type="button" onClick={()=>select(0)}>{tr("lh.firstPage")}</button>}
      {data?.next!==undefined&&<button type="button" onClick={()=>select(data.next)}>{tr("lh.nextPage")}</button>}
    </div>
  </details>
}
