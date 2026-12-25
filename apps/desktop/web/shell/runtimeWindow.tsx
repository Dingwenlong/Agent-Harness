import {text as tr,uiStatus} from "../../shared/uiLocale"
import {WindowLanguage} from "../features/settings/locale"
import React,{useEffect,useState} from "react"
import {ArrowRight,ClipboardList,RefreshCw} from "lucide-react"
import type {RuntimeAction,RuntimeEvidence,RuntimeMode,RuntimePage} from "../../shared/runtime"
import {HarnessClient,HarnessError} from "../../shared/sdk"
import {desktopTransport} from "./harnessTransport"
import type {RuntimeReview} from "../../shared/projectTasks"
import {useAppearance} from "../features/settings/appearancePanel"
import {DesktopFrame} from "./shell"
import {HistoryPicker} from "../features/chat/historyPicker"
import "./runtimeWindow.css"

export function RuntimeWindow({children}:{children:(review?:RuntimeReview,coldStart?:boolean)=>React.ReactNode}){
  const [coldStart,setColdStart]=useState(false)
  const [mode,setMode]=useState<RuntimeMode>()
  const [review,setReview]=useState<RuntimeReview>()
  useEffect(()=>{
    let disconnected=false
    const off=window.harness.onRuntimeClosed(()=>{disconnected=true;setMode("unavailable")})
    void window.harness.runtime({action:"mode"}).then(result=>{
      if(disconnected)return
      setColdStart("mode" in result&&result.mode==="owned"&&result.coldStart===true)
      setMode("mode" in result?result.mode:"unavailable")
    }).catch(()=>setMode("unavailable"))
    return off
  },[])
  if(!mode)return null
  if(mode==="owned"||mode==="reattached")return children(review,coldStart)
  return <Attached key={mode} unavailable={mode==="unavailable"}
    ready={value=>{setColdStart(false);setReview(value);setMode("owned")}} offline={()=>setMode("unavailable")}/>
}

function Attached({unavailable,ready,offline}:{
  unavailable:boolean;ready:(review?:RuntimeReview)=>void;offline:()=>void
}){
  useAppearance()
  const [client,connected]=useState<HarnessClient>()
  const [page,setPage]=useState<RuntimePage>()
  const [view,setView]=useState<{row:string;detail:RuntimeEvidence}>()
  const [busy,wait]=useState(false)
  const [error,notice]=useState("")
  async function act(command:Extract<RuntimeAction,{action:"list"|"next"|"read"|"handoff"}>,api=client){
    if(busy||unavailable||!api)return
    wait(true);notice("")
    try{
      if(command.action==="handoff"){
        // This one-shot user gesture belongs only to the native host.
        const result=await window.harness.runtime(command)
        if("ready" in result)return ready(result.review)
        if("error" in result&&result.error!=="unavailable")throw new HarnessError(result.error)
        return offline()
      }
      if(command.action==="read")setView({row:command.row,detail:await api.task(command.row)})
      else{
        const next=await api.open(command.action==="next"?{next:true}:{project:command.project})
        setPage(next);setView(undefined)
      }
    }catch(e){
      if(!(e instanceof HarnessError))return offline()
      if(e.code==="stale"){setPage(undefined);setView(undefined);notice("runtime.stale")}
      else if(e.code==="busy")notice("runtime.busy")
      else if(e.code==="cancelled")notice("runtime.cancelled")
      else offline()
    }finally{wait(false)}
  }
  useEffect(()=>{
    if(unavailable)return
    let disposed=false,session:HarnessClient|undefined
    const lost=()=>{if(!disposed)offline()}
    const {runtime,onRuntimeClosed}=window.harness
    void HarnessClient.connect(desktopTransport({runtime,onRuntimeClosed}),lost).then(api=>{
      if(disposed)return api.disconnect()
      session=api
      connected(api)
      void act({action:"list"},api)
    }).catch(lost)
    return ()=>{disposed=true;session?.disconnect()}
  },[unavailable])
  const detail=view?.detail
  return <DesktopFrame title={tr("runtime.title")}>
    <main className="runtime-browser">
      {unavailable?<div className="runtime-empty" role="alert">
        <WindowLanguage/>
        <h2>{tr("runtime.offline")}</h2>
        <p>{tr("runtime.unavailable")}</p>
      </div>:<>
        <header>
          <h2>{tr("runtime.title")}</h2><span>{tr("runtime.readOnly")}</span>
          <select aria-label={tr("nav.projects")} disabled={busy||!page} value={page?.project??""}
            onChange={e=>void act({action:"list",project:e.target.value})}>
            {page?.projects.map(p=><option key={p.token} value={p.token}>{p.name}</option>)}
          </select>
          <WindowLanguage/>
          {client&&page?.history&&<HistoryPicker key={page.project} read={query=>client.find(page.project,query)}/>}
          <button className="outline" disabled={busy} onClick={()=>void act({action:"list",...(page?{project:page.project}:{})})}>
            <RefreshCw size={14}/>{tr("common.refresh")}
          </button>
        </header>
        {error&&<p role="alert">{tr(error)}</p>}
        <div className="runtime-columns">
          <nav aria-label={tr("runtime.list")}>
            {page?.rows.map(item=><button key={item.row} aria-pressed={item.row===view?.row} disabled={busy}
              onClick={()=>void act({action:"read",row:item.row})}>
              <ClipboardList size={16}/><span>{item.title}</span><small>{uiStatus(item.state)}</small>
            </button>)}
            {page?.more&&<button disabled={busy} onClick={()=>void act({action:"next"})}>{tr("console.next")} <ArrowRight size={14}/></button>}
            {!page?.rows.length&&<p>{busy?tr("runtime.reading"):tr("runtime.empty")}</p>}
          </nav>
          <article aria-label={tr("runtime.evidence")}>
            {!detail?<p>{tr("runtime.pick")}</p>:<>
              <h2>{detail.title}</h2>
              <small>{uiStatus(detail.state)}</small>
              <h3>{tr("runtime.goal")}</h3><p>{detail.goal}</p>
              <h3>{tr("runtime.criteria")}</h3><p>{detail.criterion}</p>
              {detail.version&&<>
                <h3>{tr("runtime.checklist")} · v{detail.version}</h3>
                <pre>{detail.output}</pre>
                <h3>{tr("runtime.evidence")}</h3><p>{detail.evidence}</p>
                <small>SHA-256 · {detail.hash}</small>
              </>}
            </>}
          </article>
        </div>
        <footer>
          <span>{tr("runtime.wait")}</span>
          {view?.detail.reviewable?
            <button className="primary" data-runtime-handoff={view.row} disabled={busy}
              onClick={()=>void act({action:"handoff",row:view.row})}>{tr("runtime.review")} <ArrowRight size={15}/></button>:
            <button className="outline" data-runtime-handoff="desktop" disabled={busy}
              onClick={()=>void act({action:"handoff"})}>{tr("runtime.switch")} <ArrowRight size={15}/></button>}
        </footer>
      </>}
    </main>
  </DesktopFrame>
}
