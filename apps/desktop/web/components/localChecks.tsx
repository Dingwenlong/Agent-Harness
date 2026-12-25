import React from "react"
import {text as tr} from "../../shared/uiLocale"

export type Criteria={contains:string;ending:string;limit:string}
export const emptyCriteria:Criteria={contains:"",ending:"",limit:""}
export function LocalChecks({criteria,answer}:{criteria:Criteria;answer:string}){
  const {contains,ending,limit}=criteria
  const checks:{label:string;pass:boolean}[]=[]
  if(contains)checks.push({label:tr("checks.contains",{text:contains}),pass:answer.includes(contains)})
  if(ending)checks.push({label:tr("checks.ending",{text:ending}),pass:answer.trimEnd().endsWith(ending)})
  if(limit){
    const count=Array.from(answer).length
    checks.push({label:tr("checks.length",{limit:Number(limit),count}),pass:count<=Number(limit)})
  }
  if(!checks.length)return null
  return <section className="checks" aria-label={tr("checks.result")}>
    <h3>{tr("checks.result")}</h3>
    <ul>{checks.map(c=><li key={c.label}>
      <strong className={c.pass?"pass":"warn"}>{tr(c.pass?"checks.pass":"checks.fail")}</strong>
      <bdi>{c.label}</bdi>
    </li>)}</ul>
    <small>{tr("checks.info")}</small>
  </section>
}

export function invalidLength({limit}:Criteria){
  return limit!==""&&(!/^[0-9]+$/.test(limit)||Number(limit)<1||Number(limit)>65536)
}
export function CriteriaFields({criteria,setCriteria,planning=false,disabled=false}:{
  criteria:Criteria;setCriteria:(next:Criteria)=>void;planning?:boolean;disabled?:boolean
}){
  const invalidLimit=invalidLength(criteria)
  return <>
  <details className="criteria">
    <summary>{tr("checks.title")}</summary>
    <small>{tr(planning?"checks.plan":"checks.reply")}</small>
    <fieldset disabled={disabled}>
      <label>{tr("checks.required")}<input autoComplete="off" spellCheck={false} placeholder={tr("checks.sampleText")}
        maxLength={256} value={criteria.contains} onChange={e=>setCriteria({...criteria,contains:e.target.value})}/></label>
      <label>{tr("checks.end")}<input autoComplete="off" spellCheck={false} placeholder={tr("checks.sampleEnd")}
        maxLength={256} value={criteria.ending} onChange={e=>setCriteria({...criteria,ending:e.target.value})}/></label>
      <label>{tr("checks.max")}<input autoComplete="off" inputMode="numeric" placeholder={tr("checks.sampleLimit")}
        aria-invalid={invalidLimit} maxLength={6} value={criteria.limit} onChange={e=>setCriteria({...criteria,limit:e.target.value})}/></label>
    </fieldset>
    <small>{tr("checks.rules")}</small>
  </details>
  {invalidLimit&&<p role="alert">{tr("checks.invalid")}</p>}
  </>
}
