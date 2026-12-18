import type { RoundKind } from "./rounds"

export type LoopRef = {kind:RoundKind; id:number; board:number}
export type LoopRequest = LoopRef & {revision:number; goal:string; allowText:boolean; allowPreview:boolean; allowSave:boolean}
export type LoopAction = "dedupe"|"measure"|"preview"|"save"|"stop"
export type LoopStep = {action:LoopAction; summary:string}
export type LoopView = {
  status:"idle"|"planning"|"executing"|"confirming"|"saved"|"stopped"|"cancelled"|"interrupted"|
    "unavailable"|"invalid"|"busy"|"changed"|"failed"|"unknown"|"limit"
  steps:LoopStep[]; calls:number; row?:string
}
