import type {OutcomeAPI,OutcomeEntry} from "./outcomes"
import type {ProjectionInput,ProjectionState} from "./projections"
import type {TransitionAPI} from "./transition"
// View selection is resolved separately; task payloads never include raw file paths or grants.
export type Executor="tool"|"inspect"|"poster"|"skill"|"write"|"repair"|"checked_patch"
export type ProjectCase={symbol:string;args:unknown[];expected:unknown;keep:boolean}
export type ProjectSettings={model:"off"|"bundled"|"installed";no_model:boolean;skill:boolean;inspector:boolean;poster:boolean;required:string;cases:ProjectCase[]}
export type Profile={space:string;revision:number;settings:ProjectSettings;skill:string;inspector:string;
  knowledgeCapacity?:{revision:number;bytes:number}}
export type ProfileRequest={action:"get";space:string}|{action:"set";space:string;revision:number;settings:ProjectSettings}
  |{action:"capacity";space:string;revision:number;bytes:number}
export type RouteUnit={mode:string;unit:string;dependency:number|null;maxCalls:number;criterion:string;returns:string[]}
export type KnowledgeCitation=Pick<import("./library").LibraryAtom,
  "id"|"name"|"body"|"scope"|"version"|"source"|"filename"|"sourceVersion"|"location"|"sourceHash"|"quote"|"seal">
export type KnowledgeMode="current"|"fixed"|"optional"
export const validKnowledgeBytes=(bytes:number)=>Number.isSafeInteger(bytes)&&bytes>=0&&bytes<=8000
export const validKnowledgeLimit=(raw:string)=>/^(?:0|[1-9]\d{0,3})$/.test(raw)&&validKnowledgeBytes(Number(raw))
export type KnowledgePolicy={mode:KnowledgeMode;status:"used"|"unavailable"|"capacity"}
export type Routing={mode:string;revision:number;executor:Executor;packageHash?:string|null;model:string;required:string;cases:ProjectCase[];maxModelCalls:number;units:RouteUnit[];delivery:"message"|"file";knowledge?:KnowledgeCitation[];knowledgePolicy?:KnowledgePolicy[];knowledgeBlocked?:true;turn?:{preferences:string[];skill:{name:string;version:number;digest:string}|null}}
export type BoardSelection={board:number;revision:number;items:{id:number;version:number}[];backfill:boolean}
export type Project = { id:string; name:string; revision:number; session:string; centerRef?:string }
export type ProjectSource = { name:string; snapshot:string }
export type LocalAction = "checklist" | "report" | "review" | "patch"
export const localLabels:Record<LocalAction,string> = {
  checklist:"整理清单", report:"资料覆盖报告", review:"源码检查", patch:"生成补丁",
}
export type TaskRef = {space:string; id:string}
// Ephemeral hand-off from the read-only Runtime view. Never used as a grant.
export type RuntimeReview = TaskRef & {
  session:string;run_ref:string;attempt:number;revision:number;version:1
  hash:string;evidence:string;state:"completed";outcome:"pending"
}
export type TaskFiles = TaskRef & {filename:string; sources:string[]}
export type SessionKey={space:string; id:string}
type PromptState={id?:string;state?:string}
type SessionProjection={skill:unknown;memory:{local:string[];remote:string[];prompts:{preference?:PromptState;skill?:PromptState}}}
// Only a *bound* conversation needs this check. A prompt template has a
// source/version/prefix before the user saves any text, and is not a draft.
export function sessionContextLocked(turn:SessionProjection|null|undefined){
  const memory=turn?.memory
  if(!memory||!Array.isArray(memory.local)||!Array.isArray(memory.remote)||!memory.prompts)return true
  const saved=(p?:PromptState)=>p?.state==="draft"&&!!p.id
  return !!turn.skill||memory.local.length>0||memory.remote.length>0||
    saved(memory.prompts.preference)||saved(memory.prompts.skill)
}
export type SessionRow=SessionKey & {
  generation:number; first:boolean; title:string; summary:string; draft:boolean
}
export type SessionPage={entries:SessionRow[]; before:number|null}
export type SessionMessage={goal:string; response:string; edit:boolean; separate?:boolean}
export type SessionTurn={
  position:number; version:number; goal:string; response:string; task:string|null; linked?:boolean; restricted?:boolean
  refs:{name:string;hash:string}[]
}
export type SessionDraft={
  goal:string; model:"auto"|"local"|"chatgpt"; kind:LocalAction|""; sources:ProjectSource[]
}
export type Conversation=SessionKey & {
  generation:number; draft:SessionDraft & {invalidated?:boolean}; turns:SessionTurn[]; before:number|null
}
export type SessionWrite=SessionKey & SessionDraft & {generation:number;message:SessionMessage|null;quotes?:import("./conversation").Anchor[]}
export type LocalInput = {
  session:string; generation:number
  space:string; action:LocalAction; goal:string; sources:ProjectSource[]
  canvas?:BoardSelection;executor?:Executor;delivery?:"message"
}
export type TaskRow = TaskRef & {
  awaitingReceipt?:boolean
  goal:string; mode:"work"|"coding"; action:LocalAction; created:number; revision:number
  state:"queued"|"running"|"waiting_approval"|"blocked"|"needs_review"|"completed"|"failed"|"cancelled"
  outcome:"pending"|"accepted"|"rejected"|"partial"|"inconclusive"|"cancelled"; hash:string
  boards?:number[]; detached?:boolean; invalidated?:boolean; withdrawn?:boolean
  paused?:number; planTask?:number; managed?:number; attempt?:number; reason?:string; root?:string; parent?:string; related?:string
}
export type TaskAction="pause"|"resume"|"stop"|"advance"|"renew"|"amend"|"link"|"correct"
export type TaskControl=TaskRef & {revision:number; action:TaskAction; goal?:string}
export function taskStatus(t:TaskRow){
  if(t.withdrawn)return "已撤回"
  if(t.invalidated&&t.state==="completed"&&(t.outcome==="pending"||t.outcome==="accepted"))return "引用失效"
  if(t.state==="needs_review")return "待核对"
  if(t.paused)return "已暂停"
  if(t.awaitingReceipt)return "等待模型回执"
  if(t.state==="completed")return {pending:"待确认",accepted:"已完成",rejected:"未采用",partial:"部分通过",
    inconclusive:"待核对",cancelled:"已取消"}[t.outcome]
  return {queued:"排队中",running:"执行中",waiting_approval:"待授权",blocked:"受阻",failed:"执行失败",cancelled:"已取消"}[t.state]
}
export type PlanRow = TaskRef & {
  session:string
  goal:string; answer:string; action:LocalAction; title:string; hash:string
  delivered:boolean; blocked?:boolean; background?:boolean
  interruption?:"cancelled"|"failed"|"declined"|"interrupted"; lastTool?:ProjectTool
}
export const projectTools = {
  inspect:"核对输入", measure:"统计规模", dedupe:"合并重复内容", prepare:"生成成果", verify:"核验覆盖范围",
}
export type ProjectTool = keyof typeof projectTools
export type ToolFact = {action:ProjectTool; count:number; extra:number; index?:number}
export type LoopProgress = {
  dispatch?:import("./agentConsole").DispatchAction;controlled?:boolean
  stage:"authorizing"|"planning"|"executing"|"pausing"|"paused"|"saving"|"stopping"
  facts:ToolFact[]; tool?:ProjectTool
}
export type ProjectState = {home:string; spaces:Project[]; tasks:TaskRow[]; plans:PlanRow[]}
export type TaskDetail = TaskRow & {
  runtimeRun?:string;reviewSeal?:string
  artifacts?:OutcomeEntry[];routing?:Routing;canCorrect?:boolean
  units?:{step:number;state:string;used:number;inputHash:string|null;outputHash:string|null;evidence:string|null}[]
  session:string
  spent?:number; limit?:number; modelSpent?:number|null; modelLimit?:number|null
  runs?:{attempt:number; position:number; version:number; goal:string; criterion:string; reason:string; state:string; approval:string; hash?:string; evidence?:string}[]
  steps?:{step:number;name:string;state:string;ordinal:number|null}[]
  children?:TaskRow[]
  criterion:string; output:string; filename:string; evidence:string
  plan?:PlanRow
  sources:{name:string;text:string;hash:string}[]
}
export type ReviewIntent = TaskRef & { revision:number; hash:string; decision:"accept"|"reject";reviewSeal?:string }
export function matchesRuntimeReview(task:TaskDetail,expected:RuntimeReview){
  const primary=task.artifacts?.[0]
  return expected.state==="completed"&&expected.outcome==="pending"&&expected.version===1&&expected.attempt===1&&
    task.state===expected.state&&task.outcome===expected.outcome&&task.action==="checklist"&&!task.parent&&
    task.id===expected.id&&task.space===expected.space&&task.session===expected.session&&task.attempt===expected.attempt&&
    task.revision===expected.revision&&task.hash===expected.hash&&task.runtimeRun===expected.run_ref&&
    !!task.reviewSeal&&task.evidence===expected.evidence&&!task.withdrawn&&!task.invalidated&&!task.paused&&
    task.artifacts?.length===1&&primary?.version===expected.version&&primary.hash===expected.hash&&
    primary.attempt===expected.attempt&&primary.status==="pending"&&primary.complete&&!primary.invalidated
}
export type PersonalMemory = {
  revision:number
  verbosity:"concise"|"detailed"|null
  format:"list"|"report"|"code"|null
  items:{id:string;text:string}[]
}
export type PersonalMemoryInput = {action:"read"} | ({action:"save"} & PersonalMemory)
export type ProjectAPI = OutcomeAPI & import("./conversation").ConversationAPI & {
  center:import("./taskCenter").CenterAPI
  console:import("./agentConsole").ConsoleAPI
  dispatch:(token:string)=>Promise<boolean>
  personalMemory:(input:PersonalMemoryInput)=>Promise<PersonalMemory>
  learning:(request:{space:string;session:string;kind:"turn"|"memory"|"learn";input:object})=>Promise<any>
  profile:(request:{action:"get";space:string}|{action:"save"|"saveCapacity";space:string;revision:number})=>Promise<Profile|null>
  directory:import("./directory").DirectoryAPI
  projection:(input:ProjectionInput)=>Promise<ProjectionState>
  transition:TransitionAPI
  list:()=>Promise<ProjectState>
  files:()=>Promise<TaskFiles[]>
  create:(name:string)=>Promise<ProjectState|null>
  sessions:(space:string|null,archived:boolean,before?:number|null,turnsOnly?:boolean)=>Promise<SessionPage>
  openSession:(key:SessionKey,before?:number|null)=>Promise<Conversation>
  saveSession:(input:SessionWrite)=>Promise<number>
  archiveSession:(key:SessionKey,generation:number,archived:boolean)=>Promise<number>
  releaseSession:()=>Promise<void>
  select:(space:string,action:LocalAction,session?:string)=>Promise<ProjectSource[]>
  knowledgeSources:(space:string,session:string,sources:ProjectSource[])=>Promise<number[]|null>
  selectPlan:(ref:TaskRef)=>Promise<ProjectSource[]>
  runPlan:(ref:TaskRef,sources:ProjectSource[])=>Promise<TaskDetail|null>
  selectLoop:(ref:TaskRef)=>Promise<ProjectSource[]>
  runLoop:(ref:TaskRef,sources:ProjectSource[])=>Promise<TaskDetail|null>
  loopStatus:(ref:TaskRef)=>Promise<LoopProgress|null>
  holdLoop:(ref:TaskRef,paused:boolean)=>Promise<boolean>
  stopLoop:(ref:TaskRef)=>Promise<boolean>
  draft:()=>Promise<string>
  run:(ticket:string,input:LocalInput)=>Promise<TaskDetail|null>
  control:(input:TaskControl)=>Promise<TaskDetail|null>
  detail:(ref:TaskRef)=>Promise<TaskDetail>
  review:(value:ReviewIntent)=>Promise<TaskDetail|null>
  export:(ref:TaskRef)=>Promise<boolean>
}
