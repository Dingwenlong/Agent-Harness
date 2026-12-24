import React from "react"

export type Criteria={contains:string;ending:string;limit:string}
export const emptyCriteria:Criteria={contains:"",ending:"",limit:""}
export function LocalChecks({criteria,answer}:{criteria:Criteria;answer:string}){
  const {contains,ending,limit}=criteria
  const checks:{label:string;pass:boolean}[]=[]
  if(contains)checks.push({label:"必含文字「"+contains+"」",pass:answer.includes(contains)})
  if(ending)checks.push({label:"指定结尾「"+ending+"」",pass:answer.trimEnd().endsWith(ending)})
  if(limit){
    const count=Array.from(answer).length
    checks.push({label:"最多 "+limit+" 字，本次 "+count+" 字",pass:count<=Number(limit)})
  }
  if(!checks.length)return null
  return <section className="checks" aria-label="本机验收结果">
    <h3>本机验收结果</h3>
    <ul>{checks.map(c=><li key={c.label}>
      <strong className={c.pass?"pass":"warn"}>{c.pass?"通过":"未通过"}</strong>
      <bdi>{c.label}</bdi>
    </li>)}</ul>
    <small>只检查文字和长度。内容是否准确、是否采纳由你决定。</small>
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
    <summary>本机验收条件</summary>
    <small>可选，只在本机检查{planning?"计划原文":"本次回答"}，不会发送给模型。</small>
    <fieldset disabled={disabled}>
      <label>必含文字<input autoComplete="off" spellCheck={false} placeholder="例如　周五"
        maxLength={256} value={criteria.contains} onChange={e=>setCriteria({...criteria,contains:e.target.value})}/></label>
      <label>指定结尾<input autoComplete="off" spellCheck={false} placeholder="例如　谢谢。"
        maxLength={256} value={criteria.ending} onChange={e=>setCriteria({...criteria,ending:e.target.value})}/></label>
      <label>最多字数<input autoComplete="off" inputMode="numeric" placeholder="例如　100"
        aria-invalid={invalidLimit} maxLength={6} value={criteria.limit} onChange={e=>setCriteria({...criteria,limit:e.target.value})}/></label>
    </fieldset>
    <small>逐字匹配，检查结尾时忽略末尾空白。字数包含空格和标点。</small>
  </details>
  {invalidLimit&&<p role="alert">最多字数请填写 1 到 65,536 之间的整数，或留空。</p>}
  </>
}
