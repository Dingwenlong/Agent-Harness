// Disposable CTSK 8 -> 11, with the actual renderer, preload, channel and
// Rust reader. Never grant a Lite authorization from this integration test.
import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {mkdtemp,rm,mkdir,writeFile,stat,unlink} from "node:fs/promises"
import {tmpdir} from "node:os"
import {dirname,join} from "node:path"
import {build} from "esbuild"
import {_electron} from "playwright-core"
import {isolated,pairedDesktop} from "./runtimeFixture.mjs"

assert(isolated,"Requires an isolated debug daemon and a desktop built with --learning")
const temp=await mkdtemp(join(tmpdir(),"centaurus-learning-cutover-"))
const profile=join(temp,"profile")
let app
try{
  const desktop=await pairedDesktop(temp,profile)
  await desktop.seal()
  for(const schema of [9,10,11]){
    const result=spawnSync(isolated,["runtime","migrate","--to-"+schema,"--profile-stdin","--test-app-root",desktop.config],
      {input:profile+"\n",windowsHide:true,encoding:"utf8",timeout:180000})
    if(result.error)throw result.error
    assert.equal(result.status,0,"upgrade to "+schema+": "+result.stdout)
    assert.deepEqual(JSON.parse(result.stdout),{type:"verified",schema})
  }
  // A task upgrade alone must not manufacture a directory registry.
  const directoryFile=join(profile,"project-tasks","extension-directory.sqlite3")
  await assert.rejects(stat(directoryFile),{code:"ENOENT"})
  const init=spawnSync(isolated,["runtime","migrate","--init-dir3","--profile-stdin","--test-app-root",desktop.config],
    {input:profile+"\n",windowsHide:true,encoding:"utf8",timeout:180000})
  if(init.error)throw init.error
  assert.equal(init.status,0,init.stdout)
  assert.deepEqual(JSON.parse(init.stdout),{type:"verified",directory_schema:3})
  assert((await stat(directoryFile)).isFile())
  const home=join(temp,"home"),repo=join(temp,"repo")
  const folder=join(repo,".agents","skills","review")
  const body="---\nname: Review\nversion: 1.0.0\n---\n# Review\nVerify the sample."
  await mkdir(home)
  await mkdir(folder,{recursive:true})
  await writeFile(join(folder,"SKILL.md"),body)
  const launch=()=>_electron.launch({executablePath:desktop.exe,args:["--user-data-dir="+profile,"--disable-gpu",
    "--disable-background-networking","--host-resolver-rules=MAP * ~NOTFOUND","--window-position=-2600,0"],timeout:60000})
  app=await launch()
  const page=await app.firstWindow()
  const failures=[]
  page.on("request",req=>{if(/^(https?|wss?):/.test(req.url()))failures.push("unexpected outbound request")})
  page.on("pageerror",e=>failures.push(e.message))
  page.setDefaultTimeout(45000)
  const button=name=>page.getByRole("button",{name,exact:true})
  await button("切换当前项目").waitFor()
  assert.equal(await app.evaluate(({app})=>app.getPath("userData")),profile)
  // Only the native root picker and the existing extension confirmation
  // dialogs are answered. Real IPC, Win32 scanning and both ledgers apply.
  await app.evaluate(({app,dialog,BrowserWindow},{home,repo})=>{
    app.setPath("home",home)
    const win=BrowserWindow.getAllWindows()[0]
    const prompts=["授权发现","确认授权","确认停用","确认授权","确认授权"]
    dialog.showOpenDialog=async owner=>({canceled:owner!==win,filePaths:[repo]})
    dialog.showMessageBox=async(owner,options)=>({
      response:owner===win&&options.cancelId===0&&options.defaultId===0&&options.buttons[1]===prompts.shift()?1:0
    })
  },{home,repo})
  const space=await page.evaluate(async()=>(await window.harness.projects.list()).home)
  const directory=(op,extra={})=>page.evaluate(input=>window.harness.projects.directory(input),{space,op,...extra})
  assert.equal((await directory("list")).page.items.length,0)
  const initial=(await directory("bind")).page.items
  assert.equal(initial.length,1)
  assert.equal(initial[0].access,undefined)
  const enabled=(await directory("enable",{ref:initial[0].ref,access:"read"})).page
  assert.equal(enabled.items[0].access,"read")
  assert.doesNotMatch(JSON.stringify(enabled),/Verify the sample/)
  const read=await directory("read",{ref:enabled.items[0].ref})
  assert.equal(read.note,body)
  const disabled=(await directory("disable",{ref:read.page.items[0].ref})).page
  assert.equal(disabled.items[0].access,undefined)
  await directory("enable",{ref:disabled.items[0].ref,access:"read"})
  await writeFile(join(folder,"SKILL.md"),body+"\nChanged.")
  const expired=(await directory("list")).page
  assert.equal(expired.items[0].access,undefined)
  assert.equal(expired.lost.length,1)
  assert(expired.items[0].blocked)
  const userFolder=join(home,".centaurus","skills","guide")
  await mkdir(userFolder,{recursive:true})
  await writeFile(join(userFolder,"SKILL.md"),body.replaceAll("Review","Guide"))
  const guide=(await directory("list")).page.items.find(i=>i.slug==="guide")
  assert(guide&&!guide.blocked)
  assert((await directory("enable",{ref:guide.ref,access:"read"})).page.items.some(i=>i.slug==="guide"&&i.access==="read"))
  console.log("Isolated DIR3 desktop import, read grant, explicit revoke and same-version content loss passed")
  const mode=await page.evaluate(()=>window.harness.learning.available())
  assert(mode.enabled&&mode.maintenance)
  assert.equal(mode.corrections,"edit")
  // This needs neither a model account nor a selected Bot. Enter through
  // the ordinary local reader, without synthesizing a native approval.
  await page.locator(".history-open").click()
  await page.locator(".history-correct").click()
  await page.locator('.history-corrections[aria-busy="false"] [role="status"]').waitFor()
  assert.equal(await page.locator(".history-corrections .history-item").count(),0)
  await page.keyboard.press("Escape")
  await page.locator(".history-corrections").waitFor({state:"detached"})
  // Synthetic local checklist approval uses the existing Electron prompts.
  // No writes to the new learning journal are simulated.
  await app.evaluate(({dialog,BrowserWindow})=>{
    const win=BrowserWindow.getAllWindows()[0]
    win.focus()
    const prompts=["确认执行","验收通过","验证样例"]
    dialog.showMessageBox=async(owner,options)=>({
      response:owner===win&&options.cancelId===0&&options.buttons[1]===prompts.shift()?1:0
    })
  })
  await page.getByLabel("任务目标",{exact:true}).fill("整理发布清单；核对标题；检查内容")
  await button("发送").click()
  await button("满意，收下结果").click()
  await button("告诉 AI 怎么改进").waitFor()
  const local=await page.evaluate(space=>window.harness.learning.read(space,
    {domain:"project",action:"history.list",query:"整理发布清单",page:0}),space)
  assert.equal(local.items.length,1)
  const [old]=local.items
  assert.equal(old.text,"整理发布清单；核对标题；检查内容")
  assert(old.selectable&&old.revision===0&&old.residence==="local"&&old.scope==="session"&&old.role==="goal")
  assert.equal(old.target.length,32)
  await assert.rejects(page.evaluate(({space,old})=>window.harness.learning.apply(space,
    {domain:"project",action:"history.correct",target:old.target,expected:0,source:old.target,source_rev:0}),{space,old}))
  await button("告诉 AI 怎么改进").click()
  const panel=page.locator(".ll-panel")
  // Fire only the renderer's parent expiry. Keep the real teaching timer,
  // native prompts, main-process clock and receipt validation unchanged.
  await page.evaluate(()=>{
    const schedule=window.setTimeout
    window.setTimeout=(fn,delay,...args)=>{
      if(delay!==119000)return schedule(fn,delay,...args)
      window.setTimeout=schedule
      const timer=schedule(fn,delay,...args)
      window.expireLearningPanel=()=>{
        clearTimeout(timer)
        delete window.expireLearningPanel
        fn(...args)
      }
      return timer
    }
  })
  await panel.locator(".ll-head").click()
  await button("核对整组依据").click()
  await button("记录为学习依据").waitFor()
  await panel.getByText(/整组计一次/).waitFor()
  // Exercise receipt-bound teaching through the live bridge without ever
  // approving a persistent draft or replaying an operation on the source.
  const handoff=panel.locator(".lh-handoff")
  await handoff.getByText("我演示一次",{exact:true}).click()
  const demo=handoff.locator("details[open]")
  const step=name=>demo.getByRole("button",{name,exact:true})
  await step("开始演示").click()
  await step("核对验收任务").click()
  await step("暂停").click()
  assert.equal(await step("核对整组成果数").count(),0)
  await step("继续演示").click()
  await step("删步").click()
  await step("核对整组成果数").click()
  await step("停止并整理").click()
  await page.evaluate(()=>window.expireLearningPanel())
  assert(await panel.locator(".ll-head").isDisabled())
  await demo.getByRole("checkbox").check()
  await demo.getByLabel("用通用参数描述这一步").fill("成果总数")
  assert(await step("验证样例").isDisabled())
  for(const [name,text] of [["适用前提","来源已核对"],["成功证据","数量一致"],["例外","空组"],["失败时如何处理","停止核对"]]){
    await demo.getByLabel(name,{exact:true}).fill(text)
  }
  await step("验证样例").click()
  await demo.getByText(/本机样例预览.*成果总数.*2/).waitFor()
  await step("填入新草案").click()
  const proposal=await handoff.locator("textarea[maxlength='512']").inputValue()
  assert.match(proposal,/核对整组成果数.*成果总数/)
  assert.doesNotMatch(proposal,/核对验收任务|整理发布清单|[a-f0-9]{32}/)
  await handoff.getByRole("button",{name:"取消",exact:true}).click()
  assert.deepEqual((await page.evaluate(space=>window.harness.learning.read(space,
    {domain:"project",action:"memory.list"}),space)).items,[])
  console.log("Isolated teaching pause, deletion, 119s panel expiry, checked sample and draft cancellation passed")
  await panel.getByRole("button",{name:"个人",exact:true}).click()
  await panel.getByRole("textbox").waitFor()
  assert.equal(await button("记录为学习依据").count(),0)
  await assert.rejects(page.evaluate(()=>window.harness.learning.apply(null,
    {domain:"personal",action:"memory.correct",content:"No trusted click",expected:0})))
  assert.deepEqual(await page.evaluate(()=>window.harness.learning.read(null,{domain:"personal",action:"memory.list"})),{items:[]})
  assert.deepEqual(failures,[])
  console.log("Isolated CTSK 11 learning panel, reviewed evidence, scope change and untrusted write refusal passed")
  await app.close()
  app=undefined
  // Rebuild only the paired scratch main process with both features off,
  // retaining the same owner, registry, user package and original grants.
  await build({entryPoints:["electron/main.ts"],bundle:true,platform:"node",target:"node22",external:["electron"],
    outfile:join(desktop.app,"dist","main.cjs"),
    define:{__TASK_CENTER__:"true",__BOTS__:"false",__LEARNING__:"false",__LAUNCH__:"false"}})
  await unlink(join(dirname(desktop.app),"personal-preview.json"))
  await desktop.seal()
  app=await launch()
  const off=await app.firstWindow()
  off.setDefaultTimeout(45000)
  off.on("pageerror",e=>failures.push(e.message))
  await off.evaluate(()=>window.harness.projects.list())
  const maintenance=await off.evaluate(()=>window.harness.learning.available())
  assert(maintenance.authorizations&&!maintenance.enabled&&!maintenance.bots)
  assert.equal(maintenance.corrections,"withdraw")
  assert.deepEqual((await off.evaluate(space=>window.harness.learning.read(space,
    {action:"history.list",domain:"project"}),space)).items,[])
  assert.deepEqual(await off.evaluate(space=>window.harness.learning.read(space,
    {action:"learning.authorizations",domain:"project",page:0}),space),{items:[]})
  const manage=(op,extra={})=>off.evaluate(input=>window.harness.projects.directory(input),{space,op,...extra})
  const audit=(await manage("list")).page
  assert(audit.maintenance&&!audit.items.length&&audit.lost.length===2)
  assert.doesNotMatch(JSON.stringify(audit),/Verify the sample/)
  await assert.rejects(manage("bind"))
  await assert.rejects(manage("start"))
  await app.evaluate(({dialog,BrowserWindow})=>{
    const win=BrowserWindow.getAllWindows()[0]
    dialog.showMessageBox=async(owner,options)=>({
      response:owner===win&&options.cancelId===0&&options.buttons[1]==="确认停用"?1:0
    })
  })
  const latest=audit.lost.reduce((a,b)=>a.revision>b.revision?a:b)
  assert.equal((await manage("disable",{ref:latest.ref})).page.lost.length,1)
  await off.evaluate(async space=>{
    const cmd=window.harness.command
    await cmd({op:"board",name:"保留画布",space})
    await cmd({op:"board",name:"删除测试",space})
    const b=(await cmd({op:"state"})).boards.find(x=>x.name==="删除测试")
    await cmd({op:"delete_board",board:b.id,revision:b.revision})
    const after=(await cmd({op:"state"})).boards
    if(after.some(x=>x.id===b.id)||!after.some(x=>x.name==="保留画布"))throw Error("board mismatch")
  },space)
  assert.deepEqual(failures,[])
  console.log("Isolated CTSK 11 fallback without learning or bots retained revocation and board deletion")
}finally{
  try{await app?.close()}finally{await rm(temp,{recursive:true,force:true,maxRetries:5,retryDelay:250})}
}
