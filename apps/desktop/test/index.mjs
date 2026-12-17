// Use a disposable project and profile, with native folder and save dialogs stubbed.
// The index worker, Rust service, inference and patch review all run as shipped.
import { _electron } from "playwright-core"
import assert from "node:assert/strict"
import { createRequire } from "node:module"
import { mkdtemp, mkdir, readFile, writeFile, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { basename, dirname, join, resolve } from "node:path"
import { execFileSync } from "node:child_process"

const regression = process.argv.includes("--regression")
const verifying = regression || process.argv.includes("--verify")
const require = createRequire(import.meta.url)
const root = resolve(tmpdir())
const scratch = await mkdtemp(join(root, "harness-index-test-"))
const project = join(scratch, "sample")
const profile = join(scratch, "profile")
const patch = join(scratch, "changes.patch")
const goal = "把 price 改为 3，保留 export const、变量名和分号。"
const price = "src/price.ts"
const checkout = "src/checkout.ts"
const sources = {}
const button = (scope, name) => scope.getByRole("button", { name, exact: true })
const state = (p) => p.evaluate(() => window.harness.command({ op: "state" }))

async function session(run) {
  const app = await _electron.launch({
    executablePath: process.argv[2] ? resolve(process.argv[2]) : require("electron"),
    args: [...(process.argv[2] ? [] : ["."]), "--user-data-dir=" + profile, "--disable-gpu"],
    timeout: 20000,
  })
  try {
    const p = await app.firstWindow({ timeout: 12000 })
    p.setDefaultTimeout(10000)
    const errors = []
    p.on("pageerror", (e) => errors.push(e.message))
    p.on("request", (r) => { if (/^https?:/.test(r.url())) errors.push("external request") })
    const store = await app.evaluate(({ app, dialog, BrowserWindow }, { project, patch }) => {
      BrowserWindow.getAllWindows()[0].setContentSize(1260, 800)
      dialog.showOpenDialog = async (_win, options) =>
        options.properties.includes("openDirectory") && !options.properties.includes("openFile")
          ? { canceled: false, filePaths: [project] } : { canceled: true, filePaths: [] }
      dialog.showSaveDialog = async () => ({ canceled: false, filePath: patch })
      let confirmed = false
      dialog.showMessageBox = async (_win, options) => {
        if (options.title === "任务验收" && options.buttons[1] === "验收通过" && options.detail.includes("SHA-256"))
          return { response: 1 }
        if (options.title !== "确认隔离验证" || options.defaultId !== 0 ||
            !options.detail.includes("src/price.ts") || !options.detail.includes("src/checkout.ts"))
          throw Error("Unexpected verification dialog")
        if (confirmed) return { response: 1 }
        confirmed = true
        return { response: 0 }
      }
      return app.getPath("userData")
    }, { project, patch })
    assert.equal(resolve(store), profile)
    await p.getByRole("button", { name: "无限画布", exact: true }).click()
    await p.getByText("已保存", { exact: true }).waitFor()
    await run(p, app)
    assert.deepEqual(errors, [])
  } finally {
    await app.close()
  }
  for (const [path, text] of Object.entries(sources))
    assert.equal(await readFile(join(project, path), "utf8"), text)
}

try {
  for (const path of [price, checkout, "tests/checkout.test.ts"]) {
    const sample = new URL("../examples/workspace/" + path, import.meta.url)
    sources[path] = (await readFile(sample, "utf8")).replaceAll("\r\n", "\n")
    await mkdir(dirname(join(project, path)), { recursive: true })
    await writeFile(join(project, path), sources[path])
  }
  await session(async (p) => {
    const original = await state(p)
    const board = original.boards[0]
    await assert.rejects(p.evaluate(() => window.harness.command({ op: "index_import" })), /操作无效/)
    const info = await p.evaluate((id) => window.harness.indexOpen(id), board.id)
    assert.equal(info.name, "sample")
    assert.equal(info.count, 3)
    assert.deepEqual(Object.keys(info).sort(), ["board", "bytes", "count", "limited", "name", "session", "skipped"])
    const next = await p.evaluate((id) => window.harness.indexRefresh(id), info.session)
    assert.notEqual(next.session, info.session)
    await assert.rejects(p.evaluate((id) => window.harness.indexDetail(id, 1), info.session), /已失效/)
    await assert.rejects(p.evaluate((id) => window.harness.indexDetail(id, "../outside.ts"), next.session))
    await assert.rejects(p.evaluate((id) => window.harness.indexImport(id, 1, [1, 1]), next.session))
    await p.evaluate((id) => window.harness.indexClose(id), next.session)
    await assert.rejects(p.evaluate((id) => window.harness.indexSearch(id, ""), next.session), /已失效/)

    await button(p, "Coding").click()
    await button(p, "项目工作区").click()
    const browser = p.getByRole("dialog", { name: "项目工作区" })
    await button(browser, "选择项目目录").click()
    await browser.locator("button[data-hit]").nth(2).waitFor()
    const query = browser.getByLabel("查找项目源码")
    await query.fill("getPrice")
    await button(browser, "查找").click()
    const target = browser.locator('[data-hit="src/price.ts"]')
    await target.locator('[data-role="edit"]').waitFor()
    await browser.locator('.index-source code.in-range[data-line="3"]').waitFor()
    await browser.getByLabel("定位函数或符号").selectOption("0")
    await browser.locator('.index-source code.in-range[data-line="1"]').waitFor()
    await browser.locator('[data-used-by="src/checkout.ts"]').click()
    await browser.locator('[data-dependency="src/price.ts"]').waitFor()
    assert.equal(await browser.getByLabel("文件用途").inputValue(), "reference")
    await browser.locator('[data-used-by="tests/checkout.test.ts"]').waitFor()
    await browser.locator('[data-dependency="src/price.ts"]').click()
    await browser.locator('[data-used-by="src/checkout.ts"]').waitFor()
    assert.equal(await browser.getByLabel("文件用途").inputValue(), "edit")
    await browser.getByLabel("文件用途").selectOption("other")
    const transfer = button(browser, "带入 AI 改代码")
    assert.ok(await transfer.isDisabled())
    await query.fill(goal)
    await button(browser, "查找").click()
    await target.locator('[data-role="edit"]').waitFor()
    assert.equal((await state(p)).assets.length, original.assets.length)
    await writeFile(join(project, checkout), sources[checkout] + "// changed\n")
    await transfer.click()
    await browser.getByText(/文件已变化/).waitFor()
    assert.equal((await state(p)).assets.length, original.assets.length)
    await writeFile(join(project, checkout), sources[checkout])
    await button(browser, "重新索引").click()
    await target.locator('[data-role="edit"]').waitFor()
    await transfer.click()
    const form = p.getByRole("dialog", { name: "AI 改代码" })
    await form.getByLabel(price + " 处理方式").waitFor()
    assert.equal(await form.getByLabel("修改要求").inputValue(), goal)
    assert.equal(await form.getByLabel(price + " 处理方式").inputValue(), "edit")
    assert.equal(await form.getByLabel(checkout + " 处理方式").inputValue(), "reference")
    assert.equal(await form.getByLabel(price + " 起始行").inputValue(), "1")
    assert.equal(await form.getByLabel(price + " 结束行").inputValue(), "1")
    const snapshot = await state(p)
    assert.equal(snapshot.assets.length, original.assets.length + 2)
    assert.deepEqual(snapshot.assets.filter((a) => [price, checkout].includes(a.name)).map((a) => a.name).sort(),
      [checkout, price])
    assert.equal(snapshot.runs.length, 0)
    const start = button(form, "开始修改")
    if (!snapshot.modelsReady) {
      assert.ok(await start.isDisabled())
      assert.ok(!verifying, "The verification scenario requires the bundled models")
      return
    }
    await form.getByLabel("必含代码片段").fill("price = 3")
    if (verifying) {
      const enable = form.getByLabel("启用隔离验证")
      assert.equal(await enable.isChecked(), false)
      await enable.check()
      assert.ok(await start.isDisabled())
      await form.getByLabel("用例 1 函数").fill("getPrice")
      await form.getByLabel("用例 1 期望").fill("3")
      await button(form, "添加用例").click()
      const ref = snapshot.assets.find((a) => a.name === checkout)
      await form.getByLabel("用例 2 文件").selectOption(String(ref.id))
      await form.getByLabel("用例 2 函数").fill("checkout")
      await form.getByLabel("用例 2 参数").fill("[2]")
      // An odd total is impossible for the unchanged quantity * price with price = 3.
      await form.getByLabel("用例 2 期望").fill(regression ? "7" : "6")
      await start.click()
      await p.getByText(/已取消隔离验证/).waitFor()
      assert.equal((await state(p)).runs.length, 0)
    }
    await start.click()
    await button(p, "停止任务").waitFor()
    await button(p, "停止任务").waitFor({ state: "hidden", timeout: 360000 })
    const run = (await state(p)).runs[0]
    if (regression) {
      assert.equal(run.state, "rejected", JSON.stringify(run.progress))
      assert.equal(run.mode_task, null)
      assert.equal((await state(p)).mode_tasks.length, 0)
      assert.equal(run.progress.history.length, 2)
      for (const h of run.progress.history) {
        assert.equal(h.disposition, "request_changes")
        assert.equal(h.verification.results[1].expected, "7")
        assert.equal(h.verification.results[1].passed, false)
      }
      assert.equal(run.progress.history[0].verification.results[1].actual, "6")
      console.log("Failing frozen assertion blocked delivery before and after automatic repair")
      return
    }
    assert.equal(run.state, "delivered", JSON.stringify(run.progress))
    assert.deepEqual(run.targets, [{ id: snapshot.assets.find((a) => a.name === price).id, start: 1, end: 1 }])
    if (verifying) {
      assert.equal(run.task.cases.length, 2)
      const report = run.progress.history.at(-1).verification
      assert.match(report.digest, /^[a-f0-9]{64}$/)
      assert.equal(report.environment, "local-quickjs-wasm-v1")
      assert.equal(report.baseline, "ok")
      assert.equal(report.build, "ok")
      assert.deepEqual(report.results, [
        { before: "2", actual: "3", expected: "3", passed: true },
        { before: "4", actual: "6", expected: "6", passed: true },
      ])
      await p.locator(".mode-job").getByText("查看修改计划与审查记录").click()
      await p.locator(".probe-report").last().locator(".probe-result").nth(1).waitFor()
    }
    await button(p.locator(".mode-job"), "查看成果").click()
    const result = p.getByRole("dialog", { name: "资料预览" })
    await result.locator(".patch-row.add").waitFor()
    if (verifying) {
      assert.match(await result.innerText(), /隔离用例 2\/2 通过/)
      assert.doesNotMatch(await result.innerText(), /测试未运行/)
    }
    await button(result, "导出").click()
    await p.getByText("已导出新文件", { exact: true }).waitFor()
    const diff = await readFile(patch, "utf8")
    assert.ok(diff.startsWith("--- a/src/price.ts\n+++ b/src/price.ts\n"))
    assert.ok(diff.includes("\n-export const price = 2;\n+export const price = 3;\n"))
    assert.ok(!diff.includes(checkout))
    execFileSync("git", ["apply", "--check", patch], { cwd: project, windowsHide: true })
    if (verifying) {
      const task = (await state(p)).mode_tasks[0]
      assert.equal(task.outcome, "pending")
      await button(result, "验收通过").click()
      await result.waitFor({ state: "hidden" })
      assert.equal((await state(p)).mode_tasks[0].outcome, "accepted")
    }
    console.log("Local project model produced an applicable patch for the nested target only")
  })
  await session(async (p) => {
    await button(p, "Coding").click()
    await button(p, "项目工作区").click()
    await button(p, "选择项目目录").waitFor()
    assert.ok((await state(p)).assets.some((a) => a.name === price))
    if (verifying) {
      const verified = (await state(p)).runs[0]
      const result = verified.progress.history.at(-1).verification.results[1]
      assert.equal(result.passed, !regression)
      if (regression) assert.equal(verified.state, "rejected")
      else {
        assert.equal(result.actual, "6")
        assert.equal((await state(p)).mode_tasks[0].outcome, "accepted")
      }
      console.log("User opt-in, real compiler, two isolated cases, delivery gate and restart passed")
    }
    await writeFile(join(project, "long.ts"), "// comment\n".repeat(4100) + "export const lateSymbol = 42;\n")
    await button(p, "选择项目目录").click()
    await p.getByLabel("查找项目源码").fill("lateSymbol")
    await button(p, "查找").click()
    await p.locator('.index-source code.in-range[data-line="4101"]').waitFor()
    assert.ok(await p.locator(".index-source code").count() < 200)
    await button(p, "断开授权").click()
    await button(p, "选择项目目录").waitFor()
    assert.ok((await state(p)).assets.some((a) => a.name === checkout))
    await button(p, "选择项目目录").click()
    await button(p, "断开授权").waitFor()
    await button(p, "关闭项目工作区").click()
    await button(p, "新建画布").click()
    await p.getByPlaceholder("画布名称").fill("另一个项目")
    await button(p, "保存").click()
    await p.getByText("这张画布还是空的").waitFor()
    await button(p, "Coding").click()
    await button(p, "项目工作区").click()
    await button(p, "选择项目目录").waitFor()
  })
  console.log("Read-only index, grants, symbols, graph, stale source rejection, scoped snapshots and restart passed")
} finally {
  if (dirname(scratch) === root && basename(scratch).startsWith("harness-index-test-"))
    await rm(scratch, { recursive: true, maxRetries: 4, retryDelay: 250 })
}
