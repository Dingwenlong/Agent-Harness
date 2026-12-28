import type {ConsoleFilter,ConsoleGroup,ConsoleResult} from "./agentConsole"

export const legacyStates=[
  "pending","accepted","rejected","revoked","partial","blocked","stale","invalidated","processing","closed",
  "run_running","run_stopping","run_delivered","run_failed","run_interrupted","run_cancelled","run_rejected",
  "withdrawn","needs_review","paused","receipt","cancelled","queued","running","waiting_approval","failed","plan",
] as const
export type CenterQuery=ConsoleFilter & {
  scope:string;legacyStatus:typeof legacyStates[number]|null;cursor:string|null
}
export type CenterKind="task"|"plan"|"job"|"mode"|"run"|"bot_model"
export type ModelReceipt={
  provider:"openai"|"anthropic"|"google"|"deepseek";model:string;version:number;attempts:number
  billing:"chatgpt_plan"|"api_project"
}
export type CenterRow={
  ref:string;kind:CenterKind;title:string;projectLabel:string;sourceLabel:string|null;removed:boolean
  mode:"work"|"coding";group:ConsoleGroup;stage:string;outcome:string
  invalidated:boolean;withdrawn:boolean;created:number|null;done?:number;total?:number
  botRef?:string;botLabel?:string
}
export type CenterPage={
  snapshot:string;at:number;coverage:"full"|"partial";counts:Record<ConsoleGroup|"all",number>|null
  scopes:{ref:string;kind:"project"|"board";label:string;projectRef:string}[]
  rows:CenterRow[];offset:number;previous:string|null;next:string|null;current:string|null
  memberGroups?:string[][]
  live:boolean;focus?:string
}
export type CenterTarget={kind:CenterKind;space:string;id:string;board:number|null;session:string|null;background?:true
  receipt?:ModelReceipt;dispatch?:import("./agentConsole").DispatchAction}
export type CenterAPI={
  initial:()=>Promise<{home:string;spaces:import("./projectTasks").Project[];enabled:boolean}|null>
  available:()=>Promise<boolean>
  page:(input:CenterQuery&{members?:true})=>Promise<ConsoleResult<CenterPage>>
  resolve:(snapshot:string,ref:string)=>Promise<ConsoleResult<CenterTarget>>
  watch:(snapshot:string)=>Promise<boolean>
  release:(snapshot:string)=>Promise<void>
  close:(snapshot:string)=>Promise<void>
}
