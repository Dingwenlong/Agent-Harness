import type { ProjectSource } from "./projectTasks"

// Artifact versions and session-scoped attachment handles have separate lifetimes.
export type OutcomeKey = {
  space:string; artifact:string; version:number; hash:string; decision:number
}
export type OutcomeEntry = OutcomeKey & {
  task:string; attempt:number; revision:number|null; run:string|null; proof?:string
  kind:"file"|"message"; filename:string; privacy:"local_only"; goal:string
  status:"pending"|"accepted"|"rejected"|"withdrawn"|"superseded"
  complete:boolean; usable:boolean; invalidated?:boolean
}
export type OutcomeDetail = OutcomeEntry & {
  output:string; evidence:string; criterion:string; sources:{name:string;hash:string}[]
  learningEligible:boolean
}
export type OutcomePage = {entries:OutcomeEntry[]}
export type OutcomeRead = OutcomeKey & {action:"read"}
export type OutcomeCommand = {action:"list";space:string}|OutcomeRead|(OutcomeKey & {action:"withdraw"})
export type ReuseTarget = OutcomeKey & {
  action:"report"|"patch"|"review"; purpose:"input"|"revise"
}
export type ReuseInput = ReuseTarget & {session:string}
// Only the trusted main process translates a snapshot to these fields.
export type OutcomeBinding = Omit<OutcomeKey,"space"> & {index:number;purpose:"input"|"revise"}
export type OutcomeAPI = {
  outcome:(input:OutcomeCommand)=>Promise<OutcomePage|OutcomeDetail|null>
  reuse:(input:ReuseInput)=>Promise<ProjectSource|null>
}
