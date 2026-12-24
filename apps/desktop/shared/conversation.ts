import type {ConsoleRow,ConsoleStep} from "./agentConsole"
import type {TaskRef,SessionKey} from "./projectTasks"

export type ExecutionTarget=TaskRef & {session:string;turn:[number,number]|null;records:boolean}
export type Execution=Pick<ConsoleRow,"stage"|"revision"|"outcome"|"failure"|"invalidated"|"withdrawn">&{
  dispatch?:import("./agentConsole").DispatchAction
  observation?:string;attempt:number|null;dynamic:boolean;steps:ConsoleStep[]
  attempts:{attempt:number;version:number;state:string;approval:string;result:boolean}[]
}
export type ExecutionPreview=TaskRef & {session:string;generation:number;steps:string[];submitted:boolean}
export type TextRange={session:string;position:number;version:number;role:"user"|"assistant";start:number;end:number}
export type Anchor=TextRange & {digest:string}
export function quoteBlock(excerpts:Excerpt[]){
  return excerpts.map(item=>item.text.split("\n").map(line=>"> "+line).join("\n")).join("\n\n")
}
export type Excerpt={ref:Anchor;text:string;title:string;bound:boolean;time?:number}
export type PrivateMark=Excerpt & {checked:boolean;revision:number}
export type FileOffer={token:string;count:number}
export type AttachmentRequest=SessionKey & {
  generation:number;action:"report"|"review"|"patch";existing:number
  canvas:{id:number;revision:number}|null
}
export type ImportedFiles={ids:number[];snapshot:import("./desktop").Snapshot}
export type SelectionRequest=SessionKey & (
  {action:"resolve";ranges:(TextRange|Anchor)[]} |
  {action:"list";project:boolean} |
  {action:"add";ref:Anchor} |
  {action:"remove";ref:Anchor;revision:number} |
  {action:"check";ref:Anchor;revision:number;checked:boolean}
)
export type ConversationAPI={
  history:(input:{space:string;query:import("./history").HistoryQuery})=>Promise<import("./history").HistoryPage>
  onFiles:(notify:(offer:FileOffer)=>void)=>()=>void
  attachFiles:(token:string,scope:AttachmentRequest)=>Promise<import("./projectTasks").ProjectSource[]|ImportedFiles|null>
  execution:(target:ExecutionTarget)=>Promise<Execution>
  onPlan:(notify:(preview:ExecutionPreview)=>void)=>()=>void
  excerpts:(input:Extract<SelectionRequest,{action:"resolve"}>)=>Promise<(Excerpt|null)[]>
  marks:(input:Exclude<SelectionRequest,{action:"resolve"}>)=>Promise<PrivateMark[]>
}
