// One local inference task edits two files atomically. The third file is context only.
// Simulate the native file dialogs and user confirmation, keeping the real models and daemon.
import { _electron } from "playwright-core"
import assert from "node:assert/strict"
import { createHash } from "node:crypto"
import { createRequire } from "node:module"
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises"
import { tmpdir } from "node:os"
import { basename, dirname, join, resolve } from "node:path"

const require = createRequire(import.meta.url)
const root = resolve(tmpdir())
const scratch = await mkdtemp(join(root, "harness-project-test-"))
const profile = join(scratch, "profile")
const exported = join(scratch, "changes.patch")
const sources = {}
for (const name of ["price.ts", "limit.ts", "notes.ts"]) {
  const sample = new URL("../examples/project/" + name, import.meta.url)
  sources[name] = (await readFile(sample, "utf8")).replaceAll("\r\n", "\n")
}
const goal = "把 price 改为 3，tax 改为 2，limit 改为 5，保留 export const、变量名和分号。"
const required = ["price = 3", "tax = 2", "limit = 5"]
const expectedDiff = [
  "--- a/price.ts",
  "+++ b/price.ts",
  "@@ -1,2 +1,2 @@",
  "-export const price = 2;",
  "-export const tax = 1;",
  "+export const price = 3;",
  "+export const tax = 2;",
  "--- a/limit.ts",
  "+++ b/limit.ts",
  "@@ -1,1 +1,1 @@",
  "-export const limit = 4;",
  "+export const limit = 5;",
  "",
].join("\n")
const hash = createHash("sha256").update(expectedDiff).digest("hex")
const button = (scope, name) => scope.getByRole("button", { name, exact: true })
const state = (p) => p.evaluate(() => window.harness.command({ op: "state" }))

async function session(test) {
  const errors = []
  const app = await _electron.launch({
    executablePath: process.argv[2] ? resolve(process.argv[2]) : require("electron"),
    args: [...(process.argv[2] ? [] : ["."]), "--user-data-dir=" + profile, "--disable-gpu"],
    timeout: 20000,
  })
  try {
    const p = await app.firstWindow({ timeout: 12000 })
    p.setDefaultTimeout(8000)
    p.on("pageerror", (e) => errors.push(e.message))
    p.on("request", (r) => {
      if (/^https?:/.test(r.url())) errors.push("external request")
    })
    const store = await app.evaluate(({ app, dialog, BrowserWindow }, { paths, hash, exported }) => {
      BrowserWindow.getAllWindows()[0].setContentSize(1360, 830)
      dialog.showOpenDialog = async () => ({ canceled: false, filePaths: paths })
      dialog.showSaveDialog = async () => ({ canceled: false, filePath: exported })
      dialog.showMessageBox = async (_window, options) => ({
        response:
          options.title === "任务验收" &&
          options.defaultId === 0 &&
          options.buttons[1] === "验收通过" &&
          options.detail.includes("SHA-256") &&
          options.detail.includes(hash)
            ? 1
            : 0,
      })
      return app.getPath("userData")
    }, { paths: Object.keys(sources).map((name) => join(scratch, name)), hash, exported })
    assert.equal(resolve(store), profile)
    await p.getByRole("button", { name: "无限画布", exact: true }).click()
    await p.getByText("已保存", { exact: true }).waitFor()
    await test(p)
    assert.deepEqual(errors, [])
  } finally {
    await app.close()
  }
  for (const [name, body] of Object.entries(sources)) {
    assert.equal(await readFile(join(scratch, name), "utf8"), body)
  }
}

function checkDelivery(snapshot, outcome) {
  assert.equal(snapshot.runs.length, 1)
  const run = snapshot.runs[0]
  assert.equal(run.state, "delivered", JSON.stringify(run.progress))
  assert.equal(run.coding, true)
  assert.equal(run.job, null)
  assert.equal(run.task.goal, goal)
  assert.deepEqual(run.task.required, required)
  const ids = Object.keys(sources).map((name) => snapshot.assets.find((a) => a.name === name).id)
  assert.deepEqual(run.task.inputs, ids)
  assert.deepEqual(run.targets, [
    { id: ids[0], start: 1, end: 2 },
    { id: ids[1], start: 1, end: 1 },
  ])
  assert.ok(run.progress.calls >= 4)
  const last = run.progress.history.at(-1)
  assert.equal(last.disposition, "approve")
  assert.equal(last.failures, 0)
  assert.equal(last.executed, 2 + required.length)
  assert.equal(snapshot.jobs.length, 0)
  assert.equal(snapshot.mode_tasks.length, 1)
  const task = snapshot.mode_tasks[0]
  assert.equal(task.id, run.mode_task)
  assert.equal(task.task_mode, "coding")
  assert.equal(task.action, "patch")
  assert.deepEqual(task.inputs, ids)
  assert.equal(task.outcome, outcome)
  assert.equal(task.added, 3)
  assert.equal(task.removed, 3)
  assert.equal(task.hash, hash)
  assert.deepEqual(snapshot.assets.filter((a) => a.origin === "output").map((a) => a.id), [task.output])
}

try {
  for (const [name, body] of Object.entries(sources)) await writeFile(join(scratch, name), body)
  await session(async (p) => {
    assert.equal((await state(p)).modelsReady, true, "Both bundled local models are required")
    await button(p, "导入资料").click()
    await p.locator(".pick").nth(2).waitFor()
    await button(p, "Coding").click()
    await button(p, "AI 改代码").click()
    const form = p.getByRole("dialog", { name: "AI 改代码" })
    assert.equal(await button(form, "多行 / 多文件").getAttribute("aria-pressed"), "true")
    assert.ok(await button(form, "单行自动定位").isDisabled())
    await form.getByLabel("修改要求").fill(goal)
    await form.getByLabel("必含代码片段").fill(required.join("\n"))
    const start = button(form, "开始修改")
    for (const [name, body] of Object.entries(sources)) {
      assert.equal(await form.getByLabel(name + " 源码基线").textContent(), body)
      await form.getByLabel(name + " 处理方式").selectOption("reference")
    }
    assert.ok(await start.isDisabled())
    assert.match(await form.innerText(), /至少选择一份要修改的文件/)
    await form.getByLabel("price.ts 处理方式").selectOption("edit")
    await form.getByLabel("limit.ts 处理方式").selectOption("edit")
    const end = form.getByLabel("price.ts 结束行")
    await end.fill("3")
    assert.ok(await start.isDisabled())
    await end.fill("2")
    assert.equal(await form.getByLabel("price.ts 起始行").inputValue(), "1")
    assert.equal(await form.getByLabel("limit.ts 结束行").inputValue(), "1")
    assert.equal(await form.getByLabel("notes.ts 起始行").count(), 0)
    assert.equal((await state(p)).runs.length, 0)
    await start.click()
    await button(p, "停止任务").waitFor()
    await button(p, "停止任务").waitFor({ state: "hidden", timeout: 360000 })
    checkDelivery(await state(p), "pending")

    const job = p.locator(".mode-job")
    assert.match(await job.innerText(), /项目补丁/)
    await job.locator(".mode-details summary").click()
    const evidence = await job.locator(".mode-details").innerText()
    assert.match(evidence, /修改 L1–2 · price\.ts/)
    assert.match(evidence, /修改 L1 · limit\.ts/)
    assert.match(evidence, /只读参考 · notes\.ts/)
    await button(job, "查看成果").click()
    const result = p.getByRole("dialog", { name: "资料预览" })
    await result.locator(".patch-row.add").nth(2).waitFor()
    assert.match(await result.innerText(), /测试未运行/)
    assert.equal((await result.locator(".patch-row code").allTextContents()).join("\n"), expectedDiff)
    // Neither header pair should be counted as a source edit.
    assert.equal(await result.locator(".patch-row.add").count(), 3)
    assert.equal(await result.locator(".patch-row.remove").count(), 3)
    await button(result, "导出").click()
    await p.getByText("已导出新文件", { exact: true }).waitFor()
    assert.equal(await readFile(exported, "utf8"), expectedDiff)
    await button(result, "验收通过").click()
    await result.waitFor({ state: "hidden" })
    await job.getByText("已验收", { exact: true }).waitFor()
  })
  await session(async (p) => {
    await button(p, "任务中心").click()
    await p.getByLabel("工作方式筛选").selectOption("coding")
    await p.locator(".mode-job").getByText("已验收", { exact: true }).waitFor()
    checkDelivery(await state(p), "accepted")
  })
  console.log("Local multi-file edit, read-only context, exact patch, export, acceptance and restart passed")
} finally {
  if (dirname(scratch) === root && basename(scratch).startsWith("harness-project-test-"))
    await rm(scratch, { recursive: true, maxRetries: 4, retryDelay: 250 })
}
