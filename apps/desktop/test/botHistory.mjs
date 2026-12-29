// Called only after the Rust desktop test has released its private CTSK 10
// ledger. Exercise both published JS bundles, never either Release executable.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {copyFile,lstat,mkdtemp,readFile,realpath,rm,stat,unlink,writeFile} from "node:fs/promises"
import {tmpdir} from "node:os"
import {basename,dirname,join,resolve} from "node:path"
import {DatabaseSync} from "node:sqlite"
import {_electron} from "playwright-core"
import {isolated,pairedDesktop} from "./runtimeFixture.mjs"

const parent=await realpath(tmpdir())
const profile=await realpath(process.argv[4])
const packages=resolve(process.argv[5])
assert.equal(dirname(profile),parent)
assert.match(basename(profile),/^r11-[a-f0-9]{32}$/)
assert.equal(dirname(await realpath(isolated)),parent)
const file=join(profile,"project-tasks","tasks.sqlite3")
assert.equal(await realpath(file),file)
assert((await lstat(file)).isFile())

async function snapshot(){
  const {dev,ino}=await stat(file,{bigint:true})
  const db=new DatabaseSync(file,{readOnly:true})
  try{
    assert.equal(db.prepare("PRAGMA user_version").get().user_version,10)
    assert.equal(db.prepare("PRAGMA integrity_check").get().integrity_check,"ok")
    assert.deepEqual(db.prepare("PRAGMA foreign_key_check").all(),[])
    const tables=["bot_operation","bot_profile","bot_binding","bot_trial","bot_control","assignment","assignment_claim",
      "assignment_attempt","tasks","task_runs","task_units","feedback_events","personal_inference","api_rounds"]
    const rows=Object.fromEntries(tables.map(name=>[name,db.prepare("SELECT * FROM "+name).all()]))
    assert.equal(rows.bot_profile.length,1)
    assert.equal(rows.bot_profile[0].status,"paused")
    assert.equal(rows.assignment.length,1)
    assert.equal(rows.tasks.length,1)
    assert.equal(rows.personal_inference.length+rows.api_rounds.length,0)
    return {dev,ino,rows}
  }finally{db.close()}
}

const sha=async path=>createHash("sha256").update(await readFile(path)).digest("hex")
async function bundle(pair,mode){
  const src=join(packages,mode,"resources")
  const manifest=JSON.parse(await readFile(join(src,"personal-preview.json"),"utf8"))
  assert.equal(manifest.channel,"personal-local-preview")
  assert.equal(await sha(join(packages,mode,"Centaurus.exe")),manifest.desktop)
  assert.equal(await sha(join(src,"agent-daemon.exe")),manifest.daemon)
  assert.notEqual(await sha(isolated),manifest.daemon)
  const parts={"main.cjs":manifest.main,"preload.cjs":manifest.preload,"app.js":manifest.web,"index.html":manifest.html}
  for(const name of ["app.css","documentWorker.mjs","indexWorker.cjs","verify.cjs","ecma.json","emscripten-module.wasm"])
    parts[name]=await sha(join(src,"app","dist",name))
  for(const name of ["textPreload.cjs","reviewPreload.cjs","text.html","text.js","text.css","review.html","review.css"])
    parts[name]=manifest.text_files[name]
  for(const [name,hash] of Object.entries(parts)){
    const dest=join(pair.app,"dist",name)
    await copyFile(join(src,"app","dist",name),dest)
    assert.equal(await sha(dest),hash)
  }
  await pair.seal()
}

async function check(pair,mode,index){
  const enabled=mode==="members"
  const app=await _electron.launch({executablePath:pair.exe,args:["--user-data-dir="+profile,"--disable-gpu",
    "--disable-background-networking","--host-resolver-rules=MAP * ~NOTFOUND","--window-position=-2600,0"],timeout:30000})
  try{
    const page=await app.firstWindow()
    const errors=[]
    page.on("pageerror",e=>errors.push(e.message))
    page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("external request")})
    page.setDefaultTimeout(15000)
    assert.equal(await app.evaluate(({app})=>app.getPath("userData")),profile)
    await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].setSize(1440,920))
    async function capture(name){
      const output=process.env.CENTAURUS_B2_DESKTOP_CAPTURE
      if(!output)return
      await page.mouse.move(0,0)
      await writeFile(join(output,name+".png"),await page.screenshot({animations:"disabled"}),{flag:"wx"})
    }
    await page.getByLabel("任务目标",{exact:true}).waitFor()
    const menu=page.locator(".menu")
    const center=menu.getByRole("button",{name:"驾驶舱",exact:true})
    await center.waitFor()
    assert.equal(await center.count(),1)
    assert.doesNotMatch(await menu.innerText(),/任务记录|Agent 控制台/)
    assert.equal(await page.evaluate(()=>window.harness.projects.center.available()),true)
    assert.deepEqual(await page.evaluate(()=>window.harness.bots.available()),{enabled,maintenance:true})
    await page.locator(".bot-members-entry").click()
    const dialog=page.locator(".bm-dialog[open]")
    await dialog.locator(".bm-summary h3").waitFor()
    assert.equal(await dialog.locator(".bm-row").count(),1)
    assert.equal(await dialog.locator(".bm-summary h3").innerText(),"清单助理")
    assert.equal(await dialog.locator(".bm-summary span").innerText(),"已暂停")
    assert.equal(await dialog.locator(".bm-add").count(),Number(enabled))
    assert.equal(await dialog.locator(".bm-primary").count(),0)
    const tabs=dialog.getByRole("tab")
    assert.equal(await tabs.count(),6)
    await tabs.nth(1).click()
    await dialog.locator(".bm-controls summary").click()
    assert.equal(await dialog.getByRole("button",{name:"恢复成员",exact:true}).count(),Number(enabled))
    await dialog.getByRole("button",{name:"撤销本项目授权",exact:true}).waitFor()
    await tabs.last().click()
    const record=dialog.locator("button.bm-record")
    assert.equal(await record.count(),1)
    assert.match(await record.innerText(),/v1/)
    if(index===0)await capture("work")
    await record.click()
    await page.locator(".project-detail .project-outcome.pending").waitFor()
    assert.match(await page.locator(".project-detail").innerText(),/核对库存/)
    await center.click()
    const row=page.locator('.task-center[aria-busy="false"] .tc-line[data-group="acceptance"]')
    await row.waitFor()
    assert.equal(await row.count(),1)
    assert.match(await row.innerText(),/核对库存/)
    assert.equal((await row.innerText()).includes("清单助理"),enabled)
    assert.deepEqual(await page.locator(".tc-tabs button").evaluateAll(buttons=>buttons.map(b=>b.dataset.group)),
      ["all","attention","acceptance","active","ended"])
    if(index<2)await capture(mode)
    await row.click()
    await page.locator(".project-detail .project-outcome.pending").waitFor()
    if(index===2){
      // Reproduce the Studio page where the compatible build had two entries.
      await menu.getByRole("button",{name:"新对话",exact:true}).click()
      const button=name=>page.getByRole("button",{name,exact:true})
      await button("选择画布").click()
      await button("启用画布").click()
      const project=button("项目 · 个人项目")
      if(await project.getAttribute("aria-expanded")!=="true")await project.click()
      const boards=page.locator(".project-boards-head button[aria-expanded]")
      if(await boards.getAttribute("aria-expanded")!=="true")await boards.click()
      await page.locator("nav .ct-board").getByRole("button",{name:"潮汐发布会 · 示例",exact:true}).click()
      await page.getByText("已保存",{exact:true}).waitFor()
      await center.waitFor()
      assert.doesNotMatch(await menu.innerText(),/任务记录|Agent 控制台/)
      await capture("canvas")
      await center.click()
      await row.waitFor()
    }
    assert.deepEqual(errors,[])
  }finally{await app.close()}
}

const original=await snapshot()
const base=await mkdtemp(join(parent,"centaurus-bot-history-"))
try{
  // Initialization of a separate empty probe checks that this is an isolated
  // daemon before launching Electron. Its config remains in the scratch package.
  const pair=await pairedDesktop(base,join(base,"probe"))
  for(const [index,mode] of ["members","maintenance","members"].entries()){
    await bundle(pair,mode)
    await check(pair,mode,index)
    assert.deepEqual(await snapshot(),original)
    await unlink(join(dirname(pair.app),"personal-preview.json"))
    console.log(mode+" · paused member, original assignment and unchanged ledger passed")
  }
}finally{
  assert.equal(dirname(base),parent)
  await rm(base,{recursive:true,force:true,maxRetries:6})
}
