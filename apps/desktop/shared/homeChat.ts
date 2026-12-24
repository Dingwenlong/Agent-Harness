// Routing runs locally and is repeated by main on the captured input. Never
// classify quotes, attachments, previous turns or a model's response.
export type ChatKind = "text" | "plan" | "team"
export const kindLabel:Record<ChatKind,string> = {text:"文本",plan:"规划",team:"协作"}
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

export type ChatRequest =
  | {action:"prepare";space:string;session:string;config:number;model:string}
  | {action:"poll"|"stop"|"save";ticket:string}
  | {action:"review";ticket:string;accept:boolean}
export type ChatDelivery = {ticket:string;name:string;session:string;granted:boolean;instructions:string}
export type ChatReply = {
  kind:ChatKind;body:string;status:"completed"|"stopped"|"failed";model:string
  total?:number;outcome:"pending"|"accepted"|"rejected";canSave:boolean
  steps?:{step:number;model:string;status:string}[]
}
export type ChatResult = {
  error?:string;delivery?:ChatDelivery;running?:boolean;partial?:string;step?:number
  result?:ChatReply;cancelled?:boolean;asset?:number;projectPlan?:string
}

const errors:Record<string,string>={
  ERR_PLAN_LIMIT:"ChatGPT 返回用量限制。请在 ChatGPT 查看额度，恢复后可直接重新发送。",
  ERR_PLAN_UNAVAILABLE:"当前账号暂时无法使用 ChatGPT 套餐。",
  ERR_PLAN_CONSENT_REQUIRED:"请在设置中重新授权 ChatGPT 套餐。",
  ERR_PLAN_REAUTH_REQUIRED:"ChatGPT 授权已过期，请在设置中重新授权。",
  ERR_PLAN_TEMPORARY:"ChatGPT 暂时无法响应，请检查网络后重试。",
  ERR_PLAN_EXPIRED:"本轮请求已超时，请先核对模型任务记录。",
  ERR_PLAN_INTERRUPTED:"任务已中断，请在本机文本记录中核对结果。",
  ERR_PLAN_BUSY:"模型正在处理另一项请求，请稍后再试。",
  ERR_TEAM_MODEL:"当前账号缺少协作所需的模型，请改为普通文本请求。",
  ERR_PROJECT_RULE:"此项目禁止使用云端模型或设置了必须包含的文字，请核对项目规则。",
  ERR_PLAN_CANCELLED:"已取消发送，草稿已保留。",
  ERR_INVALID_REQUEST:"本次输入不可用，请核对内容和长度。",
  ERR_POLICY_CHANGED:"项目、会话或模型已变化，请重新核对后发送。",
  ERR_SCOPE_INVALID:"会话已变化，请重新打开原会话。",
  ERR_REVIEW_EXHAUSTED:"复核未通过，可调整目标后继续。",
  ERR_REVIEW_INVALID:"本轮复核没有返回完整意见。",
  ERR_MODEL_LIMIT:"回复超过本机接收范围。",
  ERR_PLAN_TIMEOUT:"请求超时，请先核对模型任务记录。",
  ERR_SERVICE_CLOSED:"连接已中断，请核对模型任务记录。不会自动重发。",
}
export const chatError=(code:string)=>Object.hasOwn(errors,code)?errors[code]:"请求未完成，请在模型任务记录中核对。"
