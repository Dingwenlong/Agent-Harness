import { createHash, randomUUID } from "node:crypto"
import { mkdir, readFile, writeFile } from "node:fs/promises"
import { join } from "node:path"
import type { ModeDraft, Snapshot, ToolBinding, ToolDetails, ToolHit } from "../../shared/desktop"
import { candidates, type PlanOffer, type PlanResult, type PlanSelection, type WorkPlan } from "../../shared/workPlan"
import type { WorkspaceSend } from "../tasks/workCopy"

const inspector="harness.asset-inspector.inspect"
const sha=(body:string|Buffer)=>createHash("sha256").update(body).digest("hex")
const positive=(id:unknown):id is number=>typeof id==="number"&&Number.isSafeInteger(id)&&id>0
const list=(ids:unknown,max:number)=>Array.isArray(ids)&&ids.length<=max&&new Set(ids).size===ids.length&&ids.every(positive)
const hash=(v:string)=>/^[a-f0-9]{64}$/.test(v)
const same=(a:unknown,b:unknown)=>JSON.stringify(a)===JSON.stringify(b)
const label=(s:string)=>s.replace(/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/gu," ")
const lifetime=30*60_000

// A key exists for the one terminal write, independent of the selection,
// tool revision, dialog, window or approval. The Rust transaction owns it.
const prefix="wp1_"
export function reservedPlanKey(cmd:unknown){
  if(!cmd||typeof cmd!=="object")return false
  const c=cmd as Record<string,any>
  return [c.key,c.draft?.key,c.task?.key].some(k=>k!==undefined&&(typeof k!=="string"||k.startsWith(prefix)||k.startsWith("wp3-")||
    (k.startsWith("wp2-")&&c.op!=="chief_cancel")))
}

function valid(v:unknown):v is PlanSelection {
  if(!v||typeof v!=="object"||Array.isArray(v))return false
  const p=v as PlanSelection
  return Object.keys(p).sort().join(",")==="atoms,board,inputs,revision,token"&&
    typeof p.token==="string"&&positive(p.board)&&positive(p.revision)&&
    list(p.inputs,8)&&p.inputs.length>0&&list(p.atoms,6)
}
type Grant={offer:PlanOffer; key:string; digest:string; until:number}
type Confirm=(message:string,detail:string)=>Promise<boolean>
type Failure=Exclude<PlanResult["status"],"created"|"existing">
function fail(reason:Failure):never{throw reason}
function check(condition:unknown):asserts condition{if(!condition)fail("changed")}

// Legacy plugin jobs omit the operation key from their public projection.
// Store only a lookup hint with a digest, never an approval or replay command.
// Missing hints cannot authorize anything. SQLite still rejects key conflicts.
function jobProof(state:Snapshot,id:number){
  const job=state.jobs.find(j=>j.id===id)
  const asset=state.assets.find(a=>a.id===job?.output)
  check(job&&job.kind==="inspect"&&job.plugin?.tool===inspector&&asset?.origin==="output")
  const digest=sha(JSON.stringify([job.id,job.board,job.inputs,job.plugin,job.title,job.output,asset.hash]))
  return {job,digest}
}

export function createPlanGate(studio:WorkspaceSend, confirm:Confirm, focused:()=>boolean, profile:string) {
  let current:Grant|undefined
  let running=false
  const folder=join(profile,"work-receipts")
  const receipt=(g:Grant)=>join(folder,g.key+".json")
  const live=(g:Grant)=>current===g&&Date.now()<g.until&&focused()

  function offer(id:string,asset:number,digest:string,plan?:WorkPlan){
    current=undefined
    if(!plan||!/^[a-f0-9]{32}$/.test(id)||!positive(asset)||!hash(digest))return
    const value={asset,token:randomUUID(),plan}
    current={offer:value,key:prefix+sha("work-plan-v1/"+id),digest,until:Date.now()+lifetime}
    return value
  }

  async function verifyBytes(id:number,digest:string){
    const body=await studio<{data:string}>({op:"read",id})
    check(sha(Buffer.from(body.data,"base64"))===digest)
  }

  async function existing(g:Grant,state:Snapshot,board:number):Promise<PlanResult|undefined>{
    const {plan}=g.offer
    if(plan.action==="report"){
      const task=state.mode_tasks.find(t=>t.key===g.key)
      if(!task)return
      if(task.board!==board)fail("elsewhere")
      check(task.task_mode==="work"&&task.action==="report"&&task.title===plan.title&&task.after===null&&
        state.assets.some(a=>a.id===task.output&&a.origin==="output"&&a.hash===task.hash))
      await verifyBytes(task.output,task.hash)
      return {status:"existing",row:"mode:"+task.id,board:task.board}
    }
    let data:string
    try{data=await readFile(receipt(g),"utf8")}
    catch(e){if((e as NodeJS.ErrnoException).code==="ENOENT")return;fail("unknown")}
    const hint=JSON.parse(data)
    check(positive(hint?.id))
    const {job,digest}=jobProof(state,hint.id)
    check(hint.digest===digest&&job.title===plan.title)
    if(job.board!==board)fail("elsewhere")
    const asset=state.assets.find(a=>a.id===job.output)
    check(asset)
    await verifyBytes(asset.id,asset.hash)
    return {status:"existing",row:"job:"+job.id,board:job.board}
  }

  async function prepare(g:Grant,p:PlanSelection,state:Snapshot){
    const {plan,asset}=g.offer
    const board=state.boards.find(b=>b.id===p.board)
    check(board&&board.revision===p.revision&&state.assets.some(a=>a.id===asset&&a.hash===g.digest&&
      a.origin==="import"&&a.mime==="text/plain"&&a.version===1))
    const {files,knowledge}=candidates(state,board.id,plan)
    const inputs=p.inputs.map(id=>{
      const file=files.find(a=>a.id===id)
      check(file&&file.id!==asset&&hash(file.hash))
      return file
    })
    check((plan.knowledge!==null)===(p.atoms.length>0))
    const atoms=p.atoms.map(id=>{
      const a=knowledge.find(k=>k.id===id)
      check(a&&(a.requires===null||p.atoms.includes(a.requires)))
      return a
    })
    const lines=[
      "画布  "+label(board.name)+"  #"+board.id+"  v"+board.revision,
      "任务  "+plan.title,
      ...inputs.map(f=>"资料 #"+f.id+"  "+label(f.name)+"  v"+f.version+"  "+f.hash.slice(0,12)),
      ...atoms.map(a=>"知识 K"+a.id+"  "+label(a.name)+"  v"+a.version),
    ]
    const summary=lines.join("\n")
    // Keep long native confirmations readable. Never hide an input.
    if(summary.length>950)fail("incomplete")
    const base={key:g.key,inputs:p.inputs,title:plan.title}
    if(plan.action==="report"){
      const draft:ModeDraft={...base,action:"report",task_mode:"work",board:p.board,revision:p.revision,atoms:p.atoms,after:null}
      const {mode_preview:v}=await studio<Snapshot>({op:"mode_preview",draft})
      if(!v||v.outcome!=="pending"||v.covered!==inputs.length||v.total!==inputs.length)fail("incomplete")
      check(same(v.inputs,p.inputs)&&hash(v.hash)&&hash(v.digest))
      return {command:{op:"mode_submit" as const,draft,digest:v.digest},hash:v.hash,
        message:"在本机生成一份资料报告？",
        detail:summary+"\n\n每份正文摘录前 320 个字符，附上所选知识。写入资料库和待验收任务，不联网。\nSHA-256  "+v.hash}
    }
    check(plan.action==="inspect"&&!atoms.length)
    const hits=await studio<ToolHit[]>({op:"tool_search",board:p.board,task_mode:"work",query:inspector})
    const matches=hits.filter(hit=>hit.binding.tool===inspector)
    if(matches.length!==1)fail("disabled")
    const binding:ToolBinding=matches[0].binding
    const detail=await studio<ToolDetails>({op:"tool_describe",binding})
    if(binding.board!==board.id||binding.board_revision!==board.revision||binding.task_mode!=="work"||
      ![binding.scope,binding.revision,binding.package].every(hash)||!same(detail.binding,binding)||
      !same([...detail.permissions].sort(),["artifact.create","asset.metadata.selected"]))fail("disabled")
    return {command:{op:"inspect_selection" as const,binding,...base},hash:null,
      message:"允许资料检查插件核对所选资料？",
      detail:summary+"\n\n仅使用版本、大小和摘要等元数据查重。写入资料库和待验收任务，画布有空间时加入产物。不联网。\n"+
        inspector+"  ·  包摘要 "+binding.package.slice(0,16)}
  }

  async function run(value:unknown):Promise<PlanResult>{
    if(running)return {status:"busy"}
    const g=current
    if(!g||!valid(value)||value.token!==g.offer.token||!live(g))return {status:"expired"}
    const p=structuredClone(value)
    running=true
    let issued=false
    try{
      const state=await studio<Snapshot>({op:"state"})
      const prior=await existing(g,state,p.board)
      if(!live(g))fail("expired")
      if(prior)return prior
      const ready=await prepare(g,p,state)
      if(!live(g))fail("expired")
      if(!await confirm(ready.message,ready.detail))fail("cancelled")
      if(!live(g))fail("expired")
      // Never trust a renderer-supplied command or approval. Re-resolve the
      // exact materials, board, plugin and immutable output after the dialog.
      const fresh=await studio<Snapshot>({op:"state"})
      const repeated=await prepare(g,p,fresh)
      check(same(ready,repeated))
      if(!live(g))fail("expired")
      issued=true
      const result=await studio<Snapshot>(ready.command)
      const id=result.result
      check(positive(id))
      const report=ready.command.op==="mode_submit"
      const task=report?result.mode_tasks.find(t=>t.id===id):result.jobs.find(t=>t.id===id)
      check(task&&task.board===p.board&&task.title===g.offer.plan.title&&same(task.inputs,p.inputs)&&same(task.atoms,p.atoms))
      const asset=result.assets.find(a=>a.id===task.output)
      check(asset&&asset.origin==="output"&&hash(asset.hash))
      if(ready.command.op==="mode_submit"){
        check("key" in task&&task.key===g.key&&task.task_mode==="work"&&task.action==="report"&&
          task.board_revision===p.revision&&task.covered===p.inputs.length&&task.total===p.inputs.length&&
          task.outcome==="pending"&&task.hash===ready.hash&&task.hash===asset.hash)
      }else{
        check("plugin" in task&&task.kind==="inspect"&&task.state==="pending"&&same(task.plugin,ready.command.binding))
      }
      await verifyBytes(asset.id,asset.hash)
      if(!report){
        const {digest}=jobProof(result,id)
        await mkdir(folder,{recursive:true})
        await writeFile(receipt(g),JSON.stringify({id,digest}),{flag:"wx",mode:0o600})
      }
      return {status:"created",row:(report?"mode:":"job:")+id,board:p.board}
    }catch(e){
      if(issued)return {status:"unknown"}
      const status:Failure=e==="expired"||e==="elsewhere"||e==="cancelled"||e==="incomplete"||e==="disabled"||e==="unknown"?e:"changed"
      return {status}
    }finally{running=false}
  }
  return {offer,run,reset:()=>{current=undefined}}
}
