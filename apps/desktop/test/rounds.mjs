// Optional packaged-app test with real local models. Never opens a personal session.
import { _electron } from "playwright-core"
import assert from "node:assert/strict"
import { mkdtemp, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"

const executablePath=resolve(process.argv[2])
const scratch=await mkdtemp(join(tmpdir(),"centaurus-local-rounds-"))
const profile=join(scratch,"profile")
const title="发布会素材报告"
const goal="参考资料，写一段不超过80字的潮汐发布会邀请文案。"
const errors=[]
async function session(test){
  const app=await _electron.launch({executablePath,args:["--user-data-dir="+profile,"--disable-gpu"],timeout:30000})
  try{
    const page=await app.firstWindow()
    page.setDefaultTimeout(20000)
    page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("unexpected external request")})
    page.on("pageerror",e=>errors.push(e.message))
    assert.equal(resolve(await app.evaluate(({app})=>app.getPath("userData"))),profile)
    await app.evaluate(({app,dialog,BrowserWindow,screen})=>{
      const win=BrowserWindow.getAllWindows()[0]
      win.setContentSize(1260,820)
      win.setPosition(Math.min(...screen.getAllDisplays().map(d=>d.bounds.x))-1600,20)
      app.approvals=[]
      dialog.showMessageBox=async(owner,d)=>{
        if(owner!==win||d.defaultId!==0||d.cancelId!==0)throw Error("invalid confirmation")
        if(d.title==="任务验收")return {response:1}
        if(d.title!=="Centaurus · 授权本机迭代")throw Error("unexpected dialog")
        app.approvals.push(d)
        return {response:app.approvals.length===1?0:1}
      }
    })
    const click=name=>page.getByRole("button",{name,exact:true}).click()
    const foreground=async()=>{
      await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].focus())
      await page.waitForFunction(()=>document.hasFocus())
    }
    const state=()=>page.evaluate(()=>window.harness.command({op:"state"}))
    await click("画布工作台")
    await page.getByLabel("任务目标").waitFor()
    assert.equal((await state()).modelsReady,true,"Use a full package with both local models")
    await test({page,app,click,foreground,state})
    assert.deepEqual(errors,[])
  }finally{await app.close()}
}
try{
  await session(async({page,app,click,foreground,state})=>{
    const {boards,assets}=await state()
    const draft={key:"round-e2e-report",board:boards[0].id,revision:boards[0].revision,
      task_mode:"work",action:"report",title,inputs:[assets.find(a=>a.name==="创意方向").id],atoms:[],after:null}
    await page.evaluate(async draft=>{
      const {mode_preview}=await window.harness.command({op:"mode_preview",draft})
      await window.harness.command({op:"mode_submit",draft,digest:mode_preview.digest})
    },draft)
    await page.reload()
    await click("画布工作台")
    await click("打开任务 · "+title)
    await click("验收通过")
    await click("根据结果继续")
    await page.getByLabel("交付目标").fill(goal)
    await page.getByText(/按目标收紧至 80 字/).waitFor()
    await page.getByLabel("正文必含词").fill("潮汐，海蓝")
    await page.getByLabel("最多返工").selectOption("2")
    await foreground()
    await click("核对并启动")
    await page.getByText(/已取消授权，本机迭代未启动/).waitFor()
    assert.equal((await state()).runs.length,0)
    await foreground()
    await click("核对并启动")
    await page.locator(".ct-thread h1").filter({hasText:goal}).waitFor()
    const approvals=await app.evaluate(({app})=>app.approvals)
    assert.equal(approvals.length,2)
    assert.equal(approvals[0].detail,approvals[1].detail)
    for(const term of [goal,"创意方向","报告覆盖 1/1","最多返工 2 次","SHA-256"])
      assert(approvals[1].detail.includes(term))
    await page.locator(".ct-decisions").getByText("待验收",{exact:true}).first().waitFor({timeout:240000})
    const text=await page.locator(".ct-result-body pre").textContent()
    assert([...text].length<=80&&text.includes("潮汐")&&text.includes("海蓝"))
    const s=await state()
    assert.equal(s.runs.length,1)
    assert.equal(s.runs[0].state,"delivered")
    assert.equal(s.runs[0].task.max_chars,80)
    assert.equal(s.jobs[0].state,"pending")
    await click("查看来源任务 · "+title)
    await click("查看本机迭代")
    await click("验收通过")
    await page.locator(".ct-decisions").getByText("已验收",{exact:true}).first().waitFor()
    console.log("Packaged local approval, cancellation, feedback, review and human acceptance passed")
  })
  await session(async({click,page,state,app})=>{
    await click("打开任务 · "+title)
    await click("查看本机迭代")
    await page.locator(".ct-decisions").getByText("已验收",{exact:true}).first().waitFor()
    assert.equal((await state()).runs.length,1)
    assert.equal(await app.evaluate(({app})=>app.approvals.length),0)
    await click("查看来源任务 · "+title)
    await click("撤回验收")
    await page.locator(".ct-decisions").getByText("已撤回",{exact:true}).waitFor()
    await click("查看本机迭代")
    await page.locator(".ct-decisions").getByText("来源失效",{exact:true}).waitFor()
    await click("任务中心")
    await page.locator(".job").getByText("来源失效",{exact:true}).waitFor()
    await click("已验收")
    assert.equal(await page.locator(".job").count(),0)
    console.log("Packaged restart, non-redispatch and invalidation after source withdrawal passed")
  })
}finally{await rm(scratch,{recursive:true,maxRetries:6,retryDelay:250})}
