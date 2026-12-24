import type {RuntimeReview} from "./projectTasks"

export type RuntimeMode="owned"|"reattached"|"runtime_attached"|"unavailable"
export type RuntimeAction=
  |{action:"mode"}
  |{action:"list";project?:string}
  |{action:"next"}
  |{action:"read";row:string}
  |{action:"handoff";row?:string}
export type RuntimePage={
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
  |{mode:RuntimeMode}
  |{page:RuntimePage}
  |{detail:RuntimeEvidence}
  |{ready:true;review?:RuntimeReview}
  |{error:"busy"|"stale"|"unavailable"|"cancelled"}
export type RuntimeApi=(request:RuntimeAction)=>Promise<RuntimeResult>
