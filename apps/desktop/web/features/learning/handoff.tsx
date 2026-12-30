import {useLayoutEffect,useRef,useState} from "react"
import {teachingChecks as papers,type DraftKind,type LearningItem,type LearningPreview,type TeachingStep,type Template} from "../../../shared/learning"
import type {DirectoryPage} from "../../../shared/directory"
import {text as tr} from "../../../shared/uiLocale"
import {BotMembers} from "../bots/botMembers"

type Act=(action:string,fields?:Record<string,unknown>)=>void
type Draft={kind:DraftKind;content:string;item?:LearningItem;source?:LearningItem}
type Lock=()=>()=>void

export function Handoff({space,project,task,enabled,bots,entries,act,lock,refresh,handoffTo,matching}:{
  handoffTo?:"existing"|"new_member"|"routine";matching?:string
  space:string;project?:string;task?:string;enabled:boolean;bots:boolean;entries:LearningItem[]
  act:Act;lock:Lock;refresh:()=>void
}){
  const sources=entries.filter(row=>row.kind==="attribution"&&(!handoffTo||matching===row.target))
  const [draft,edit]=useState<Draft|undefined>(()=>handoffTo&&handoffTo!=="existing"&&sources.length&&
      !entries.some(row=>row.kind===handoffTo&&row.source===matching)?
    {kind:handoffTo,source:sources[0],content:""}:undefined)
  const [roster,open]=useState(false)
  useLayoutEffect(()=>roster?lock():undefined,[roster,lock])
  const drafts=entries.filter(row=>row.kind!=="memory"&&row.kind!=="attribution"&&
    (!handoffTo||handoffTo===row.kind&&row.source===matching))
  const source=draft?.source?.target??draft?.item?.source
  const version=draft?.source?.revision??draft?.item?.source_rev
  const role=(content:string)=>edit({kind:"role",content})
  if(!enabled&&!drafts.length)return null
  return <section className="ll-row lh-handoff">
    <strong>{tr("lh.title")}</strong>
    <small>{tr("lh.hint")}</small>
    {enabled&&bots&&project&&(!handoffTo||handoffTo==="existing")&&<>
      <button type="button" onClick={()=>open(true)}>{tr("lh.existing")}</button>
      {roster&&<BotMembers space={space} name={project} origin={task} onClose={()=>{open(false);refresh()}}/>}
    </>}
    {enabled&&<>
      {!sources.length&&handoffTo!=="existing"&&<small>{tr("lh.requireSource")}</small>}
      {sources.map(source=><div key={source.target} className="ll-actions">
        <span>{source.content}</span>
        {(["new_member","routine"] as const).filter(kind=>!handoffTo||handoffTo===kind).map(kind=><button type="button" key={kind}
          onClick={()=>edit({kind,source,content:""})}>{tr("lh."+kind)}</button>)}
      </div>)}
      {!handoffTo&&<RoleTemplate space={space} lock={lock} draft={role}/>}
      {!handoffTo&&task&&<Teach space={space} project={project} task={task} draft={role} lock={lock}/>}
    </>}
    {drafts.map(item=><div key={item.target} className="ll-row">
      <small>{tr("lh."+item.kind)} · v{item.revision} · {tr("lh.inactive")}</small>
      {item.content&&<p>{item.content}</p>}
      <div className="ll-actions">
        {enabled&&<button type="button" onClick={()=>edit({kind:item.kind as DraftKind,item,content:item.content})}>{tr("ll.edit")}</button>}
        <button type="button" data-learning-action="learning.withdraw" onClick={()=>act("learning.withdraw",{
          target:item.target,kind:item.kind,expected:item.revision})}>{tr("lh.withdraw")}</button>
      </div>
    </div>)}
    {draft&&<div className="ll-row">
      <strong>{tr("lh."+draft.kind)}</strong>
      {source&&<small>{tr("ll.source")} · {sources.find(row=>row.target===source)?.content??"—"} · v{version}</small>}
      <small>{tr("lh.draftNote")}</small>
      <textarea maxLength={512} rows={4} value={draft.content} aria-label={tr("lh."+draft.kind)}
        onChange={e=>edit({...draft,content:e.target.value})}/>
      <div className="ll-actions">
        <small>{draft.content.length} / 512</small>
        <button type="button" onClick={()=>edit(undefined)}>{tr("ll.cancel")}</button>
        <button type="button" disabled={!draft.content.trim()||draft.content.length>512} data-learning-action="learning.propose"
          onClick={()=>act("learning.propose",{kind:draft.kind,content:draft.content.trim(),expected:draft.item?.revision??0,
            ...draft.item&&{target:draft.item.target},...source&&{source,source_rev:version}})}>{tr("lh.saveDraft")}</button>
      </div>
    </div>}
  </section>
}

const blank:Template={format:"centaurus.role.v1",role:"",inputs:"",limits:"",deliverable:"",methods:[],tools:[]}
const fields=["role","inputs","limits","deliverable"] as const
function compareNeeds(template:Template,page?:DirectoryPage){
  if(!page?.enabled||!page.discover||page.pending)return
  const fold=(s:string)=>s.normalize("NFKC").trim().toLowerCase()
  function assess(name:string,kind:"skills"|"tools"){
    const matches=page!.items.filter(row=>row.kind===kind&&[row.name,row.slug].some(v=>fold(v)===fold(name)))
    const learned=kind==="skills"?page!.learned.filter(row=>fold(row.name)===fold(name)):[]
    if(matches.length+learned.length>1)return "lh.conflict"
    const row=matches[0]
    if(!row&&!learned.length)return page!.issues.length||page!.lost.length?"lh.gap":"lh.missing"
    return learned.length||row.access==="read"&&!row.blocked?"lh.needsGrant":"lh.denied"
  }
  return {methods:template.methods.map(name=>assess(name,"skills")),tools:template.tools.map(name=>assess(name,"tools"))}
}
function RoleTemplate({space,draft,lock}:{space:string;draft:(content:string)=>void;lock:Lock}){
  const [form,set]=useState(blank)
  const [gaps,compare]=useState<ReturnType<typeof compareNeeds>>()
  const [status,tell]=useState("")
  const [working,wait]=useState(false)
  useLayoutEffect(()=>working?lock():undefined,[working,lock])
  const mounted=useRef(false)
  useLayoutEffect(()=>{mounted.current=true;return ()=>{mounted.current=false}},[])
  useLayoutEffect(()=>{
    if(!gaps)return
    const timer=setTimeout(()=>compare(undefined),90_000)
    return ()=>clearTimeout(timer)
  },[gaps])
  const valid=fields.every(k=>form[k].trim())&&JSON.stringify(form).length<=512
  async function exchange(action:"import"|"export"){
    if(working)return
    tell("");wait(true)
    try{
      const value=await window.harness.learning!.template(space,action,action==="export"?form:undefined)
      if(!value||!mounted.current)return
      if(action==="import"){
        set(value);compare(undefined)
        if((value.methods.length||value.tools.length)&&window.harness.projects.directory){
          const directory=await window.harness.projects.directory({space,op:"list"}).catch(()=>null)
          if(mounted.current)compare(compareNeeds(value,directory?.page))
        }
      }
      tell(action==="import"?"imported":"exported")
    }catch{if(mounted.current)tell("invalid")}
    finally{if(mounted.current)wait(false)}
  }
  return <details>
    <summary>{tr("lh.template")}</summary>
    <small>{tr("lh.templateHint")}</small>
    <fieldset disabled={working}>
      {fields.map(key=><label key={key}>{tr("lh."+key)}
        <input maxLength={96} value={form[key]} onChange={e=>{set({...form,[key]:e.target.value});tell("")}}/>
      </label>)}
      {(["methods","tools"] as const).map(key=><label key={key}>{tr("lh."+key)}
        <textarea rows={2} maxLength={390} value={form[key].join("\n")}
          onChange={e=>{set({...form,[key]:e.target.value?e.target.value.split("\n"):[]});compare(undefined);tell("")}}/>
        {form[key].filter(Boolean).map((name,i)=><small key={i}>{name} · {tr(gaps?.[key][i]??"lh.gap")}</small>)}
      </label>)}
      <div className="ll-actions">
        <button type="button" data-learning-action="template.import" onClick={()=>void exchange("import")}>{tr("lh.import")}</button>
        <button type="button" disabled={!valid} data-learning-action="template.export" onClick={()=>void exchange("export")}>{tr("lh.export")}</button>
        <button type="button" disabled={!valid} onClick={()=>draft(JSON.stringify(form))}>{tr("lh.useDraft")}</button>
      </div>
      {status&&<small role="status">{tr("lh."+status)}</small>}
    </fieldset>
  </details>
}

// Capture only successful local reads started inside this isolated teaching
// view. Never record user input, artifact content, raw task IDs or approvals.
type Step=TeachingStep&{include:boolean}
function Teach({space,project,task,draft,lock}:{space:string;project?:string;task:string;draft:(content:string)=>void;lock:Lock}){
  const [mode,start]=useState<"intro"|"active"|"paused"|"stopped">("intro")
  const [steps,update]=useState<Step[]>([])
  const [note,tell]=useState("")
  const [busy,wait]=useState(false)
  const [checks,plan]=useState<string[]>([])
  const nonce=useRef(0)
  const running=mode!=="intro"
  const clear=()=>{nonce.current++;start("intro");update([]);tell("");plan([]);wait(false)}
  useLayoutEffect(()=>{
    if(!running)return
    const release=lock()
    const timer=setTimeout(clear,90_000)
    return ()=>{
      nonce.current++;clearTimeout(timer);release()
      void window.harness.learning!.discardTeaching().catch(()=>{})
    }
  },[running,lock])
  const capture=async(kind:Step["kind"])=>{
    if(mode!=="active"||busy||steps.length>=8)return
    const seq=++nonce.current
    wait(true)
    try{
      const p:LearningPreview=await window.harness.learning!.read(space,{action:"learning.preview",domain:"project",task,step:kind})
      if(seq!==nonce.current)return
      tell(kind==="inspect"?p.title:tr("ll.group",{count:p.count}))
      update([...steps,{kind,receipt:p.preview,slot:"",include:false}])
    }catch{if(seq===nonce.current)clear()}
    finally{if(seq===nonce.current)wait(false)}
  }
  const selected=steps.filter(step=>step.include)
  const ready=selected.length>0&&selected.every(s=>s.slot.trim())
  const complete=ready&&papers.every((_,i)=>checks[i]?.trim())
  async function prepare(verify:boolean){
    if(busy||!ready||verify&&!complete)return
    const seq=++nonce.current
    wait(true);tell("")
    try{
      const value=await window.harness.learning!.teach(space,task,{verify,
        steps:selected.map(({kind,receipt,slot})=>({kind,receipt,slot:slot.trim()})),
        checks:papers.map((_,i)=>(checks[i]??"").trim())})
      if(seq!==nonce.current||!value)return
      if(verify)tell(tr("lh.example")+" · "+value)
      else{draft(value);clear()}
    }catch{if(seq===nonce.current)tell(tr("lh.verifyFailed"))}
    finally{if(seq===nonce.current)wait(false)}
  }
  return <details onToggle={e=>{if(!e.currentTarget.open)clear()}}>
    <summary>{tr("lh.teach")}</summary>
    <small>{project} · {tr("lh.capture")}</small>
    {mode==="intro"?<button type="button" onClick={()=>start("active")}>{tr("lh.start")}</button>:<>
      <fieldset disabled={busy} onChange={()=>tell("")}>
        {mode==="active"&&<div className="ll-actions">
          {(["inspect","count"] as const).map(k=><button type="button" key={k} disabled={steps.length>=8}
            onClick={()=>void capture(k)}>{tr("lh."+k)}</button>)}
        </div>}
        {note&&<p role="status">{note}</p>}
        {steps.map((s,i)=><div key={i}>
          <div className="ll-actions"><span>{i+1}. {tr("lh."+s.kind)}</span>
            <button type="button" onClick={()=>{tell("");update(steps.filter((_,n)=>i!==n))}}>{tr("lh.delete")}</button></div>
          {mode==="stopped"&&<label className="lh-check">
            <input type="checkbox" checked={s.include} onChange={e=>update(steps.map((t,n)=>n===i?{...t,include:e.target.checked}:t))}/>
            <input maxLength={40} value={s.slot} aria-label={tr("lh.slot")} placeholder={tr("lh.slot")}
              onChange={e=>update(steps.map((t,n)=>n===i?{...t,slot:e.target.value}:t))}/>
          </label>}
        </div>)}
        {mode==="stopped"&&papers.map((k,i)=><label key={k}>{tr("lh."+k)}<input maxLength={64} value={checks[i]??""}
          onChange={e=>{const next=[...checks];next[i]=e.target.value;plan(next)}}/></label>)}
      </fieldset>
      <div className="ll-actions">
        <button type="button" onClick={clear}>{tr("lh.discard")}</button>
        {mode==="stopped"?<>
          <button disabled={busy||!complete} type="button" data-learning-action="teaching.verify"
            onClick={()=>void prepare(true)}>{tr("lh.verify")}</button>
          <button disabled={busy||!ready} type="button" data-learning-action="teaching.draft"
            onClick={()=>void prepare(false)}>{tr("lh.useDraft")}</button>
        </>:<>
          <button type="button" disabled={busy} onClick={()=>start(mode==="active"?"paused":"active")}>{tr(mode==="active"?"lh.pause":"lh.resume")}</button>
          <button type="button" disabled={busy||!steps.length} onClick={()=>{tell("");start("stopped")}}>{tr("lh.stop")}</button>
        </>}
      </div>
    </>}
  </details>
}
