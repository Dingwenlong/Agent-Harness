import type {TaskDetail,TaskRow} from "./projectTasks"

export type ConsoleGroup="active"|"attention"|"acceptance"|"ended"
export type ConsoleFilter={group:"all"|ConsoleGroup;mode:"all"|"work"|"coding";query:string}
export type ConsoleQuery={space:string;filter:ConsoleFilter;cursor:string|null}
export type ConsoleTarget={snapshot:string;ref:string}
export type ConsoleStep={
  ordinal:number;name:string;state:string;dependency:number|null;model:boolean;version:string|null;verifiedOutput:boolean
}
export type ConsoleRow=Pick<TaskRow,"mode"|"created"|"state"|"outcome"|"revision"|"invalidated"|"withdrawn">&{
  ref:string;title:string;group:ConsoleGroup;attempt:number;failure:string|null
  stage:"receipt"|"running"|"queued"|"approval"|"editing"|"paused"|"reconcile"|"blocked"|"failed"|"invalidated"|"acceptance"|"ended"
  latest:Pick<ConsoleStep,"name"|"state"|"ordinal">|null;done:number;total:number|null
}
export type ConsolePage={
  snapshot:string;at:number;counts:Record<ConsoleFilter["group"],number>;rows:ConsoleRow[]
  offset:number;current:string;next:string|null;previous:string|null
}
export type ConsoleDetail={
  steps:ConsoleStep[];decision:number;policy:number|null
  evidence:{kind:string;version:number;attempt:number;digest:string;usable:boolean;complete:boolean}[]
  usage:{attempts:number|null;limit:number|null;reserved:number|null;modelLimit:number|null;requests?:number;actions?:number}
}
export type ConsoleError="changed"|"denied"|"timeout"|"unavailable"
export type ConsoleResult<T>={ok:T}|{error:ConsoleError}
export type ConsoleAPI={
  available:()=>Promise<boolean>
  snapshot:(input:ConsoleQuery)=>Promise<ConsoleResult<ConsolePage>>
  detail:(target:ConsoleTarget)=>Promise<ConsoleResult<ConsoleDetail>>
  openTask:(target:ConsoleTarget)=>Promise<ConsoleResult<TaskDetail>>
  close:()=>Promise<void>
  onDisconnect:(notify:()=>void)=>()=>void
}
