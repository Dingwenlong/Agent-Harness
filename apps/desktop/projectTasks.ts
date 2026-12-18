// Project surface. No Studio IDs, paths, raw model requests or approval flags.
export type Project = { id:string; name:string; revision:number; session:string }
export type ProjectSource = { name:string; snapshot:string }
export type LocalAction = "checklist" | "report" | "review" | "patch"
export const localLabels:Record<LocalAction,string> = {
  checklist:"整理清单", report:"资料覆盖报告", review:"源码检查", patch:"生成补丁",
}
export type TaskRef = {space:string; id:string}
export type TaskFiles = TaskRef & {filename:string; sources:string[]}
export type SessionKey={space:string; id:string}
export type SessionRow=SessionKey & {
  generation:number; first:boolean; title:string; summary:string; draft:boolean
}
export type SessionPage={entries:SessionRow[]; before:number|null}
export type SessionMessage={goal:string; response:string; edit:boolean}
export type SessionTurn={
  position:number; version:number; goal:string; response:string; task:string|null
  refs:{name:string;hash:string}[]
}
export type SessionDraft={
  goal:string; model:"auto"|"local"|"chatgpt"; kind:LocalAction|""; sources:ProjectSource[]
}
export type Conversation=SessionKey & {
  generation:number; draft:SessionDraft; turns:SessionTurn[]; before:number|null
}
export type SessionWrite=SessionKey & SessionDraft & {generation:number;message:SessionMessage|null}
export type LocalInput = {
  session:string; generation:number
  space:string; action:LocalAction; goal:string; sources:ProjectSource[]
}
export type TaskRow = TaskRef & {
  goal:string; mode:"work"|"coding"; action:LocalAction; created:number; revision:number
  state:"completed"; outcome:"pending"|"accepted"|"rejected"; hash:string
}
export type PlanRow = TaskRef & {
  goal:string; answer:string; action:LocalAction; title:string; hash:string
  delivered:boolean; blocked?:boolean
  interruption?:"cancelled"|"failed"|"declined"|"interrupted"; lastTool?:ProjectTool
}
export const projectTools = {
  inspect:"核对输入", measure:"统计规模", dedupe:"合并重复内容", prepare:"生成成果", verify:"核验覆盖范围",
}
export type ProjectTool = keyof typeof projectTools
export type ToolFact = {action:ProjectTool; count:number; extra:number}
export type LoopProgress = {
  stage:"authorizing"|"planning"|"executing"|"paused"|"saving"|"stopping"
  facts:ToolFact[]; tool?:ProjectTool
}
export type ProjectState = {home:string; spaces:Project[]; tasks:TaskRow[]; plans:PlanRow[]}
export type TaskDetail = TaskRow & {
  session:string
  criterion:string; output:string; filename:string; evidence:string
  plan?:PlanRow
  sources:{name:string;text:string;hash:string}[]
}
export type ReviewIntent = TaskRef & { revision:number; hash:string; decision:"accept"|"reject" }
export type ProjectAPI = {
  list:()=>Promise<ProjectState>
  files:()=>Promise<TaskFiles[]>
  create:(name:string)=>Promise<ProjectState|null>
  sessions:(space:string|null,archived:boolean,before?:number|null)=>Promise<SessionPage>
  openSession:(key:SessionKey,before?:number|null)=>Promise<Conversation>
  saveSession:(input:SessionWrite)=>Promise<number>
  archiveSession:(key:SessionKey,generation:number,archived:boolean)=>Promise<number>
  releaseSession:()=>Promise<void>
  select:(space:string,action:LocalAction,session?:string)=>Promise<ProjectSource[]>
  selectPlan:(ref:TaskRef)=>Promise<ProjectSource[]>
  runPlan:(ref:TaskRef,sources:ProjectSource[])=>Promise<TaskDetail|null>
  selectLoop:(ref:TaskRef)=>Promise<ProjectSource[]>
  runLoop:(ref:TaskRef,sources:ProjectSource[])=>Promise<TaskDetail|null>
  loopStatus:(ref:TaskRef)=>Promise<LoopProgress|null>
  holdLoop:(ref:TaskRef,paused:boolean)=>Promise<boolean>
  stopLoop:(ref:TaskRef)=>Promise<boolean>
  draft:()=>Promise<string>
  run:(ticket:string,input:LocalInput)=>Promise<TaskDetail|null>
  detail:(ref:TaskRef)=>Promise<TaskDetail>
  review:(value:ReviewIntent)=>Promise<TaskDetail|null>
  export:(ref:TaskRef)=>Promise<boolean>
}
