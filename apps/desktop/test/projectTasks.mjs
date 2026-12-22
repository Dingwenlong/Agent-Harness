// Real Electron, Rust and SQLite. Only native confirmations and the file picker are simulated.
import assert from "node:assert/strict"
import { createHash } from "node:crypto"
import { mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { basename, dirname, join, resolve } from "node:path"
import { setTimeout as delay } from "node:timers/promises"
import { _electron } from "playwright-core"

const parent = resolve(tmpdir())
const scratch = await mkdtemp(join(parent, "centaurus-projects-"))
const profile = join(scratch, "profile")
const base = join(scratch, "price.ts")
const candidate = join(scratch, "candidate.ts")
const exported = join(scratch, "checklist.md")
const before = "export const price = 2\n"
const after = "export const price = 3\n"
const goal = "核对资料；发送邀请；核对资料"
const change = "对比两份价格快照"
const checklist = "# 待办清单\n\n- [ ] 核对资料\n- [ ] 发送邀请\n"
const patch = "--- a/price.ts\n+++ b/price.ts\n@@ -1,1 +1,1 @@\n-" + before + "+" + after
const packaged = process.argv[2]
const hash = text => createHash("sha256").update(text).digest("hex")

async function noStudio() {
  const files = await readdir(profile)
  assert.deepEqual(files.filter(name => name==="content"||name.startsWith("studio.sqlite3")), [])
}

async function session(test, expectBlocked = false) {
  const app = await _electron.launch({
    executablePath: packaged ? resolve(packaged) : createRequire(import.meta.url)("electron"),
    args: [...(packaged ? [] : ["."]), "--user-data-dir=" + profile, "--disable-gpu"],
    timeout: 30000,
  })
  try {
    const page = await app.firstWindow()
    page.setDefaultTimeout(10000)
    const errors = []
    page.on("pageerror", e => errors.push(e.message))
    page.on("request", r => { if (/^(https?|wss?):/.test(r.url())) errors.push("external request") })
    const userData = await app.evaluate(({ app, BrowserWindow, dialog }, {paths,exported}) => {
      const win = BrowserWindow.getAllWindows()[0]
      app.prompts = []
      app.pickers = 0
      dialog.showOpenDialog = async owner => {
        app.pickers++
        if (owner !== win) throw Error("Unexpected file picker owner")
        return { canceled: false, filePaths: paths }
      }
      dialog.showSaveDialog = async (owner, options) => {
        app.pickers++
        if (owner !== win || options.defaultPath !== "checklist.md") throw Error("Unexpected export")
        return { canceled:false, filePath:exported }
      }
      dialog.showMessageBox = async (owner, options) => {
        if (owner !== win || options.defaultId !== 0 || options.cancelId !== 0 || options.buttons[0] !== "取消")
          throw Error("Invalid confirmation")
        app.prompts.push(options)
        const response = app.allow === options.buttons[1] ? 1 : 0
        app.allow = null
        return { response }
      }
      return app.getPath("userData")
    }, {paths:[base,candidate],exported})
    assert.equal(resolve(userData), profile)
    const click = name => page.getByRole("button", { name, exact: true }).click()
    const allow = action => app.evaluate(({ app }, value) => { app.allow = value }, action)
    const prompts = () => app.evaluate(({ app }) => app.prompts)
    const pickers = () => app.evaluate(({ app }) => app.pickers)
    const list = () => page.evaluate(() => window.harness.projects.list())
    const detail = task => page.evaluate(ref => window.harness.projects.detail(ref),
      { id: task.id, space: task.space })
    const input = page.getByLabel("任务目标", { exact: true })
    const result = page.locator(".project-detail")
    const status = text => result.getByText(text, { exact: true }).first().waitFor()
    if (expectBlocked) await page.getByRole("alert").waitFor()
    else await input.waitFor()
    await noStudio()
    await test({ page, click, input, result, status, list, detail, allow, prompts, pickers })
    await noStudio()
    assert.deepEqual(errors, [])
  } finally {
    await app.close()
  }
  await noStudio()
}

try {
  await writeFile(base, before)
  await writeFile(candidate, after)
  let saved, chat, stale
  await session(async ({ page, click, input, result, status, list, detail, allow, prompts }) => {
    const initial = await list()
    assert.equal(initial.spaces.length, 1)
    assert.equal(initial.spaces[0].id, initial.home)
    assert.equal(initial.tasks.length, 0)
    await input.fill(goal)
    await click("发送")
    // The first prompt defaults to cancel. Wait for it before arming the next.
    for (let i = 0; i < 200 && !(await prompts()).length; i++) await delay(25)
    const first = await prompts()
    assert.equal(first.length, 1)
    assert.equal(first[0].title, "任务预览")
    assert.ok(first[0].detail.includes(goal))
    assert.deepEqual(await list(), initial)
    assert.equal(await page.locator(".goal-message .goal-body").innerText(), goal)

    await allow("确认执行")
    await click("继续执行")
    await status("待确认")
    await result.locator("pre").filter({ hasText: "- [ ] 发送邀请" }).first().waitFor()
    const [work] = (await list()).tasks
    assert.equal(work.space, initial.home)
    assert.equal(work.action, "checklist")
    assert.equal(work.state, "completed")
    assert.equal(work.outcome, "pending")
    assert.equal(work.hash, hash(checklist))
    const pending = await detail(work)
    assert.equal(pending.output, checklist)
    assert.deepEqual(pending.sources, [])
    await allow("验收通过")
    await click("满意，收下结果")
    await status("已完成")
    assert.equal((await detail(work)).outcome, "accepted")
    assert.ok((await prompts()).at(-1).detail.includes(work.hash))
    await click("导出副本")
    await page.getByRole("status").filter({hasText:"已导出成果副本"}).waitFor()
    assert.equal(await readFile(exported,"utf8"),checklist)
    await writeFile(exported,"existing")
    await click("导出副本")
    await page.getByRole("alert").filter({hasText:"其他新文件名"}).waitFor()
    assert.equal(await readFile(exported,"utf8"),"existing")
    await assert.rejects(page.evaluate(row => window.harness.projects.review({
      id: row.id, space: row.space, revision: row.revision, hash: row.hash, decision: "reject",
    }), work))

    await click("新对话")
    await click("添加项目")
    await page.getByLabel("项目名称", { exact: true }).fill("商城")
    await click("创建项目")
    await page.getByLabel("项目名称", { exact: true }).waitFor({ state: "hidden" })
    const project = (await list()).spaces.find(s => s.name === "商城")
    assert.ok(project && project.id !== initial.home)
    await click("选择画布")
    // Only this project’s own boards may appear. Opening the menu must not initialize Studio.
    assert.deepEqual(await page.locator(".choice-menu button").allTextContents(),["不关联画布","启用画布"])
    await noStudio()
    await click("选择画布")
    await assert.rejects(detail({ space: project.id, id: work.id }))
    // A real selection is only valid in its original project and mode.
    const refs = await page.evaluate(space => window.harness.projects.select(space,"patch"),initial.home)
    assert.deepEqual(Object.keys(refs[0]).sort(),["name","snapshot"])
    const misuse = (space, action, sources) => page.evaluate(async input => {
      const api=window.harness.projects
      return api.run(await api.draft(),input)
    }, {space,action,sources,goal:change})
    await assert.rejects(misuse(project.id,"patch",refs))
    await assert.rejects(misuse(initial.home,"review",refs))
    await assert.rejects(misuse(initial.home,"patch",[{name:"x.ts",text:"injected"}]))
    await input.fill(change)
    await click("添加资料")
    await page.getByText("候选版 · candidate.ts",{exact:true}).waitFor()
    await writeFile(candidate,"changed after selection")
    await allow("确认执行")
    await click("发送")
    await status("待确认")
    await result.locator("pre").filter({ hasText: "+++ b/price.ts" }).first().waitFor()
    const coding = (await list()).tasks.find(t => t.goal === change)
    assert.equal(coding.space, project.id)
    assert.equal(coding.mode, "coding")
    assert.equal(coding.action, "patch")
    assert.equal(coding.hash, hash(patch))
    const generated = await detail(coding)
    assert.equal(generated.output, patch)
    assert.deepEqual(generated.sources.map(s => s.hash), [hash(before), hash(after)])
    assert.equal(await readFile(candidate,"utf8"),"changed after selection")
    await allow("不采用")
    await click("不满意")
    await status("未采用")
    saved = await list()
    assert.equal(saved.home, initial.home)
    assert.equal(saved.tasks.length, 2)
    assert.equal(saved.tasks.find(t => t.id === coding.id).outcome, "rejected")
    assert.deepEqual((await prompts()).map(p => p.buttons[1]),
      ["确认执行", "确认执行", "验收通过", "确认执行", "不采用"])
    // Reuse this launch and restart for session coverage. No extra profile or live model.
    await click("新对话 · 商城")
    await input.fill("订单兼容边界")
    await click("发送")
    await page.locator(".goal-message").hover()
    await click("编辑消息")
    await page.getByLabel("编辑最后一条消息").fill("订单兼容规则")
    await click("提交修改并重新执行")
    const continuation=page.getByLabel("继续对话",{exact:true})
    await continuation.fill("先保留这里")
    await click("添加资料")
    await page.locator(".ct-composer").getByText("candidate.ts",{exact:true}).waitFor()
    await click("新对话 · 商城")
    assert.equal(await input.inputValue(),"")
    await input.fill("另一份草稿")
    await click("新对话")
    const entries=await page.evaluate(space=>window.harness.projects.sessions(space,false),project.id)
    chat=entries.entries.find(r=>r.title==="订单兼容规则")
    assert(chat?.draft)
    assert.equal(new Set(entries.entries.map(r=>r.id)).size,4)
    assert.equal(entries.entries.filter(r=>r.first).length,1)
    assert.equal((await list()).spaces.length,2)
    await assert.rejects(page.evaluate(ref=>window.harness.projects.openSession(ref),{space:initial.home,id:chat.id}))
    await click("打开会话 · 订单兼容规则")
    assert.equal(await continuation.inputValue(),"先保留这里")
    const state=await page.evaluate(ref=>window.harness.projects.openSession(ref),{space:chat.space,id:chat.id})
    assert.equal(state.turns.length,1)
    assert.equal(state.turns[0].version,2)
    assert.equal(state.turns[0].goal,"订单兼容规则")
    assert.equal(state.draft.sources.length,2)
    assert(!JSON.stringify(state).includes("changed after selection"))
    stale=state.draft.sources
    await page.getByRole("button",{name:"打开会话 · 订单兼容规则",exact:true}).click({button:"right"})
    await page.getByRole("menuitem",{name:"归档对话"}).click()
    await page.getByRole("button",{name:"打开会话 · 订单兼容规则",exact:true}).waitFor({state:"hidden"})
    await assert.rejects(page.evaluate(ref=>window.harness.projects.openSession(ref),{space:chat.space,id:chat.id}))
    assert.deepEqual(await list(),saved)
  })
  assert.equal(await readFile(base, "utf8"), before)
  assert.equal(await readFile(candidate, "utf8"), "changed after selection")
  await session(async ({ page, click, input, result, status, list, prompts, pickers, allow }) => {
    assert.deepEqual(await list(), saved)
    await click("对话列表选项")
    await page.getByRole("menuitem",{name:"查看已归档对话"}).click()
    await click("恢复会话 · 订单兼容规则")
    await click("退出归档视图")
    await click("打开会话 · 订单兼容规则")
    const continuation=page.getByLabel("继续对话",{exact:true})
    assert.equal(await continuation.inputValue(),"先保留这里")
    assert.equal(await page.locator(".goal-body").innerText(),"订单兼容规则")
    await page.locator(".ct-composer").getByText("candidate.ts",{exact:true}).waitFor()
    await assert.rejects(page.evaluate(data=>window.harness.projects.saveSession(data),
      {space:chat.space,id:chat.id,generation:chat.generation+2,goal:"覆盖",kind:"report",model:"auto",sources:stale,message:null}))
    await click("打开会话 · 另一份草稿")
    assert.equal(await input.inputValue(),"另一份草稿")
    assert.equal(await page.locator(".ct-composer").getByText("candidate.ts",{exact:true}).count(),0)
    await click("新对话")
    assert.equal(await pickers(),0)
    assert.deepEqual(await prompts(),[])
    assert.deepEqual(await list(),saved)
    // Search only the names of delivered snapshots, including other projects.
    const files = await page.evaluate(() => window.harness.projects.files())
    assert.deepEqual(files, saved.tasks.map(({ space, id, action }) => action === "patch"
      ? { space, id, sources: ["price.ts", "candidate.ts"], filename: "changes.patch" }
      : { space, id, sources: [], filename: "checklist.md" }))
    const header = page.getByRole("banner").getByRole("button", { name: "全局搜索", exact: true })
    const query = page.getByRole("combobox", { name: "搜索目标", exact: true })
    const options = page.getByRole("listbox", { name: "工作区匹配项" }).getByRole("option")
    await page.keyboard.press("Control+k")
    await query.fill("type:输入文件 ext:ts !price")
    await options.filter({ hasText: "candidate.ts" }).waitFor()
    await page.getByText("共 1 项", { exact: true }).waitFor()
    assert.equal(await options.count(), 1)
    await query.press("Enter")
    await query.waitFor({ state: "hidden" })
    await status("未采用")
    const source = result.locator("details[open]").filter({ hasText: "candidate.ts" })
    await source.waitFor()
    assert.equal(await source.locator("pre").textContent(), after)
    // A repeated hit is a new navigation even if the task, source and version are identical.
    await click("收起核对依据")
    await source.waitFor({state:"detached"})
    await page.keyboard.press("Control+k")
    await query.fill("type:输入文件 ext:ts !price")
    await options.filter({hasText:"candidate.ts"}).click()
    await query.waitFor({state:"hidden"})
    await source.waitFor()
    assert.equal(await source.locator("pre").textContent(), after)
    assert.equal(await result.getByRole("button",{name:"排版",exact:true}).count(),0)

    await click("新对话")
    await input.waitFor()
    await header.click()
    await query.fill("candidate.ts")
    await options.filter({ hasText: "candidate.ts" }).waitFor()
    await query.fill('"export const price = 3"')
    await page.getByText("没有匹配的内容", { exact: true }).waitFor()
    assert.equal(await options.count(), 0)
    await query.press("Escape")
    await query.waitFor({ state: "hidden" })
    await input.waitFor()
    await header.click()
    await query.fill("*.patch")
    await options.filter({ hasText: "changes.patch" }).click()
    await query.waitFor({ state: "hidden" })
    await status("未采用")
    assert.equal(await result.locator(".ct-result-body pre").textContent(), patch)
    assert.equal(await pickers(), 0)
    assert.deepEqual(await prompts(), [])
    assert.deepEqual(await list(), saved)
    for (const [title, outcome, content] of [
      [goal, "已完成", "- [ ] 发送邀请"], [change, "未采用", "+++ b/price.ts"],
    ]) {
      await click("任务记录")
      await page.locator("button.project-row").filter({ hasText: title }).click()
      await status(outcome)
      await result.locator("pre").filter({ hasText: content }).first().waitFor()
    }
    assert.deepEqual(await list(), saved)
    assert.deepEqual(await prompts(), [])
    await click("新对话")
    await input.fill("核对两份资料")
    await click("添加资料")
    await page.getByText("candidate.ts",{exact:true}).waitFor()
    await allow("确认执行")
    await click("发送")
    await status("待确认")
    await result.locator(".ct-result-body").filter({hasText:"正文覆盖 2/2"}).waitFor()
    await allow("验收通过")
    await click("满意，收下结果")
    await status("已完成")
    await click("新对话")
    await input.fill("检查遗留事项")
    await writeFile(candidate, "// TODO: review\n")
    await click("添加资料")
    await page.getByText("candidate.ts",{exact:true}).waitFor()
    await allow("确认执行")
    await click("发送")
    await status("待确认")
    await result.locator(".ct-result-body").filter({hasText:"L1 · 含 TODO"}).waitFor()
    await click("满意，收下结果")
    // Do not arm the next confirmation until the cancelled native dialog has returned.
    await page.locator(".workspace:not([inert]) .project-detail").waitFor()
    assert.equal((await list()).tasks.find(t=>t.action==="review").outcome,"pending")
    await allow("验收通过")
    await click("满意，收下结果")
    await status("已完成")
    assert.equal((await list()).tasks.length,4)
    // Reuse this Electron launch for revision, pause cancellation and session navigation.
    const priorCount=(await list()).tasks.length
    await click("新对话")
    await input.fill("待办：核对旧接口")
    await allow("确认执行")
    await click("发送")
    await status("待确认")
    const current=async()=> (await list()).tasks.find(t=>t.goal.includes("旧接口"))
    const first=await current()
    await click("排版")
    await result.locator(".ct-result-body .md-view").waitFor()
    assert.equal(await result.locator(".ct-proof").count(),0)
    await click("核对依据")
    await result.locator(".ct-proof").waitFor()
    await click("收起核对依据")
    assert.equal(await result.locator(".ct-proof").count(),0)
    await result.locator(".goal-message").hover()
    await click("编辑消息")
    await page.getByText("已暂停后续步骤",{exact:true}).waitFor()
    assert.equal((await current()).paused,1)
    await click("取消编辑")
    await page.getByLabel("编辑最后一条消息").waitFor({state:"hidden"})
    assert.equal((await current()).attempt,1)
    await result.locator(".goal-message").hover()
    await click("编辑消息")
    await page.getByLabel("编辑最后一条消息").fill("待办：核对旧接口；验证空参数")
    await allow("确认执行")
    await click("提交修改并重新执行")
    await result.locator(".ct-result-body").filter({hasText:"验证空参数"}).waitFor()
    assert.equal(await result.locator(".ct-result-body pre").count(),1)
    assert.equal((await current()).id,first.id)
    assert.equal((await current()).attempt,2)
    assert.equal((await list()).tasks.length,priorCount+1)
    await click("继续对话")
    await page.locator(".turn-page .goal-body").filter({hasText:"验证空参数"}).waitFor()
    await click("查看任务 · 待确认")
    await allow("验收通过")
    await click("满意，收下结果")
    await status("已完成")
    await click("新对话")
    await input.fill("待办：准备出行物品")
    await allow("确认执行")
    await click("发送")
    await status("待确认")
    const parent=(await list()).tasks.find(t=>t.goal.includes("出行物品"))
    await result.locator(".goal-message").hover()
    await click("编辑消息")
    await page.getByLabel("编辑最后一条消息").fill("待办：收集出发时间")
    await allow("确认执行")
    await click("另建关联任务")
    await result.locator(".ct-result-body").filter({hasText:"收集出发时间"}).waitFor()
    assert.equal(await result.locator(".ct-result-body pre").count(),1)
    await click("排版")
    await result.locator(".ct-result-body .md-view .md-checklist li").first().waitFor()
    assert.equal(await result.locator(".ct-result-body .md-view script").count(),0)
    await click("原文")
    await result.locator(".ct-result-body pre").waitFor()
    const related=(await list()).tasks.find(t=>t.goal.includes("出发时间"))
    assert.equal(related.related,parent.id)
    assert.notEqual(related.id,parent.id)
    assert.equal((await list()).tasks.find(t=>t.id===parent.id).attempt,1)
  })
  const storage=join(profile,"project-tasks")
  const owner=await readFile(join(storage,"owner"),"utf8")
  const wrong="0".repeat(64)
  await writeFile(join(storage,"binding"),wrong)
  await session(async ({page,list,prompts})=>{
    await assert.rejects(list())
    await assert.rejects(page.evaluate(() => window.harness.projects.files()))
    assert.equal(await page.getByLabel("任务目标",{exact:true}).count(),0)
    assert.equal(await page.locator(".project-row").count(),0)
    assert.deepEqual(await prompts(),[])
  },true)
  assert.equal(await readFile(join(storage,"owner"),"utf8"),owner)
  assert.equal(await readFile(join(storage,"binding"),"utf8"),wrong)
  console.log("Project tasks: lifecycle, scoped edits, four actions, no Studio, export, decisions, restart and invalid binding passed")
} finally {
  if (dirname(scratch) === parent && basename(scratch).startsWith("centaurus-projects-"))
    await rm(scratch, { recursive: true, maxRetries: 5, retryDelay: 250 })
}
