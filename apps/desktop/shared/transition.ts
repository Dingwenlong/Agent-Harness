// The project owner and both physical library identities stay in the host.
export const retiredTaskMessage="操作无效。请从「新建任务」提交。旧画布保留历史记录和验收。"
export type TransitionSource="project"|"studio"
export type TransitionKind="task"|"plan"|"message"|"delivery"|"execution"|"asset"|"board"|"job"|"mode"|"run"
type Scope={space:string}
type Selection=Scope & {source:TransitionSource;kind:TransitionKind}
export type TransitionRequest=
  | Scope & {action:"status"}
  | Scope & {action:"gate";generation:number;enabled:boolean}
  | Selection & {action:"catalog";offset:number}
  | Selection & {action:"import";id:string;version:number;receipt:string}

export type TransitionStatus=Scope & {
  generation:number;enabled:boolean;digest:string
  counts:Record<"tasks"|"budgets"|"executions"|"messages"|"approvals"|"versions"|"pending"|"imports",number>
}
export type TransitionItem={
  source:TransitionSource;kind:TransitionKind;name:string;id:string;version:number
  hash:string;state:string;receipt:string;mapped:boolean;eligible:boolean;localOnly:true
}
export type TransitionCatalog={entries:TransitionItem[];more:boolean}
export type TransitionAPI=(request:TransitionRequest)=>Promise<TransitionStatus|TransitionCatalog|TransitionItem|null>
