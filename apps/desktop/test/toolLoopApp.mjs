// Packaged Windows smoke test. Native dialogs are scripted. Shared CI desktops
// may also simulate losing and regaining focus in this isolated test process.
// The inspector, planner, Studio and report all use their real IPC.
import assert from "node:assert/strict"
import { createHash } from "node:crypto"
import { mkdtemp, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import { setTimeout as wait } from "node:timers/promises"
import { _electron } from "playwright-core"

const executablePath=resolve(process.argv[2])
const simulate=process.argv.includes("--simulate-focus")
const scratch=await mkdtemp(join(tmpdir(),"centaurus-tool-loop-app-"))
const profile=join(scratch,"profile")
const title="发布会素材检查"
const goal="去重并统计正文，预览报告，覆盖完整就保存"
const dialogs=["Centaurus · 本机工具规划","Centaurus · 本机工具规划","Centaurus · 保存工具报告"]
if(simulate)dialogs.unshift(dialogs[0])
const button=(scope,name)=>scope.getByRole("button",{name,exact:true})
const loopStatus=(page,ref)=>page.evaluate(ref=>window.harness.loopStatus(ref),ref)

async function session(expected,test){
  const app=await _electron.launch({executablePath,args:["--user-data-dir="+profile,"--disable-gpu"],timeout:30000})
  const errors=[]
  try{
    const page=await app.firstWindow()
    page.setDefaultTimeout(20000)
    page.on("pageerror",e=>errors.push(e.message))
    page.context().on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("external request")})
    page.on("websocket",()=>errors.push("WebSocket opened"))
    await page.context().route(/^https?:/,route=>route.abort())
    assert.equal(resolve(await app.evaluate(({app})=>app.getPath("userData"))),profile)
    await app.evaluate(({app,dialog,BrowserWindow,screen},expected)=>{
      const win=BrowserWindow.getAllWindows()[0]
      win.setContentSize(1260,820)
      win.setPosition(Math.min(...screen.getAllDisplays().map(d=>d.bounds.x))-1600,20)
      app.prompts=[]
      dialog.showMessageBox=async(owner,d)=>{
        const allowed=owner===win&&d.defaultId===0&&d.cancelId===0&&
          d.buttons?.[0]==="取消"&&d.title===expected[app.prompts.length]
        app.prompts.push({title:d.title,allowed,detail:d.detail})
        return {response:allowed?1:0}
      }
    },expected)
    const state=()=>page.evaluate(()=>window.harness.command({op:"state"}))
    const focus=async value=>app.evaluate(({BrowserWindow},value)=>{
      const win=BrowserWindow.getAllWindows()[0]
      win.isFocused=()=>value
    },value)
    const foreground=async()=>{
      if(simulate)return focus(true)
      await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].focus())
      await page.waitForFunction(()=>document.hasFocus())
    }
    if(await page.evaluate(()=>!!window.harness.projects))await button(page,"画布工作台").click()
    await page.getByLabel("任务目标").waitFor()
    assert((await state()).modelsReady,"Use a package with both real local models")
    const panel=page.getByRole("region",{name:"多步工具"})
    await test({page,panel,state,foreground,focus})
    const prompts=await app.evaluate(({app})=>app.prompts)
    assert.deepEqual(prompts.map(d=>d.title),expected)
    assert(prompts.every(d=>d.allowed))
    assert.deepEqual(errors,[])
    return prompts
  }finally{await app.close()}
}

async function waitForResult(page,ref){
  const end=Date.now()+360000
  let view
  while(Date.now()<end){
    view=await loopStatus(page,ref)
    if(!["idle","confirming","planning","executing"].includes(view.status))return view
    await wait(500)
  }
  assert.fail("Planner timed out: "+JSON.stringify(view))
}

async function checkReport(page,state,ref,input,row){
  const data=await state()
  assert.equal(data.jobs.length,1)
  assert.equal(data.jobs[0].id,ref.id)
  assert.equal(data.jobs[0].state,"accepted")
  assert.equal(data.mode_tasks.length,1)
  const [report]=data.mode_tasks
  assert.match(report.key,/^wp3-/)
  assert.equal("mode:"+report.id,row)
  assert.equal(report.board,ref.board)
  assert.equal(report.task_mode,"work")
  assert.equal(report.action,"report")
  assert.equal(report.outcome,"pending")
  assert.deepEqual(report.inputs,[input])
  assert.deepEqual([report.covered,report.total],[1,1])
  const bytes=Buffer.from(await page.evaluate(id=>window.harness.read(id),report.output),"base64")
  assert.equal(createHash("sha256").update(bytes).digest("hex"),report.hash)
  assert.match(bytes.toString("utf8"),/正文覆盖 1\/1/)
  await page.locator(".ct-decisions").getByText("待验收",{exact:true}).first().waitFor()
  return {key:report.key,output:report.output,hash:report.hash,assets:data.assets.length}
}

try{
  let ref,input,row,receipt
  const approvals=await session(dialogs,async({page,panel,state,foreground,focus})=>{
    const {boards,assets}=await state()
    for(const op of ["work_step_start","work_step_poll"]){
      await assert.rejects(page.evaluate(op=>window.harness.command({
        op,key:"a".repeat(32),allowed:["stop"],goal:"拒绝直连",facts:["1"]
      }),op))
    }
    input=assets.find(a=>a.name==="创意方向").id
    ref=await page.evaluate(async({board,input,title})=>{
      const api=window.harness
      const tool="harness.asset-inspector.inspect"
      const hit=(await api.toolSearch(board,"work",tool)).find(h=>h.binding.tool===tool)
      const {result:id}=await api.command({op:"inspect_selection",binding:hit.binding,
        key:"loop-app-source",title,inputs:[input]})
      await api.command({op:"decide",id,accept:true})
      return {kind:"inspect",board,id}
    },{board:boards[0].id,input,title})
    assert.equal((await state()).mode_tasks.length,0)
    await page.reload()
    if(await page.evaluate(()=>!!window.harness.projects))await button(page,"画布工作台").click()
    await button(page,"打开任务 · "+title).click()
    await button(panel,"让模型规划下一步").click()
    assert.equal(await panel.getByLabel("规划目标").inputValue(),goal)
    const read=panel.getByLabel("允许读取正文",{exact:true})
    const preview=panel.getByLabel("允许预览报告",{exact:true})
    const save=panel.getByLabel("允许申请保存报告",{exact:true})
    assert(!await read.isChecked()&&!await save.isChecked()&&await save.isDisabled())
    assert(!await preview.isChecked()&&await preview.isDisabled())
    if(simulate){
      await foreground()
      await read.check()
      await button(panel,"核对并开始规划").click()
      await panel.getByText(/已决策 1/).waitFor()
      await focus(false)
      const denied=await waitForResult(page,ref)
      assert.equal(denied.status,"interrupted",JSON.stringify(denied))
      assert.equal(denied.steps.length,0)
      assert.equal((await state()).mode_tasks.length,0)
      await panel.getByText(/上次规划已中断/).waitFor()
      await foreground()
      await button(panel,"让模型规划下一步").click()
      assert(!await read.isChecked())
      console.log("Simulated loss of focus blocked tool execution and cleared the grant")
    }
    // With only text statistics enabled, the same source must never
    // produce a preview or write. A new run needs a fresh grant.
    await panel.getByLabel("规划目标").fill("只统计字数，其他什么都不要做。")
    await read.check()
    await foreground()
    await button(panel,"核对并开始规划").click()
    const counted=await waitForResult(page,ref)
    assert.equal(counted.status,"stopped",JSON.stringify(counted))
    assert.deepEqual(counted.steps.map(s=>s.action),["measure","stop"])
    assert.match(counted.steps[0].summary,/1 份有正文/)
    assert.equal((await state()).mode_tasks.length,0)
    await panel.getByText(/本次规划已结束/).waitFor()
    await button(panel,"让模型规划下一步").click()
    assert(!await read.isChecked()&&!await preview.isChecked()&&!await save.isChecked())
    await panel.getByLabel("规划目标").fill(goal)
    await read.check()
    await preview.check()
    await save.check()
    await foreground()
    await button(panel,"核对并开始规划").click()
    await panel.getByText(/正在规划下一步/).waitFor()
    const result=await waitForResult(page,ref)
    const trace=JSON.stringify(result)
    const actions=result.steps.map(s=>s.action)
    assert.equal(result.status,"saved",trace)
    assert(result.calls>=actions.length&&result.calls<=5,trace)
    assert(actions.length<=4&&new Set(actions).size===actions.length,trace)
    assert.deepEqual(actions,["dedupe","measure","preview","save"],trace)
    row=result.row
    await button(panel,"查看生成的报告").click()
    receipt=await checkReport(page,state,ref,input,row)
    console.log("Packaged tool planning passed",result.calls,actions.join(" -> "))
  })
  assert(approvals.at(-1).detail.includes(receipt.hash))
  await session([],async({page,panel,state})=>{
    await button(page,"打开任务 · "+title).click()
    await button(panel,"查看生成的报告").click()
    const recovered=await loopStatus(page,ref)
    assert.equal(recovered.status,"saved",JSON.stringify(recovered))
    assert.equal(recovered.row,row)
    assert.deepEqual(await checkReport(page,state,ref,input,row),receipt)
    console.log("Restart recovered the same pending report without another approval or write")
  })
}finally{await rm(scratch,{recursive:true,maxRetries:6,retryDelay:250})}
