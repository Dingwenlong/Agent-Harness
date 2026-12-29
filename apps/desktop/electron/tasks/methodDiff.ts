import {createHash} from "node:crypto"
import {text as tr} from "../../shared/uiLocale"

// Preserve the full candidate in the approval. The additional hunk includes
// removed, reordered and inserted lines, even when a line occurs twice.
export function methodDiff(candidate:string,version:number,previous:unknown){
  const prior=previous as {version:number;body:string;digest:string}
  if(!prior||!Number.isSafeInteger(prior.version)||prior.version<1||prior.version>=version||
    typeof prior.body!=="string"||!prior.body.length||prior.body.length>8000||
    createHash("sha256").update(prior.body).digest("hex")!==prior.digest)throw Error("ERR_APPROVAL_STALE")
  const before=prior.body.split("\n"),after=candidate.split("\n")
  let i=0,j=0
  while(i<before.length&&before[i]===after[i])i++
  while(j+i<Math.min(before.length,after.length)&&before.at(-1-j)===after.at(-1-j))j++
  const removed=before.slice(i,before.length-j).map(line=>"− "+line)
  const added=after.slice(i,after.length-j).map(line=>"+ "+line)
  return [tr("lh.compare")+" · v"+prior.version+" → v"+version,"SHA-256 "+prior.digest,
    ...removed,...added].join("\n")
}
