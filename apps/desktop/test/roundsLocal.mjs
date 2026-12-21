// Optional integration test for an agent-daemon with a local inference provider.
// Invoke explicitly with node test/roundsLocal.mjs <path-to-agent-daemon>.
// This is an isolated Studio, not a personal account or a simulated Chief.
import assert from "node:assert/strict"
import { spawn } from "node:child_process"
import { mkdtemp, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import { createInterface } from "node:readline"
import { setTimeout as wait } from "node:timers/promises"
import { pathToFileURL } from "node:url"
import { build } from "esbuild"

const daemon=resolve(process.argv[2]??join("../../target/release",process.platform==="win32"?"agent-daemon.exe":"agent-daemon"))
const scratch=await mkdtemp(join(tmpdir(),"centaurus-rounds-local-"))
let child,closed
try {
  const bundle=join(scratch,"rounds.mjs")
  await build({platform:"node",format:"esm",bundle:true,outfile:bundle,stdin:{
    resolveDir:process.cwd(),
    contents:'export * from "./rounds"; export * from "./electron/roundGate"'
  }})
  const {createRoundGate,budgetFor,roundTitle}=await import(pathToFileURL(bundle).href)
  child=spawn(daemon,["workspace",join(scratch,"studio.sqlite3")],{
    cwd:scratch,windowsHide:true,stdio:["pipe","pipe","inherit"],timeout:2_000_000
  })
  closed=new Promise(resolve=>child.once("close",resolve))
  let launchError
  child.once("error",err=>{launchError=err})
  const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]()
  let starts=0,approvals=0
  async function studio(cmd){
    if(cmd.op==="chief_start")starts++
    if(launchError)throw launchError
    child.stdin.write(JSON.stringify(cmd)+"\n")
    const line=await lines.next()
    if(launchError)throw launchError
    assert(!line.done,"Rust workspace stopped")
    const {ok,error}=JSON.parse(line.value)
    assert(!error,error)
    return ok
  }
  const state=()=>studio({op:"state"})
  const initial=await state()
  assert(initial.modelsReady,"A local inference provider is required")
  const board=initial.boards[0].id
  const asset=initial.assets.find(a=>a.name==="创意方向")
  assert(asset)
  const gate=createRoundGate(studio,async(message,detail)=>{
    assert(detail.includes(asset.name))
    assert(detail.includes("SHA-256"))
    approvals++
    return true
  },()=>true)

  async function exercise(label,goal,required,max_chars,retries){
    const s=await state()
    const revision=s.boards.find(b=>b.id===board).revision
    const draft={key:"source-"+label,board,revision,task_mode:"work",action:"report",
      title:"潮汐资料报告",inputs:[asset.id],atoms:[],after:null}
    const preview=(await studio({op:"mode_preview",draft})).mode_preview
    assert.equal(preview.outcome,"pending")
    const saved=await studio({op:"mode_submit",draft,digest:preview.digest})
    const source=saved.mode_tasks.find(t=>t.id===saved.result)
    const before=await studio({op:"mode_decide",id:source.id,revision:source.revision,decision:"accept"})
    const req={kind:"report",board,revision,id:source.id,goal,required,max_chars,retries}
    return runTask(label,req,before)
  }

  async function runTask(label,req,before){
    const {goal,retries,kind}=req
    const started=await gate.start(req)
    assert.equal(started.status,"started")
    const {key}=started
    const until=Date.now()+930000
    let last
    while(true){
      assert(Date.now()<until,"Local model run exceeded the time budget")
      const {run}=await studio({op:"chief_progress",key})
      assert.equal(run.task.key,key)
      assert.equal(roundTitle(run),goal)
      if(kind==="report"){
        assert.deepEqual(run.task.inputs,[asset.id])
        assert.match(run.task.goal,/报告覆盖 1\/1/)
      }else{
        assert.deepEqual(run.task.inputs,[])
        assert.deepEqual(run.task.atoms,[])
        assert(!run.task.goal.includes(asset.name))
        assert.match(run.task.goal,/1 个版本 · \d+ 字节 · 0 个重复副本/)
      }
      const p=run.progress
      const step=[run.state,p.stage,p.round,p.calls].join(" ")
      if(step!==last){console.log(label,step);last=step}
      if(!["running","stopping"].includes(run.state))break
      await wait(350)
    }
    const after=await state()
    const run=after.runs.find(r=>r.task.key===key)
    const history=run.progress.history??[]
    console.log(label,run.state,run.progress.high,run.progress.low,run.progress.calls,
      history.map(h=>[h.round,h.disposition,h.items.filter(i=>i.validated).length,h.items.length]),run.progress.reason??"")
    assert(run.progress.calls<=budgetFor(retries))
    const repeated=await gate.start(req)
    assert.equal(repeated.status,"existing")
    assert.equal(repeated.key,key)
    return {before,after,run,history}
  }

  const ok=await exercise("delivery","参考资料，写一段不超过80字的潮汐发布会邀请文案。",["潮汐","海蓝"],80,2)
  assert.equal(ok.run.state,"delivered")
  assert.equal(ok.after.jobs.length,ok.before.jobs.length+1)
  const job=ok.after.jobs.find(j=>j.id===ok.run.job)
  assert.equal(job.state,"pending")
  assert.equal(ok.history.at(-1).items.length,4)
  assert(ok.history.at(-1).items.every(item=>item.validated))
  const body=Buffer.from((await studio({op:"read",id:job.output})).data,"base64").toString("utf8")
  assert.match(body,/潮汐/)
  assert.match(body,/海蓝/)
  assert([...body].length<=80)
  assert(await gate.canAccept(job.id))
  const accepted=await studio({op:"decide",id:job.id,accept:true})
  assert.equal(accepted.jobs.find(j=>j.id===job.id).state,"accepted")
  console.log("Validated and accepted",Array.from(body).length,"characters")

  // Any two phrases exceed the limit. With three disjoint phrases, the
  // first two reviews must share a failed check, triggering replanning.
  const fail=await exercise("repair","写一条潮汐发布会邀请语。",["潮汐发布会","海蓝邀请函","春季新品展"],8,2)
  assert(["rejected","failed"].includes(fail.run.state))
  assert.equal(fail.history.length,3)
  assert.equal(fail.run.progress.calls,budgetFor(2))
  assert(fail.history.every(h=>h.items.some(i=>!i.validated)))
  assert.equal(fail.run.job,null)
  assert.equal(fail.after.jobs.length,fail.before.jobs.length)
  assert.equal(fail.after.assets.length,fail.before.assets.length)
  assert.equal(await gate.canAccept(job.id),false)
  async function checkStatistics(label,goal,required){
    const [hit]=await studio({op:"tool_search",board,task_mode:"work",query:"harness.asset-inspector.inspect"})
    const inspection=await studio({op:"inspect_selection",binding:hit.binding,key:"round-inspect-"+label,
      title:"检查统计",inputs:[asset.id]})
    const id=inspection.result
    const before=await studio({op:"decide",id,accept:true})
    const revision=before.boards.find(b=>b.id===board).revision
    const stats=await runTask(label,{kind:"inspect",id,board,revision,
      goal,required,
      max_chars:120,retries:2},before)
    if(stats.run.state==="delivered"){
      const output=stats.after.jobs.find(j=>j.id===stats.run.job)
      const body=Buffer.from((await studio({op:"read",id:output.output})).data,"base64").toString("utf8")
      for(const term of stats.run.task.required)assert(body.includes(term))
      // Check the figures even if the user did not require literal phrases.
      const compact=body.replaceAll(" ","")
      assert(compact.includes("1个版本")&&compact.includes(asset.size+"字节"))
      assert(/无重复|0个重复副本|没有重复/.test(compact))
      assert(await gate.canAccept(output.id))
    }else{
      assert.equal(stats.run.state,"rejected")
      assert.equal(stats.run.job,null)
      assert.equal(stats.after.assets.length,before.assets.length)
    }
    return stats
  }
  const goal="根据资料检查统计写一份核查说明"
  const terms=["1 个版本",asset.size+" 字节","0 个重复副本"]
  const natural=await checkStatistics("natural",goal,[])
  assert.equal(natural.run.state,"delivered")
  // Preserve a separate strict case. A paraphrase cannot pass verbatim checks.
  await checkStatistics("strict",goal,terms)
  const exact=await checkStatistics("exact","只写一行核查说明，逐字照抄以下真实统计，不添加其他内容。"+terms.join("，")+"。",terms)
  assert.equal(exact.run.state,"delivered")
  assert.equal(starts,5)
  assert.equal(approvals,5)
  console.log("Real local feedback, review, rework budget and non-delivery passed")
}finally{
  try{
    if(child){child.stdin.end();await closed}
  }finally{
    await rm(scratch,{recursive:true,maxRetries:6,retryDelay:250})
  }
}
