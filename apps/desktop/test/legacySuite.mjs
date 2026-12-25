// Run the final pre-cutover binaries and scripts in a separate tree. Never
// expose an "old writes allowed" switch in either shipping process.
import assert from "node:assert/strict"
import { spawnSync } from "node:child_process"
import { cp, mkdir, mkdtemp, readFile, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { basename, dirname, join, resolve } from "node:path"
import { fileURLToPath } from "node:url"
import { initializeDesktopProfile } from "./runtimeFixture.mjs"

const revision="7dae8f671c84567bccadd89416c3d5ca83a08fe9"
const source=resolve(dirname(fileURLToPath(import.meta.url)),"../../..")
const parent=resolve(tmpdir())
const scratch=await mkdtemp(join(parent,"centaurus-legacy-"))
const profile=join(scratch,"profile")
const desktop=join(scratch,"apps","desktop")
const binary=process.platform==="win32"?"agent-daemon.exe":"agent-daemon"
const previous=join(scratch,"target","release",binary)
const current=resolve("../../target/release",binary)
const cli=["planGate","roundGate","toolLoop"]
const ui=["workspace","modes","plugins","centaurus","workCopy","planFlow"]
const subset=process.argv[2]??"all"
const run=(cmd,args,cwd=desktop)=>{
  const result=spawnSync(cmd,args,{cwd,stdio:"inherit",windowsHide:true,env:{...process.env,CENTAURUS_SNAPSHOTS:""}})
  if(result.error)throw result.error
  assert.equal(result.status,0,cmd+" "+args[0]+" failed")
}

// A fresh process for every operation also verifies durable, cross-version
// reads. No pre-existing Studio or profile is ever passed to either binary.
function workspace(exe,input){
  const result=spawnSync(exe,["workspace",join(profile,"studio.sqlite3")],
    {input:JSON.stringify(input)+"\n",encoding:"utf8",windowsHide:true,timeout:30000})
  assert.equal(result.status,0,result.error?.message??result.stderr)
  return JSON.parse(result.stdout)
}
function bridge(){
  const {boards,assets}=workspace(previous,{op:"state"}).ok
  const {id:board,revision,scene}=boards[0]
  const text=assets.find(a=>a.excerpt&&scene.nodes.some(node=>node.id===a.id))
  assert(text)
  const task={key:"prior-job-0001",board,revision,kind:"todo",title:"核对待办",inputs:[]}
  const draft={key:"prior-mode-0001",board,revision,task_mode:"work",action:"report",
    title:"核对旧记录",inputs:[text.id],atoms:[]}
  const preview=workspace(previous,{op:"mode_preview",draft}).ok.mode_preview
  const submit={op:"mode_submit",draft,digest:preview.digest}
  const prior=workspace(previous,submit).ok
  const mode=prior.mode_tasks[0]
  assert.equal(mode.outcome,"pending")
  task.revision=prior.boards[0].revision
  const stored=workspace(previous,{op:"run",...task}).ok
  const job=stored.jobs[0]
  const action=(cmd)=>workspace(current,cmd)
  const read=action({op:"state"}).ok
  for(const key of ["jobs","mode_tasks","runs"])assert.deepEqual(read[key],stored[key])
  // The current reader exposes the project scope. A legacy board asset
  // must stay unassigned, with every other field identical to the old read.
  const unassigned=stored.assets.map(asset=>({...asset,space:null}))
  assert.deepEqual(read.assets,unassigned)
  assert.match(action(submit).error,/新建任务/)
  assert.match(action({op:"run",...task,key:"new-job-0001",revision:read.boards[0].revision}).error,/新建任务/)
  assert.equal(action({op:"decide",id:job.id,accept:true}).ok.jobs[0].state,"accepted")
  const accept={op:"mode_decide",id:mode.id,revision:mode.revision,decision:"accept"}
  assert.equal(action(accept).ok.mode_tasks[0].outcome,"accepted")
  assert(action({...accept,decision:"reject"}).error)
  const after=action({op:"state"}).ok
  assert.equal(after.jobs.length,1)
  assert.equal(after.mode_tasks.length,1)
  assert.equal(after.jobs[0].state,"accepted")
  assert.equal(after.mode_tasks[0].outcome,"accepted")
  assert.deepEqual(after.assets,unassigned)
  console.log("Historical Studio bridge passed: original mode, job and assets, two settlements, zero new jobs")
}

try{
  assert(["all","cli","ui"].includes(subset),"Expected all, cli or ui")
  // Windows now requires a bound task ledger even for standalone Studio reads.
  // Initialize only that ledger. The archived binary must create Studio itself.
  if(process.platform==="win32"){
    const isolated=process.env.CENTAURUS_TEST_DAEMON||join(source,"target","debug",binary)
    await initializeDesktopProfile(scratch,profile,isolated)
    await assert.rejects(readFile(join(profile,"studio.sqlite3")),{code:"ENOENT"})
  }else await mkdir(profile)
  const tar=join(scratch,"source.tar")
  run("git",["archive","--format=tar","--output="+tar,revision,
    "Cargo.toml","Cargo.lock","crates","docs/v2/phase-1/schema.sql","apps/desktop"],source)
  run("tar",["-xf",tar,"-C",scratch],scratch)
  const lock=async dir=>{
    const {packages}=JSON.parse(await readFile(join(dir,"package-lock.json"),"utf8"))
    delete packages[""]
    return packages
  }
  // Additional document readers are only used by the current build. Every
  // dependency in the archived app must still match its original lock entry.
  const baseline = await lock(desktop)
  const installed = await lock(process.cwd())
  for(const [key,entry] of Object.entries(baseline))
    assert.deepEqual(installed[key],entry,"Baseline dependency differs: "+key)
  await cp(resolve("node_modules"),join(desktop,"node_modules"),{recursive:true})
  run("cargo",["build","--offline","--locked","--target-dir",join(scratch,"target"),"-p","agent-daemon","--bin","agent-daemon"],scratch)
  await mkdir(dirname(previous),{recursive:true})
  await cp(join(scratch,"target","debug",binary),previous)
  bridge()
  if(subset!=="ui")for(const file of cli)run(process.execPath,["test/"+file+".mjs"])
  if(subset!=="cli"){
    run(process.execPath,["node_modules/typescript/bin/tsc","--noEmit"])
    run(process.execPath,["build.mjs"])
    for(const file of ui)run(process.execPath,["test/"+file+".mjs"])
  }
}finally{
  if(dirname(scratch)===parent&&basename(scratch).startsWith("centaurus-legacy-"))
    await rm(scratch,{recursive:true,maxRetries:5,retryDelay:250})
}
