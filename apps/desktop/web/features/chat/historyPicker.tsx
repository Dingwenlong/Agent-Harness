import {useEffect,useRef,useState} from "react"
import {createPortal} from "react-dom"
import {History,Search} from "lucide-react"
import {text as tr} from "../../../shared/uiLocale"
import type {HistoryItem,HistoryPage,HistoryQuery,HistoryRead} from "../../../shared/history"
import type {CorrectionMode} from "../../../shared/learning"
import {Corrections} from "./corrections"
import {Sheet} from "../../shell/centaurus"
import "./historyPicker.css"

// Neither the conversation composer nor its selection/quote handlers receive
// a message. Keep this reader in a separate modal and discard state on close.
type Picker={read:HistoryRead;session?:string;space?:string;changed?:()=>void}
export function HistoryPicker({read,session,space,changed}:Picker){
  const [open,show]=useState(false)
  return <>
    <button className="meta-pill history-open" type="button" onClick={()=>show(true)}
      aria-haspopup="dialog" aria-label={tr("history.title")} title={tr("history.title")}>
      <History size={14}/><span>{tr("history.title")}</span>
    </button>
    {open&&createPortal(<Viewer read={read} session={session} space={space} changed={changed} close={()=>show(false)}/>,document.body)}
  </>
}

function Viewer({read,session,space,changed,close}:Picker&{close:()=>void}){
  const [mode,allow]=useState<CorrectionMode>()
  const [correct,switchView]=useState(false)
  const [term,edit]=useState("")
  const [page,display]=useState<HistoryPage>()
  const [selected,select]=useState<HistoryItem>()
  const [busy,wait]=useState(false)
  const [notice,say]=useState("")
  const generation=useRef(0)
  const expires=useRef<ReturnType<typeof setTimeout>|undefined>(undefined)
  function clear(){
    generation.current++
    clearTimeout(expires.current)
    display(undefined)
    select(undefined)
    wait(false)
  }
  useEffect(()=>{
    let live=true
    if(space)void window.harness.learning?.available().then(r=>{if(live)allow(r.corrections)}).catch(()=>{})
    const off=window.harness.projects.console.onDisconnect(()=>{clear();close()})
    return ()=>{live=false;off();generation.current++;clearTimeout(expires.current)}
  },[])
  function dismiss(){
    clear()
    void read({mode:"only_this"}).catch(()=>{})
    close()
  }
  async function run(q:HistoryQuery){
    if(busy)return
    const remove=q.mode==="only_this",locate=q.mode==="search"&&"source_ref" in q
    const next=q.mode==="search"&&"cursor" in q
    if(!remove&&!locate&&!next)clear()
    const expected=++generation.current
    wait(true);say("")
    try{
      const result=await read(q)
      if(generation.current!==expected)return
      if(result.availability!=="available"){
        clear()
        say(result.availability==="missing"?"history.missing":"history.changed")
        return
      }
      if(remove){
        if(q.source_ref){
          display(v=>v&&({...v,items:v.items.filter(i=>i.source_ref!==q.source_ref)}))
          select(undefined)
        }else clear()
        return
      }
      if(locate){
        if(result.items.length!==1||result.items[0].source_ref!==q.source_ref)throw Error()
        select(result.items[0])
      }else{
        display(result);select(undefined)
        if(!next)expires.current=setTimeout(()=>{clear();say("history.unavailable")},110_000)
      }
    }catch{
      if(generation.current===expected){clear();say("history.unavailable")}
    }finally{if(generation.current===expected)wait(false)}
  }
  const search=(cursor?:string)=>void run({mode:"search",query:term.trim(),...(cursor?{cursor}:{})})
  if(correct&&mode&&space)return <Sheet title={tr("hc.open")} close={dismiss}>
    <Corrections space={space} mode={mode} changed={changed} back={()=>switchView(false)}/>
  </Sheet>
  return <Sheet title={tr("history.title")} close={dismiss}>
    <section className="history-reader" aria-busy={busy}>
      <p>{tr("history.private")}</p>
      <form onSubmit={e=>{e.preventDefault();search()}}>
        <input autoFocus type="search" value={term} disabled={busy} maxLength={256}
          aria-label={tr("history.search")} placeholder={tr("history.search")}
          onChange={e=>{edit(e.target.value);clear();say("")}}/>
        <button type="submit" className="primary" disabled={busy} aria-label={tr("history.search")}><Search size={15}/></button>
      </form>
      <div className="row">
        {mode&&<button type="button" className="outline history-correct" disabled={busy} onClick={()=>{
          clear();say("");edit("");switchView(true)
          void read({mode:"only_this"}).catch(()=>{})
        }}>{tr("hc.open")}</button>}
        {session&&<button type="button" className="outline history-previous" disabled={busy}
          onClick={()=>void run({mode:"previous",session})}>{tr("history.previous")}</button>}
        <button type="button" className="outline history-only" disabled={busy} onClick={dismiss}>{tr("history.only")}</button>
      </div>
      {notice&&<p role="status">{tr(notice)}</p>}
      {selected&&<article className="history-selection" aria-label={tr("history.selected")}>
        <strong>{tr("history.selected")} · {tr("history."+selected.provenance)}</strong>
        <p>{selected.text}</p>
        <button type="button" className="outline" disabled={busy} onClick={()=>void run({mode:"only_this",source_ref:selected.source_ref})}>{tr("history.remove")}</button>
      </article>}
      {page&&!page.items.length&&<p role="status">{tr("history.empty")}</p>}
      {page?.items.map(row=><article key={row.source_ref} className="history-item">
        <div className="row"><strong>{tr("history."+row.role)} · {row.position} · v{row.version}</strong>
          <small>{tr("history."+row.provenance)}</small><span className="grow"/>
          <button type="button" className="outline" disabled={busy}
            onClick={()=>void run({mode:"search",source_ref:row.source_ref})}>{tr("history.locate")}</button>
        </div>
        <p>{row.text}</p>
      </article>)}
      {page?.cursor&&<button type="button" disabled={busy} className="outline" onClick={()=>search(page.cursor!)}>{tr("history.next")}</button>}
    </section>
  </Sheet>
}
