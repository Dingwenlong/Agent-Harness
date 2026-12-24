import assert from "node:assert/strict"
import {build} from "esbuild"

async function load(path){
  const bundle=await build({entryPoints:[path],bundle:true,platform:"node",format:"esm",write:false})
  return import("data:text/javascript;base64,"+Buffer.from(bundle.outputFiles[0].contents).toString("base64"))
}
const {matchesRuntimeReview,sessionContextLocked}=await load("shared/projectTasks.ts")
const {runtimeReviewSeal}=await load("electron/tasks/runtimeReview.ts")
export {sessionContextLocked}

// Real turns usually retain a local preference or selected skill as well.
// Isolate the remote-only and saved-draft predicates with synthetic turns.
const empty={skill:null,memory:{remote:[],local:[],prompts:{}}}
const template={source:"source",prefix:"prefix",version:1}
for(const unavailable of [undefined,null,{}, {skill:null,memory:{}}])assert(sessionContextLocked(unavailable))
assert(!sessionContextLocked(empty))
assert(sessionContextLocked({...empty,skill:{version:1}}))
for(const field of ["local","remote"]){
  assert(sessionContextLocked({...empty,memory:{...empty.memory,[field]:["已授权"]}}))
}
for(const target of ["preference","skill"]){
  const prompt=props=>({...empty,memory:{...empty.memory,prompts:{[target]:{...template,...props}}}})
  assert(!sessionContextLocked(prompt({})))
  assert(!sessionContextLocked(prompt({state:"draft"})))
  assert(!sessionContextLocked(prompt({id:"old",state:"expired"})))
  assert(sessionContextLocked(prompt({id:"stored",state:"draft"})))
}

const id="a".repeat(32),space="b".repeat(32),session="c".repeat(32)
const runtimeRun="1".repeat(64),hash="2".repeat(64),proof="3".repeat(64)
const goal="核对版本",evidence="已逐项核对",criterion="保留首项"
const file={space,task:id,attempt:1,version:1,hash,complete:true,run:"4".repeat(64),proof,
  filename:"checklist.md",status:"pending"}
const task={space,id,session,runtimeRun,revision:4,managed:1,attempt:1,action:"checklist",state:"completed",
  outcome:"pending",goal,criterion,evidence,hash,filename:file.filename,sources:[],artifacts:[file],
  runs:[{attempt:1,state:"completed",goal,criterion,evidence,hash}]}
const bound={...task,reviewSeal:runtimeReviewSeal(task)}
const review={space,id,session,revision:4,run_ref:runtimeRun,attempt:1,state:"completed",
  outcome:"pending",version:1,hash,evidence}
assert(matchesRuntimeReview(bound,review))
for(const change of [{id:space},{space:id},{session:id},{run_ref:proof},{revision:5},
    {evidence:"已变化"},{hash:proof},{attempt:2},{version:2},{outcome:"accepted"}])
  assert(!matchesRuntimeReview(bound,{...review,...change}))
for(const change of [{invalidated:true},{withdrawn:true},{attempt:2},{evidence:"替换"},
    {artifacts:[file,file]},{artifacts:[{...file,version:2}]},{artifacts:[{...file,hash:proof}]}])
  assert.throws(()=>runtimeReviewSeal({...task,...change}),/ERR_APPROVAL_STALE/)
for(const change of [{session:id},{runtimeRun:proof},{revision:5},{artifacts:[{...file,proof:runtimeRun}]},
    {artifacts:[{...file,run:runtimeRun}]}])
  assert.notEqual(runtimeReviewSeal({...task,...change}),bound.reviewSeal)
