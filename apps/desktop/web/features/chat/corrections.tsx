import {useEffect,useRef,useState} from "react"
import {ArrowLeft,Search} from "lucide-react"
import {canReplace,type CorrectionItem,type CorrectionMode,type CorrectionPage} from "../../../shared/learning"
import {text as tr} from "../../../shared/uiLocale"

type Props={space:string;mode:CorrectionMode;changed?:()=>void;back:()=>void}
type Action="history.correct"|"history.withdraw"|"recover"
function label(item:CorrectionItem){
  return [tr(item.role==="goal"?"history.user":"history.assistant"),item.position,"v"+item.version,
    tr("hc."+item.residence),item.state==="current"?"":tr("hc."+item.state)].filter(Boolean).join(" · ")
}

// A separate, modal selection. Neither message body is copied to the
// composer, persisted in the renderer, or included in a write request.
export function Corrections({space,mode,changed,back}:Props){
  const api=window.harness.learning!
  const [term,edit]=useState("")
  const [page,display]=useState<CorrectionPage&{index:number}>()
  const [old,select]=useState<CorrectionItem>()
  const [next,replace]=useState<CorrectionItem>()
  const [busy,wait]=useState(false)
  const [notice,tell]=useState("")
  const generation=useRef(0)
  const expiry=useRef<ReturnType<typeof setTimeout>|undefined>(undefined)
  const submitting=useRef(false)
  const search=useRef<HTMLInputElement>(null),review=useRef<HTMLElement>(null)
  function clear(){
    generation.current++
    clearTimeout(expiry.current)
    expiry.current=undefined
    void api.clear().catch(()=>{})
  }
  function reset(message:string){
    clear()
    display(undefined);select(undefined);replace(undefined);wait(false);tell(message)
  }
  async function read(index=0,message=""){
    const epoch=++generation.current
    wait(true);tell(message)
    // A new search may keep the original selected on another page.
    // Never extend its lifetime by navigating or repeating that search.
    expiry.current??=setTimeout(()=>{
      // The native challenge owns its own lifetime. Let it settle, but don't
      // renew a selection if the user cancels after its original deadline.
      expiry.current=undefined
      if(!submitting.current)reset("hc.expired")
    },110_000)
    try{
      const result=await api.read(space,{action:"history.list",domain:"project",query:term.trim(),page:index})
      if(generation.current!==epoch)return
      if(old&&result.items.some(row=>row.identity===old.identity&&row.target!==old.target)){
        reset("history.changed")
        return
      }
      display({...result,index})
    }catch{if(generation.current===epoch)reset("ll.error")}
    finally{if(generation.current===epoch)wait(false)}
  }
  useEffect(()=>{
    void read()
    return clear
  },[])
  useEffect(()=>{
    if(next||old&&mode==="withdraw")review.current?.focus()
    else search.current?.focus()
  },[old,next])
  async function submit(action:Action){
    if(busy||submitting.current||action!=="recover"&&!old||action==="history.correct"&&!next)return
    const epoch=++generation.current
    submitting.current=true
    wait(true);tell("")
    try{
      const result=action==="recover"?await api.recover(space):
        (await api.apply(space,{domain:"project",action,target:old!.target,expected:old!.revision,
          ...action==="history.correct"&&{source:next!.target,source_rev:next!.revision}})).status
      submitting.current=false
      if(generation.current!==epoch)return
      if(result==="pending"){reset("ll.pending");return}
      if(result!=="none")changed?.()
      reset("")
      await read(0,result==="none"?"ll.nothing":result==="cleared"?"ll.cleared":"ll.done")
    }catch(error){
      submitting.current=false
      if(generation.current!==epoch)return
      const code=String(error)
      if(code.includes("ERR_LEARNING_CANCELLED")){
        if(!expiry.current)reset("hc.expired")
        else{tell("hc.cancelled");wait(false)}
      }
      else{
        if(action!=="recover")changed?.()
        reset(code.includes("ERR_LEARNING_UNKNOWN")?"ll.pending":"ll.error")
      }
    }
  }
  const selected=(item:CorrectionItem,title:string)=><article className="history-selection">
    <strong>{tr(title)}</strong> <small>{label(item)}</small>
    <p tabIndex={0}>{item.text}</p>
  </article>
  const action=(name:Action,title:string)=><button type="button" className={name==="history.correct"?"primary":"outline"}
    data-learning-action={name} disabled={busy} onClick={()=>void submit(name)}>{tr(title)}</button>
  const choices=page?.items.filter(item=>!old||item.identity!==old.identity&&old.replacement!==item.identity&&canReplace(old,item))
  return <section className="history-reader history-corrections" aria-busy={busy}>
    <div className="row">
      <button type="button" className="outline" disabled={busy} onClick={back}><ArrowLeft size={14}/>{tr("hc.back")}</button>
      <span className="grow"/>{action("recover","ll.recover")}
    </div>
    <p>{tr(mode==="edit"?"hc.info":"hc.maintenance")}</p>
    {notice&&<p role="status">{tr(notice)}</p>}
    {old&&<section ref={review} tabIndex={-1} className="hc-review" aria-label={tr("hc.original")}>
      {selected(old,"hc.original")}
      {next&&selected(next,"hc.new")}
      {old.state==="replaced"&&!next&&<small>{tr("hc.keep")}</small>}
      <div className="row">
        <button type="button" className="outline" disabled={busy} onClick={()=>{
          if(next)replace(undefined)
          else select(undefined)
          tell("")
        }}>{tr("ctx.cancel")}</button>
        {next?action("history.correct",old.state==="replaced"?"hc.replace":"hc.confirm"):
          old.state==="replaced"&&action("history.withdraw","hc.withdraw")}
      </div>
    </section>}
    {!next&&(!old||mode==="edit")&&<>
      {old&&<p>{tr("hc.compatible")}</p>}
      <form onSubmit={e=>{e.preventDefault();if(!busy)void read()}}>
        <input ref={search} type="search" disabled={busy} value={term} maxLength={128}
          aria-label={tr("history.search")} placeholder={tr("history.search")}
          onChange={e=>{edit(e.target.value);display(undefined);tell("")}}/>
        <button className="primary" disabled={busy} type="submit" aria-label={tr("history.search")}><Search size={15}/></button>
      </form>
      {choices&&!choices.length&&!busy&&<p role="status">{tr("history.empty")}</p>}
      {choices?.map(row=><article key={row.target} className="history-item">
        <div className="row"><strong>{label(row)}</strong><span className="grow"/>
          <button type="button" className="outline" disabled={busy} onClick={()=>{
            tell("")
            if(old)replace(row)
            else select(row)
          }}>{tr(old?"hc.select":mode==="withdraw"?"history.locate":"hc.choose")}</button>
        </div>
        <p>{row.text}</p>
      </article>)}
      {page&&(page.index>0||page.next!==undefined)&&<div className="row">
        {page.index>0&&<button type="button" disabled={busy} className="outline" onClick={()=>void read(page.index-1)}>{tr("hc.previous")}</button>}
        {page.next!==undefined&&<button type="button" disabled={busy} className="outline" onClick={()=>void read(page.next)}>{tr("history.next")}</button>}
      </div>}
    </>}
  </section>
}
