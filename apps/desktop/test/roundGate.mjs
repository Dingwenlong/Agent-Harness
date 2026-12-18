// Real local report, knowledge, plugin and approval transactions. No model
// package or personal account is used. Only the local Chief launch is simulated.
import assert from "node:assert/strict"
import { spawn } from "node:child_process"
import { mkdtemp, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import { createInterface } from "node:readline"
import { pathToFileURL } from "node:url"
import { build } from "esbuild"

const profile=await mkdtemp(join(tmpdir(),"centaurus-rounds-"))
const daemon=resolve("../../target/release",process.platform==="win32"?"agent-daemon.exe":"agent-daemon")
const child=spawn(daemon,["workspace",join(profile,"studio.sqlite3")],{
  stdio:["pipe","pipe","inherit"],windowsHide:true,timeout:60000
})
const closed=new Promise(resolve=>child.once("close",resolve))
const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]()
async function studio(command){
  child.stdin.write(JSON.stringify(command)+"\n")
  const line=await lines.next()
  assert(!line.done,"workspace stopped")
  const {ok,error}=JSON.parse(line.value)
  assert(!error,error)
  return ok
}
const state=()=>studio({op:"state"})
const text=async id=>Buffer.from((await studio({op:"read",id})).data,"base64").toString()
try {
  const file=join(profile,"rounds.mjs")
  await build({platform:"node",format:"esm",bundle:true,outfile:file,stdin:{
    resolveDir:process.cwd(),
    contents:'export * from "./rounds"; export * from "./electron/roundGate"'
  }})
  const {roundSource,findFollowup,parentSource,roundTitle,budgetFor,effectiveLimit,createRoundGate}=await import(pathToFileURL(file).href)
  assert.deepEqual([0,1,2].map(budgetFor),[4,7,11])
  const home=(await state()).boards[0],board=home.id
  const other=(await studio({op:"board",name:"独立画布"})).result
  const current=async()=>(await state()).boards.find(b=>b.id===board)
  const note=async(name,text)=>(await studio({op:"note",name,text})).result
  const secret="这段正文只属于原始资料。"
  const first=await note("only-first.md",secret)
  const copy=await note("only-copy.md",secret)
  const last=await note("only-last.md","另一个版本，需核对日期。")
  const big=await note("too-long.md","测".repeat(2400))
  const scene={...home.scene,nodes:[...home.scene.nodes,...[first,copy,last,big].map((id,i)=>({id,x:100*i,y:750}))]}
  await studio({op:"save",board,revision:home.revision,scene})
  const atom=(await studio({op:"propose",board,draft:{source:last,name:"日期规则",kind:"rule",
    body:"提交前核对日期。",quote:"核对日期",aliases:[],previous:null,requires:null}})).result
  await studio({op:"review_atom",board,id:atom,decision:"approve"})

  // Selecting the later duplicate first verifies order, not just set size.
  const inputs=[copy,first,last]
  const report=async(key,files=inputs,after=null)=>{
    const draft={key,board,revision:(await current()).revision,task_mode:"work",action:"report",
      inputs:files,title:"资料报告",atoms:[atom],after}
    const {mode_preview:v}=await studio({op:"mode_preview",draft})
    assert.equal(v.outcome,"pending")
    const result=await studio({op:"mode_submit",draft,digest:v.digest})
    return result.mode_tasks.find(t=>t.id===result.result)
  }
  const decide=async(task,decision="accept")=>{
    const result=await studio({op:"mode_decide",id:task.id,revision:task.revision,decision})
    return result.mode_tasks.find(t=>t.id===task.id)
  }
  const original=await report("round-report")
  assert.match(await text(original.output),/提交前核对日期/)
  const request=async(kind,id)=>({kind,id,board,revision:(await current()).revision,
    goal:"写一段进展说明",required:["进展"],max_chars:120,retries:2})

  const calls=[],prompts=[],reads=[],runs=[]
  let ready=true,focused=true,lose=false,approve=()=>true
  async function send(cmd){
    if(cmd.op==="chief_start"){
      calls.push(structuredClone(cmd.task))
      runs.push({task:structuredClone(cmd.task),coding:false,targets:[],mode_task:null,job:null,
        placed:0,state:"running",progress:{},created:Date.now()})
      if(lose)throw Error("response lost after launch")
      return send({op:"state"})
    }
    if(cmd.op==="read")reads.push(cmd.id)
    assert(["state","read","tool_search","tool_describe"].includes(cmd.op),"unexpected command "+cmd.op)
    const result=await studio(cmd)
    if(cmd.op==="state"){
      result.modelsReady=ready
      result.runs=structuredClone(runs)
    }
    return result
  }
  const make=()=>createRoundGate(send,async(message,detail)=>{
    prompts.push({message,detail})
    return approve()
  },()=>focused)
  const gate=make()
  const blocked=async(value,want)=>{
    const before=calls.length
    const result=await gate.start(value)
    assert.equal(calls.length,before,"blocked request reached the local Chief")
    assert(!["started","existing"].includes(result.status))
    if(want)assert.equal(result.status,want)
  }

  assert.equal(effectiveLimit("控制在 55 字以内，最多 30 字",300),30)
  assert.equal(effectiveLimit("最多 20 字",10),10)
  assert.equal(effectiveLimit("核对 1234 字节，不超过 80 字",200),80)
  assert.equal(await gate.canAccept("1"),false)
  assert.equal(await gate.canAccept(0),false)
  const r=await request("report",original.id)
  await blocked(r)
  const accepted=await decide(original)
  const source=roundSource(await state(),"report",accepted.id)
  assert.equal(source.accepted,true)
  assert.deepEqual([source.total,source.unique,source.atoms],[3,2,1])
  const rejected=await decide(await report("round-rejected"),"reject")
  await blocked(await request("report",rejected.id))
  const dependent=await decide(await report("round-dependent",[last],accepted.id))
  await blocked(await request("report",dependent.id))
  const oversized=await decide(await report("round-too-large",[big]))
  await blocked(await request("report",oversized.id))
  for(const patch of [{approved:true},{inputs:[first]},{atoms:[]},{kind:"shell"},{key:"wp2-fake"},
    {id:-1},{board:other},{revision:r.revision+1},{goal:" "},{required:["x","x"]},
    {required:["1","2","3","4"]},{required:["x".repeat(37)]},{goal:"x".repeat(501)},
    {retries:-1},{retries:3},{retries:1.5},{max_chars:0},{max_chars:301}]){
    await blocked({...r,...patch})
  }
  await blocked({...r,goal:"最多 0 字"},"invalid")
  await blocked({...r,goal:"限 1 字"},"invalid")
  ready=false
  await blocked(r,"unavailable")
  ready=true
  assert.equal(prompts.length,0)
  approve=()=>false
  await blocked(r,"cancelled")
  assert.equal(prompts.length,1)
  approve=()=>{focused=false;return true}
  await blocked(r)
  focused=true
  approve=()=>{gate.reset();return true}
  await blocked(r)
  approve=async()=>{await studio({op:"save",board,revision:r.revision,scene});return true}
  await blocked(r)
  r.revision=(await current()).revision
  approve=()=>true
  const launched=gate.start(r)
  await blocked(r,"busy")
  const start=await launched
  assert.equal(start.status,"started")
  assert.equal(calls.length,1)
  const [task]=calls
  assert.match(task.key,/^wp2-/)
  assert.equal(task.key,start.key)
  assert.equal(task.board,board)
  assert.equal(task.revision,r.revision)
  assert.deepEqual(task.inputs,[copy,last])
  assert.deepEqual(task.atoms,[atom])
  assert.deepEqual(task.required,r.required)
  assert.equal(task.max_chars,r.max_chars)
  assert.equal(task.retries,r.retries)
  assert(task.goal.includes(r.goal))
  assert(reads.includes(accepted.output))
  const restored=await send({op:"state"})
  const followup=findFollowup(restored,roundSource(restored,"report",accepted.id))
  assert.equal(followup.task.key,start.key)
  assert.equal(roundTitle(followup),r.goal)
  assert.deepEqual(parentSource(restored,followup),source)
  const count=prompts.length
  const replay=await make().start(r)
  assert.equal(replay.status,"existing")
  assert.equal(replay.key,start.key)
  assert.equal(prompts.length,count)
  assert.equal(calls.length,1)

  // A second local model session uses the same real Studio. Neither original
  // text nor file names from the inspection may become Chief context.
  runs.length=0
  reads.length=0
  const [hit]=await studio({op:"tool_search",board,task_mode:"work",query:"harness.asset-inspector.inspect"})
  const inspection=await studio({op:"inspect_selection",binding:hit.binding,key:"round-inspect",
    title:"重复检测",inputs})
  const job=inspection.jobs.find(j=>j.id===inspection.result)
  assert.match(await text(job.output),/3 个版本.*1 个重复副本/)
  const inspect=await request("inspect",job.id)
  await blocked(inspect)
  await studio({op:"decide",id:job.id,accept:true})
  const inspected=roundSource(await state(),"inspect",job.id)
  assert.equal(inspected.accepted,true)
  assert.deepEqual([inspected.total,inspected.unique,inspected.atoms],[3,2,0])
  const before=calls.length
  lose=true
  assert.equal((await gate.start(inspect)).status,"unknown")
  lose=false
  assert.equal(calls.length,before+1)
  const check=calls.at(-1)
  assert.match(check.key,/^wp2-/)
  assert.notEqual(check.key,start.key)
  assert.deepEqual(check.inputs,[])
  assert.deepEqual(check.atoms,[])
  assert(!JSON.stringify(check).includes(secret))
  assert.doesNotMatch(JSON.stringify(check),/only-(first|copy|last)\.md/)
  assert(check.goal.includes(inspect.goal))
  assert.match(check.goal,/3/)
  assert.match(check.goal,/1/)
  assert(reads.includes(job.output))
  const total=prompts.length
  const recovered=await make().start(inspect)
  assert.equal(recovered.status,"existing")
  assert.equal(recovered.key,check.key)
  assert.equal(calls.length,before+1)
  assert.equal(prompts.length,total)

  runs.length=0
  const late=await decide(await report("round-late"))
  approve=async()=>{await decide(late,"revoke");return true}
  await blocked(await request("report",late.id))
  const stale=await decide(await report("round-stale"))
  approve=async()=>{await studio({op:"review_atom",board,id:atom,decision:"retire"});return true}
  await blocked(await request("report",stale.id))
  console.log("Real report and inspection feedback, scope, deduplication, authorization, budgets and recovery passed")
} finally {
  child.stdin.end()
  try{assert.equal(await closed,0)}finally{await rm(profile,{recursive:true,maxRetries:5})}
}
