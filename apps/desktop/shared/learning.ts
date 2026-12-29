/** Reserved local command only at the start of a message. */
export function isLearnCommand(input:unknown):boolean{
  return typeof input==="string"&&/^[\s\u0085]*\/learn(?:[\s\u0085]|$)/i.test(input)
}

/** Targets and previews are document-local selections. No persistent IDs or source receipts cross this bridge. */
export type LearningItem={
  target:string;revision:number;kind:"memory"|"attribution";content:string;usage:"note"|"detail"
}
export type LearningPreview={preview:string;title:string;count:number;kind:"task"|"method";expected:number}
export type LearningApi={
  available():Promise<{enabled:boolean;maintenance:boolean;bots:boolean;lookupOnly?:boolean}>
  read(space:string|null,request:Record<string,unknown>&{action:"memory.list"}):Promise<{items:LearningItem[]}>
  read(space:string|null,request:Record<string,unknown>&{action:"learning.preview"}):Promise<LearningPreview>
  apply(space:string|null,request:Record<string,unknown>):Promise<{status:"accepted";revision:number}>
  recover(space:string|null):Promise<"none"|"cleared"|"pending"|"accepted">
  clear():Promise<void>
}
