// Packaged integration test with real Studio, plugin discovery and local Qwen.
// Optional --simulate-focus affects only this isolated test window.
import assert from "node:assert/strict"
import { mkdtemp, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import { setTimeout as wait } from "node:timers/promises"
import { _electron } from "playwright-core"

const executablePath=resolve(process.argv[2])
const simulate=process.argv.includes("--simulate-focus")
const profile=await mkdtemp(join(tmpdir(),"centaurus-discovery-app-"))
const title="清单与配图核对"
const errors=[]
let app
try{
  app=await _electron.launch({executablePath,args:["--user-data-dir="+profile,"--disable-gpu"],timeout:30000})
  const page=await app.firstWindow()
  page.setDefaultTimeout(20000)
  page.on("pageerror",e=>errors.push(e.message))
  page.on("websocket",()=>errors.push("unexpected WebSocket"))
  page.context().on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("external request")})
  await page.context().route(/^https?:/,route=>route.abort())
  assert.equal(resolve(await app.evaluate(({app})=>app.getPath("userData"))),profile)
  await app.evaluate(({app,dialog,BrowserWindow,screen},simulate)=>{
    const win=BrowserWindow.getAllWindows()[0]
    win.setContentSize(1260,820)
    win.setPosition(Math.min(...screen.getAllDisplays().map(d=>d.bounds.x))-1600,20)
    if(simulate)win.isFocused=()=>true
    app.decisions=[]
    dialog.showMessageBox=async(owner,d)=>{
      const grant=["允许按行统计 Markdown 标题和清单项","允许排除空白和非文本资料"][app.decisions.length]
      const allowed=!!grant&&owner===win&&d.title==="Centaurus · 本机工具规划"&&
        d.defaultId===0&&d.cancelId===0&&d.buttons[0]==="取消"&&d.buttons[1]==="允许本次规划"&&
        d.detail.includes(grant)&&d.detail.includes("仅核对，不保存报告")
      app.decisions.push(allowed)
      return {response:allowed?1:0}
    }
  },simulate)
  const click=name=>page.getByRole("button",{name,exact:true}).click()
  const studio=async()=>{
    if(await page.evaluate(()=>!!window.harness.projects))await click("画布工作台")
    await page.getByLabel("任务目标").waitFor()
  }
  const command=cmd=>page.evaluate(cmd=>window.harness.command(cmd),cmd)
  const state=()=>command({op:"state"})
  await studio()
  const {modelsReady,boards:[home],assets}=await state()
  assert(modelsReady,"Use the package with real local models")
  const image=assets.find(a=>a.origin==="sample"&&a.mime.startsWith("image/")&&
    !a.excerpt&&home.scene.nodes.some(n=>n.id===a.id))
  assert(image,"Expected the built-in board illustration")
  const {result:note}=await command({op:"note",name:"验收清单.md",
    text:"# 筹备\n- [ ] 核对资料\n- [x] 审阅文案\n## 交付\n- [X] 校对\n~~~\n# 示例\n- [ ] 不计入清单\n~~~"})
  await command({op:"save",board:home.id,revision:home.revision,
    scene:{...home.scene,nodes:[...home.scene.nodes,{id:note,x:735,y:20}]}})
  const inputs=[note,image.id]
  const binding=await page.evaluate(async board=>{
    const tool="harness.asset-inspector.inspect"
    return (await window.harness.toolSearch(board,"work",tool)).find(h=>h.binding.tool===tool).binding
  },home.id)
  // Even a valid live binding cannot authorize the private dispatch channel.
  await assert.rejects(command({op:"work_inspect_groups",binding,inputs}),/操作无效/)
  const {result:id}=await command({op:"inspect_selection",key:"discovery-app-source",title,binding,inputs})
  const initial=await command({op:"decide",id,accept:true})
  assert.equal(initial.jobs.find(j=>j.id===id).state,"accepted")
  await page.reload()
  await studio()
  await click("打开任务 · "+title)
  const panel=page.getByRole("region",{name:"多步工具"})
  const checkbox=name=>panel.getByLabel(name,{exact:true})
  const history=panel.getByRole("list",{name:"工具执行记录"})
  const ref={kind:"inspect",id,board:home.id}
  async function run(example,outline){
    await click("让模型规划下一步")
    const names=["允许读取正文","允许统计清单","允许预览报告","允许修复覆盖缺口","允许申请保存报告"]
    const grants=()=>Promise.all(names.map(name=>checkbox(name).isChecked()))
    assert.deepEqual(await grants(),[false,false,false,false,false])
    await click(example)
    assert.deepEqual(await grants(),[true,outline,!outline,!outline,false])
    if(!simulate){
      await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].focus())
      await page.waitForFunction(()=>document.hasFocus())
    }
    await click("核对并开始规划")
    await panel.getByText(/正在规划下一步/).waitFor()
    const end=Date.now()+610000
    let result
    do{
      result=await page.evaluate(ref=>window.harness.loopStatus(ref),ref)
      if(!["idle","confirming","planning","executing"].includes(result.status))break
      await wait(500)
    }while(Date.now()<end)
    const trace=JSON.stringify(result)
    assert.equal(result.status,"stopped",trace)
    assert.equal(result.inspector,true,trace)
    assert(result.calls>0&&result.calls<=8&&result.steps.length<=8,trace)
    await panel.getByText(/本次规划已结束/).waitFor()
    const after=await state()
    assert.equal(after.mode_tasks.length,0)
    assert.deepEqual(after.assets,initial.assets)
    assert.deepEqual(after.jobs,initial.jobs)
    return result.steps
  }
  const first=await run("统计清单",true)
  assert(first.every(s=>["dedupe","measure","outline","stop"].includes(s.action)))
  const stats=first.find(s=>s.action==="outline")
  assert(stats,JSON.stringify(first))
  assert.match(stats.summary,/清单统计 1\/2 份，标题 2 个，待办 1 项，已完成 2 项/)
  await history.getByText(stats.summary,{exact:true}).waitFor()

  const second=await run("排查覆盖缺口",false)
  const checked=second.filter(s=>!["dedupe","stop"].includes(s.action))
  assert.deepEqual(checked.map(s=>s.action),["measure","preview","repair","preview"],JSON.stringify(second))
  assert.match(checked[1].summary,/正文覆盖 1\/2 .*覆盖不全/)
  assert.match(checked[2].summary,/已排除 1 份.*仅保留 1 份/)
  assert.match(checked[3].summary,/仅保留可读资料.*正文覆盖 1\/1/)
  await history.getByText(checked[3].summary,{exact:true}).waitFor()
  await panel.getByText("选材范围已缩小",{exact:true}).waitFor()
  assert.deepEqual(await app.evaluate(({app})=>app.decisions),[true,true])
  assert.deepEqual(errors,[])
  console.log("Packaged outline and read-only coverage repair passed",first.map(s=>s.action),second.map(s=>s.action))
}finally{
  try{if(app)await app.close()}finally{await rm(profile,{recursive:true,maxRetries:6,retryDelay:250})}
}
