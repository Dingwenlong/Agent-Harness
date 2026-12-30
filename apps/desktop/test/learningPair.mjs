// Paired feature builds, two real renderer processes and a single private
// CTSK 11 / DIR3. Requires the runtime-isolation debug daemon and installed desktop dependencies.
import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {copyFile,cp,mkdir,mkdtemp,readFile,realpath,rm,symlink,unlink,writeFile} from "node:fs/promises"
import {tmpdir} from "node:os"
import {basename,dirname,join} from "node:path"
import {DatabaseSync} from "node:sqlite"
import {build} from "esbuild"
import {_electron} from "playwright-core"
import {isolated,pairedDesktop} from "./runtimeFixture.mjs"

assert(process.platform==="win32"&&isolated)
const root=await mkdtemp(join(tmpdir(),"centaurus-b3-pair-"))
const profile=join(root,"profile"),home=join(root,"home")
const failures=[]
let app
async function compile(enabled){
  const cwd=await mkdtemp(join(root,"build-"))
  for(const name of ["electron","web","shared","package.json","tsconfig.json"])
    await cp(name,join(cwd,name),{recursive:true})
  const target=join(cwd,"target")
  await mkdir(join(target,"release"),{recursive:true})
  await copyFile(isolated,join(target,"release","agent-daemon.exe"))
  const flags=enabled?["--task-center","--bots","--learning"]:["--task-center"]
  const modules=join(cwd,"node_modules")
  await symlink(join(process.cwd(),"node_modules"),modules,"junction")
  try{
    const compiled=spawnSync(process.execPath,[join(process.cwd(),"build.mjs"),...flags],{
      cwd,windowsHide:true,encoding:"utf8",timeout:90000,
      env:{...process.env,CARGO_TARGET_DIR:target}})
    if(compiled.error)throw compiled.error
    assert.equal(compiled.status,0,compiled.stderr)
  }finally{await unlink(modules)}
  return cwd
}
// Only this third package substitutes a test main. Both feature builds run
// unmodified product main and preload, using the private daemon's exact hash.
async function pack(name,cwd){
  const base=await mkdtemp(join(root,name+"-")),previous=process.cwd()
  let pair
  try{
    process.chdir(cwd)
    pair=await pairedDesktop(base,profile,name!=="enabled")
  }finally{process.chdir(previous)}
  const dist=join(pair.app,"dist")
  if(name==="duo"){
    await writeFile(join(dist,"pair.html"),'<meta http-equiv="Content-Security-Policy" content="default-src \'none\'">')
    await build({entryPoints:["test/learningPairMain.mjs"],bundle:true,platform:"node",target:"node22",
      external:["electron"],outfile:join(dist,"main.cjs"),
      define:{__TASK_CENTER__:"true",__BOTS__:"true",__LEARNING__:"true",__LAUNCH__:"false"}})
  }
  await pair.seal()
  const manifest=JSON.parse(await readFile(join(dirname(pair.app),"personal-preview.json"),"utf8"))
  const info=JSON.parse(await readFile(join(dist,"build-info.json"),"utf8"))
  assert.equal(manifest.daemon,info.daemonSha256)
  return {...pair,manifest,enabled:name==="enabled"}
}
const open=async pair=>{
  app=await _electron.launch({executablePath:pair.exe,env:{...process.env,CENTAURUS_PAIR_ROOT:root},
    args:["--user-data-dir="+profile,"--disable-gpu","--disable-background-networking",
      "--host-resolver-rules=MAP * ~NOTFOUND","--window-position=-2600,0"],timeout:90000})
  assert.equal(await app.evaluate(({app})=>app.getPath("userData")),profile)
  app.on("window",page=>{
    page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))failures.push("unexpected outbound request")})
    page.on("pageerror",e=>failures.push(e.message))
  })
}
async function product(pair,prompts,roots=[]){
  await open(pair)
  const page=await app.firstWindow()
  page.setDefaultTimeout(45000)
  await app.evaluate(({app,dialog,BrowserWindow},{home,roots,prompts})=>{
    app.setPath("home",home)
    const win=BrowserWindow.getAllWindows()[0]
    app.pairPrompts=prompts
    dialog.showOpenDialog=async owner=>({canceled:owner!==win||!roots.length,filePaths:[roots.shift()]})
    dialog.showMessageBox=async(owner,options)=>({
      response:owner===win&&options.cancelId===0&&options.buttons[1]===prompts[0]&&prompts.shift()?1:0
    })
  },{home,roots,prompts})
  // Let the real shell finish its initial project/session read before a
  // directory mutation changes the project revision. Both builds start here.
  await page.getByRole("button",{name:"新对话",exact:true}).first().waitFor()
  if(pair.enabled)await page.getByLabel("任务目标",{exact:true}).waitFor()
  await page.evaluate(()=>window.harness.projects.list())
  return page
}
async function close(){
  assert.deepEqual(await app.evaluate(({app})=>app.pairPrompts??[]),[])
  await app.close()
  app=undefined
}
async function plugin(version){
  const path=join(root,"repo-"+version)
  const dir=join(path,".centaurus","plugins","checks")
  await mkdir(join(dir,"skills","review"),{recursive:true})
  await mkdir(join(dir,"tools","sum"),{recursive:true})
  await writeFile(join(dir,"plugin.json"),JSON.stringify({id:"checks",name:"质量检查",version,contributes:{
    skills:["skills/review"],tools:[{id:"sum",path:"tools/sum/tool.json"}]}}))
  await writeFile(join(dir,"skills","review","SKILL.md"),"---\nname: Review\nversion: 1.0.0\n---\n# Review\nVerify the sample.")
  await writeFile(join(dir,"tools","sum","tool.json"),JSON.stringify({name:"计数",version:"1.1"}))
  return path
}
const directory=(page,space,op,extra={})=>page.evaluate(input=>window.harness.projects.directory(input),{space,op,...extra})
const permissions=page=>page.items.filter(i=>i.access).map(i=>i.kind).sort()
const mode=page=>page.evaluate(()=>window.harness.learning.available())
const prompt="整理发布清单；核对标题；检查内容"

// Check durable effects only after every daemon has closed. A losing renderer
// must leave neither a reservation nor a positive authority in either file.
function verify(winner,loser,task){
  const db=path=>new DatabaseSync(join(profile,"project-tasks",path),{readOnly:true})
  const ledger=db("tasks.sqlite3"),dir=db("extension-directory.sqlite3")
  try{
    assert.equal(ledger.prepare("PRAGMA user_version").get().user_version,11)
    assert.equal(dir.prepare("PRAGMA user_version").get().user_version,3)
    const rows=ledger.prepare("SELECT * FROM directory_order ORDER BY epoch").all()
    const acks=ledger.prepare("SELECT * FROM directory_ack ORDER BY epoch").all()
    const receipts=dir.prepare("SELECT * FROM dir3_receipt ORDER BY seq").all()
    assert.equal(acks.length,rows.length)
    assert.equal(receipts.length,rows.length)
    for(const [index,row] of rows.entries()){
      const ack=acks[index],receipt=receipts[index]
      assert.equal(ack.state,"applied")
      for(const key of ["owner_id","space_id","epoch","operation","request_digest","result"])assert.equal(ack[key],row[key])
      for(const key of ["scope","seq","operation","request_digest","previous","result"])assert.equal(receipt[key],row[key])
      assert.equal(ack.observed_seq,receipt.seq)
      assert.equal(ack.observed_result,receipt.result)
    }
    assert.equal(rows.filter(r=>r.operation===winner.operation).length,1)
    assert.equal(rows.filter(r=>r.operation===loser.operation).length,0)
    const enabled=rows.filter(r=>r.action==="enable")
    assert.equal(enabled.length,4)
    assert.equal(enabled.at(-1).operation,winner.operation)
    assert.equal(JSON.parse(enabled.at(-1).cuts).length,3)
    assert.equal(rows.at(-1).action,"disable")
    assert.equal(dir.prepare("SELECT count(*) AS n FROM grants").get().n,0)
    assert.equal(ledger.prepare("SELECT count(*) AS n FROM directory_pending").get().n,0)
    for(const table of ["assignment","assignment_claim","personal_inference","tasks","task_runs"])
      assert.equal(ledger.prepare("SELECT count(*) AS n FROM "+table).get().n,["tasks","task_runs"].includes(table)?1:0,table)
    assert.equal(ledger.prepare("SELECT outcome FROM tasks WHERE task_id=?").get(task).outcome,"accepted")
    console.log("B3 paired desktop: two windows, revision %d, one applied, one stale, %d matched receipts, 0 pending, 0 grants, 1 existing checklist accepted",winner.revision,rows.length)
  }finally{ledger.close();dir.close()}
}

try{
  await mkdir(home)
  const active=await compile(true),fallback=await compile(false)
  const on=await pack("enabled",active),off=await pack("maintenance",fallback),duo=await pack("duo",active)
  for(const key of ["daemon","desktop","preload","web","html"])assert.equal(on.manifest[key],off.manifest[key])
  assert.notEqual(on.manifest.main,off.manifest.main)
  assert.deepEqual(on.manifest.text_files,off.manifest.text_files)
  console.log("B3 pairing SHA-256 prefixes",...[
    on.manifest.main,off.manifest.main,on.manifest.daemon,on.manifest.desktop,on.manifest.preload,
    on.manifest.web,on.manifest.html
  ].map(hash=>hash.slice(0,12)))
  for(const flag of ["--to-9","--to-10","--to-11","--init-dir3"]){
    const result=spawnSync(isolated,["runtime","migrate",flag,"--profile-stdin","--test-app-root",on.config],
      {input:profile+"\n",windowsHide:true,encoding:"utf8",timeout:300000})
    if(result.error)throw result.error
    assert.equal(result.status,0,flag+" "+result.stdout)
    console.log("Verified isolated migration",flag)
    assert.deepEqual(JSON.parse(result.stdout),flag==="--init-dir3"?{type:"verified",directory_schema:3}:
      {type:"verified",schema:Number(flag.slice(5))})
  }

  const page=await product(on,["授权发现","授权发现","确认授权","确认授权","确认授权","确认执行"],
    [await plugin("1.0"),await plugin("2.0")])
  const state=await mode(page)
  assert(state.enabled&&state.maintenance&&state.bots&&state.corrections==="edit")
  const space=await page.evaluate(async()=>(await window.harness.projects.list()).home)
  await directory(page,space,"list")
  await directory(page,space,"bind")
  let listed=(await directory(page,space,"bind")).page
  assert.equal(listed.items.length,6)
  // Resolve each selection against a fresh page and the exact parent version.
  // Never reuse a child ref across a change of grant or retry a failed write.
  const enabled=[]
  for(const kind of ["plugins","skills","tools"]){
    listed=(await directory(page,space,"list")).page
    assert.deepEqual(permissions(listed),enabled)
    const rows=listed.items.filter(i=>i.kind===kind&&!i.blocked&&
      (kind==="plugins"?i.version==="1.0":i.provider==="质量检查 · 1.0"))
    assert.equal(rows.length,1,kind)
    const [row]=rows
    assert(!row.access)
    listed=(await directory(page,space,"enable",{ref:row.ref,access:"read"})).page
    enabled.push(kind)
    assert.deepEqual(permissions(listed),enabled)
    assert.equal(listed.items.find(i=>i.kind===kind&&i.access)?.digest,row.digest)
    console.log("Verified v1 read grant",kind)
  }
  // Leave one existing local checklist awaiting acceptance at cutover.
  await page.getByLabel("任务目标",{exact:true}).fill(prompt)
  await page.getByRole("button",{name:"发送",exact:true}).click()
  await page.getByRole("button",{name:"满意，收下结果",exact:true}).waitFor()
  await close()
  console.log("Enabled package: parent, skill, tool granted and local checklist awaiting acceptance")

  await open(duo)
  const ready=await app.evaluate(({app})=>new Promise(resolve=>{
    const until=Date.now()+45000
    const poll=()=>{
      if(app.pairReady||app.pairError||Date.now()>until)resolve(app.pairError||app.pairReady)
      else setTimeout(poll,50)
    }
    poll()
  }))
  assert.equal(ready,true)
  const windows=app.windows()
  assert.equal(windows.length,2)
  const targets=await Promise.all(windows.map(async win=>{
    const result=(await directory(win,space,"list")).page
    assert.deepEqual(permissions(result),["plugins","skills","tools"])
    const v2=result.items.find(i=>i.kind==="plugins"&&i.version==="2.0")
    assert(v2.replace&&!v2.access&&!v2.blocked)
    return v2
  }))
  assert.notEqual(targets[0].ref,targets[1].ref)
  const race=await Promise.allSettled(windows.map((win,i)=>directory(win,space,"enable",
    {ref:targets[i].ref,access:"read"})))
  const intents=await app.evaluate(({app})=>app.pairIntents)
  assert.equal(intents.length,2)
  const [a,b]=intents
  assert(a.window!==b.window&&a.operation!==b.operation)
  assert.equal(a.space,space)
  assert.equal(a.space,b.space)
  assert.equal(a.revision,b.revision)
  assert.equal(a.key,b.key)
  assert.equal(race.filter(r=>r.status==="fulfilled").length,1)
  const winner=intents.find(r=>r.ok),loser=intents.find(r=>r.error)
  assert(winner&&loser)
  assert.equal(loser.error,"ERR_APPROVAL_STALE")
  for(const win of windows){
    const result=(await directory(win,space,"list")).page
    assert.deepEqual(permissions(result),["plugins"])
    assert.equal(result.items.find(i=>i.access).version,"2.0")
    assert.equal(result.lost.length,0)
  }
  await close()
  console.log("Two windows: independent refs, same revision, one stale replacement")

  const maintenance=await product(off,["确认停用","验收通过"])
  const features=await mode(maintenance)
  assert(!features.enabled&&!features.bots&&features.maintenance&&features.authorizations&&features.corrections==="withdraw")
  await assert.rejects(maintenance.evaluate(()=>window.harness.bots.apply(null,{action:"bot.create",label:"Sample"})))
  const history=await maintenance.evaluate(space=>window.harness.learning.read(space,{action:"history.list",domain:"project"}),space)
  assert.deepEqual(history.items,[])
  const audit=(await directory(maintenance,space,"list")).page
  assert(audit.maintenance&&!audit.items.length&&audit.lost.length===1)
  const grant=audit.lost[0]
  assert.equal(grant.digest,targets[0].digest)
  assert.doesNotMatch(JSON.stringify(audit),/Verify the sample/)
  await assert.rejects(directory(maintenance,space,"bind"))
  await assert.rejects(directory(maintenance,space,"start"))
  await assert.rejects(directory(maintenance,space,"enable",{ref:grant.ref,access:"read"}))
  const renewed=(await directory(maintenance,space,"list")).page
  assert.equal(renewed.lost.length,1)
  assert.equal(renewed.lost[0].digest,grant.digest)
  const revoked=(await directory(maintenance,space,"disable",{ref:renewed.lost[0].ref})).page
  assert(revoked.maintenance&&!revoked.items.length&&!revoked.lost.length)

  const old=await maintenance.evaluate(async()=>(await window.harness.projects.list()).tasks)
  assert.equal(old.length,1)
  assert.equal(old[0].goal,prompt)
  assert.equal(old[0].outcome,"pending")
  await maintenance.getByRole("button",{name:"打开会话 · "+prompt,exact:true}).first().click()
  await maintenance.locator(".ct-task-card").click()
  const receipt=maintenance.getByRole("button",{name:"满意，收下结果",exact:true})
  await receipt.click()
  await receipt.waitFor({state:"hidden"})
  const after=await maintenance.evaluate(async()=>(await window.harness.projects.list()).tasks)
  assert.equal(after.length,1)
  assert.equal(after[0].id,old[0].id)
  assert.equal(after[0].state,"completed")
  assert.equal(after[0].outcome,"accepted")
  await close()

  assert.deepEqual(failures,[])
  verify(winner,loser,old[0].id)
}finally{
  try{await app?.close()}finally{
    assert.equal(dirname(await realpath(root)),await realpath(tmpdir()))
    assert.match(basename(root),/^centaurus-b3-pair-[a-zA-Z0-9]{6}$/)
    await rm(root,{recursive:true,force:true,maxRetries:8,retryDelay:250})
  }
}
