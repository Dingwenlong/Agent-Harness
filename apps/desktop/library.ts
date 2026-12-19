import type { Atom, AtomDraft, Snapshot } from "./shared"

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
  upload: () => Promise<null | {snapshot:Snapshot; ids:number[]; errors:string[]}>
  extract: (scope:string,ids:number[]) => Promise<Extraction>
  progress: (notify:(message:string)=>void) => () => void
  cancel: () => Promise<void>
  save: (scope:string,draft:LibraryDraft,edit?:number) => Promise<Stage>
  review: (scope:string,ids:number[],decision:Decision) => Promise<LibraryAtom[] | null>
}
