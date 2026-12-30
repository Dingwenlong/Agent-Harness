import {useLayoutEffect,useRef,useState} from "react"
import type {LearningPreview,Method,MethodList} from "../../../shared/learning"
import {text as tr} from "../../../shared/uiLocale"

const label=(m:Method)=>m.name+" · v"+m.version
type Role={role:string;instructions:string;deliverable:string;requirements:string[]}
export function MethodDiff({bound,choices,selected,role,oldRole}:{
  bound:Method[];choices:Method[];selected?:string[];role:Role;oldRole?:Role
}){
  const value=(r:Role)=>[r.role,r.instructions,r.deliverable,...r.requirements].join("\n")
  const names=(items:string[])=>items.join(" → ")||"—"
  return <details className="bm-compare" open>
    <summary>{tr("lh.compare")}</summary>
    <dl>
      {oldRole&&value(oldRole)!==value(role)&&<>
        <dt>{tr("lh.priorRole")}</dt><dd>{value(oldRole)}</dd>
      </>}
      <dt>{tr("lh.bound")}</dt><dd>{names(bound.map(label))}</dd>
      <dt>{tr("lh.next")}</dt><dd>{selected?names(selected.map(digest=>{
        const option=choices.find(c=>c.digest===digest)
        return option?label(option):tr("lh.gap")
      })):"—"}</dd>
    </dl>
    <small>{tr("lh.boundary")}</small>
  </details>
}

export function AdoptMethods({methods,pick}:{methods:Method[];pick:(slugs:string[])=>void}){
  const [chosen,select]=useState<string[]>([])
  const guides=methods.filter(m=>typeof m.version==="string")
  return <>
    {!!guides.length&&<>
      <p>{tr("lh.guidance")}</p>
      {guides.map(m=><details className="bm-compare" key={m.slug}>
        <summary>{label(m)}</summary>
        <pre>{m.body}</pre>
        <label className="bm-choice"><input type="checkbox" checked={chosen.includes(m.slug)}
          onChange={e=>select(e.target.checked?[...chosen,m.slug]:chosen.filter(id=>id!==m.slug))}/>
          {tr("lh.applyGuide")}</label>
      </details>)}
    </>}
    <button className="bm-primary" onClick={()=>pick(guides.filter(m=>chosen.includes(m.slug)).map(m=>m.slug))}>
      {tr("bm.invite")}</button><p>{tr("bm.note")}</p>
  </>
}

type MethodCard=MethodList["methods"][number]
export function MethodPanel({catalog,space,bot,hold,reload,setup}:{
  catalog:MethodList;space:string;bot:string;hold:(v:boolean)=>void;reload:(page?:number)=>Promise<void>;setup:()=>void
}){
  const api=window.harness.learning!
  const [notice,tell]=useState("")
  const [review,setReview]=useState<LearningPreview>()
  // A same-page refresh can retire an entire ordered use without changing Bot or page.
  useLayoutEffect(()=>setReview(undefined),[catalog])
  const lock=useRef(false)
  const profile={domain:"bot",bot_id:bot}
  const groups=new Map<number,MethodList["history"]>()
  for(const row of catalog.history){
    const items=groups.get(row.group)??[]
    items.push(row)
    groups.set(row.group,items)
  }
  const run=async(work:()=>Promise<unknown>)=>{
    if(lock.current)return
    hold(true);lock.current=true;tell("")
    try{
      const result=await work()
      if(typeof result==="object"&&result&&"preview" in result){
        setReview(result as LearningPreview)
      }else{
        setReview(undefined)
        await reload()
        tell(result==="pending"?"ll.pending":result==="none"?"ll.nothing":result==="cleared"?"ll.cleared":"ll.done")
      }
    }catch(err){
      if(!String(err).includes("ERR_LEARNING_CANCELLED")){
        setReview(undefined)
        await reload(catalog.page)
        tell(String(err).includes("ERR_LEARNING_UNKNOWN")?"ll.pending":"ll.error")
      }
    }finally{lock.current=false;hold(false)}
  }
  const offer=(m:MethodCard,usage:string)=><button type="button" data-learning-action="learning.propose"
    onClick={()=>void run(()=>api.apply(space,{action:"learning.propose",domain:"project",expected:0,
      kind:"method",method:m.token,usage,recipient:bot}))}>{tr("lh."+usage)}</button>
  return <section className="bm-methods">
    <strong>{tr("lh.scope")}</strong>
    <p>{tr("lh.limit")}</p>
    {!catalog.methods.length&&<p>{tr("lh.empty")}</p>}
    {catalog.methods.map(m=><details key={m.token}>
      <summary>{label(m)} · {tr("lh.scope."+m.scope)} · {tr(m.retired?(m.gate?"lh.proofLost":"lh.retired"):
        m.disabled?"lh.removed":m.granted?"lh.granted":"lh.denied")}</summary>
      <small>SHA-256 {m.digest}</small>
      {m.gate&&!(m.retired&&m.gate==="eligible")&&<small>{tr("wf."+m.gate)}</small>}
      {!m.retired&&!m.disabled&&m.body&&<pre>{m.body}</pre>}
      <div className="bm-actions">
        {!m.retired&&!m.disabled&&m.scope==="none"&&offer(m,"private")}
        {!m.retired&&!m.disabled&&!m.granted&&m.scope!=="private"&&(!m.gate||m.gate==="eligible")&&offer(m,"shared")}
        {!m.disabled&&m.granted&&offer(m,"remove")}
        {!m.disabled&&m.scope==="shared"&&offer(m,"disable")}
      </div>
    </details>)}
    <div className="bm-actions">
      {!!catalog.page&&<button type="button" onClick={()=>void reload(0)}>{tr("lh.firstMethods")}</button>}
      {catalog.next!==undefined&&<button type="button" onClick={()=>void reload(catalog.next)}>{tr("lh.moreMethods")}</button>}
      <button type="button" className="bm-primary" onClick={setup}>{tr("lh.setup")}</button>
      <button type="button" data-learning-action="recover" onClick={()=>void run(()=>api.recover(space))}>{tr("ll.recover")}</button>
    </div>
    {notice&&<p role="status">{tr(notice)}</p>}
    {!!catalog.history.length&&<details>
      <summary>{tr("lh.history")}</summary>
      {[...groups].reverse().map(([group,items])=><div key={group} className="bm-method-group">
        <small>{tr("lh.group",{number:group})}</small>
        {items.sort((a,b)=>a.ordinal-b.ordinal).map(h=><div key={h.use} className="bm-actions">
          <span>{h.ordinal}. {h.name} · v{h.version} · {tr("lh."+h.action)}</span>
          {!h.retired&&h.action!=="view"&&<button type="button" onClick={()=>void run(()=>api.read(space,
            {...profile,action:"learning.preview",use:h.use}))}>{tr("ll.approve")}</button>}
        </div>)}
      </div>)}
      {review&&<div className="bm-actions">
        <span>{review.title} · {tr("ll.group",{count:review.count})}</span>
        {review.expected?<span>{tr("ll.source")}</span>:<button type="button" data-learning-action="learning.propose"
          onClick={()=>void run(()=>api.apply(space,{...profile,action:"learning.propose",preview:review.preview,expected:0}))}>
          {tr("ll.accept")}</button>}
      </div>}
    </details>}
    <h4>{tr("lh.bound")}</h4>
  </section>
}
