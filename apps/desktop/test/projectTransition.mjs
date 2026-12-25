// Both protocols are exercised against the same isolated profile. The legacy
// pending job is a data fixture, never a privileged application test mode.
import assert from "node:assert/strict"
import { initializeDesktopProfile } from "./runtimeFixture.mjs"
import { spawnSync } from "node:child_process"
import { createHash } from "node:crypto"
import { readFileSync, statSync } from "node:fs"
import { createRequire } from "node:module"
import { mkdtemp, mkdir, rm } from "node:fs/promises"
import { basename, dirname, join, resolve } from "node:path"
import { tmpdir } from "node:os"
import { DatabaseSync } from "node:sqlite"
import { _electron } from "playwright-core"

const root=resolve(tmpdir())
const scratch=await mkdtemp(join(root,"centaurus-transition-"))
const profile=join(scratch,"profile")
const legacy=join(profile,"studio.sqlite3")
const packaged=process.argv[2] && resolve(process.argv[2])
const binary=process.platform==="win32"?"agent-daemon.exe":"agent-daemon"
const daemon=packaged?join(dirname(packaged),"resources",binary):resolve("../../target/release",binary)
const key="earlier-work-001",board=1,revision=1
const task={key,board,revision,goal:"核对资料",required:[],retries:0,inputs:[],atoms:[]}
const draft={key,board,revision,title:"核对资料",task_mode:"work",action:"report",inputs:[1],atoms:[]}
const binding={tool:"harness.asset-inspector.inspect",package:"builtin",revision:"1",
  scope:"local",board,board_revision:1,task_mode:"work"}
const retired=[
  {op:"run",kind:"todo",key,board,revision,title:"整理会议",inputs:[]},
  {op:"mode_preview",draft},{op:"mode_submit",draft,digest:"1".repeat(64)},
  {op:"chief_start",task},{op:"code_start",task},{op:"project_start",task,targets:[]},
  {op:"inspect_selection",key,binding,title:"查重",inputs:[1]},
  {op:"poster_selection",key,binding,title:"海报",inputs:[1]},
  {op:"work_step_start",key,goal:"报告",facts:[],allowed:["stop"]},
  {op:"work_inspect_groups",binding,inputs:[1]},
]
function prepare(){
  const commands=[...retired,{op:"state"}]
  const r=spawnSync(daemon,["workspace",":memory:"],{windowsHide:true,encoding:"utf8",
    input:commands.map(cmd=>JSON.stringify(cmd)+"\n").join(""),timeout:30000})
  assert.equal(r.status,0,r.error?.message??r.stderr)
  const replies=r.stdout.trim().split("\n").map(line=>JSON.parse(line))
  assert.equal(replies.length,commands.length)
  const state=replies.pop().ok
  for(const response of replies)assert.match(response.error,/新建任务/)
  for(const k of ["jobs","mode_tasks","runs"])assert.equal(state[k].length,0)
  // The new writer cannot create old tasks. Seed a real Studio v1 database
  // independently, including a pending job and an immutable input version.
  const db=new DatabaseSync(legacy)
  try{
    db.exec("PRAGMA journal_mode=WAL;")
    db.exec(readFileSync(new URL("../../../core/agent-storage/migrations/studio-001.sql",import.meta.url),"utf8"))
    const source="旧版发布清单"
    db.prepare("INSERT INTO assets(id,series,version,name,mime,hash,bytes,body,origin) "+
      "VALUES(1,1,1,'plan.md','text/markdown',?,?,?,'import')").run(
        createHash("sha256").update(source).digest("hex"),Buffer.from(source),source)
    db.prepare("INSERT INTO boards(name,scene) VALUES('已有画布',?)")
      .run(JSON.stringify({nodes:[{id:1,x:0,y:0}],x:0,y:0,zoom:1}))
    db.exec("INSERT INTO jobs(operation,fingerprint,board,board_revision,kind,title,inputs,state) "+
      "VALUES('existing-job','local',1,1,'todo','核对旧工作','[1]','pending')")
  }finally{db.close()}
  return readFileSync(legacy)
}

async function session(check){
  const app=await _electron.launch({
    executablePath:packaged||createRequire(import.meta.url)("electron"),
    args:[...(packaged?[]:["."]),"--user-data-dir="+profile,"--disable-gpu"],timeout:30000,
  })
  try{
    const page=await app.firstWindow()
    page.setDefaultTimeout(10000)
    const errors=[]
    page.on("pageerror",e=>errors.push(e.message))
    page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("external request")})
    const data=await app.evaluate(({app,dialog,BrowserWindow})=>{
      const win=BrowserWindow.getAllWindows()[0]
      app.prompts=[]
      dialog.showMessageBox=async(owner,options)=>{
        assertNative(owner===win&&options.defaultId===0&&options.cancelId===0&&options.buttons[0]==="取消")
        app.prompts.push(options.message)
        const response=app.acceptNext?1:0
        app.acceptNext=false
        return {response}
      }
      function assertNative(ok){if(!ok)throw Error("Unsafe prompt")}
      return app.getPath("userData")
    })
    assert.equal(resolve(data),profile)
    await page.getByLabel("任务目标",{exact:true}).waitFor()
    const allow=()=>app.evaluate(({app})=>{app.acceptNext=true})
    const prompts=()=>app.evaluate(({app})=>app.prompts)
    const space=await page.evaluate(async()=>(await window.harness.projects.list()).home)
    const act=data=>page.evaluate(q=>window.harness.projects.transition(q),{...data,space})
    const workspace=cmd=>page.evaluate(c=>window.harness.command(c),cmd)
    await check({page,act,workspace,allow,prompts})
    assert.deepEqual(errors,[])
  }finally{await app.close()}
}

try{
  await mkdir(profile)
  await initializeDesktopProfile(scratch, profile)
  const original=prepare()
  await session(async({page,act,workspace,allow,prompts})=>{
    for(const cmd of retired)await assert.rejects(workspace(cmd),/新建任务/)
    for(const method of ["runWorkPlan","startRounds","loopStart"]){
      await assert.rejects(page.evaluate(key=>window.harness[key]({}),method),/新建任务/)
    }
    const state=await workspace({op:"state"})
    assert.equal(state.jobs.length,1)
    assert.equal(state.jobs[0].state,"pending")
    assert.deepEqual(state.mode_tasks,[])
    assert.deepEqual(state.runs,[])
    assert.deepEqual(await prompts(),[])
    const updated=await workspace({op:"decide",id:state.jobs[0].id,accept:true})
    assert.equal(updated.jobs[0].state,"accepted")
    await assert.rejects(workspace({op:"decide",id:state.jobs[0].id,accept:false}))
    await workspace({op:"note",name:"新笔记.md",text:"只在新版资料库中"})
    const before=await act({action:"status"})
    assert.equal(before.enabled,true)
    assert.equal(before.counts.tasks,0)
    for(const action of ["resolve","preview","freeze","handoff","authority"]){
      await assert.rejects(act({action,id:"0".repeat(32)}))
    }
    const lookup={source:"studio",kind:"asset"}
    const catalog=await act({...lookup,action:"catalog",offset:0})
    const asset=catalog.entries.find(x=>x.eligible && x.id==="1")
    assert(asset)
    assert(!("text" in asset))
    const use={...lookup,action:"import",id:asset.id,version:asset.version,receipt:asset.receipt}
    await assert.rejects(act({...use,text:"forged"}))
    assert.equal(await act(use),null)
    assert.equal((await act({action:"status"})).counts.imports,0)
    await allow()
    const result=await act(use)
    assert.equal(result.mapped,true)
    assert(!("text" in result))
    const after=await act({action:"status"})
    assert.equal(after.counts.imports,1)
    assert.equal(after.counts.approvals,0)
    assert.equal(after.counts.tasks,0)
    assert.equal(after.digest,before.digest)
    const stop={action:"gate",generation:after.generation,enabled:false}
    assert.equal(await act(stop),null)
    await allow()
    const stopped=await act(stop)
    assert.equal(stopped.enabled,false)
    assert.equal(stopped.digest,before.digest)
  })
  await session(async({page,workspace,act,allow})=>{
    const state=await workspace({op:"state"})
    assert.equal(state.jobs.length,1)
    assert.equal(state.jobs[0].state,"accepted")
    assert(state.assets.some(a=>a.name==="新笔记.md"))
    const result=await act({action:"status"})
    assert.equal(result.enabled,false)
    assert.equal(result.counts.imports,1)
    assert.equal(result.counts.tasks,0)
    const click=name=>page.getByRole("button",{name,exact:true}).click()
    await click("设置")
    await page.getByRole("tab",{name:"数据与核对",exact:true}).click()
    const panel=page.getByRole("tabpanel",{name:"数据与核对",exact:true})
    await panel.getByText("恢复新提交",{exact:true}).waitFor()
    await panel.getByLabel("记录来源").selectOption("studio")
    await panel.getByLabel("记录类型").selectOption("job")
    await panel.getByText(/核对旧工作.*已验收/).waitFor()
    await allow()
    await click("恢复新提交")
    await panel.getByText("暂停新提交",{exact:true}).waitFor()
    assert.equal((await act({action:"status"})).enabled,true)
    await click("新对话")
    await panel.waitFor({state:"detached"})
  })
  assert.deepEqual(readFileSync(legacy),original)
  assert(statSync(join(profile,"content","content.sqlite3")).size>0)
  console.log("Project transition: immutable v1 source, content cutover, settlement, scoped mapping, gate and restart passed")
}finally{
  if(dirname(scratch)===root&&basename(scratch).startsWith("centaurus-transition-"))
    await rm(scratch,{recursive:true,maxRetries:5,retryDelay:250})
}
