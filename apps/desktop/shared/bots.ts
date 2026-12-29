/** An opaque, short-lived selection for this project and document only. */
export type BotPick={bot_id:string;version:number;expected:number;label:string;model?:true;adopt?:string[]}
export type BotRoute={provider:"ChatGPT"|import("./desktop").CustomProviderId;model:string}
export type BotLaunch={session:string;route?:BotRoute}
export const botTools=["calculate","text_stats","group_items","tool_search"] as const
export type BotTool=typeof botTools[number]
export type BotApi={
  available():Promise<{enabled:boolean;maintenance:boolean;readOnly?:boolean;model?:boolean}>
  recover?(space:string):Promise<"none"|"cleared"|"pending"|"accepted">
  read(space:string|null,request:Record<string,unknown>):Promise<unknown>
  apply(space:string|null,request:Record<string,unknown>,launch?:BotLaunch):Promise<unknown>
}
