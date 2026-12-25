import React,{useEffect,useMemo,useState} from "react"
import {text as tr,uiLocale} from "../../../shared/uiLocale"
import type {ProjectState} from "../../../shared/projectTasks"
import type {ProjectHit} from "../search/workspaceEntries"
import {BotActivity,BotRail} from "./botRail"
import {projectWork,type Observation,type Preview} from "./botStatus"

export function ProjectBots({data,space,preview,blocked,open,children,center}:{
  center?:boolean
  data?:ProjectState;space:string;preview?:Preview;blocked:boolean;open?:(hit:ProjectHit)=>void;children:React.ReactNode
}){
  const [observation,publish]=useState<Observation>()
  const [offline,disconnect]=useState(false)
  useEffect(()=>window.harness.projects.console?.onDisconnect(()=>disconnect(true)),[])
  const project=data?.spaces.find(p=>p.id===space)
  const live=observation?.space===space&&!!observation.center===!!center?observation:undefined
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
    <BotRail key={"rail/"+space} scope={live?.scope??project?.name??tr("bot.project")} rows={rows}
      disabled={blocked} unavailable={!project||offline||live?.unavailable||!!center&&!live?.scope}
      view={!live?.scope&&open?row=>open(row.slot===1?{kind:"plan",id:row.id,space}:{kind:"task",ref:{space,id:row.id}}):undefined}/>
  </BotActivity.Provider>
}
