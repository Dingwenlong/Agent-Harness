// Disposable CTSK 8 -> 11, with the actual renderer, preload, channel and
// Rust reader. Never grant a Lite authorization from this integration test.
import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {mkdtemp,rm} from "node:fs/promises"
import {tmpdir} from "node:os"
import {join} from "node:path"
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
  app=await _electron.launch({executablePath:desktop.exe,args:["--user-data-dir="+profile,"--disable-gpu"],timeout:30000})
  const page=await app.firstWindow()
  const failures=[]
  page.on("request",req=>{if(/^(https?|wss?):/.test(req.url()))failures.push("unexpected outbound request")})
  page.on("pageerror",e=>failures.push(e.message))
  page.setDefaultTimeout(45000)
  const button=name=>page.getByRole("button",{name,exact:true})
  await button("切换当前项目").waitFor()
  assert.equal(await app.evaluate(({app})=>app.getPath("userData")),profile)
  const mode=await page.evaluate(()=>window.harness.learning.available())
  assert(mode.enabled&&mode.maintenance)
  // Synthetic local checklist approval uses the existing Electron prompts.
  // No writes to the new learning journal are simulated.
  await app.evaluate(({dialog,BrowserWindow})=>{
    const win=BrowserWindow.getAllWindows()[0]
    win.focus()
    const prompts=["确认执行","验收通过"]
    dialog.showMessageBox=async(owner,options)=>({
      response:owner===win&&options.cancelId===0&&options.buttons[1]===prompts.shift()?1:0
    })
  })
  await page.getByLabel("任务目标",{exact:true}).fill("整理发布清单；核对标题；检查内容")
  await button("发送").click()
  await button("满意，收下结果").click()
  await button("告诉 AI 怎么改进").click()
  const panel=page.locator(".ll-panel")
  await panel.locator(".ll-head").click()
  await button("核对整组依据").click()
  await button("记录为学习依据").waitFor()
  await panel.getByText(/整组计一次/).waitFor()
  await panel.getByRole("button",{name:"个人",exact:true}).click()
  await panel.getByRole("textbox").waitFor()
  assert.equal(await button("记录为学习依据").count(),0)
  await assert.rejects(page.evaluate(()=>window.harness.learning.apply(null,
    {domain:"personal",action:"memory.correct",content:"No trusted click",expected:0})))
  assert.deepEqual(await page.evaluate(()=>window.harness.learning.read(null,{domain:"personal",action:"memory.list"})),{items:[]})
  assert.deepEqual(failures,[])
  console.log("Isolated CTSK 11 learning panel, reviewed evidence, scope change and untrusted write refusal passed")
}finally{
  try{await app?.close()}finally{await rm(temp,{recursive:true,force:true,maxRetries:5,retryDelay:250})}
}
