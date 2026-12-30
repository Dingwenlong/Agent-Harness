/** Reserved local command only at the start of a message. */
export function isLearnCommand(input:unknown):boolean{
  return typeof input==="string"&&/^[\s\u0085]*\/learn(?:[\s\u0085]|$)/i.test(input)
}

/** Targets and previews are document-local selections. No persistent IDs or source receipts cross this bridge. */
export type LearningItem={
  target:string;revision:number;kind:"memory"|"attribution"|DraftKind;content:string;usage:"note"|"detail"
  source?:string;source_rev?:number
}
export const draftKinds=["new_member","routine","role"] as const
export type DraftKind=typeof draftKinds[number]
export type MethodCheck="order"|"coverage"|"duplicates"
export type Method={
  slug:string;name:string;version:string|number;digest:string;checks:MethodCheck[];body?:string;fromTask?:boolean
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
export type LearningApi={
  available():Promise<{enabled:boolean;maintenance:boolean;bots:boolean;lookupOnly?:boolean;handoff?:boolean;authorizations?:boolean}>
  eligible(space:string,task:string):Promise<boolean>
  read(space:string|null,request:Record<string,unknown>&{action:"memory.list"}):Promise<{items:LearningItem[]}>
  read(space:string|null,request:Record<string,unknown>&{action:"learning.preview"}):Promise<LearningPreview>
  read(space:string,request:{action:"learning.list";domain:"project";recipient:string;origin?:string;page?:number}):Promise<MethodList>
  read(space:string,request:{action:"learning.authorizations";domain:"project";page?:number}):Promise<MethodAuthorizations>
  teach(space:string,task:string,example:Teaching):Promise<string|undefined>
  discardTeaching():Promise<void>
  template(space:string,action:"import"|"export",template?:Template):Promise<Template|undefined>
  apply(space:string|null,request:Record<string,unknown>):Promise<{status:"accepted";revision:number;target?:string}>
  recover(space:string|null):Promise<"none"|"cleared"|"pending"|"accepted">
  clear():Promise<void>
}
