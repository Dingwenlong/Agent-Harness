import type {MemoryExplanation} from "../../shared/learning"

type Fields=Record<string,unknown>
function check(ok:unknown):asserts ok{if(!ok)throw Error("ERR_LEARNING_CHANGED")}
function visible(v:unknown):v is string{
  return typeof v==="string"&&!!v.trim()&&!/[\x00-\x08\x0b-\x1f\x7f-\x9f\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069]/u.test(v)
}
const positive=(n:unknown):n is number=>typeof n==="number"&&Number.isSafeInteger(n)&&n>0

// Only the host constructs a budget. No free-form destination, extra target,
// persistent reference, baseline or derived digest crosses the renderer bridge.
export async function explainLocal(read:(v:Fields)=>Promise<Fields>,route:Fields,
  selection:{target:string;revision:number},level:number):Promise<MemoryExplanation>{
  const {target,revision}=selection
  const total=16384,execution=2048,output=1024
  const layers=[1024,2048,2048,8192].map((n,i)=>i<=level?n:0)
  const budget={purpose:"local_review",total,execution,output,layers,items:[{target,revision,required:true}]}
  const {frames,bytes,coverage,remaining,mode,baseline}=await read({...route,budget})
  check(mode==="full"&&typeof baseline==="string"&&/^[a-f0-9]{64}$/.test(baseline)&&
    Array.isArray(frames)&&frames.length===level+1&&Array.isArray(bytes)&&bytes.length===4&&
    Array.isArray(coverage)&&coverage.length===4)
  let used=0
  for(let i=0;i<4;i++){
    if(i>level){check(bytes[i]===0&&coverage[i]===0);continue}
    const frame=frames[i]
    check(frame?.index===0&&frame.revision===revision&&frame.level===i&&frame.body&&coverage[i]===1)
    const actual=Buffer.byteLength(JSON.stringify(frame))+(i===0?2:1)
    check(bytes[i]===actual&&actual<=layers[i])
    used+=actual
  }
  check(remaining===total-execution-output-used&&remaining>=0)
  const {hint,shortened}=frames[0].body as Fields
  check(visible(hint)&&[...hint].length<=48&&typeof shortened==="boolean")
  const result:MemoryExplanation={hint,shortened,bytes:used}
  if(level>=1){
    const {method,steps}=frames[1].body as Fields
    check(visible(method)&&(steps===undefined||Array.isArray(steps)&&steps.length<=128&&steps.every(visible)))
    result.method=method
    if(steps)result.steps=steps
  }
  if(level>=2){
    const {condition,except}=frames[2].body as Fields
    check(condition==="local_note"&&except==="different_scope"||
      (condition==="local_checklist"||condition==="accepted_group")&&except==="withdrawn_source")
    result.condition=condition
    result.except=except
  }
  if(level===3){
    const {original,goal,receipt,count,acceptance,evaluation}=frames[3].body as Fields
    if(result.condition==="local_note"){
      check(visible(original)&&original===result.method)
      result.original=original
    }else{
      check(visible(goal)&&visible(receipt)&&positive(count)&&positive(acceptance)&&positive(evaluation))
      result.evidence={goal,receipt,count,acceptance,evaluation}
    }
  }
  return result
}
