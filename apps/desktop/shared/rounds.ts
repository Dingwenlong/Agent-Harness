import type { Asset, ChiefRun, Snapshot } from "./desktop"

export type RoundKind = "report"|"inspect"
export type RoundSource = {
  kind:RoundKind; id:number; board:number; output:number; title:string
  total:number; unique:number; atoms:number; accepted:boolean
}
export type RoundRequest = {
  kind:RoundKind; id:number; board:number; revision:number
  goal:string; required:string[]; max_chars:number; retries:number
}
export type RoundResult =
  | {status:"started"|"existing"; key:string}
  | {status:"changed"|"expired"|"unavailable"|"busy"|"cancelled"|"oversize"|"unknown"|"invalid"}

export function roundSource(state:Snapshot,kind:RoundKind,id:number):RoundSource|undefined{
  const row=kind==="report"?state.mode_tasks.find(t=>t.id===id):state.jobs.find(j=>j.id===id)
  if(!row||!row.output||row.after!==null||!row.inputs.length||row.inputs.length>8||
    new Set(row.inputs).size!==row.inputs.length||row.atoms.length>6)return
  const output=state.assets.find(a=>a.id===row.output)
  if(!output||output.origin!=="output")return
  if("action" in row){
    if(row.task_mode!=="work"||row.action!=="report"||row.covered!==row.inputs.length||
      row.total!==row.covered||row.hash!==output.hash)return
  }else if(row.kind!=="inspect"||row.plugin?.tool!=="harness.asset-inspector.inspect"||
      row.plugin.task_mode!=="work"||row.plugin.board!==row.board||row.atoms.length)return
  const files=row.inputs.map(i=>state.assets.find(f=>f.id===i))
  if(files.some(f=>!f||f.origin==="output"))return
  return {kind,id,output:output.id,board:row.board,title:row.title,total:files.length,
    unique:new Set(files.map(f=>f!.hash)).size,atoms:row.atoms.length,
    accepted:("action" in row?row.outcome:row.state)==="accepted"}
}

// One child operation per immutable source, never per retry or per dialog.
// The type discriminator matters because workspace job and report ids overlap.
export function roundKey(source:RoundSource){
  return "wp2-"+(source.kind==="report"?"r":"i")+source.id+"-b"+source.board+"-o"+source.output
}
export function findFollowup(state:Snapshot,source:RoundSource):ChiefRun|undefined{
  return state.runs.find(r=>r.task.key===roundKey(source))
}
export function parentSource(state:Snapshot,run:ChiefRun){
  const m=/^wp2-([ri])(\d+)-b\d+-o\d+$/.exec(run.task.key)
  if(!m||run.coding)return
  const source=roundSource(state,m[1]==="r"?"report":"inspect",Number(m[2]))
  if(source&&roundKey(source)===run.task.key&&source.board===run.task.board)return source
}
// Match ChiefTask::limit in agent-proto, including compact "80 字以内".
// An explicit setting can narrow the goal, never relax it.
export function effectiveLimit(goal:string,max:number){
  let limit=Math.min(300,max)
  const text=goal.replaceAll(" ","")
  for(const m of text.matchAll(/([0-9]+)字/g)){
    if(!/(?:不超过|最多|限|至多)$/.test(text.slice(0,m.index))&&
      !text.startsWith("以内",m.index!+m[0].length))continue
    limit=Math.min(limit,Number(m[1]))
  }
  return limit
}

export function invalidRoundJobs(state:Snapshot){
  const ids=new Set<number>()
  for(const run of state.runs){
    if(run.job&&run.task.key.startsWith("wp2-")&&!parentSource(state,run)?.accepted)ids.add(run.job)
  }
  return ids
}

export const feedbackSeparator="\n【本机工具反馈】"
export const roundTitle=(run:ChiefRun)=>run.task.key.startsWith("wp2-")
  ?run.task.goal.split(feedbackSeparator)[0]:run.task.goal
export const budgetFor=(retries:number)=>[4,7,11][retries]

export function uniqueFiles(files:Asset[]){
  const seen=new Set<string>()
  return files.filter(f=>{
    if(seen.has(f.hash))return false
    seen.add(f.hash)
    return true
  })
}
