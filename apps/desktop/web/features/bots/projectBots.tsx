import React,{useEffect,useLayoutEffect,useMemo,useState} from "react"
import {text as tr,uiLocale,uiStatus} from "../../../shared/uiLocale"
import {stages} from "../../../shared/agentConsole"
import type {ProjectState} from "../../../shared/projectTasks"
import type {ProjectHit} from "../search/workspaceEntries"
import {BotActivity,BotRail} from "./botRail"
import {memberWork,projectWork,type MemberWork,type Observation,type Preview} from "./botStatus"

// One project summary, independent from the filtered cockpit. Changes arrive
// over the existing project stream. Without coverage, wait for explicit focus
// or a workspace change instead of polling or claiming the members are idle.
function useProjectMembers(scope:string|undefined,data?:ProjectState){
  const [members,set]=useState<MemberWork[]>()
  const locale=uiLocale()
  useLayoutEffect(()=>{
    const {center,console:events}=window.harness.projects
    set(undefined)
    if(!scope||!center||!events)return
    let active=true,seq=0,current:string|undefined,watching=false,timer:ReturnType<typeof setTimeout>|undefined
    function retire(){
      clearTimeout(timer)
      if(current)void center.close(current).catch(()=>{})
      current=undefined
      watching=false
      if(active)set(undefined)
    }
    async function load(){
      const request=++seq
      retire()
      try{
        const result=await center.page({scope:scope!,mode:"all",group:"all",query:"",legacyStatus:null,cursor:null,members:true})
        if("error" in result)return
        const page=result.ok
        if(!active||request!==seq||page.coverage!=="full"||!page.memberGroups){
          void center.close(page.snapshot).catch(()=>{})
          return
        }
        current=page.snapshot
        timer=setTimeout(()=>{if(current===page.snapshot)retire()},120000)
        if(page.live&&!await center.watch(page.snapshot)){
          if(current===page.snapshot)retire()
          return
        }
        if(!active||current!==page.snapshot)return
        watching=page.live
        set(memberWork(page,row=>{
          const stage=stages[row.stage as keyof typeof stages]
          return stage?uiStatus(stage):tr("bot.unknown")
        }))
      }catch{if(active&&seq===request)retire()}
    }
    const stop=events.onUpdate(snapshot=>{
      if(!active||current!==snapshot)return
      // A failed subscribe may synchronously publish reset. Never recurse
      // into another request before the subscription was acknowledged.
      if(watching)void load()
      else retire()
    })
    const focus=()=>void load()
    window.addEventListener("focus",focus)
    void load()
    return ()=>{active=false;retire();stop();window.removeEventListener("focus",focus)}
  },[scope,data,locale])
  return members
}

export function ProjectBots({data,space,preview,blocked,open,children,center,onMembers}:{
  onMembers?:()=>void
  center?:boolean
  data?:ProjectState;space:string;preview?:Preview;blocked:boolean;open?:(hit:ProjectHit)=>void;children:React.ReactNode
}){
  const [observation,publish]=useState<Observation>()
  const [offline,disconnect]=useState(false)
  useEffect(()=>window.harness.projects.console?.onDisconnect(()=>disconnect(true)),[])
  const project=data?.spaces.find(p=>p.id===space)
  const [enabled,enable]=useState(false)
  useEffect(()=>{
    if(!window.harness.bots||!project?.centerRef||offline)return
    let active=true
    void window.harness.bots.available().then(v=>{if(active)enable(v.enabled)}).catch(()=>{})
    return ()=>{active=false}
  },[project?.centerRef,offline])
  const live=observation?.space===space&&!!observation.center===!!center?observation:undefined
  const summary=useProjectMembers(!offline&&enabled&&!center&&!blocked&&!live?.scope?project?.centerRef:undefined,data)
  const members=center?live?.members:summary
  const mode=enabled||members!==undefined
  const locale=uiLocale()
  const base=useMemo(()=>!center&&data&&project?projectWork(data,space,preview):[],[data,project,space,preview,locale,center])
  const rows=useMemo(()=>{
    if(!project||offline||live?.unavailable||center&&!live?.scope)return []
    // A console page is a separate, filtered projection with opaque references.
    // Never join it to local task IDs, infer owners, or retain it after reset.
    if(live?.scope)return live.rows
    const updates=live?.rows??[]
    return updates.length?[...updates,...base.filter(row=>!updates.some(item=>item.id===row.id))]:base
  },[project,offline,live,base,center])
  return <BotActivity.Provider value={publish}>
    {children}
    <BotRail key={"rail/"+space} scope={live?.scope??project?.name??tr("bot.project")} rows={mode?[]:rows}
      members={mode?members??[]:undefined}
      onMembers={!offline&&project?onMembers:undefined}
      disabled={blocked} unavailable={!project||offline||live?.unavailable||!!center&&!live?.scope||mode&&!members}
      view={!mode&&!live?.scope&&open?row=>open(row.slot===1?{kind:"plan",id:row.id,space}:{kind:"task",ref:{space,id:row.id}}):undefined}/>
  </BotActivity.Provider>
}
