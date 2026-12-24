import { createHash } from "node:crypto"
import type { Asset, ChiefTask, Snapshot } from "../../shared/desktop"
import type { WorkspaceSend } from "../tasks/workCopy"
import { budgetFor, effectiveLimit, invalidRoundJobs, feedbackSeparator, findFollowup, parentSource, roundKey, roundSource,
  uniqueFiles, type RoundRequest, type RoundResult, type RoundSource } from "../../shared/rounds"

type Failure=Exclude<RoundResult["status"],"existing"|"started">
const positive=(x:unknown):x is number=>Number.isSafeInteger(x)&&Number(x)>0
const same=(a:unknown,b:unknown)=>JSON.stringify(a)===JSON.stringify(b)
const sha=(body:Buffer|string)=>createHash("sha256").update(body).digest("hex")
const digest=(v:string)=>typeof v==="string"&&/^[a-f0-9]{64}$/.test(v)
const hidden=/[\p{Cc}\p{Cf}\p{Cs}\p{Zl}\p{Zp}]/u
const label=(s:string)=>s.replace(/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/gu," ")
function ensure(condition:unknown,reason:Failure="changed"):asserts condition{
  if(!condition)throw reason
}

function valid(v:unknown):v is RoundRequest{
  if(!v||typeof v!=="object"||Array.isArray(v))return false
  const p=v as RoundRequest
  return Object.keys(p).sort().join(",")==="board,goal,id,kind,max_chars,required,retries,revision"&&
    (p.kind==="report"||p.kind==="inspect")&&positive(p.board)&&positive(p.id)&&positive(p.revision)&&
    typeof p.goal==="string"&&!!p.goal.trim()&&p.goal.length<=400&&Array.from(p.goal).length<=200&&
    !p.goal.includes("【本机工具反馈】")&&!hidden.test(p.goal.replaceAll("\n",""))&&
    positive(p.max_chars)&&p.max_chars<=300&&[0,1,2].includes(p.retries)&&
    Array.isArray(p.required)&&p.required.length<=3&&new Set(p.required).size===p.required.length&&
    Array.from(p.required).every(s=>typeof s==="string"&&!!s&&s.trim()===s&&!hidden.test(s)&&
      Array.from(s).length<=Math.min(36,p.max_chars))
}

export function sourceEvidence(studio:WorkspaceSend){
  async function read(asset:Asset){
    ensure(digest(asset.hash))
    const {data}=await studio<{data:string}>({op:"read",id:asset.id})
    const bytes=Buffer.from(data,"base64")
    ensure(bytes.length===asset.size&&sha(bytes)===asset.hash)
    return new TextDecoder("utf-8",{fatal:true}).decode(bytes)
  }

  async function evidence(s:Snapshot,src:RoundSource){
    const report=src.kind==="report"
    const row=report?s.mode_tasks.find(t=>t.id===src.id):s.jobs.find(j=>j.id===src.id)
    const output=s.assets.find(a=>a.id===src.output)
    const board=s.boards.find(b=>b.id===src.board)
    ensure(src.accepted&&row&&board&&output)
    const files=row.inputs.map(id=>{
      const f=s.assets.find(a=>a.id===id)
      ensure(f&&digest(f.hash)&&Number.isSafeInteger(f.size)&&f.size>=0&&board.scene.nodes.some(n=>n.id===id))
      return f
    })
    const rules=row.atoms.map(id=>{
      const a=s.atoms.find(a=>a.id===id)
      ensure(a&&a.board===src.board&&a.state==="active"&&a.fresh===1&&(!a.requires||row.atoms.includes(a.requires)))
      return a
    })
    const selected=report?uniqueFiles(files):[]
    const total=files.reduce((sum,f)=>sum+f.size,0)
    const redundant=src.total-src.unique
    const result=await read(output)
    const heading="# "+row.title+"\n\n"
    const coverage="正文覆盖 "+src.total+"/"+src.total+" · 0 份未覆盖"
    const counts=src.total+" 个版本 · "+total+" 字节 · "+redundant+" 个重复副本"
    ensure(result.startsWith(heading+(report?coverage:counts)))
    const feedback=report
      ?"报告覆盖 "+src.total+"/"+src.total+" 份，按内容保留 "+src.unique+" 份，引用 "+src.atoms+" 条知识。"+
        (redundant?"相同内容不重复计入。":"")+"根据已选材料写稿，统计仅用于规划。"
      :"检查统计为 "+counts+"，共 "+src.unique+" 组不同内容。只依据这些统计，不推断文件内容。"
    const proof=sha(JSON.stringify([board.id,board.name,board.revision,row,output.hash,
      files.map(f=>[f.id,f.version,f.hash,f.name,f.size]),rules.map(a=>[a.id,a.name,a.version,a.body,a.requires])]))
    return {board,selected,files,rules,feedback,proof,hash:output.hash}
  }

  return {read,evidence}
}

// No renderer-supplied prompt context, source list, tool name or cloud route.
// The model sees bounded, recomputed facts; markup in a tool output cannot
// become a system instruction or a request to run another tool.
export function createRoundGate(studio:WorkspaceSend,confirm:(message:string,detail:string)=>Promise<boolean>,
  focused:()=>boolean){
  let inFlight=false,generation=0
  const state=()=>studio<Snapshot>({op:"state"})
  const {read,evidence}=sourceEvidence(studio)
  async function prepare(s:Snapshot,src:RoundSource,p:RoundRequest){
    ensure(s.modelsReady&&!s.modelPack?.blocked,"unavailable")
    ensure(!s.runs.some(r=>r.state==="running"||r.state==="stopping"),"busy")
    const e=await evidence(s,src)
    ensure(e.board.revision===p.revision&&e.board.id===p.board)
    const task:ChiefTask={
      key:roundKey(src),board:p.board,revision:p.revision,inputs:e.selected.map(f=>f.id),
      atoms:e.rules.map(a=>a.id),goal:p.goal.trim()+feedbackSeparator+e.feedback,
      required:p.required,max_chars:p.max_chars,retries:p.retries
    }
    ensure(e.selected.reduce((n,f)=>n+f.size,0)<=6000,"oversize")
    const detail=[
      "画布「"+label(e.board.name)+"」 #"+p.board+" v"+p.revision,
      "来源  "+(p.kind==="report"?"资料报告":"资料检查")+" #"+src.id+"  "+label(src.title),
      "目标  "+p.goal.trim(),e.feedback,
      p.kind==="report"?"将以下资料全文和知识交给本机模型。重复内容仅读取首份。":"只向本机模型提供上述统计，不传原件、文件名或报告正文。",
      ...e.files.map(f=>(p.kind==="inspect"?"统计":task.inputs.includes(f.id)?"全文":"重复跳过")+" #"+f.id+" · "+label(f.name)+" v"+f.version),
      ...e.rules.map(a=>"知识 K"+a.id+" · "+label(a.name)+" v"+a.version),
      "上限 "+p.max_chars+" 字"+(p.required.length?"，必含「"+p.required.join("」「")+"」":""),
      "本机模型 · 最多返工 "+p.retries+" 次，推理 "+budgetFor(p.retries)+" 次，限时 15 分钟。",
      "不联网。通过审查后保存一份待验收文稿，可能加入画布。不会改写原件或再次运行来源工具。",
      "来源 SHA-256  "+e.hash,
    ].join("\n")
    ensure(detail.length<=1450,"oversize")
    return {task,detail,proof:e.proof,model:s.modelPack?.source}
  }

  async function start(value:unknown):Promise<RoundResult>{
    if(inFlight)return {status:"busy"}
    if(!valid(value))return {status:"invalid"}
    const p=structuredClone(value)
    p.max_chars=effectiveLimit(p.goal,p.max_chars)
    if(!p.max_chars||p.required.some(word=>Array.from(word).length>p.max_chars))return {status:"invalid"}
    const epoch=generation,until=Date.now()+120_000
    const active=()=>ensure(generation===epoch&&Date.now()<until&&focused(),"expired")
    let issued=false
    inFlight=true
    try{
      active()
      const before=await state()
      const src=roundSource(before,p.kind,p.id)
      ensure(src&&src.board===p.board&&src.accepted)
      const old=findFollowup(before,src)
      if(old){
        active()
        ensure(!old.coding&&old.task.board===p.board)
        return {status:"existing",key:old.task.key}
      }
      const draft=await prepare(before,src,p)
      active()
      ensure(await confirm("授权本机模型根据工具结果继续？",draft.detail),"cancelled")
      active()
      const fresh=await state()
      const current=roundSource(fresh,p.kind,p.id)
      ensure(current&&same(src,current)&&!findFollowup(fresh,current))
      ensure(same(draft,await prepare(fresh,current,p)))
      // Full report sources are opened only after the separate grant. Match
      // Rust's JSON context budget instead of silently clipping any source.
      const materials=[]
      for(const id of draft.task.inputs){
        active()
        const file=fresh.assets.find(a=>a.id===id)!
        materials.push({name:file.name,version:file.version,text:await read(file)})
      }
      const knowledge=draft.task.atoms.map(id=>{
        const a=fresh.atoms.find(a=>a.id===id)!
        return {name:a.name,version:a.version,text:a.body}
      })
      ensure(Buffer.byteLength(JSON.stringify({资料:materials,知识:knowledge}))<=6000,"oversize")
      const last=await state()
      const source=roundSource(last,p.kind,p.id)
      ensure(source&&same(source,src)&&!findFollowup(last,source)&&same(draft,await prepare(last,source,p)))
      active()
      issued=true
      const result=await studio<Snapshot>({op:"chief_start",task:draft.task})
      const run=findFollowup(result,src)
      ensure(run&&!run.coding&&run.task.board===p.board&&run.task.goal===draft.task.goal&&
        same(run.task.inputs,draft.task.inputs)&&same(run.task.atoms,draft.task.atoms)&&
        same(run.task.required,p.required)&&run.task.max_chars===p.max_chars&&run.task.retries===p.retries)
      return {status:"started",key:run.task.key}
    }catch(e){
      if(issued)return {status:"unknown"}
      const status:Failure=e==="busy"||e==="unavailable"||e==="cancelled"||e==="expired"||e==="oversize"?e:"changed"
      return {status}
    }finally{inFlight=false}
  }

  async function canAccept(jobId:number){
    if(!positive(jobId))return false
    try{
      const s=await state()
      const after=s.jobs.find(j=>j.id===jobId)?.after
      if(after&&invalidRoundJobs(s).has(after))return false
      const run=s.runs.find(r=>r.job===jobId)
      if(!run?.task.key.startsWith("wp2-"))return true
      const src=parentSource(s,run)
      ensure(src?.accepted&&run.state==="delivered")
      const e=await evidence(s,src)
      ensure(same(e.selected.map(f=>f.id),run.task.inputs)&&same(e.rules.map(a=>a.id),run.task.atoms)&&
        run.task.goal.endsWith(feedbackSeparator+e.feedback))
      const job=s.jobs.find(j=>j.id===jobId)
      const out=s.assets.find(a=>a.id===job?.output)
      ensure(job?.state==="pending"&&job.board===src.board&&out?.origin==="output")
      await read(out)
      const current=await state()
      const source=parentSource(current,run)
      ensure(source&&same(source,src)&&current.jobs.some(j=>j.id===jobId&&j.state==="pending"&&j.output===out.id))
      ensure((await evidence(current,source)).proof===e.proof)
      return true
    }catch{return false}
  }
  return {start,canAccept,reset:()=>{generation++}}
}
