import {useLayoutEffect,useState} from "react"
import type {LearningApi,MethodCheck,WorkflowItem,WorkflowPage} from "../../../shared/learning"
import {text as tr} from "../../../shared/uiLocale"

type Act=(action:string,fields:Record<string,unknown>)=>void

function Judgment({row,act,locked}:{row:WorkflowItem;act:Act;locked:boolean}){
  const [reason,choose]=useState<MethodCheck>()
  const selection={kind:"workflow",token:row.token,expected:row.revision}
  const propose=(usage:"failure"|"veto")=>{
    if(!locked&&reason&&row.checks.includes(reason)&&!row.changed&&!row.verdict)
      act("learning.propose",{...selection,usage,content:reason})
  }
  return <article className="ll-row">
    <strong>{row.name} · v{row.version} · {tr("wf."+row.state)}</strong>
    <p>{row.title}</p>
    <small>{tr("wf.counts",{failures:row.failures,scenarios:row.scenarios})}</small>
    <small>{tr("wf."+row.gate)}</small>
    {row.candidate&&<small>{tr("wf.candidate")}</small>}
    {row.changed&&<small>{tr("wf.changed")}</small>}
    {row.verdict?<div className="ll-actions">
      <span>{tr("wf."+row.verdict)} · {tr("wf."+row.reason)}</span>
      <button type="button" data-learning-action="learning.withdraw" disabled={locked} onClick={()=>act("learning.withdraw",selection)}>{tr("wf.undo")}</button>
    </div>:!row.changed&&<div className="ll-actions">
      <select aria-label={tr("wf.reason")} disabled={locked} value={reason??""}
        onChange={e=>choose(row.checks.find(k=>k===e.target.value))}>
        <option value="">{tr("wf.reason")}</option>
        {row.checks.map(k=><option key={k} value={k}>{tr("wf."+k)}</option>)}
      </select>
      {(["failure","veto"] as const).map(k=><button type="button" key={k} data-learning-action="learning.propose" disabled={!reason||locked}
        onClick={()=>propose(k)}>{tr("wf."+k)}</button>)}
    </div>}
  </article>
}

// An open page only holds short selections. Discard it on close, remount,
// lost access or a failed read. Host and store recheck the row on submission.
export function Workflow({api,space,act,locked}:{api:LearningApi;space:string;act:Act;locked:boolean}){
  const [page,go]=useState<number>()
  const [data,set]=useState<WorkflowPage|null>()
  useLayoutEffect(()=>{
    set(undefined)
    if(page===undefined)return
    let current=true
    void api.read(space,{action:"learning.list",domain:"project",kind:"workflow",page})
      .then(value=>{if(current)set(value)}).catch(()=>{if(current)set(null)})
    return ()=>{current=false}
  },[api,space,page])
  return <details className="ll-row ll-workflow" onToggle={e=>go(e.currentTarget.open?0:undefined)}>
    <summary>{tr("wf.title")}</summary>
    <small>{tr("wf.hint")}</small>
    {data===null&&<small role="status">{tr("ll.error")}</small>}
    {data&&!data.items.length&&<small>{tr("wf.empty")}</small>}
    {data?.items.map(row=><Judgment key={row.token} row={row} act={act} locked={locked}/>)}
    <div className="ll-actions">
      {!!page&&<button type="button" disabled={locked} onClick={()=>go(0)}>{tr("lh.firstPage")}</button>}
      {data?.next!==undefined&&<button type="button" disabled={locked} onClick={()=>go(data.next)}>{tr("lh.nextPage")}</button>}
    </div>
  </details>
}
