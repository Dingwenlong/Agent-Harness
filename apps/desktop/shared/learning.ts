/** Reserved local command only at the start of a message. */
export function isLearnCommand(input:unknown):boolean{
  return typeof input==="string"&&/^[\s\u0085]*\/learn(?:[\s\u0085]|$)/i.test(input)
}

/** Match agent_proto::local_tasks::memory_body. Count scalar values, not UTF-16 code units. */
export function visibleMemoryText(v:unknown):v is string{
  return typeof v==="string"&&!!v.trim()&&
    !/[\x00-\x08\x0b-\x1f\x7f-\x9f\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069\ud800-\udfff]/u.test(v)
}
export function memoryBody(v:unknown):v is string{
  return typeof v==="string"&&v.length<=1024&&visibleMemoryText(v)&&[...v].length<=512
}

/** Targets and previews are document-local selections. No persistent IDs or source receipts cross this bridge. */
export type LearningItem={
  target:string;revision:number;kind:"memory"|"attribution"|DraftKind;content:string;usage:"note"|"detail"
  source?:string;source_rev?:number
}
export const draftKinds=["new_member","routine","role"] as const
export type DraftKind=typeof draftKinds[number]
export type MethodCheck="order"|"coverage"|"duplicates"
export type WorkflowItem={
  token:string;revision:number;name:string;version:number;title:string;changed:boolean
  state:"active"|"downranked"|"quarantined";failures:number;scenarios:number;candidate:boolean
  gate:"eligible"|"examples"|"counterexample"|"regression"|"blocked"
  verdict?:"failure"|"veto";reason?:MethodCheck;checks:MethodCheck[]
}
export type WorkflowPage={items:WorkflowItem[];next?:number}
export type Method={
  slug:string;name:string;version:string|number;digest:string;checks:MethodCheck[];body?:string;fromTask?:boolean;gate?:WorkflowItem["gate"]
}
export type MethodList={
  page?:number
  next?:number
  methods:(Method&{token:string;scope:"private"|"shared"|"none";granted:boolean;disabled:boolean;retired?:boolean})[]
  history:{name:string;version:string|number;group:number;ordinal:number;action:"check"|"view"|"adopt";use:string;retired?:boolean}[]
}
export type MethodAuthorizations={
  items:{token:string;name:string;version:string|number;usage:"private"|"shared";label?:string}[]
  next?:number
}
export type Template={format:"centaurus.role.v1";role:string;deliverable:string;limits:string;inputs:string;methods:string[];tools:string[]}
export const teachingChecks=["condition","success","exception","failure"] as const
export type TeachingStep={kind:"inspect"|"count";receipt:string;slot:string}
export type Teaching={steps:TeachingStep[];checks:string[];verify:boolean}
export type LearningPreview={preview:string;title:string;count:number;kind:"task"|"method";expected:number;source?:string}
export type MemoryExplanation={
  hint:string;shortened:boolean;bytes:number
  method?:string;steps?:string[]
  condition?:"local_checklist"|"accepted_group"|"local_note"
  except?:"withdrawn_source"|"different_scope"
  original?:string
  evidence?:{goal:string;receipt:string;count:number;acceptance:number;evaluation:number}
}
export type CorrectionMode="edit"|"withdraw"
export type CorrectionAnchor={
  target:string;session:string;audience:string;scope:"session"|"project";residence:"local"|"cloud"
  role:"goal"|"response";version:number;position:number;revision:number
  state:"current"|"replaced"|"withdrawn";selectable:boolean
}
export type CorrectionItem=CorrectionAnchor&{text:string;identity:string;replacement?:string}
export type CorrectionPage={items:CorrectionItem[];next?:number}
export function canReplace(old:CorrectionAnchor,next:CorrectionAnchor){
  return next.selectable&&old.target!==next.target&&old.audience===next.audience&&old.residence===next.residence&&
    (old.session===next.session||old.residence==="cloud"&&old.scope==="project"&&next.scope==="project")
}
export type LearningApi={
  available():Promise<{enabled:boolean;maintenance:boolean;bots:boolean;lookupOnly?:boolean;handoff?:boolean;authorizations?:boolean;corrections?:CorrectionMode;layers?:boolean}>
  read(space:string,request:{action:"history.list";domain:"project";query?:string;page?:number}):Promise<CorrectionPage>
  eligible(space:string,task:string):Promise<boolean>
  read(space:string|null,request:Record<string,unknown>&{action:"memory.list"}):Promise<{items:LearningItem[]}>
  read(space:string|null,request:Record<string,unknown>&{action:"memory.explain";target:string;expected:number;level:number}):Promise<MemoryExplanation>
  read(space:string|null,request:Record<string,unknown>&{action:"learning.preview"}):Promise<LearningPreview>
  read(space:string,request:{action:"learning.list";domain:"project";recipient:string;origin?:string;page?:number}):Promise<MethodList>
  read(space:string,request:{action:"learning.list";domain:"project";kind:"workflow";page?:number}):Promise<WorkflowPage>
  read(space:string,request:{action:"learning.authorizations";domain:"project";page?:number}):Promise<MethodAuthorizations>
  teach(space:string,task:string,example:Teaching):Promise<string|undefined>
  discardTeaching():Promise<void>
  template(space:string,action:"import"|"export",template?:Template):Promise<Template|undefined>
  apply(space:string|null,request:Record<string,unknown>):Promise<{status:"accepted";revision:number;target?:string}>
  recover(space:string|null):Promise<"none"|"cleared"|"pending"|"accepted">
  clear():Promise<void>
}
