import type {TaskDetail,TaskRow} from "./projectTasks"

export const stages={
  receipt:"等待模型回执",running:"执行中",queued:"排队中",approval:"待授权",editing:"编辑中",pausing:"暂停中",paused:"已暂停",
  reconcile:"待核对",blocked:"受阻",failed:"执行失败",invalidated:"引用失效",acceptance:"待验收",ended:"已结束",
}
export const outcomes={accepted:"已通过",rejected:"未采用",cancelled:"已取消",pending:"未裁决",partial:"部分通过",inconclusive:"结论未定"}
export const stateText=(state:string)=>({
  queued:"待执行",running:"执行中",completed:"已完成",failed:"失败",blocked:"受阻",cancelled:"已取消",dispatched:"已发出",
  planned:"排队中",pending_approval:"待授权",suspended:"已暂停",partial:"部分完成",denied:"未授权",expired:"已过期",interrupted:"已中断",
} as Record<string,string>)[state]??"待核对"

export type ConsoleGroup="active"|"attention"|"acceptance"|"ended"
export type ConsoleFilter={group:"all"|ConsoleGroup;mode:"all"|"work"|"coding";query:string}
export type ConsoleQuery={space:string;filter:ConsoleFilter;cursor:string|null}
export type ConsoleTarget={snapshot:string;ref:string}
export type ConsoleStep={
  ordinal:number;name:string;state:string;dependency:number|null;model:boolean;version:string|null;verifiedOutput:boolean
}
export type ConsoleRow=Pick<TaskRow,"mode"|"created"|"state"|"outcome"|"revision"|"invalidated"|"withdrawn">&{
  ref:string;title:string;group:ConsoleGroup;attempt:number;failure:string|null
  stage:"receipt"|"running"|"queued"|"approval"|"editing"|"pausing"|"paused"|"reconcile"|"blocked"|"failed"|"invalidated"|"acceptance"|"ended"
  latest:Pick<ConsoleStep,"name"|"state"|"ordinal">|null;done:number;total:number|null
}
export type ConsolePage={
  live?:boolean
  snapshot:string;at:number;counts:Record<ConsoleFilter["group"],number>;rows:ConsoleRow[]
  offset:number;current:string;next:string|null;previous:string|null
}
export type DispatchAction={token:string;action:"hold"|"release"}
export type ConsoleDetail={
  dispatch?:DispatchAction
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
  watch:(snapshot:string)=>Promise<boolean>
  release:(snapshot:string)=>Promise<void>
  onUpdate:(notify:(snapshot:string,reset:boolean)=>void)=>()=>void
  close:()=>Promise<void>
  onDisconnect:(notify:()=>void)=>()=>void
}
