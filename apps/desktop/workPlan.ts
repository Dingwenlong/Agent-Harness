import type { Snapshot } from "./shared"

// A closed text grammar. No tool schema, workspace context, local identifiers
// or grants are sent to the provider. Tuples avoid duplicate JSON keys.
const prefix = [
  "Centaurus Work Plan v1",
  "只设计一份本机工作计划。你无法读取本机数据，不执行任何操作，不要声称已经完成。",
  "只输出一行 JSON 数组，不加解释或代码块。每步严格为两个字符串。",
  '第一步 ["materials","*"] 由用户选画布资料。仅当目标明确指定文件名关键词时才用该词替换 *。',
  '若需要引用已确认的知识，在报告前添加 ["knowledge","*"]。用户明确指定知识名称时可用短关键词替换 *。',
  '末步二选一。整理资料用 ["report","报告标题"]，摘录文本并附所选知识。查重、统计大小和版本用 ["inspect","检查标题"]，不能搭配 knowledge。',
  "标题和关键词只用中英文、数字、空格及常见标点，标题不超过 40 字，关键词不超过 24 字。无需路径、编号或其他字段。",
  '格式示例 [["materials","*"],["report","项目进展"]] 或 [["materials","*"],["inspect","资料查重"]]。',
  "无法用上述能力完成时仅输出 []。下方是用户目标。",
  "",
].join("\n")

export const planningInput = (goal:string) => prefix + goal
export const isPlanningInput = (value:string) =>
  typeof value==="string" && value.startsWith(prefix) && !!value.slice(prefix.length).trim()

export type WorkPlan = {
  materials:string
  knowledge:string|null
  action:"report"|"inspect"
  title:string
}
const safe = (s:string,max:number) => s===s.trim() && s.length>0 &&
  Array.from(s).length<=max && /^[\p{L}\p{N} .,，。·、（()）《》：！?？_-]+$/u.test(s) && /[\p{L}\p{N}]/u.test(s)
const query = (s:string) => s==="*" || safe(s,24)

export function parseWorkPlan(answer:string):WorkPlan|undefined {
  if(typeof answer!=="string" || answer.length>2048)return
  let rows:unknown
  try{rows=JSON.parse(answer)}catch{return}
  if(!Array.isArray(rows) || (rows.length!==2 && rows.length!==3) ||
    !rows.every(row=>Array.isArray(row)&&row.length===2&&row.every(v=>typeof v==="string")))return
  const [first,materials]=rows[0]
  const [action,title]=rows[rows.length-1]
  if(first!=="materials" || !query(materials) ||
    (action!=="report"&&action!=="inspect") || !safe(title,40))return
  if(rows.length===3 && (action!=="report"||rows[1][0]!=="knowledge"||!query(rows[1][1])))return
  return {materials,knowledge:rows.length===3?rows[1][1]:null,action,title}
}

export type PlanOffer = {asset:number; token:string; plan:WorkPlan}
export type PlanSelection = {token:string; board:number; revision:number; inputs:number[]; atoms:number[]}
export type PlanResult =
  | {status:"created"|"existing"; row:string; board:number}
  | {status:"cancelled"|"expired"|"changed"|"incomplete"|"disabled"|"unknown"|"busy"|"elsewhere"}

const matches=(word:string,value:string)=>word==="*"||value.toLowerCase().includes(word.toLowerCase())

// Suggestions are not grants. Both processes compute the same bounded set
// independently. Never use the library-wide FTS index for a board query.
export function candidates(state:Snapshot,board:number,plan:WorkPlan){
  const current=state.boards.find(b=>b.id===board)
  const ids=new Set(current?.scene.nodes.map(n=>n.id))
  const files=state.assets.filter(a=>ids.has(a.id)&&a.origin!=="output"&&
    (plan.action==="inspect"||!!a.excerpt&&a.size<=1048576)&&matches(plan.materials,a.name))
  const words=plan.knowledge
  const knowledge=state.atoms.filter(a=>words!==null&&a.board===board&&a.state==="active"&&a.fresh===1&&
    [a.name,...a.aliases].some(n=>matches(words,n)))
  return {files,knowledge}
}
