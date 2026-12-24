import {createHash} from "node:crypto"
import type {TaskDetail} from "../../shared/projectTasks"

const hex=(v:unknown)=>typeof v==="string"&&/^[0-9a-f]{64}$/.test(v)

// A UI selection fingerprint, not a grant. Only the daemon can resolve the
// run, recheck its sources and write the actual acceptance receipt.
export function runtimeReviewSeal(task:TaskDetail){
  const file=task.artifacts?.[0], run=task.runs?.[0]
  if(!hex(task.runtimeRun)||task.managed!==1||task.action!=="checklist"||task.attempt!==1||
    task.state!=="completed"||task.outcome!=="pending"||task.paused||task.withdrawn||task.invalidated||
    task.parent||task.planTask||task.sources.length||!hex(task.hash)||!task.evidence||
    task.runs?.length!==1||run?.attempt!==1||run.hash!==task.hash||run.evidence!==task.evidence||
    run.goal!==task.goal||run.criterion!==task.criterion||run.state!=="completed"||
    task.artifacts?.length!==1||file?.space!==task.space||file.task!==task.id||
    file.attempt!==1||file.version!==1||file.hash!==task.hash||file.filename!==task.filename||
    !hex(file.run)||!hex(file.proof)||!file.complete||file.invalidated||file.status!=="pending")
    throw Error("ERR_APPROVAL_STALE")
  const selection=[task.space,task.id,task.session,task.runtimeRun,task.revision,task.attempt,
    task.goal,task.criterion,task.hash,task.evidence,task.runs,task.units,task.artifacts]
  return createHash("sha256").update(JSON.stringify(selection)).digest("hex")
}
