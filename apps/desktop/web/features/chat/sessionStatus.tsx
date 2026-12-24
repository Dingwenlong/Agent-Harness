import {text as tr} from "../../../shared/uiLocale"
import {useEffect,useId,useRef,useState,type ReactNode} from "react"
import {Database,Folder} from "lucide-react"
import type {Project} from "../../../shared/projectTasks"
import "./sessionStatus.css"

export function SessionProject({project}:{project:Project}){
  return <span className="session-folder" title={tr("chat.owner",{name:project.name})}>
    <Folder size={14}/><span className="ct-cut">{project.name}</span>
  </span>
}

const usageLabels={get tokens(){return tr("chat.usage")},get context(){return tr("chat.contextTitle")}}
type Usage=keyof typeof usageLabels

// Session totals and the model's current context window have different scopes.
// Neither can be inferred from the last turn's receipt.
function UsageDetail({kind}:{kind:Usage}){
  const context=kind==="context"
  const rows=context?["system","tools","messages"]:["cache","input","uncached","read","write","output"]
  return <>
    <div className="usage-head">
      {context?<>{tr("chat.contextUsed")} —<strong>— / —</strong></>:<><Database size={14}/>{tr("chat.usage")}<strong>—</strong></>}
    </div>
    {context&&<div className="usage-track" aria-hidden="true"/>}
    <dl>{rows.map(label=><div key={label}><dt>{tr("chat."+label)}</dt><dd>—</dd></div>)}</dl>
  </>
}

function SessionUsage({blocked}:{blocked:boolean}){
  const id=useId()
  const host=useRef<HTMLDivElement>(null)
  const [open,setOpen]=useState<{kind:Usage;pinned:boolean}>()
  useEffect(()=>{
    if(!open)return
    const close=()=>setOpen(undefined)
    if(blocked){close();return}
    const outside=(event:Event)=>{if(!host.current?.contains(event.target as Node))close()}
    const escape=(event:KeyboardEvent)=>{
      if(event.key!=="Escape"||event.isComposing)return
      event.stopPropagation()
      close()
    }
    document.addEventListener("pointerdown",outside,true)
    document.addEventListener("focusin",outside,true)
    document.addEventListener("keydown",escape,true)
    window.addEventListener("blur",close)
    return ()=>{
      document.removeEventListener("pointerdown",outside,true)
      document.removeEventListener("focusin",outside,true)
      document.removeEventListener("keydown",escape,true)
      window.removeEventListener("blur",close)
    }
  },[open,blocked])
  const preview=(kind:Usage)=>setOpen({kind,pinned:false})
  const leave=()=>setOpen(current=>current?.pinned?current:undefined)
  return <div className="session-usage" ref={host}>
    {(["tokens","context"] as const).map(kind=>{
      const visible=!blocked&&open?.kind===kind
      const pinned=visible&&open?.pinned
      return <div key={kind} className="usage-slot" onPointerLeave={leave}>
        <button type="button" aria-label={usageLabels[kind]} aria-expanded={visible}
          aria-describedby={visible?id:undefined}
          onPointerEnter={e=>{if(!open?.pinned&&e.pointerType!=="touch")preview(kind)}}
          onFocus={e=>{if(e.currentTarget.matches(":focus-visible"))preview(kind)}}
          onBlur={leave} onClick={()=>setOpen(pinned?undefined:{kind,pinned:true})}>
          {kind==="tokens"?<><Database size={14}/>{tr("chat.total")} —<span className="usage-cache">· {tr("chat.cache")} —</span></>:
            <><span className="usage-ring" aria-hidden="true"/>{tr("chat.context")} —</>}
        </button>
        {visible&&<div role="tooltip" id={id} className="usage-pop" data-kind={kind}>
          <UsageDetail kind={kind}/>
        </div>}
      </div>
    })}
  </div>
}

export function SessionStatus({project,blocked,children}:{project:Project;blocked:boolean;children:ReactNode}){
  return <div className="session-status" role="group" aria-label={tr("chat.status")} inert={blocked}>
    <SessionProject project={project}/>
    {children}
    <SessionUsage blocked={blocked}/>
  </div>
}
