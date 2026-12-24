import { invalidRoundJobs } from "./rounds"
import type { Asset, Atom, AtomDraft, Snapshot } from "./desktop"

export type LibraryDraft = Omit<AtomDraft, "previous" | "requires">
export type LibraryAtom = Omit<Atom, "board" | "requires" | "uses"> & {
  scope: string
  filename: string
  series: number
  sourceVersion: number
  sourceHash: string
  generator: "local" | "manual"
  location: string
  seal: string
}
export type Stage = {added:number[];duplicates:string[];blocked:string[]}
export type Extraction = Stage & {cancelled:boolean;skipped:number;errors:string[]}
export type Decision = "approve" | "reject" | "retire"
export type LibraryAPI = {
  list: (scope:string) => Promise<LibraryAtom[]>
  extract: (scope:string,ids:number[],space?:string) => Promise<Extraction>
  progress: (notify:(message:string)=>void) => () => void
  cancel: () => Promise<void>
  save: (scope:string,draft:LibraryDraft,edit?:number,space?:string) => Promise<Stage>
  review: (scope:string,ids:number[],decision:Decision) => Promise<LibraryAtom[] | null>
}

// The file owner and the visibility of a knowledge note are separate.
// Untagged assets predate project support and belong to the home project.
export function knowledgeSources(state:Snapshot, space:string, home:string): Asset[] {
  const invalid=invalidRoundJobs(state)
  const accepted=new Set(state.jobs.filter(j=>j.state==="accepted"&&!invalid.has(j.id)).map(j=>j.output))
  const heads=new Map<number,Asset>()
  for(const a of state.assets) {
    if((a.space??home)!==space)continue
    const previous=heads.get(a.series)
    if(!previous||previous.version<a.version)heads.set(a.series,a)
  }
  return Array.from(heads.values()).filter(a=>
    (a.mime.startsWith("text/")||a.mime==="application/json")&&
    (a.origin!=="output"||accepted.has(a.id)))
}

// Show shared notes in another project only once reviewed and still current.
// Browsing that project never grants access to the original file.
export function visibleKnowledge(rows:LibraryAtom[],state:Snapshot|undefined,space:string,home:string) {
  if(!state||!space)return []
  const owned=new Set(state.assets.filter(a=>(a.space??home)===space).map(a=>a.id))
  return rows.filter(a=>a.scope===space||a.scope==="personal"&&
    (owned.has(a.source)||a.state==="active"&&a.fresh))
}
