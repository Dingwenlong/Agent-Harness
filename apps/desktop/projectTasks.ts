// Local task_space_v1. No Studio IDs, paths, authority or cloud operations.
export type Project = { id:string; name:string; revision:number; session:string }
export type ProjectSource = { name:string; snapshot:string }
export type LocalAction = "checklist" | "report" | "review" | "patch"
export const localLabels:Record<LocalAction,string> = {
  checklist:"整理清单", report:"资料覆盖报告", review:"源码检查", patch:"生成补丁",
}
export type TaskRef = {space:string; id:string}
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
  create:(name:string)=>Promise<ProjectState|null>
  select:(space:string,action:LocalAction)=>Promise<ProjectSource[]>
  selectPlan:(ref:TaskRef)=>Promise<ProjectSource[]>
  runPlan:(ref:TaskRef,sources:ProjectSource[])=>Promise<TaskDetail|null>
  draft:()=>Promise<string>
  run:(ticket:string,input:LocalInput)=>Promise<TaskDetail|null>
  detail:(ref:TaskRef)=>Promise<TaskDetail>
  review:(value:ReviewIntent)=>Promise<TaskDetail|null>
  export:(ref:TaskRef)=>Promise<boolean>
}
