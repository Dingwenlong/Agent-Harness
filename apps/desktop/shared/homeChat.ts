import {homeChatLocale} from "./homeChatLocale"
import {text,type Locale} from "./uiLocale"

// Routing runs locally and is repeated by main on the captured input. Never
// classify quotes, attachments, previous turns or a model's response.
export type ChatKind = "text" | "plan" | "team"
const kindKeys={text:"home.text",plan:"surface.plan",team:"surface.collab"} as const
export const kindLabel=(kind:ChatKind)=>text(kindKeys[kind])
export function chatKind(input:string):ChatKind {
  const task=input.trim().split(/(?:^|\n)[ \t]*(?:>|```)/,1)[0]
  if(/^(?:文本|普通回答)[：:]|只(?:用|要)(?:文本|回答)|只回复|只回答/.test(task))return "text"
  const solo=/(?:不用|不要|无需|不必|不需要).{0,6}(?:双模型|协作|复核|审查|校对)|(?:解释|介绍|什么是).{0,20}(?:双模型|协作|复核)/.test(task)
  const collaboration=/^协作[：:]|双模型协作|协作任务|协作(?:完成|编写|撰写|起草|检查)|(?:独立|交叉)(?:复核|审查|检查)|\b(?:peer review|double.check my work)\b/i
  const revision=/(?:写|改|起草|生成|执行|制作).{0,140}(?:并|再|后|然后|同时|自行)(?:进行|自己|自我|独立)?(?:审校|复核|审核|检查|校对|自检)/
  if(!solo&&(collaboration.test(task)||revision.test(task)))return "team"
  if(/不要规划|无需规划|不必规划|不需要计划/.test(task))return "text"
  if(/分步|(?:文件|资料).{0,60}(?:整理成|合并|分组|摘录)|核对.{0,60}(?:资料|覆盖情况|报告)|(?:制定|整理|列出).{0,48}清单|(?:对比|比较).{0,20}(?:版本|候选版)|静态检查|检查源码/.test(task))return "plan"
  if(/^请?(?:帮我|先|给我|为我)?规划|规划任务|(?:制定|设计|拟定|安排|列出|生成|做|写|整理|制订).{0,60}(?:计划|规划|步骤|待办清单)|拆[分解].{0,60}(?:任务|目标|步骤)|(?:拆成|分解成|分成).{0,12}(?:步骤|任务|待办)|\b(?:make a plan|plan (?:a|the|my)|break down)\b/i.test(task))return "plan"
  return "text"
}

export type TeamFields={required:string;source:string;examples:string}
export const emptyTeam:TeamFields={required:"",source:"",examples:""}
export function teamGoal(text:string,fields:TeamFields=emptyTeam){
  if(!fields||Object.keys(fields).sort().join(",")!=="examples,required,source"||
    !Object.values(fields).every(v=>typeof v==="string"))return
  const {required,source,examples}=fields
  const bytes=(s:string)=>new TextEncoder().encode(s).length
  if(bytes(text)>4000||bytes(source)>4000||bytes(required)>400||bytes(examples)>8192)return
  try{
    const cases:unknown[]=examples.trim()?JSON.parse(examples):[]
    if(!Array.isArray(cases)||cases.length>4||!!source.trim()!==!!cases.length)return
    return {text,required,source,cases,max_repairs:2}
  }catch{return}
}

export type HistoryRange="none"|"session"|"project"
export type HistoryOptions={mode?:HistoryRange;manual?:string[];excluded?:string[]}
export type HistoryChoice={read:HistoryRange|"disable_project";future:HistoryRange}
export type HistorySource={
  ref:string;session:string;position:number;version:number;role:"user"|"assistant";text:string
  selection?:"manual"|"previous"|"recent"|"project"
}
export type HistoryPreview={
  read:HistoryRange;future:HistoryRange;project:boolean;account:string;model:string;pending?:boolean
  items:HistorySource[];bytes?:number;automatic?:number;error?:string
}
export type CommittedTurn={position:number;version:number}
export const refersToHistory=(body:string)=>/上(?:一)?(?:条|條|轮|輪|次|个答|個答)|上一段|刚才|剛才|之前(?:说|說|聊|提|的|决定|決定)|接着上|昨天|昨日|\b(?:(?:last|previous) (?:reply|response|message|answer|time)|previously decided|yesterday)\b/i.test(body)
export type ChatRequest =
  | {action:"prepare";space:string;session:string;config:number;model:string;body?:string;options?:HistoryOptions}
  | {action:"context";op:"find";space:string;session:string;query:string;blank:boolean}
  | {action:"context";op:"locate";space:string;session:string;ref:string;blank:boolean}
  | {action:"context";op:"sources";space:string;session:string;position:number;version:number}
  | {action:"context";op:"grant"|"recover";ticket:string}
  | {action:"context";op:"policy";ticket:string;choice:HistoryChoice}
  | {action:"poll"|"stop"|"save";ticket:string}
  | {action:"review";ticket:string;accept:boolean}
export type ChatDelivery = {ticket:string;name:string;session:string;granted:boolean;instructions:string;history?:HistoryPreview}
export type ChatReply = {
  kind:ChatKind;body:string;status:"completed"|"stopped"|"failed";model:string
  total?:number;outcome:"pending"|"accepted"|"rejected";canSave:boolean
  steps?:{step:number;model:string;status:string}[]
}
export type ChatResult = {
  error?:string;delivery?:ChatDelivery;running?:boolean;partial?:string;step?:number
  result?:ChatReply;cancelled?:boolean;asset?:number;projectPlan?:string
  items?:HistorySource[];committed?:CommittedTurn;unbound?:boolean
}

export function chatError(code:string,locale?:Locale){
  const key="home.error."+(code==="ERR_APPROVAL_STALE"?"ERR_POLICY_CHANGED":code)
  return text(Object.hasOwn(homeChatLocale,key)?key:"home.failed",{},locale)
}
