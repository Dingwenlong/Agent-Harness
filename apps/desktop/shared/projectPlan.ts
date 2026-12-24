// Saved requests identify the grammar by the exact, disclosed prefix. Keep v1
// stable so an existing answer cannot be reinterpreted as a different action.
const prefix=[
  "Centaurus Project Plan v1",
  "你负责规划个人项目。根据下方用户目标，选择一项本机工具。你看不到文件，不执行操作，也不要声称已经完成。",
  "只返回一个 JSON 数组，无代码块、注释或其他字段。以下是四种允许的格式。",
  '分解目标或制定待办清单用 [["checklist","标题",["具体步骤一","具体步骤二"]]]。按目标提出有用的行动步骤，不要照抄目标。工具仅整理为 Markdown 清单，不会代办。',
  '逐份摘录资料用 [["materials","*"],["report","标题"]]。每份最多摘录前 320 个字符，不能总结未提供的内容。',
  '静态检查源码用 [["materials","*"],["review","标题"]]。仅查冲突标记、TODO、FIXME 和行尾格式。',
  '对比原版和候选版用 [["materials","*"],["patch","标题"]]。仅生成差异补丁，不写回。',
  'materials 的第二项始终是 "*"。用户稍后在本机选择文件。不要建议路径、命令或额外调用。',
  "标题 1 至 60 字。清单含 1 至 12 条互不重复的单行文字，每条 1 至 80 字，不带序号、前缀或分号。用换行连接后总长不超过 500 字。",
  "如以上工具均无法满足目标，只返回 []。以下是本次目标。",
  "",
].join("\n")

export const projectInput=(goal:string)=>prefix+goal
export const isProjectInput=(input:string)=>typeof input==="string"&&input.startsWith(prefix)

const hidden=/[\p{Cc}\p{Cf}\p{Cs}\u2028\u2029\u2060-\u206f]/u
function line(value:unknown,limit:number):value is string{
  return typeof value==="string"&&value.length>0&&value===value.trim()&&
    Array.from(value).length<=limit&&!hidden.test(value)
}

export function projectGoal(input:string):string|undefined {
  if(!isProjectInput(input))return
  const goal=input.slice(prefix.length)
  if(goal&&goal===goal.trim()&&Array.from(goal).length<=500&&!hidden.test(goal.replaceAll("\n","")))return goal
}

export type ProjectPlan=
  | {action:"checklist";title:string;items:string[]}
  | {action:"report"|"review"|"patch";title:string;items?:never}

// Only data is returned. The file selector, authorization, and tool invocation
// are local and cannot be supplied by the model or an earlier Work plan.
export function parseProjectPlan(answer:string):ProjectPlan|undefined {
  if(typeof answer!=="string"||answer.length>4096||new TextEncoder().encode(answer).length>4096)return
  let rows:unknown
  try{rows=JSON.parse(answer)}catch{return}
  if(!Array.isArray(rows)||!Array.isArray(rows[0]))return
  const [first,second]=rows
  if(rows.length===1&&first.length===3&&first[0]==="checklist"){
    const [,title,items]=first
    if(!line(title,60)||!Array.isArray(items)||items.length<1||items.length>12||
      !items.every(v=>line(v,80)&&!/[;；]/.test(v))||new Set(items).size!==items.length||
      Array.from(items.join("\n")).length>500)return
    return {action:"checklist",title,items}
  }
  if(rows.length!==2||first.length!==2||first[0]!=="materials"||first[1]!=="*"||
    !Array.isArray(second)||second.length!==2)return
  const [action,title]=second
  if((action==="report"||action==="review"||action==="patch")&&line(title,60))return {action,title}
}
