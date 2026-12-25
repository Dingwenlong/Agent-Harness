import type {RuntimeReview} from "./projectTasks"

export type RuntimeMode="owned"|"reattached"|"runtime_attached"|"unavailable"
export type RuntimeAction=
  |{action:"mode"}
  |{action:"describe"}
  |{action:"list";project?:string}
  |{action:"next"}
  |{action:"history";project:string;query:import("./history").HistoryQuery}
  |{action:"read";row:string}
  |{action:"handoff";row?:string}
export type RuntimePage={
  history?:boolean
  projects:{token:string;name:string}[]
  project:string
  rows:{row:string;title:string;state:string}[]
  more:boolean
}
export type RuntimeEvidence={
  title:string;goal:string;criterion:string;state:string
  version?:number;hash?:string;evidence?:string;output?:string;reviewable?:boolean
}
export type RuntimeResult=
  |{mode:RuntimeMode;coldStart?:boolean}
  |{session:{protocol:"centaurus.runtime";version:1;valid_until:number;capabilities:string[]}}
  |{page:RuntimePage}
  |{history:import("./history").HistoryPage}
  |{detail:RuntimeEvidence}
  |{ready:true;review?:RuntimeReview}
  |{error:"busy"|"stale"|"unavailable"|"cancelled"}
export type RuntimeApi=(request:RuntimeAction)=>Promise<RuntimeResult>
