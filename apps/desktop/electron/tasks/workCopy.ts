import { createHash } from "node:crypto"
import type { Snapshot } from "../../shared/desktop"
import { isPlanningInput, parseWorkPlan, type WorkPlan } from "../../shared/workPlan"
import {isProjectInput} from "../../shared/projectPlan"

export type WorkspaceSend = <T>(command:unknown)=>Promise<T>
type Receipt = {text?:string; id:string; status:string; outcome:string; answer:string|null}
type Details = {planned:boolean; name:string; chars:number; hash:string; excerpt:string}
const stale="ERR_POLICY_CHANGED"
const failed="ERR_WORK_COPY"
const hash=(text:string)=>createHash("sha256").update(text).digest("hex")

// No Studio input, tool parameters, account label, or provider-supplied file
// name may cross this boundary. A fresh history lookup checks the evidence
// in the personal vault. This is a local copy, never a grant to send it back.
export async function copyWorkAnswer(
  id:string, history:()=>Promise<{items:Receipt[]}>, live:()=>boolean,
  confirm:(details:Details)=>Promise<boolean>, studio:WorkspaceSend,
  verified?:(asset:number,hash:string,plan:WorkPlan|undefined)=>void, space?:string
):Promise<number|undefined>{
  const read=async()=>{
    if(!live()||!/^[a-f0-9]{32}$/.test(id))throw stale
    const {items}=await history()
    const rows=items.filter(row=>row.id===id)
    const row=rows[0]
    if(!live()||rows.length!==1||row.status!=="completed"||row.outcome!=="accepted"||
       typeof row.answer!=="string"||!row.answer.trim()||row.answer.includes("\0")||
       Buffer.byteLength(row.answer)>65536)throw stale
    return {answer:row.answer, text:row.text}
  }
  const {answer,text}=await read()
  if(text&&isProjectInput(text))throw stale
  const plan=text&&isPlanningInput(text)?parseWorkPlan(answer,text):undefined
  const digest=hash(answer)
  const name="ChatGPT 回答 "+hash("centaurus-work-copy:"+id).slice(0,16)+".txt"
  const chars=Array.from(answer)
  const excerpt=chars.slice(0,88).join("").replace(/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/g," ")+(chars.length>88?"…":"")
  if(!await confirm({name,hash:digest,chars:chars.length,excerpt,planned:!!plan}))return
  const current=await read()
  if(current.answer!==answer||current.text!==text)throw stale

  // Serialized by the foreground session. A previous import can have
  // committed even if the old window disappeared before receiving the id.
  const valid=(a:Snapshot["assets"][number])=>(a.space??undefined)===space&&a.name===name&&a.version===1&&
    a.origin==="import"&&a.mime==="text/plain"&&a.hash===digest&&Number.isSafeInteger(a.id)&&a.id>0
  const prior=(await studio<Snapshot>({op:"state"})).assets.find(valid)
  if(!live())throw stale
  const data=Buffer.from(answer).toString("base64")
  let asset=prior
  if(!asset){
    const next=await studio<Snapshot>({op:"import",name,mime:"text/plain",data,...(space?{space}:{})})
    asset=next.assets.find(a=>a.id===next.result&&valid(a))
  }
  if(!asset||!live())throw failed
  const bytes=await studio<{data:string}>({op:"read",id:asset.id})
  if(!live()||bytes.data!==data)throw failed
  verified?.(asset.id,digest,plan)
  return asset.id
}
