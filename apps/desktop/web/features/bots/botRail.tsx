import React,{useContext,useEffect,useId,useLayoutEffect,useMemo,useRef,useState} from "react"
import {createPortal} from "react-dom"
import {UsersRound} from "lucide-react"
import {text as tr} from "../../../shared/uiLocale"
import {groupWork,type BotState,type MemberWork,type Observation,type Work} from "./botStatus"

const faces=[
    <svg aria-hidden="true" viewBox="0 0 24 24"><path d="M12 7V3H9M7 7h10a3 3 0 0 1 3 3v7a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3v-7a3 3 0 0 1 3-3ZM2 12v3m20-3v3M9 12v2m6-2v2"/></svg>,
    <svg aria-hidden="true" viewBox="0 0 24 24"><path d="M3 13v-1a9 9 0 0 1 18 0v4a5 5 0 0 1-5 5h-4M5 11H3a1 1 0 0 0-1 1v4a1 1 0 0 0 1 1h2zm14 0h2a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1h-2zM9 11v3m6-3v3"/></svg>,
    <svg aria-hidden="true" viewBox="0 0 24 24"><path d="M3 13V5l5 3a14 14 0 0 1 8 0l5-3v8a7 7 0 0 1-7 7h-4a7 7 0 0 1-7-7ZM7 13l2-1 1 1m4 0 1-1 2 1M11 16h2"/></svg>,
]

// A live view publishes only its already-authorized read model. Never open
// another console page: doing so would retire the foreground page's grants.
export const BotActivity=React.createContext<React.Dispatch<React.SetStateAction<Observation|undefined>>>(()=>{})
export function useBotActivity(value?:Observation){
  const publish=useContext(BotActivity)
  useLayoutEffect(()=>{
    if(!value)return
    publish(value)
    // A late cleanup can only retire its own publication.
    return ()=>publish(current=>current===value?undefined:current)
  },[publish,value])
}

function useCompletion(rows:Work[]){
  const prior=useRef(new Set<string>())
  const [flashes,set]=useState(new Map<string,number>())
  useLayoutEffect(()=>{
    const seen=prior.current
    prior.current=new Set(rows.filter(w=>w.status!=="done"&&w.status!=="idle").map(w=>w.id))
    const finished=rows.filter(w=>w.status==="done"&&seen.has(w.id))
    if(finished.length)set(old=>{
      const next=new Map(old)
      for(const row of finished)next.set(row.id,Date.now()+3000)
      return next
    })
  },[rows])
  useEffect(()=>{
    if(!flashes.size)return
    const timer=setTimeout(()=>set(old=>new Map([...old].filter(([,end])=>end>Date.now()))),
      Math.max(0,Math.min(...flashes.values())-Date.now()))
    return ()=>clearTimeout(timer)
  },[flashes])
  return useMemo(()=>groupWork(rows.filter(w=>w.status!=="done"||flashes.has(w.id))),[rows,flashes])
}

function Signal({state}:{state:BotState}){
  return <i className="bot-signal" aria-hidden="true" data-state={state}/>
}

function MemberEntry({show,disabled}:{show:()=>void;disabled:boolean}){
  const [caption,mount]=useState<HTMLElement|null>(null)
  useLayoutEffect(()=>{
    const narrow=matchMedia("(max-width:720px)")
    const update=()=>mount(narrow.matches?document.querySelector<HTMLElement>(".desktop .shell-tools"):null)
    update()
    narrow.addEventListener("change",update)
    return ()=>narrow.removeEventListener("change",update)
  },[])
  const entry=<button type="button" className="bot-members-entry" onClick={show} disabled={disabled}
    aria-label={tr("bm.title")} title={tr("bm.title")} aria-haspopup="dialog"><UsersRound aria-hidden="true"/></button>
  return caption?createPortal(entry,caption):entry
}

export function BotRail({rows,scope,names=[tr("bot.code"),tr("bot.planner"),tr("bot.docs")],disabled=false,unavailable=false,view,onMembers,members}:{
  onMembers?:()=>void
  members?:MemberWork[]
  rows:Work[];scope:string;names?:string[];disabled?:boolean;unavailable?:boolean;view?:(row:Work)=>void
}){
  const slots=useCompletion(rows)
  const roster=members&&(unavailable?[]:members)
  const icons=roster?faces.slice(0,Math.max(1,roster.length)):faces
  const [hover,preview]=useState<number>()
  const [opened,open]=useState<number>()
  const rail=useRef<HTMLDivElement>(null)
  const buttons=useRef<(HTMLButtonElement|null)[]>([])
  const panel=useId()
  const selected=opened??hover
  const close=()=>{open(undefined);preview(undefined)}
  useLayoutEffect(()=>{close()},[disabled,unavailable,scope,members])
  useEffect(()=>{
    if(selected===undefined)return
    const outside=(e:Event)=>{if(!rail.current?.contains(e.target as Node))close()}
    const escape=(e:KeyboardEvent)=>{
      if(e.key!=="Escape"||e.isComposing)return
      e.stopPropagation()
      if(opened!==undefined)buttons.current[opened]?.focus({preventScroll:true})
      close()
    }
    const narrow=matchMedia("(max-width:720px)")
    document.addEventListener("pointerdown",outside,true)
    document.addEventListener("focusin",outside,true)
    document.addEventListener("keydown",escape,true)
    window.addEventListener("blur",close)
    narrow.addEventListener("change",close)
    return ()=>{
      document.removeEventListener("pointerdown",outside,true)
      document.removeEventListener("focusin",outside,true)
      document.removeEventListener("keydown",escape,true)
      window.removeEventListener("blur",close)
      narrow.removeEventListener("change",close)
    }
  },[selected,opened])
  return <div ref={rail} className="bot-rail" role="group" aria-label={tr("bot.status")} inert={disabled}>
    {icons.map((face,i)=>{
      const more=roster&&i===2&&roster.length>3
      const work=unavailable?[]:more?roster.slice(2).flatMap(m=>m.work.map(w=>({...w,title:m.label+" · "+w.title}))):
        roster?roster[i]?.work??[]:slots[i]
      const absent=roster?.length===0&&!unavailable
      const state=unavailable||absent?"unknown":work[0]?.status??"idle"
      const name=roster?more||!roster[i]?tr("bm.title"):roster[i].label:names[i]
      const label=tr(absent?"center.assignee":"bot."+state)
      const pinned=opened===i
      const visible=!disabled&&i===selected
      return <div className="bot-slot" key={i} onPointerLeave={()=>preview(undefined)}>
        <button type="button" className="bot-face" ref={el=>{buttons.current[i]=el}}
          data-state={state} aria-label={name+" · "+label}
          aria-expanded={pinned} aria-controls={visible?panel:undefined} aria-haspopup="dialog"
          aria-describedby={visible&&!pinned?panel:undefined}
          onPointerEnter={e=>{if(opened===undefined&&e.pointerType!=="touch")preview(i)}}
          onFocus={e=>{if(e.currentTarget.matches(":focus-visible"))preview(i)}}
          onBlur={()=>preview(undefined)}
          onClick={()=>{preview(undefined);open(pinned?undefined:i)}}>
          {face}<Signal state={state}/>
        </button>
        {visible&&<div className="bot-pop" id={panel} role={pinned?"dialog":"tooltip"}
          aria-label={pinned?tr("bot.label",{name}):undefined}>
          <div className="bot-head"><b>{name}</b><span><Signal state={state}/>{label}</span></div>
          {pinned&&<div className="bot-scope">{scope} · {tr("bot.details")}</div>}
          {!work.length&&!absent&&<div className="bot-item">{tr(unavailable?"bot.unknownProgress":"bot.empty")}</div>}
          {work.slice(0,pinned?work.length:1).map(item=><div key={item.id} className="bot-item">
            <div>{item.title}</div><div className="bot-note">{item.note}</div>
            {pinned&&(item.view||view)&&<button className="bot-view" onClick={()=>{close();if(item.view)item.view();else view?.(item)}}>{tr("bot.view")}</button>}
          </div>)}
          {!pinned&&work.length>1&&<div className="bot-note">{tr("bot.more",{count:work.length-1})}</div>}
          {pinned&&<button className="bot-close" onClick={()=>{buttons.current[i]?.focus({preventScroll:true});close()}}>{tr("bot.close")}</button>}
        </div>}
      </div>
    })}
    {onMembers&&<MemberEntry show={()=>{close();onMembers()}} disabled={disabled}/>}
  </div>
}
