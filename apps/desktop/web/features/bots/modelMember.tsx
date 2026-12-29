import React,{useEffect,useState} from "react"
import {botTools,type BotRoute,type BotTool} from "../../../shared/bots"
import {text as tr} from "../../../shared/uiLocale"

export function ToolScope({tools,choose}:{tools:BotTool[];choose?:(tools:BotTool[])=>void}){
  if(!choose)return <p>{tools.length?tools.map(t=>tr("bm.tool."+t)).join(" · "):tr("bm.noTools")}</p>
  return <fieldset>
    <legend>{tr("bm.pureTools")}</legend>
    {botTools.map(t=><label key={t} className="bm-choice">
      <input type="checkbox" checked={tools.includes(t)} onChange={event=>
        choose(event.target.checked?[...tools,t]:tools.filter(v=>v!==t))}/>
      {tr("bm.tool."+t)}
    </label>)}
    <p>{tr("bm.toolLimit")}</p>
  </fieldset>
}

// Read only configured models. Never select a paid destination implicitly,
// look up a catalog online or pass catalog tickets to an assignment.
export function TrialRoute({session,apiOnly,start}:{session?:string;apiOnly:boolean;start:(r:BotRoute)=>void}){
  const [items,list]=useState<BotRoute[]|"busy">()
  const [attempt,retry]=useState(0)
  const [chosen,choose]=useState("")
  useEffect(()=>{
    list(undefined)
    choose("")
    if(!session)return
    let live=true
    void window.harness.configuredModels().then(({plan,custom,busy})=>{
      if(!live)return
      if(busy){list("busy");return}
      const routes:BotRoute[]=custom.map(({id,model})=>({provider:id,model}))
      if(!apiOnly&&plan?.selected)routes.unshift({provider:"ChatGPT",model:plan.selected.slug})
      list(routes)
    }).catch(()=>{if(live)list([])})
    return ()=>{live=false}
  },[session,apiOnly,attempt])
  if(!session)return <p className="bm-warn">{tr("bm.session")}</p>
  if(!items)return <p>{tr("bm.load")}</p>
  if(items==="busy")return <div className="bm-actions">
    <p role="status">{tr("bm.modelsBusy")}</p>
    <button type="button" onClick={()=>retry(n=>n+1)}>{tr("common.retry")}</button>
  </div>
  if(!items.length)return <p className="bm-warn">{tr(apiOnly?"bm.configureApi":"bm.configure")}</p>
  const route=items.find(v=>v.provider+"/"+v.model===chosen)
  return <>
    <label>{tr("bm.trialRoute")}
      <select value={chosen} onChange={e=>choose(e.target.value)}>
        <option value="">{tr("bm.selectRoute")}</option>
        {items.map(({provider,model})=><option key={provider+"/"+model} value={provider+"/"+model}>
          {provider==="ChatGPT"?tr("bm.planBilling"):provider+" · "+tr("bm.apiBilling")} · {model}
        </option>)}
      </select>
    </label>
    <p>{tr("bm.trialCloud")}</p>
    <button className="bm-primary" disabled={!route} onClick={()=>route&&start(route)}>{tr("bm.modelTrial")}</button>
  </>
}

export function MemberProgress(){
  return <div className="bm-wait" role="status">
    <span>{tr("bm.waitModel")}</span>
    <button type="button" data-member-stop="">{tr("bm.stop")}</button>
  </div>
}
