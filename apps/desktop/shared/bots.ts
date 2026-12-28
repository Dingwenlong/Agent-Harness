/** An opaque, short-lived selection for this project and document only. */
export type BotPick={bot_id:string;version:number;expected:number;label:string}
export type BotApi={
  available():Promise<{enabled:boolean;maintenance:boolean;readOnly?:boolean}>
  recover?(space:string):Promise<"none"|"cleared"|"pending"|"accepted">
  read(space:string|null,request:Record<string,unknown>):Promise<unknown>
  apply(space:string|null,request:Record<string,unknown>):Promise<unknown>
}
