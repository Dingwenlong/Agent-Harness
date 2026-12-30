import {useEffect,useImperativeHandle,useRef,useState} from "react"
import {createPortal} from "react-dom"
import {MessagesSquare,Search} from "lucide-react"
import {text as tr,uiNumber} from "../../../shared/uiLocale"
import {chatError,type ChatRequest,type HistoryRange,type HistorySource,type HistoryPreview} from "../../../shared/homeChat"
import {Sheet} from "../../shell/centaurus"
import type {useHomeChat} from "./homeChat"
import "./historyPicker.css"

type Context=ReturnType<typeof useHomeChat>["context"]
type SourceRequest=Extract<ChatRequest,{op:"sources"}>
type Control=Extract<ChatRequest,{action:"context";ticket:string}>
const lookup=window.harness.homeChat
const messages:Record<string,string>={
  ERR_HISTORY_PREVIOUS_MISSING:"history.missing",ERR_HISTORY_VERSION_CHANGED:"history.changed",
  ERR_HISTORY_UNAVAILABLE:"history.unavailable",ERR_HISTORY_SOURCE_UNVERIFIED:"history.unverified",
  ERR_HISTORY_LIMIT:"ctx.limit",ERR_HISTORY_CHOOSE:"ctx.choose",ERR_HISTORY_UNKNOWN:"ctx.recover"
}
const status=(key:string)=>messages[key]?tr(messages[key]):chatError(key)

// No message list is attached to the assistant reply. Open the original
// receipt on demand, rechecking visibility even when reopened after restart.
export function ContextReceipt({space,session,turn}:{space:string;session:string;turn:{position:number;version:number}}){
  const [visible,show]=useState(false)
  const {position,version}=turn
  return <>
    <button className="ct-minor ctx-source-link" type="button" aria-haspopup="dialog"
      onClick={()=>show(true)}>{tr("ctx.receipt")}</button>
    {visible&&createPortal(<ReceiptReader key={JSON.stringify([space,session,position,version])}
      request={{action:"context",op:"sources",space,session,position,version}}
      close={()=>show(false)}/>,document.body)}
  </>
}

function ReceiptReader({request,close}:{request:SourceRequest;close:()=>void}){
  const [items,display]=useState<HistorySource[]>()
  const [error,report]=useState("")
  const {space,session,position,version}=request
  useEffect(()=>{
    let live=true,timer:ReturnType<typeof setTimeout>
    const hide=()=>{live=false;display(undefined);close()}
    async function read(attempt=0){
      if(!live)return
      const reply=await lookup(request).catch(()=>null)
      if(!live)return
      // Model discovery and preview share this channel on session reopen.
      // Only retry a busy read. Loss of authority must clear the text now.
      if(reply?.error==="ERR_PLAN_BUSY"&&attempt<5){
        display(undefined)
        timer=setTimeout(()=>void read(attempt+1),100*2**attempt)
        return
      }
      if(reply?.error||!reply?.items){
        display(undefined)
        report(reply?.error||"ERR_HISTORY_UNAVAILABLE")
        return
      }
      display(reply.items)
      if(reply.items.length)timer=setTimeout(()=>void read(),5000)
    }
    const off=window.harness.projects.console.onDisconnect(hide)
    window.addEventListener("blur",hide)
    void read()
    return ()=>{live=false;off();clearTimeout(timer);window.removeEventListener("blur",hide)}
  },[space,session,position,version])
  return <Sheet title={tr("ctx.receipt")} close={close}>
    <section className="history-reader" aria-busy={!items&&!error}>
      {error&&<p role="alert">{status(error)}</p>}
      {items&&!items.length&&<p role="status">{tr("ctx.noSources")}</p>}
      {items?.map(item=><article key={item.ref} className="history-selection">
        <strong>{tr("history."+item.role)} · {item.session} · {item.position} · v{item.version}</strong>
        <small> · {tr("ctx."+item.selection)}</small>
        <p>{item.text}</p>
      </article>)}
    </section>
  </Sheet>
}
export function ContextLine({context,issue}:{context:Context;issue?:string}){
  const {choices,choose,delivery}=context
  const h=delivery?.history
  if(!h&&!choices.manual?.length&&issue!=="ERR_HISTORY_UNAVAILABLE")return null
  const count=h?.items.length??0
  const only=choices.mode==="none"&&!choices.manual?.length
  if(h&&!h.error&&!h.pending&&!count&&!only&&h.future==="none"&&h.read==="none")return null
  return <div className="ctx-line">
    {h?.pending?<span role="alert">{tr("ctx.recover")}</span>:<>
      {h?.error?<span role="alert">{delivery?.granted?status(h.error):tr("ctx.network")}</span>:
        h&&<span>{tr("ctx.count",{n:count})} · OpenAI · {h.account} · {tr("ctx.future")}{tr("ctx."+h.future)}</span>}
      {count>0&&<button type="button" aria-haspopup="dialog" onClick={()=>context.openPicker.current?.()}>{tr("ctx.review")}</button>}
      {!only?<button type="button" onClick={()=>choose({mode:"none"})}>{tr("ctx.only")}</button>:
        <button type="button" onClick={()=>choose({})}>{tr("ctx.auto")}</button>}
    </>}
  </div>
}

export function ContextPicker({context,recovered}:{context:Context;recovered:()=>void}){
  const [open,show]=useState(false)
  useImperativeHandle(context.openPicker,()=>()=>show(true),[])
  const h=context.delivery?.history
  const selected=context.choices.manual?.length??0
  if(!open&&!context.blank&&context.delivery&&!h&&!selected)return null
  return <>
    <button type="button" className="meta-pill history-open ctx-open" aria-haspopup="dialog"
      aria-label={tr("ctx.title")} title={tr("ctx.title")} onClick={()=>show(true)}>
      <MessagesSquare size={14}/><span>{selected?tr("ctx.chosen",{n:selected}):tr("ctx.title")}</span>
      {!!h?.items.length&&<b>{h.items.length}</b>}
    </button>
    {open&&createPortal(<Picker context={context} recovered={recovered} close={()=>show(false)}/>,document.body)}
  </>
}

function Picker({context,recovered,close}:{context:Context;recovered:()=>void;close:()=>void}){
  const {space,session,blank,choices,choose,delivery,refresh}=context
  const h=delivery?.history
  const [term,edit]=useState("")
  const [hits,display]=useState<HistorySource[]>()
  const [located,locate]=useState<HistorySource>()
  const [busy,wait]=useState(false)
  const [notice,say]=useState("")
  const stamp=useRef(0)
  const clear=()=>{stamp.current++;display(undefined);locate(undefined);wait(false);say("")}
  useEffect(()=>{stamp.current++;display(undefined);locate(undefined);wait(false)},[space,session,blank,delivery?.ticket])
  useEffect(()=>{
    const off=window.harness.projects.console.onDisconnect(()=>{clear();close()})
    const drop=()=>{display(undefined);locate(undefined)}
    const restore=()=>{if(!busy&&!blank)refresh()}
    window.addEventListener("blur",drop)
    window.addEventListener("focus",restore)
    return ()=>{off();window.removeEventListener("blur",drop);window.removeEventListener("focus",restore)}
  },[busy,blank])
  useEffect(()=>{
    return ()=>{stamp.current++}
  },[])
  useEffect(()=>{
    if(!hits&&!located)return
    const t=setTimeout(()=>{clear();say("ERR_HISTORY_UNAVAILABLE")},110_000)
    return ()=>clearTimeout(t)
  },[hits,located])
  async function search(item?:HistorySource){
    if(busy)return
    clear()
    const expected=stamp.current
    wait(true)
    try{
      const result=await lookup(item
        ?{action:"context",op:"locate",space,session,blank,ref:item.ref}
        :{action:"context",op:"find",space,session,blank,query:term.trim()})
      if(expected!==stamp.current)return
      if(!result.items){if(item)refresh();say(result.error||"ERR_HISTORY_UNAVAILABLE");return}
      if(!item){display(result.items);return}
      const found=result.items.find(x=>x.ref===item.ref)
      if(!found){refresh();say("ERR_HISTORY_UNAVAILABLE");return}
      locate(found)
    }catch{if(expected===stamp.current)say("ERR_HISTORY_UNAVAILABLE")}
    finally{if(expected===stamp.current)wait(false)}
  }
  async function control(input:Control){
    if(busy)return
    clear()
    const expected=stamp.current
    wait(true)
    try{
      const result=await lookup(input)
      if(expected!==stamp.current)return
      if(result.error){say(result.error);return}
      if(!result.cancelled){
        if(input.op!=="grant")choose({})
        if(result.committed)recovered()
        if(result.unbound){say("ERR_HISTORY_UNKNOWN");return}
        close()
      }
    }catch{if(expected===stamp.current)say("ERR_HISTORY_UNKNOWN")}
    finally{if(expected===stamp.current){wait(false);refresh()}}
  }
  const manual=choices.manual??[],excluded=choices.excluded??[]
  function pick(ref:string,remove:boolean){
    if(!blank)clear()
    choose({...choices,
      manual:remove?manual.filter(x=>x!==ref):[...new Set([...manual,ref])],
      excluded:remove?[...new Set([...excluded,ref])]:excluded.filter(x=>x!==ref)})
  }
  const row=(item:HistorySource,preview:boolean)=>{
    const remove=preview||manual.includes(item.ref)
    return <article key={item.ref} className={preview?"history-selection":"history-item"}>
      <div className="row"><strong>{tr("history."+item.role)} · {item.session} · {item.position} · v{item.version}</strong>
        <small>{item.selection?tr("ctx."+item.selection):tr("history.verified")}</small><span className="grow"/>
        <button type="button" disabled={busy} onClick={()=>void search(item)}>{tr("history.locate")}</button>
        <button type="button" className="outline" disabled={busy||!remove&&manual.length>=20}
          onClick={()=>pick(item.ref,remove)}>{tr(remove?"history.remove":"ctx.add")}</button>
      </div>
      <p>{item.text}</p>
    </article>
  }

  return <Sheet title={tr("ctx.title")} close={close}>
    <section className="history-reader ctx-reader" aria-busy={busy}>
      {h&&delivery&&<Permissions key={delivery.ticket} history={h} ticket={delivery.ticket}
        granted={delivery.granted} control={control} busy={busy}/>}
      {h?.error&&<p role="alert">{status(h.error)}</p>}
      {notice&&<p role="status">{status(notice)}</p>}
      {!h?.pending&&<>
        <div className="row">
          <strong>{h&&!h.error?tr("ctx.count",{n:h.items.length}):tr("ctx.chosen",{n:manual.length})}</strong>
          {h?.bytes!==undefined&&<small>{uiNumber(h.bytes)} / 16 KiB</small>}
          <span className="grow"/>
          {h?.read==="project"&&<button className="outline" disabled={busy} onClick={()=>{clear();choose({mode:"session"})}}>{tr("ctx.sessionOnly")}</button>}
          <button className="outline" disabled={busy} onClick={()=>{clear();choose({mode:"none"})}}>{tr("ctx.only")}</button>
          {(choices.mode||excluded.length>0)&&<button className="outline" disabled={busy} onClick={()=>{clear();choose({})}}>{tr("ctx.auto")}</button>}
        </div>
        {h?.items.map(item=>row(item,true))}
        <p>{tr("ctx.hint")}</p>
        <form onSubmit={e=>{e.preventDefault();void search()}}>
          <input type="search" value={term} disabled={busy} maxLength={128}
            aria-label={tr("history.search")} placeholder={tr("history.search")}
            onChange={e=>{clear();edit(e.target.value)}}/>
          <button type="submit" className="primary" disabled={busy} aria-label={tr("history.search")}><Search size={15}/></button>
        </form>
        {hits&&!hits.length&&<p role="status">{tr("history.empty")}</p>}
        {hits?.map(item=>row(item,false))}
        {located&&<article className="history-selection"><strong>{tr("history.selected")} · {tr("history.verified")}</strong>
          <p>{located.text}</p>
          <button className="outline" disabled={busy||!manual.includes(located.ref)&&manual.length>=20}
            onClick={()=>pick(located.ref,manual.includes(located.ref))}>
            {tr(manual.includes(located.ref)?"history.remove":"ctx.add")}
          </button>
        </article>}
      </>}
    </section>
  </Sheet>
}

function Permissions({history:h,ticket,granted,control,busy}:{
  history:HistoryPreview;ticket:string;granted:boolean;control:(input:Control)=>Promise<void>;busy:boolean
}){
  const [read,setRead]=useState(h.read)
  const [future,setFuture]=useState(h.future)
  const ranges=["none","session","project"].map(key=><option key={key} value={key}>{tr("ctx."+key)}</option>)
  return <>
    <div className="row"><strong>OpenAI · {h.account} · {h.model}</strong><span className="grow"/>
      {h.pending?<button disabled={busy} className="outline" onClick={()=>void control({action:"context",op:"recover",ticket})}>{tr("ctx.recover")}</button>:
        !granted?<button disabled={busy} className="outline" onClick={()=>void control({action:"context",op:"grant",ticket})}>{tr("ctx.allow")}</button>:
        h.project&&<button disabled={busy} onClick={()=>void control({action:"context",op:"policy",ticket,choice:{read:"disable_project",future:"none"}})}>{tr("ctx.disable_project")}</button>}
    </div>
    <div className="row">
      <label>{tr("ctx.read")}<select disabled={busy||h.pending||!granted} value={read}
        onChange={e=>setRead(e.target.value as HistoryRange)}>{ranges}</select></label>
      <label>{tr("ctx.future")}<select disabled={busy||h.pending||!granted} value={future}
        onChange={e=>setFuture(e.target.value as HistoryRange)}>{ranges}</select></label>
      {granted&&!h.pending&&<button className="primary" disabled={busy||read===h.read&&future===h.future}
        onClick={()=>void control({action:"context",op:"policy",ticket,choice:{read,future}})}>{tr("ctx.apply")}</button>}
    </div>
    <small>{tr(granted?"ctx.disclosure":"ctx.online")}</small>
  </>
}
