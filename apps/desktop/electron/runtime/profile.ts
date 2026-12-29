import { lstatSync, mkdirSync } from "node:fs"
import { isAbsolute, join } from "node:path"

// Keep the p21 profile names. Only an exclusive creation of the leaf directory
// proves a first launch. A recursive mkdir could instead report an ancestor.
export function profileDirectory(parent:string, packaged:boolean){
  if (!isAbsolute(parent)) throw Error("ERR_SCOPE_INVALID")
  return join(parent, packaged ? "Centaurus 2.9 Preview" : "Agent Harness Dev 2.7.2")
}
export function desktopProfile(parent:string, packaged:boolean):{dir:string; proof?:string} {
  const dir = profileDirectory(parent,packaged)
  try {
    mkdirSync(dir)
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== "EEXIST") throw error
    return {dir}
  }
  if (!packaged) return {dir}
  const info = lstatSync(dir, {bigint:true})
  if (!info.isDirectory() || info.isSymbolicLink() || !info.dev || !info.ino)
    throw Error("ERR_SCOPE_INVALID")
  return {dir, proof:info.dev + "-" + info.ino}
}
