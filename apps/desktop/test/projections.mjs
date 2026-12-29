// Exercise the main-process confirmation boundary and the real Studio / CTSK
// ledgers. Only native confirmation clicks are simulated. No model is needed.
import assert from "node:assert/strict"
import { initializeDesktopProfile } from "./runtimeFixture.mjs"
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { basename, dirname, join, resolve } from "node:path"
import { _electron } from "playwright-core"

const parent = resolve(tmpdir())
const scratch = await mkdtemp(join(parent,"centaurus-projections-"))
const profile = join(scratch, "profile")
const goal = "生成资料报告，摘录本次发布主题"
const boards = ["潮汐发布会 · 示例", "第二张画布", "第三张画布"]
const binary = process.argv[2]

async function session(run, directory = profile) {
  const app = await _electron.launch({
    executablePath: binary ? resolve(binary) : createRequire(import.meta.url)("electron"),
    args: [...(binary ? [] : ["."]), "--user-data-dir=" + directory, "--disable-gpu"],
    timeout: 30000,
  })
  try {
    const page = await app.firstWindow()
    page.setDefaultTimeout(12000)
    const errors = []
    page.on("pageerror", e => errors.push(e.message))
    page.on("request", r => { if (/^(https?|wss?):/.test(r.url())) errors.push("unexpected network request") })
    const folder = await app.evaluate(({app, BrowserWindow, dialog}, target) => {
      const owner = BrowserWindow.getAllWindows()[0]
      owner.setContentSize(1440, 920)
      app.prompts = []
      dialog.showMessageBox = async (win, opts) => {
        if (win !== owner || opts.defaultId !== 0 || opts.cancelId !== 0 || opts.buttons?.[0] !== "取消" ||
          !["确认关联","确认执行","验收通过"].includes(opts.buttons[1])) throw Error("unexpected confirmation")
        app.prompts.push({ title: opts.title, detail: opts.detail, action: opts.buttons[1] })
        return { response: 1 }
      }
      dialog.showSaveDialog = async (win, opts) => {
        if (win !== owner || opts.defaultPath !== "poster.svg" || opts.filters[0].extensions.join() !== "svg")
          throw Error("unexpected export")
        app.prompts.push({title:opts.title, action:"导出副本"})
        return {canceled:false, filePath:target}
      }
      return app.getPath("userData")
    }, join(directory,"export.svg"))
    assert.equal(resolve(folder), directory)
    const prompts = () => app.evaluate(({app}) => app.prompts)
    const projects = () => page.evaluate(() => window.harness.projects.list())
    const studio = () => page.evaluate(() => window.harness.command({op:"state"}))
    const button = name => page.getByRole("button", {name, exact:true})
    const click = name => button(name).click()
    const input = page.getByLabel("任务目标", {exact:true})
    await input.waitFor()
    const card = kind => page.locator(".projection-card.pc-"+kind)
    const open = async (name, owner="个人项目") => {
      const project = button("项目 · "+owner)
      if (await project.getAttribute("aria-expanded") !== "true") await project.click()
      const group = project.locator("xpath=../following-sibling::*[1]").locator(".project-boards-head button[aria-expanded]")
      if (await group.getAttribute("aria-expanded") !== "true") await group.click()
      await page.locator("nav .ct-board").getByRole("button", {name, exact:true}).click()
      await page.locator(".ct-board button.current").filter({hasText:name}).waitFor()
      await page.locator(".pc-tools button:enabled").filter({hasText:"添加引用"}).waitFor()
    }
    const add = async (kind, text) => {
      await page.locator(".pc-tools button").filter({hasText:"添加引用"}).click()
      const picker = page.getByRole("dialog", {name:"添加引用"})
      await picker.getByRole("button",{name:kind,exact:true}).click()
      await picker.locator(".pc-option").filter({hasText:text}).first().click()
      await picker.waitFor({state:"detached"})
    }
    await run({app,page,projects,studio,click,input,prompts,card,open,add})
    assert.deepEqual(errors,[])
  } finally {
    await app.close()
  }
}

async function posters() {
  const directory = join(scratch, "poster-profile")
  await initializeDesktopProfile(scratch, directory)
  await session(async ({page,projects,click,input,prompts}) => {
    assert.equal(await page.evaluate(()=>window.harness.hasStudio()), false)
    await click("项目设置 · 个人项目")
    const rules = page.getByRole("dialog",{name:"项目设置 · 个人项目"})
    const poster = rules.getByRole("checkbox",{name:/排版海报/})
    assert.equal(await poster.isChecked(),false)
    assert(await page.getByRole("button",{name:"保存规则",exact:true}).isDisabled())
    await rules.locator("label").filter({hasText:"排版海报 · 内置插件"}).click()
    assert.equal(await poster.isChecked(),true)
    await rules.getByText("启用排版海报",{exact:true}).waitFor()
    await click("保存规则")
    await rules.waitFor({state:"detached"})
    assert.deepEqual(await prompts(),[])
    await input.fill("海报：<script>")
    await click("发送")
    const result = page.locator(".ct-result-body pre").filter({hasText:"&lt;script&gt;"})
    await result.waitFor()
    const xml = await result.innerText()
    assert.match(xml,/本机排版/)
    assert.doesNotMatch(xml,/<script|<image/)
    assert.equal(await result.locator("*").count(),0)
    const {tasks} = await projects()
    assert.equal(tasks.length,1)
    const row = await page.evaluate(({space,id})=>window.harness.projects.detail({space,id}),tasks[0])
    assert.equal(row.filename,"poster.svg")
    assert.equal(row.routing.executor,"poster")
    assert.equal(row.routing.maxModelCalls,0)
    assert.equal(row.sources.length,0)
    assert.equal(row.output,xml)
    assert.equal(await page.evaluate(()=>window.harness.hasStudio()),false)
    const path = join(directory,"export.svg")
    await assert.rejects(readFile(path,"utf8"),{code:"ENOENT"})
    await click("导出副本")
    await page.getByText("已导出成果副本",{exact:true}).waitFor()
    assert.equal(await readFile(path,"utf8"),xml)
    assert.deepEqual((await prompts()).map(c=>c.action),["确认执行","导出副本"])
  },directory)
  await session(async ({page,projects,studio,click,input,prompts,open,card}) => {
    await click("选择画布")
    await click("启用画布")
    await click("添加资料")
    const inputs = page.getByRole("dialog",{name:"本次输入"})
    await inputs.getByRole("button",{name:/创意方向/}).click()
    await click("完成")
    await input.fill("制作海报：潮汐")
    await click("发送")
    const result = page.locator(".ct-result-body pre").filter({hasText:"创意方向"})
    await result.waitFor()
    const xml = await result.innerText()
    assert.match(xml,/潮汐/)
    assert.doesNotMatch(xml,/海岸线|发布清单|<image/)
    const {tasks} = await projects()
    assert.equal(tasks.length,2)
    assert.deepEqual((await prompts()).map(c=>c.action),["确认关联","确认执行"])
    await open(boards[0])
    const poster = card("artifact").filter({hasText:"poster.svg"})
    await poster.waitFor()
    await click("定位画布引用")
    await poster.locator(".pc-open").click()
    const body = page.getByRole("dialog",{name:"成果版本"}).locator(".pc-output")
    assert.equal(await body.innerText(),xml)
    assert.equal(await body.locator("*").count(),0)
    assert.equal((await studio()).jobs.length,0)
  },directory)
}

try {
  await initializeDesktopProfile(scratch, profile)
  let taskId, originalHash
  await session(async ({app,page,projects,studio,click,input,prompts,card,open,add}) => {
    assert.equal((await projects()).tasks.length,0)
    await click("选择画布")
    await click("启用画布")
    await click("添加资料")
    const inputs = page.getByRole("dialog",{name:"本次输入"})
    await inputs.getByRole("button",{name:/创意方向/}).click()
    await click("完成")
    await input.fill("上一会话的私有草稿")
    await click("新对话")
    await click("选择画布")
    await page.locator(".choice-menu").getByRole("button",{name:boards[0],exact:true}).click()
    assert.equal(await input.inputValue(),"")
    assert.equal(await page.locator(".ct-attachments button").count(),0)
    await click("添加资料")
    await inputs.getByRole("button",{name:/创意方向/}).click()
    await click("完成")
    await input.fill(goal)
    assert.equal(await page.getByRole("button",{name:"选择画布",exact:true}).textContent(),boards[0])
    await click("发送")
    await page.locator(".project-outcome").filter({hasText:"待确认"}).waitFor()
    const confirmations = await prompts()
    assert.deepEqual(confirmations.map(c=>c.action),["确认关联","确认执行"])
    assert.match(confirmations[1].detail,/交付后向所选画布添加版本卡/)
    for (const p of confirmations) {
      assert.match(p.detail,/创意方向/)
      assert.doesNotMatch(p.detail,/发布清单|清晨主视觉|暮色主视觉/)
    }
    const initial = await projects()
    assert.equal(initial.tasks.length,1)
    const [task] = initial.tasks
    assert.equal(task.boards.length,1)
    taskId = task.id
    originalHash = task.hash
    const detail = await page.evaluate(({space,id})=>window.harness.projects.detail({space,id}),task)
    assert.equal(detail.spent,1)
    assert.equal(detail.sources.length,1)
    assert.match(detail.output,/海岸线/)
    assert.doesNotMatch(detail.output,/发布清单|清晨主视觉|暮色主视觉/)
    const before = await studio()
    assert.equal(before.jobs.length,0)
    assert.equal(before.mode_tasks.length,0)
    await open(boards[0])
    await card("artifact").waitFor()
    assert.equal(await card("artifact").count(),1)
    assert.match(await card("artifact").innerText(),/v1/)
    await add("任务",goal)
    await card("task").waitFor()
    for (const name of boards.slice(1)) {
      await click("新建画布 · 个人项目")
      await page.getByPlaceholder("画布名称").fill(name)
      await click("保存")
      await page.locator(".ct-board button.current").filter({hasText:name}).waitFor()
      await add("任务",goal)
      await add("成果","report.md")
      await card("artifact").waitFor()
      assert.equal(await card("task").count(),1)
      assert.equal(await card("artifact").count(),1)
    }
    const handle = card("task").getByRole("button",{name:"移动引用"})
    const position = await card("task").getAttribute("style")
    await handle.press("ArrowRight")
    await page.waitForFunction(before=>document.querySelector(".pc-task")?.getAttribute("style")!==before,position)
    await add("会话",goal)
    await card("session").waitFor()
    await click("定位画布引用")
    await card("artifact").locator(".pc-open").click()
    const version = page.getByRole("dialog",{name:"成果版本"})
    await version.locator(".pc-output").filter({hasText:"海岸线"}).waitFor()
    await version.getByRole("button",{name:"关闭"}).click()
    await card("session").getByRole("button",{name:"移除引用"}).click()
    await card("session").waitFor({state:"detached"})
    // A task projection leaves Studio without changing the native window.
    // Revoke the real in-memory index immediately, not at its idle deadline.
    const source=join(profile,"example-index")
    await mkdir(source)
    await writeFile(join(source,"example.ts"),"export const count = 1")
    await app.evaluate(({dialog},dir)=>{
      dialog.showOpenDialog=async (_win,opts)=>{
        if(opts.buttonLabel!=="允许只读索引")throw Error("unexpected picker")
        return {canceled:false,filePaths:[dir]}
      }
    },source)
    await page.evaluate(()=>{
      window.closedIndexes=[]
      window.stopTracking=window.harness.onIndexClosed(id=>window.closedIndexes.push(id))
    })
    await click("更多")
    await click("浏览项目源码目录")
    await click("选择项目目录")
    await page.locator(".index-meta").filter({hasText:"已索引 1 份"}).waitFor()
    await click("关闭项目工作区")
    assert.deepEqual(await page.evaluate(()=>window.closedIndexes),[])
    await card("task").locator(".pc-open").click()
    await page.locator(".project-detail").waitFor()
    const closed=await page.evaluate(()=>{window.stopTracking();return window.closedIndexes})
    assert.equal(closed.length,1)
    await assert.rejects(page.evaluate(id=>window.harness.indexSearch(id,"count"),closed[0]),/失效/)
    await click("满意，收下结果")
    await page.locator(".project-outcome").filter({hasText:"已完成"}).waitFor()
    assert.deepEqual((await prompts()).map(c=>c.action),["确认关联","确认执行","验收通过"])
  })

  await session(async ({page,projects,studio,card,open,prompts,click}) => {
    for (const board of boards) {
      await open(board)
      for (const type of ["task","artifact"]) {
        await card(type).filter({hasText:"已验收"}).waitFor()
        assert.equal(await card(type).count(),1)
      }
      assert.equal(await card("session").count(),0)
    }
    const snapshot = await studio()
    assert.equal(snapshot.jobs.length,0)
    assert.equal(snapshot.mode_tasks.length,0)
    const {home,tasks} = await projects()
    assert.equal(tasks.length,1)
    assert.deepEqual(tasks[0].boards,snapshot.boards.map(b=>b.id).sort((a,b)=>a-b))
    assert.equal(tasks[0].id,taskId)
    assert.equal(tasks[0].hash,originalHash)
    const row = await page.evaluate(ref=>window.harness.projects.detail(ref),{space:home,id:taskId})
    assert.equal(row.outcome,"accepted")
    assert.equal(row.spent,1)
    const denied = await page.evaluate(async scope=>{
      const rejected=[]
      for (const action of ["sources","select"]) {
        try {await window.harness.projects.projection({...scope,action,layout:1,items:[]})}
        catch {rejected.push(action)}
      }
      return rejected
    },{space:home,board:snapshot.boards[0].id,revision:snapshot.boards[0].revision})
    assert.deepEqual(denied,["sources","select"])
    assert.deepEqual(await prompts(),[])

    // A blank thread in a different project must bind before the model view
    // tries to open. This disposable profile cannot open a real model channel.
    await click("添加项目")
    await page.getByLabel("项目名称",{exact:true}).fill("工作区边界")
    await click("创建项目")
    await page.getByRole("button",{name:"切换当前项目",exact:true}).filter({hasText:"工作区边界"}).waitFor()
    const other=(await projects()).spaces.find(p=>p.name==="工作区边界")
    assert.ok(other&&other.id!==home)
    const sessions=()=>page.evaluate(id=>window.harness.projects.sessions(id,false),other.id)
    const before=(await sessions()).entries
    await click("选择画布")
    assert.deepEqual(await page.locator(".choice-menu button").allTextContents(),["不关联画布","启用画布"])
    const foreign=snapshot.boards[0]
    await assert.rejects(page.evaluate(ref=>window.harness.projects.projection(ref),
      {space:other.id,board:foreign.id,revision:foreign.revision,action:"sync"}))
    await click("启用画布")
    const owned="工作区边界 · 画布"
    await page.getByRole("button",{name:"选择画布",exact:true}).filter({hasText:owned}).waitFor()
    assert.equal((await studio()).boards.find(b=>b.name===owned).space,other.id)
    await open(owned,other.name)
    const tree=page.locator("nav .session-tree")
    const personal=tree.getByRole("group",{name:"个人项目",exact:true})
    const workspace=tree.getByRole("group",{name:other.name,exact:true})
    await personal.getByText(boards[0],{exact:true}).waitFor()
    assert.equal(await personal.getByText(owned,{exact:true}).count(),0)
    assert.equal(await workspace.locator(".ct-board button.current").innerText(),owned)
    // The project containing the active board can still be collapsed independently.
    await click("项目 · "+other.name)
    await workspace.waitFor({state:"detached"})
    assert.equal(await personal.getByText(boards[0],{exact:true}).isVisible(),true)
    await click("项目 · "+other.name)
    await workspace.locator(".ct-board button.current").waitFor()
    const editor=page.getByLabel("画布任务目标",{exact:true})
    const preview=page.getByRole("button",{name:"预览任务",exact:true})
    await editor.fill(" /LeArN 画布原稿")
    await page.locator(".chief [role=alert]").filter({hasText:"/learn"}).waitFor()
    assert(await preview.isDisabled())
    await editor.evaluate(node=>node.form.requestSubmit())
    assert.deepEqual((await sessions()).entries,before)
    assert.equal(await editor.inputValue()," /LeArN 画布原稿")
    const draft="此草稿只应保留在画布上"
    await editor.fill(draft)
    assert(await preview.isEnabled())
    assert.equal(await page.locator(".chief-heading small").textContent(),other.name)
    assert.equal(await editor.inputValue(),draft)
    assert.deepEqual((await sessions()).entries,before)
    await click("设置")
    await page.getByRole("tab",{name:"模型与授权",exact:true}).click()
    await page.locator(".setting-model").filter({hasText:"OpenAI"}).getByRole("button",{name:"配置 API Key",exact:true}).click()
    await page.getByText("请在 Windows 个人 Beta 版中打开自定义模型。",{exact:true}).waitFor()
    assert.equal((await sessions()).entries.length,before.length+1)
    await page.keyboard.press("Escape")
    await editor.waitFor()
    assert.equal(await editor.inputValue(),draft)
    assert.equal((await projects()).tasks.length,1)
  })
  console.log("One selected version, one task, one decision across three boards, no legacy jobs or replay")
  await posters()
  console.log("Wasm poster with no Studio and with one selected asset, inert SVG source, explicit export only")
} finally {
  if (dirname(scratch)===parent && basename(scratch).startsWith("centaurus-projections-"))
    await rm(scratch,{recursive:true,maxRetries:5,retryDelay:250})
}
