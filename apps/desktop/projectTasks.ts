// Project surface. No Studio IDs, paths, raw model requests or approval flags.
export type Project = { id:string; name:string; revision:number; session:string }
export type ProjectSource = { name:string; snapshot:string }
export type LocalAction = "checklist" | "report" | "review" | "patch"
export const localLabels:Record<LocalAction,string> = {
  checklist:"整理清单", report:"资料覆盖报告", review:"源码检查", patch:"生成补丁",
}
export type TaskRef = {space:string; id:string}
export type TaskFiles = TaskRef & {filename:string; sources:string[]}
export type LocalInput = {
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
  criterion:string; output:string; filename:string; evidence:string
  plan?:PlanRow
  sources:{name:string;text:string;hash:string}[]
}
export type ReviewIntent = TaskRef & { revision:number; hash:string; decision:"accept"|"reject" }
export type ProjectAPI = {
  list:()=>Promise<ProjectState>
  files:()=>Promise<TaskFiles[]>
  create:(name:string)=>Promise<ProjectState|null>
  select:(space:string,action:LocalAction)=>Promise<ProjectSource[]>
  selectPlan:(ref:TaskRef)=>Promise<ProjectSource[]>
  runPlan:(ref:TaskRef,sources:ProjectSource[])=>Promise<TaskDetail|null>
  selectLoop:(ref:TaskRef)=>Promise<ProjectSource[]>
  runLoop:(ref:TaskRef,sources:ProjectSource[])=>Promise<TaskDetail|null>
  loopStatus:(ref:TaskRef)=>Promise<LoopProgress|null>
  stopLoop:(ref:TaskRef)=>Promise<boolean>
  draft:()=>Promise<string>
  run:(ticket:string,input:LocalInput)=>Promise<TaskDetail|null>
  detail:(ref:TaskRef)=>Promise<TaskDetail>
  review:(value:ReviewIntent)=>Promise<TaskDetail|null>
  export:(ref:TaskRef)=>Promise<boolean>
}
