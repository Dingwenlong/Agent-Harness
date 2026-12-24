import type { Asset, Snapshot, ToolBinding, ToolDetails, ToolHit } from "../../shared/desktop"
import type { LoopAction, LoopRequest, LoopStep } from "../../shared/toolLoop"
import type { WorkspaceSend } from "./workCopy"

const inspectorID = "harness.asset-inspector.inspect"
const hash = (s:string) => /^[a-f0-9]{64}$/.test(s)
export const same = (a:unknown,b:unknown) => JSON.stringify(a)===JSON.stringify(b)

export function inspectorEnabled(s:Snapshot) {
  return s.plugins.items.some(p=>p.enabled && p.card.id==="asset-inspector" && p.card.modes.includes("work"))
}

// Search results are hints. Only an exact, live Work binding can enable the
// read-only projection. No runtime registration, model-supplied query or guide.
export async function discoverInspector(send:WorkspaceSend,s:Snapshot,p:LoopRequest) {
  const hits=await send<ToolHit[]>({op:"tool_search",board:p.board,task_mode:"work",query:inspectorID})
  const matches=hits.filter(h=>h.binding.tool===inspectorID)
  if(!matches.length && !inspectorEnabled(s))return undefined
  if(matches.length!==1 || !inspectorEnabled(s))throw "changed"
  const binding=matches[0].binding
  if(binding.board!==p.board || binding.board_revision!==p.revision ||
    binding.task_mode!=="work" || !hash(binding.package) || !hash(binding.scope) ||
    binding.revision!==s.plugins.revision)throw "changed"
  const card=await send<ToolDetails>({op:"tool_describe",binding})
  if(!same(binding,card.binding) || !same(card.permissions,["asset.metadata.selected","artifact.create"]) ||
    card.input.type!=="array" || card.output.type!=="array")throw "changed"
  return binding
}

export async function groupFiles(send:WorkspaceSend,binding:ToolBinding,files:Asset[]){
  const result=await send<{groups:number[][]}>({
    op:"work_inspect_groups",binding,inputs:files.map(f=>f.id)
  })
  // Require the exact partition and order. A missing, reordered or substituted
  // input would otherwise silently change a subsequent report.
  const grouped=new Map<string,number[]>()
  for(const file of files){
    const list=grouped.get(file.hash)
    if(list)list.push(file.id)
    else grouped.set(file.hash,[file.id])
  }
  if(!same(result.groups,[...grouped.values()]))throw "changed"
  const first=new Set(result.groups.map(group=>group[0]))
  return files.filter(f=>first.has(f.id))
}

export type Counts={headings:number; open:number; done:number}
export function outline(text:string):Counts{
  const counts={headings:0,open:0,done:0}
  let fence="",length=0
  for(const line of text.split(/\r\n?|\n/u)){
    const marker=/^ {0,3}(`{3,}|~{3,})/.exec(line)
    if(fence){
      if(marker && marker[1][0]===fence && marker[1].length>=length &&
        !line.slice(marker[0].length).trim())fence=""
      continue
    }
    if(marker){fence=marker[1][0];length=marker[1].length;continue}
    if(/^ {0,3}#{1,6}(?:\s|$)/u.test(line))counts.headings++
    const item=/^\s*(?:[-*+]|\d{1,9}[.)])\s+\[([ xX])\](?:\s|$)/u.exec(line)
    if(item)counts[item[1]===" "?"open":"done"]++
  }
  return counts
}

type Action = Exclude<LoopAction,"stop">
type Tool = {
  enabled:()=>boolean
  run:()=>Promise<string>
  limit?:number
}
// This is the single dispatch table. The host builds fresh offers after each
// result, never accepting a call by name from a renderer or a provider.
export function registry(steps:LoopStep[],entries:Record<Action,Tool>){
  const names=Object.keys(entries) as Action[]
  const available=(name:Action)=>{
    const entry=entries[name]
    return steps.filter(s=>s.action===name).length<(entry.limit??1) && entry.enabled()
  }
  const offer=():LoopAction[]=>[...names.filter(available),"stop"]
  const call=async(name:Action)=>{
    if(!names.includes(name) || !available(name))throw "failed"
    if(steps.length>=7)throw "limit"
    return entries[name].run()
  }
  return {offer,call}
}
