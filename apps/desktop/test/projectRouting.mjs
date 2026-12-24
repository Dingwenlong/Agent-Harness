// Uses a real private pipe, a fresh profile and the packaged QuickJS verifier.
import assert from "node:assert/strict"
import {mkdtemp,writeFile,rm,readdir} from "node:fs/promises"
import {tmpdir} from "node:os"
import {resolve,join} from "node:path"
import {createRequire} from "node:module"
import {_electron} from "playwright-core"
import {fixtureExecutable} from "./runtimeFixture.mjs"

const root=await mkdtemp(join(tmpdir(),"centaurus-routing-"))
const profile=join(root,"profile")
const files=["price.ts","next.ts"].map(name=>join(root,name))
const base="export function price(x?: number) { return x ?? 0 }\n"
const broken="export function price(x: number) { return x * 2 }\n"
const fixed="export function price(x?: number) { return (x ?? 0) * 2 }\n"
const cases=[{symbol:"price",args:[],expected:0,keep:true},{symbol:"price",args:[3],expected:6,keep:false}]
let app
try{
  const packed=await fixtureExecutable(root,profile)
  await writeFile(files[0],base)
  await writeFile(files[1],broken)
  app=await _electron.launch({executablePath:packed?resolve(packed):createRequire(import.meta.url)("electron"),
    args:[...(packed?[]:["."]),"--user-data-dir="+profile,"--disable-gpu"],timeout:30000})
  const page=await app.firstWindow()
  page.setDefaultTimeout(12000)
  const errors=[]
  page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("network")})
  page.on("pageerror",e=>errors.push(e.message))
  assert.equal(await app.evaluate(({app,dialog,BrowserWindow},paths)=>{
    BrowserWindow.getAllWindows()[0].setPosition(-2600,0)
    dialog.showOpenDialog=async()=>({filePaths:paths,canceled:false})
    app.rulePrompts=0
    dialog.showMessageBox=async (_win,opts)=>{
      if(opts.title==="项目规则")app.rulePrompts++
      return {response:opts.buttons[1]==="确认执行"?1:0}
    }
    return app.getPath("userData")
  },files),profile)
  const button=name=>page.getByRole("button",{name,exact:true})
  const goal=page.getByLabel("任务目标",{exact:true})
  await goal.waitFor()
  const space=await page.evaluate(async()=>(await window.harness.projects.list()).home)
  const read=()=>page.evaluate(space=>window.harness.projects.profile({action:"get",space}),space)
  const rules=page.locator(".project-rules")
  const edit=async()=>{
    await button("项目设置 · 个人项目").click()
    await rules.waitFor()
    assert(await button("保存规则").isDisabled())
  }
  const save=async()=>{
    // The isolated window is offscreen. Restore native foreground ownership
    // before the trusted click, including after file picker and detail flows.
    await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].focus())
    await page.waitForFunction(()=>document.hasFocus())
    await button("保存规则").click()
    await page.waitForFunction(()=>!document.querySelector(".project-rules")||document.querySelector(".pr-error"))
    assert.equal(await rules.locator(".pr-error").count(),0,(await rules.locator(".pr-error").allTextContents()).join(" "))
    await rules.waitFor({state:"detached"})
    assert.equal(await app.evaluate(({app})=>app.rulePrompts),0)
    return read()
  }
  const toggle=name=>rules.locator("label").filter({hasText:name}).click()
  await edit()
  await toggle("本项目禁止联网调用")
  await rules.locator(".pr-footer").getByText("禁止联网调用模型",{exact:true}).waitFor()
  await rules.getByRole("button",{name:"取消"}).click()
  assert.equal((await read()).revision,1)
  await edit()
  await toggle("逐份摘要 · 内置技能")
  await toggle("资料检查 · 内置插件")
  await rules.locator("summary").click()
  await rules.getByLabel("隔离验证用例").fill(JSON.stringify(cases))
  await rules.locator(".pr-dirty").getByText(/启用资料检查.*启用逐份摘要.*更新验证用例/).waitFor()
  for(const action of ["set","save"]){
    assert(await page.evaluate(async ({action,space})=>{
      const api=window.harness.projects
      const {settings,revision}=await api.profile({action:"get",space})
      try{await api.profile({action,space,revision,...(action==="set"?{settings:{...settings,skill:true}}:{})});return false}
      catch{return true}
    },{action,space}))
  }
  await button("保存规则").evaluate(el=>el.click())
  await rules.getByRole("alert").waitFor()
  assert.equal((await read()).revision,1)
  const setup=await save()
  assert.equal(setup.revision,2)
  const other=await page.evaluate(async space=>{
    const api=window.harness.projects
    const data=await api.create("另一个项目")
    const second=data.spaces.find(s=>s.id!==space)
    return api.profile({action:"get",space:second.id})
  },space)
  assert.equal(other.settings.skill,false)
  assert.equal(other.settings.inspector,false)
  assert.deepEqual(other.settings.cases,[])
  const execute=async (text,local=false,split=false)=>{
    await button("新对话").click()
    if(local){
      await button("选择模型").click()
      await page.getByText("暂未配置可用模型",{exact:true}).waitFor()
      assert.equal(await page.locator(".model-list .model-row").count(),0)
      await button("选择模型").click()
    }
    await goal.fill(text)
    if(split)await app.evaluate(({dialog},paths)=>{
      const remaining=[...paths]
      dialog.showOpenDialog=async()=>({filePaths:[remaining.shift()],canceled:false})
    },files)
    await button("添加资料").click()
    await page.locator(".ct-attachments button").first().waitFor()
    if(split){
      await button("添加资料").click()
      await page.locator(".ct-attachments button").nth(1).waitFor()
    }
    await button("发送").click()
    await page.locator(".project-detail").waitFor()
    await page.locator(".project-detail .project-state").filter({hasText:/执行完成|执行失败/}).waitFor()
    return page.evaluate(async ({space,text})=>{
      const api=window.harness.projects
      const task=(await api.list()).tasks.find(t=>t.goal===text)
      return api.detail({space,id:task.id})
    },{space,text})
  }
  const bad=await execute("检查并修复接口，旧版可留空，再写说明",false,true)
  assert.equal(bad.routing.executor,"checked_patch")
  assert.deepEqual(bad.sources.map(f=>f.name),["price.ts","next.ts"])
  assert.match(bad.criterion,/运行项目配置的兼容与新行为用例/)
  assert.equal(bad.state,"failed")
  assert.equal(bad.reason,"ERR_CASE_FAILED")
  assert.equal(bad.units[2].state,"blocked")
  await page.locator(".project-state .exec-list li[data-state=blocked]").waitFor()
  assert.equal(await page.locator(".project-state .exec-list li[data-state=failed]").count(),1)
  assert.equal(bad.output,"")
  await button("Agent 控制台").click()
  const queue=page.locator(".ac-row")
  await queue.filter({hasText:bad.goal}).click()
  await page.locator(".ac-detail").getByText("编译或行为用例未通过").waitFor()
  await page.locator(".ac-detail li[data-state=blocked]").waitFor()
  assert.equal(await page.locator(".ac-detail li[data-state=blocked]").count(),1)
  await button("打开原任务").click()
  await writeFile(files[1],fixed)
  await app.evaluate(({dialog},filename)=>{dialog.showOpenDialog=async()=>({filePaths:[filename],canceled:false})},files[1])
  await button("选择修正版并复验").click()
  // Wait for the completed delivery to reach the UI before reading the new revision.
  await page.locator(".project-detail .project-outcome.pending").waitFor()
  const ok=await page.evaluate(async ref=>window.harness.projects.detail(ref),{space,id:bad.id})
  assert.equal(ok.id,bad.id)
  assert.equal(ok.attempt,2)
  await button("执行记录").click()
  await page.locator(".project-state .exec-log p").filter({hasText:"第 1 次执行"}).getByText("失败",{exact:true}).waitFor()
  await page.locator(".project-state .exec-log p").filter({hasText:"第 2 次执行"}).getByText("已记录结果",{exact:true}).waitFor()
  assert.equal(ok.spent,2)
  assert.equal(ok.sources[0].hash,bad.sources[0].hash)
  assert.notEqual(ok.sources[1].hash,bad.sources[1].hash)
  assert.deepEqual(ok.runs.map(r=>r.state),["failed","completed"])
  await app.evaluate(({dialog},paths)=>{dialog.showOpenDialog=async()=>({filePaths:paths,canceled:false})},files)
  assert.equal(ok.state,"completed")
  assert.equal(ok.outcome,"pending")
  assert.equal(ok.routing.executor,"checked_patch")
  assert.deepEqual(ok.routing.units.map(u=>u.mode),["coding","coding","work"])
  assert.equal(ok.units[1].outputHash,ok.units[2].inputHash)
  assert.equal(ok.artifacts.length,2)
  await button("Agent 控制台").click()
  await queue.filter({hasText:ok.goal}).click()
  await page.locator(".ac-proof").nth(1).waitFor()
  assert.equal(await queue.count(),1)
  assert.equal(await page.locator(".ac-detail li[data-state=completed]").count(),3)
  assert.equal((await page.locator(".agent-console").innerText()).includes("function price"),false)
  await button("打开原任务").click()
  await page.locator(".project-detail .project-outcome.pending").waitFor()
  assert.match(ok.evidence,/QuickJS.*2 例/)
  assert.equal(await page.evaluate(async()=> (await window.harness.projects.list()).tasks.length),1)
  const equivalent=await execute("对比两个版本，旧接口参数可选")
  assert.equal(equivalent.routing.executor,"checked_patch")
  assert.equal(equivalent.state,"completed")
  assert.deepEqual(equivalent.sources.map(f=>f.hash),ok.sources.map(f=>f.hash))
  const inspected=await execute("资料查重",true)
  assert.equal(inspected.routing.executor,"inspect")
  assert.equal(inspected.routing.maxModelCalls,0)
  assert.match(inspected.routing.packageHash,/^[a-f0-9]{64}$/)
  assert.ok(!inspected.output.includes("function price"))
  const summary=await execute("逐份摘要",true)
  assert.equal(summary.routing.executor,"skill")
  assert.equal(summary.routing.maxModelCalls,0)
  assert.ok(summary.output.includes("function price"))
  await edit()
  await rules.locator('input[name="required"]').fill("此条未满足")
  assert.equal((await save()).revision,3)
  const gap=await execute("资料覆盖报告")
  assert.equal(gap.reason,"ERR_PROJECT_RULE")
  assert.equal(gap.hash,"")
  assert.equal(gap.spent,1)
  // Use the actual visible controls and real store for both directions.
  // A second click with no net change must not rotate the session permit.
  await edit()
  await toggle("本项目禁止联网调用")
  await toggle("本项目禁止联网调用")
  assert(await button("保存规则").isDisabled())
  await toggle("本项目禁止联网调用")
  const disabled=await save()
  assert.equal(disabled.revision,4)
  assert.equal(disabled.settings.no_model,true)
  await edit()
  await toggle("本项目禁止联网调用")
  await rules.getByText("允许按需联网",{exact:true}).waitFor()
  const restored=await save()
  assert.equal(restored.revision,5)
  assert.deepEqual(restored.settings,{...disabled.settings,no_model:false})
  assert.deepEqual(await page.evaluate(space=>window.harness.projects.profile({action:"get",space}),other.space),other)
  assert.deepEqual((await readdir(profile)).filter(n=>n==="content"||n.startsWith("studio.sqlite3")),[])
  assert.deepEqual(errors,[])
  console.log("Project routing, scoped skills and plugin, mandatory rules and paired QuickJS validation passed")
}finally{
  if(app)await app.close()
  await rm(root,{recursive:true,force:true,maxRetries:5})
}
