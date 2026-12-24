import type { Snapshot } from "./desktop"

// A closed text grammar. No tool schema, workspace context, local identifiers
// or grants are sent to the provider. Tuples avoid duplicate JSON keys.
// The full template is part of each saved request. Keep v1 byte-for-byte.
const v1 = [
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

const inspectionDraft="根据资料检查统计写一份核查说明"
const v2=[
  "Centaurus Work Plan v2",
  "只设计工作计划。你无法读取本机数据，不执行操作，不声称已经完成。",
  "只输出一行 JSON 数组，不加解释或代码块。每步严格为两个字符串。",
  '第一步 ["materials","*"]。仅在用户明确指定资料名关键词时用该词替换 *。',
  '需要引用已确认知识时，在报告前添加 ["knowledge","*"]。用户明确指定知识名称时可用短关键词替换 *。',
  '选择一项工具。整理资料用 ["report","报告标题"]。查重、统计大小和版本用 ["inspect","检查标题"]，不可搭配 knowledge。',
  '只有用户明确要求根据结果撰写文稿时，才在工具之后追加唯一的 ["draft","本机写作目标"]。仅要求报告或检查时省略。写稿、自检和最多两次返工由本机模型在用户另行确认后完成。',
  'inspect 只核对元数据，后续仅允许 ["draft","'+inspectionDraft+'"]，不得建议读取正文。',
  "关键词不超过 24 字，标题不超过 40 字，写作目标不超过 100 字。使用中英文、数字、空格和中文标点，不写路径、链接、代码或编号。",
  '示例 [["materials","*"],["inspect","资料查重"]] 或 [["materials","*"],["report","项目进展"],["draft","根据项目进展写一段例会发言稿"]]。',
  "无法用上述能力完成时仅输出 []。下方是用户目标。",
  "",
].join("\n")

export const planningInput = (goal:string,version:1|2=2) => (version===1?v1:v2) + goal
export function planningGoal(value:string):string|undefined {
  if(typeof value!=="string")return
  const prefix=value.startsWith(v2)?v2:value.startsWith(v1)?v1:undefined
  if(!prefix)return
  const goal=value.slice(prefix.length)
  return goal.trim()?goal:undefined
}
export const isPlanningInput=(value:string)=>planningGoal(value)!==undefined

export type WorkPlan = {
  materials:string
  knowledge:string|null
  action:"report"|"inspect"
  title:string
  draft?:string
}
const safe = (s:string,max:number) => s===s.trim() && s.length>0 &&
  Array.from(s).length<=max && /^[\p{L}\p{N} .,，。·、（()）《》：！?？_-]+$/u.test(s) && /[\p{L}\p{N}]/u.test(s)
const query = (s:string) => s==="*" || safe(s,24)

// Suggested prose only. No markup, shell punctuation, paths, URLs or controls.
// Inspection has a single allowed follow-up and never requests file contents.
function draftGoal(goal:string,action:WorkPlan["action"]){
  if(action==="inspect")return goal===inspectionDraft
  return safe(goal,100)&&/^[\p{L}\p{N} ,，。·、（）《》：！?？_-]+$/u.test(goal)
}

export function parseWorkPlan(answer:string,input?:string):WorkPlan|undefined {
  if(typeof answer!=="string" || answer.length>2048 || (input!==undefined&&!isPlanningInput(input)))return
  let rows:unknown
  try{rows=JSON.parse(answer)}catch{return}
  if(!Array.isArray(rows) || rows.length<2 || rows.length>4 ||
    !rows.every(row=>Array.isArray(row)&&row.length===2&&row.every(v=>typeof v==="string")))return
  const last=rows[rows.length-1]
  const draft=last[0]==="draft"?last[1]:undefined
  const toolIndex=rows.length-(draft===undefined?1:2)
  if(toolIndex!==1&&toolIndex!==2)return
  const [first,materials]=rows[0]
  const [action,title]=rows[toolIndex]
  if(first!=="materials" || !query(materials) ||
    (action!=="report"&&action!=="inspect") || !safe(title,40))return
  if(toolIndex===2 && (action!=="report"||rows[1][0]!=="knowledge"||!query(rows[1][1])))return
  const plan:WorkPlan={materials,knowledge:toolIndex===2?rows[1][1]:null,action,title}
  if(draft!==undefined){
    if(input?.startsWith(v1)||!draftGoal(draft,action))return
    plan.draft=draft
  }
  return plan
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
