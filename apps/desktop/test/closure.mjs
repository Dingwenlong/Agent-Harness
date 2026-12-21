// Cross-stage acceptance in a disposable packaged desktop profile. No model
// credentials, network, or application data from the user's workspace.
import assert from "node:assert/strict"
import { _electron } from "playwright-core"
import {mkdtemp,rm} from "node:fs/promises"
import {tmpdir} from "node:os"
import {join,resolve} from "node:path"

const profile=await mkdtemp(join(tmpdir(),"centaurus-closure-"))
const app=await _electron.launch({executablePath:resolve(process.argv[2]),
  args:["--user-data-dir="+profile,"--disable-gpu"],timeout:30000})
try{
  const p=await app.firstWindow()
  const errors=[]
  p.setDefaultTimeout(12000)
  p.on("pageerror",e=>errors.push(e.message))
  p.on("request",r=>{if(/^https?:/.test(r.url()))errors.push("network request")})
  assert.equal(await app.evaluate(({app,BrowserWindow,dialog})=>{
    const owner=BrowserWindow.getAllWindows()[0]
    owner.setContentSize(1310,850)
    app.actions=[]
    dialog.showMessageBox=async(win,o)=>{
      const name=o.buttons?.[1]
      if(win!==owner||o.defaultId!==0||o.cancelId!==0||!["确认关联","确认执行","验收通过"].includes(name))throw Error("Unexpected prompt")
      app.actions.push(name)
      return {response:1}
    }
    return app.getPath("userData")
  }),profile)
  const button=name=>p.getByRole("button",{name,exact:true})
  const click=name=>button(name).click()
  const input=p.getByLabel("任务目标",{exact:true})
  const center=p.locator(".unified-center"),rows=center.locator(".project-row")
  const send=async(text)=>{
    await input.fill(text)
    await click("发送")
    await p.locator(".project-detail .project-outcome.pending").waitFor()
  }
  await input.waitFor()
  await click("选择画布")
  await click("启用画布")
  await click("添加资料")
  await p.getByRole("dialog",{name:"本次输入"}).getByRole("button",{name:/创意方向/}).click()
  await click("完成")
  const report="生成资料报告，摘录本次发布主题"
  await send(report)
  await click("验收通过")
  await p.locator(".project-detail .project-outcome.accepted").waitFor()
  // Cross both native page boundaries (32 tasks and 32 versions).
  for(let i=1;i<=32;i++){
    await click("新建任务")
    await send("核对资料 "+i+"；发送邀请；核对资料 "+i)
  }
  const {home,tasks}=await p.evaluate(()=>window.harness.projects.list())
  assert.equal(tasks.length,33)
  assert.equal(new Set(tasks.map(t=>t.space+"/"+t.id)).size,33)
  const linked=tasks.filter(t=>t.boards?.length)
  assert.equal(linked.length,1)
  assert.equal(linked[0].goal,report)
  await click("任务中心")
  await rows.nth(19).waitFor()
  const scope=p.getByLabel("任务归属")
  await scope.selectOption("b/"+linked[0].boards[0])
  assert.equal(await rows.count(),1)
  assert((await rows.first().innerText()).includes(report))
  await scope.selectOption("projects")
  assert.equal(await rows.count(),20)
  assert(!(await center.innerText()).includes(report))
  await click("下一页")
  assert.equal(await rows.count(),12)
  await rows.first().click()
  await click("返回任务中心")
  assert.equal(await scope.inputValue(),"projects")
  assert.equal(await rows.count(),12)
  await scope.selectOption("p/"+home)
  assert.equal(await rows.count(),20)
  await click("已验收")
  assert.equal(await rows.count(),1)
  await click("全部")
  await click("下一页")
  assert.equal(await rows.count(),13)
  await click("资料空间")
  const choices=p.getByRole("group",{name:"项目成果"}).getByRole("button")
  await choices.nth(15).waitFor()
  await click("下一页")
  await click("下一页")
  assert.equal(await choices.count(),1)
  await p.getByLabel("搜索成果或任务").fill(report)
  assert.equal(await choices.count(),1)
  await p.locator(".ao-current").getByLabel("成果正文").waitFor()
  assert.equal((await app.evaluate(({app})=>app.actions)).filter(a=>a==="确认执行").length,33)
  assert.deepEqual(errors,[])
  console.log("Packaged desktop passed: one board report and 32 local tasks, unique rows, scoped filtering, detail return, grouped artifact pagination and search")
}finally{
  await app.close()
  await rm(profile,{force:true,recursive:true,maxRetries:5})
}
