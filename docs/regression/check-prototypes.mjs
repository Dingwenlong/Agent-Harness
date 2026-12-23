// Offline UI checks only. Use the desktop's existing browser test dependency.
import assert from "node:assert/strict"
import { createRequire } from "node:module"
import { execFileSync } from "node:child_process"
import { mkdtemp, rmdir, unlink } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { fileURLToPath, pathToFileURL } from "node:url"

const { chromium } = createRequire(new URL("../../apps/desktop/package.json", import.meta.url))("playwright-core")
const browser = await chromium.launch({ channel: process.env.BROWSER_CHANNEL || "msedge", headless: true })
const errors = []

async function example(version, view) {
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 } })
  page.setDefaultTimeout(4500)
  page.on("pageerror", e => errors.push(e.message))
  await page.route(/^https?:/, route => {
    errors.push("Unexpected remote request")
    return route.abort()
  })
  const open = hash => page.goto(new URL("../ui/" + version + "/index.html#" + hash, import.meta.url).href)
  if (version) await open(view)
  const run = async (...actions) => {
    for (const action of actions) await page.click('[data-action="' + action + '"]')
  }
  return { page, open, run }
}

async function members() {
  const { page, open, run } = await example("v0.2.2", "role")
  await run("binding", "bindingConfirm", "member", "memberConfirm", "binding", "bindingConfirm")
  assert.match(await page.innerText("#content"), /成员已暂停/)
  await run("member", "memberConfirm")
  await open("designer/manual")
  await run("advance", "advance", "advance")
  assert.match(await page.innerText("#content"), /试跑通过.*尚未启用/)
  await run("advance", "advance")
  assert.match(await page.innerText("#content"), /已回读/)
  await open("handoff")
  await run("memberDraft", "scheduleDraft")
  await open("routines")
  await page.waitForSelector('[data-action="schedule"]')
  assert.equal(await page.locator('[data-action="tick"]').count(), 0)
  await run("schedule", "enable", "tick")
  assert.match(await page.innerText("#content"), /未创建任务，未占用预算/)
  await run("skip", "tick", "inspect")
  assert.equal(await page.getAttribute('[data-action="claim"]', "data-occurrence"), "O-2")
  await run("claim")
  assert.match(await page.innerText("#content"), /查看上次认领的任务/)
  assert.equal(await page.locator('[data-action="inspect"]').count(), 0)
  await page.close()
}

async function preview() {
  const { page, open, run } = await example("v0.2.2", "designer")
  await page.emulateMedia({ reducedMotion: "reduce" })
  await page.getByRole("link", { name: /预览工作页/ }).click()
  const reply = page.locator("#work-preview")
  const press = name => reply.getByRole("button", { name, exact: true }).click()
  const box = page.locator(".composer textarea")
  const note = reply.getByLabel("补充修改意见")
  const picker = reply.getByLabel("预览示例")
  const width = reply.locator("input[type=range]").first()
  const pixels = selector => reply.locator(selector).first().evaluate(el => el.getBoundingClientRect().width)
  const fits = () => page.evaluate(() =>
    ["main", "#work-preview", ".dv-stage", ".dv-window", ".dv-controls"].every(s => {
      const el = document.querySelector(s)
      return el.scrollWidth <= el.clientWidth + 1
    }))
  await reply.waitFor()
  assert.equal(await pixels(".dv-faces"), 44)
  const shell = await page.locator(".bot-rail").boundingBox()
  await press("需要处理")
  await press("技术架构师 · 受阻")
  assert.match(await reply.innerText(), /缺少发布分支快照/)
  await press("全部空闲")
  assert.equal(await reply.locator(".dv-faces i:visible").count(), 0)
  await press("日常协作")
  await width.press("End")
  await reply.getByRole("slider", { name: /角标大小/ }).press("ArrowRight")
  assert.equal(await pixels(".dv-faces"), 60)
  assert.equal(await pixels(".dv-faces i"), 7)
  assert.deepEqual(await page.locator(".bot-rail").boundingBox(), shell)
  await press("对比原稿")
  assert.equal(await pixels(".dv-faces"), 44)
  await page.keyboard.press("Escape")
  assert.equal(await pixels(".dv-faces"), 60)
  await press("收起设计控件")
  await press("打开设计控件")
  const text = "<script>示例</script> 不要自动发布"
  await box.fill("已有草稿")
  await note.fill(text)
  await press("带入对话草稿")
  const draft = await box.inputValue()
  assert.match(draft, /^已有草稿\n.*日常协作.*44 → 60 px.*6 → 7 px/)
  assert.ok(draft.endsWith(text))
  assert.equal(await page.locator("dialog[open]").count(), 0)
  await press("带入对话草稿")
  assert.equal(await box.inputValue(), draft)
  await run("check")
  assert.equal(await page.textContent("#goal"), draft)
  assert.equal(await page.locator("#goal script").count(), 0)
  await run("close")
  await box.fill("原".repeat(240))
  await note.fill("保留这条意见")
  await note.press("Enter")
  assert.match(await reply.innerText(), /超出草稿上限/)
  assert.equal(await box.inputValue(), "原".repeat(240))
  await press("重置右栏宽度")
  assert.equal(await pixels(".dv-faces i"), 7)
  await press("重置全部参数")
  assert.equal(await pixels(".dv-faces i"), 6)
  assert.equal(await note.inputValue(), "保留这条意见")
  await picker.selectOption("report")
  assert.equal(await note.inputValue(), "")
  await reply.locator("summary").last().click()
  assert.match(await reply.innerText(), /缺少原始回执/)
  await press("仅看文字")
  assert.equal(await reply.locator(".dv-stage:visible").count(), 0)
  await press("返回交互预览")
  await picker.selectOption("fallback")
  assert.equal(await reply.getByRole("slider").count(), 0)
  assert.match(await reply.innerText(), /未登记的组件/)
  await picker.selectOption("rail")
  assert.equal(await note.inputValue(), "保留这条意见")
  await run("theme")
  for (const w of [1440, 1080, 820, 390, 320]) {
    await page.setViewportSize({ width: w, height: 760 })
    assert.ok(await fits(), "preview must fit " + w)
  }
  await page.selectOption("#project", { label: "个人项目" })
  assert.equal(await reply.count(), 0)
  assert.equal(await box.count(), 0)
  assert.equal(await page.locator("#goal").count(), 0)
  await run("return")
  assert.equal(await note.inputValue(), "")
  assert.equal(await box.inputValue(), "")
  await open("mention/design")
  await reply.locator(".dv-report").waitFor()
  await width.press("End")
  assert.equal(await reply.locator(".dv-report details").first().evaluate(el => getComputedStyle(el).paddingTop), "16px")
  await press("带入对话草稿")
  assert.match(await box.inputValue(), /架构报告布局.*条目间距 9 → 16 px/)
  await page.reload()
  assert.equal(await width.inputValue(), "9")
  assert.equal(await box.inputValue(), "")
  await page.close()
}

async function language() {
  const { page } = await example("v0.2.1", "settings")
  assert.equal(await page.inputValue("#language"), "zh-CN")
  await page.selectOption("#language", "en")
  await page.click("#checks summary")
  for (const fault of ["partial", "missing"]) {
    await page.selectOption("#sample-fault", fault)
    assert.equal(await page.textContent('[data-text="chat"]'), "新对话")
  }
  for (const fault of ["version", "unknown", "blocked"]) {
    await page.selectOption("#sample-fault", fault)
    await page.click("#sample-open")
    assert.ok(await page.isDisabled("#sample-confirm"))
    await page.click("#sample-cancel")
  }
  await page.selectOption("#sample-fault", "fallback")
  await page.click("#sample-open")
  assert.equal(await page.getAttribute("#sample-review", "lang"), "zh-CN")
  await page.click("#sample-cancel")
  await page.selectOption("#sample-fault", "none")
  await page.click("#sample-open")
  const frozen = await page.textContent("#sample-review")
  await page.selectOption("#language", "zh-TW")
  assert.equal(await page.textContent("#sample-review"), frozen)
  assert.ok(await page.isDisabled("#sample-confirm"))
  await page.focus("#sample-copy")
  await page.keyboard.press("End")
  await page.waitForSelector("#sample-confirm:enabled")
  await page.click("#sample-cancel")
  await page.reload()
  assert.equal(await page.inputValue("#language"), "zh-TW")
  await page.close()
}

async function clientPreview() {
  const { page, open } = await example("v0.2.3", "preview")
  const select = id => page.click('[data-client="' + id + '"]')
  const simulate = state => page.selectOption("#preview-state", state)
  const view = page.locator("#preview-view")
  const draft = view.locator("textarea")
  const spacing = view.locator("#dv-field-0")
  const readonly = async () => assert.equal(await view.locator("#work-preview, textarea, input, button").count(), 0)
  const unavailable = async () => {
    await readonly()
    assert.equal(await view.locator("blockquote, details").count(), 0)
    assert.doesNotMatch(await view.textContent(), /重复提交|样例 T4|保留这行/)
  }

  assert.equal(await page.locator("main").evaluate(el => el.scrollTop), 0)
  assert.equal(await view.locator(".dv-bar select").count(), 0)
  await draft.fill("保留这行")
  await spacing.press("End")
  await view.locator("summary").nth(1).click()
  await page.fill(".dv-note input", "间距宽一些")
  await page.click('[data-control="compare"]')
  await page.selectOption("#locale", "en")
  assert.equal(await spacing.inputValue(), "9")
  assert.equal(await page.getAttribute('[data-control="insert"]', "aria-label"), "Add to chat draft")
  assert.match(await view.innerText(), /重复提交会生成两条记录/)
  assert.equal(await view.locator("details[open]").count(), 2)
  await page.click('[data-control="compare"]')
  assert.equal(await spacing.inputValue(), "16")
  await page.click('[data-control="insert"]')
  const line = await draft.inputValue()
  assert.match(line, /^保留这行\n.*Row spacing 9 → 16 px.*间距宽一些$/)
  assert.doesNotMatch(line, /样例|P0/)
  await page.selectOption("#locale", "zh-TW")
  assert.equal(await draft.inputValue(), line)
  assert.equal(await page.getAttribute('[data-control="insert"]', "aria-label"), "帶入對話草稿")
  await page.click('[data-control="insert"]')
  assert.equal(await draft.inputValue(), line)
  await draft.fill("保留这行")
  await page.click('[data-control="insert"]')
  assert.match(await draft.inputValue(), /項目間距 9 → 16 px/)
  await page.click("#theme")
  for (const width of [320, 820, 1280]) {
    await page.setViewportSize({ width, height: 800 })
    assert.ok(await page.evaluate(() => ["main", ".client-bar", ".dv-stage", ".dv-controls"].every(
      s => document.querySelector(s).scrollWidth <= document.querySelector(s).clientWidth + 1
    )), "client preview must fit " + width)
  }
  await page.selectOption("#locale", "zh-CN")
  await simulate("lostView")
  await unavailable()
  for (const state of ["freshView", "oldView"]) {
    await simulate(state)
    await readonly()
    assert.match(await view.innerText(), /只读摘要/)
    assert.match(await view.locator("blockquote").innerText(), /重复提交/)
  }
  for (const state of ["changedView", "revokedView"]) {
    await simulate("liveView")
    assert.equal(await draft.inputValue(), "")
    assert.equal(await spacing.inputValue(), "9")
    await draft.fill("保留这行")
    await spacing.press("End")
    await simulate(state)
    await unavailable()
  }
  await select("editor")
  await readonly()
  await simulate("movedView")
  await view.locator("summary").click()
  assert.match(await view.innerText(), /重新选择范围[\s\S]*样例 T4/)
  await simulate("untrustedView")
  await unavailable()
  for (const client of ["mcp", "sdk"]) {
    await select(client)
    await unavailable()
    await simulate("allowedResult")
    await readonly()
    assert.equal(await view.locator("blockquote").innerText(), "接口检查完成。请补充重复提交的测试用例。")
    assert.doesNotMatch(await view.textContent(), /P0|样例 T4|保留这行/)
  }
  await simulate("revokedView")
  await unavailable()
  await select("mcp")
  assert.match(await view.innerText(), /task_result/)
  assert.equal(await view.locator("blockquote").count(), 1)
  await select("web")
  await unavailable()
  await page.click("#reset")
  await draft.fill("保留这行")
  await open("background")
  await page.waitForSelector("#client-preview", { state: "hidden" })
  assert.equal(await view.count(), 0)
  await open("preview")
  await draft.waitFor()
  assert.equal(await draft.inputValue(), "")
  await page.close()
}

async function connections() {
  const { page, run, open } = await example("v0.2.3", "background")
  for (const mode of ["none", "expired", "valid"]) {
    await page.click("#reset")
    if (mode !== "none") await run("withPermit")
    await run("exit", "settle")
    if (mode === "expired") await run("expire")
    await run("claim")
    assert.match(await page.innerText("#decision"), mode === "valid" ? /完成/ : /阻止/)
  }
  await open("recovery")
  await run("lose", "refresh", "switchClient", "pair", "restore", "lookup", "oldCursor")
  assert.match(await page.innerText("#decision"), /拒绝/)
  await run("lookup")
  assert.match(await page.innerText("#decision"), /已找回/)
  await open("delegation")
  await run("delegate")
  assert.match(await page.innerText("#decision"), /拒绝/)
  await run("request", "grant")
  assert.match(await page.innerText("#facts"), /1 个 · 内部任务/)
  await run("sendAndLose", "unknown", "status", "status")
  assert.match(await page.innerText("#facts"), /2 个 · 内部任务/)
  await run("revoke", "status")
  assert.match(await page.innerText("#decision"), /查询被拒绝/)
  await page.close()
}

async function exportView() {
  const dir = await mkdtemp(join(tmpdir(), "centaurus-matrix-"))
  const file = join(dir, "matrix.html")
  try {
    execFileSync("python", ["-B", fileURLToPath(new URL("check.py", import.meta.url)), "--html", file])
    const { page } = await example()
    await page.goto(pathToFileURL(file).href)
    assert.equal(await page.locator("tbody tr").count(), 506)
    for (const [name, id, count] of [["V0.2.1", "R1-03", 21], ["V0.2.2", "BOT-28", 74]]) {
      await page.getByRole("button", { name, exact: true }).click()
      assert.equal(await page.innerText("#count"), count + " / 506 项")
      await page.fill("#query", id)
      assert.equal(await page.innerText("#count"), "1 / 506 项")
      await page.click("#reset")
    }
    await page.getByRole("button", { name: "V0.2.3", exact: true }).click()
    assert.equal(await page.innerText("#count"), "21 / 506 项")
    await page.fill("#query", "INT-")
    assert.equal(await page.innerText("#count"), "8 / 506 项")
    await page.fill("#query", "INT-08")
    assert.equal(await page.innerText("#count"), "1 / 506 项")
    await page.click("tr:visible summary")
    assert.match(await page.innerText("details[open]"), /docs\/v0.2.3\/acceptance.md/)
    await page.click("#reset")
    assert.equal(await page.innerText("#count"), "506 / 506 项")
    await page.close()
  } finally {
    await unlink(file).catch(err => { if (err.code !== "ENOENT") throw err })
    await rmdir(dir)
  }
}

try {
  for (const test of [language, members, preview, clientPreview, connections, exportView]) {
    await test()
    assert.deepEqual(errors, [])
    console.log(test.name + " OK")
  }
} finally {
  await browser.close()
}
