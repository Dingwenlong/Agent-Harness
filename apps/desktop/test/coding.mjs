// Real Electron, daemon and bundled local models. Simulate only the native file and approval dialogs.
import { _electron } from "playwright-core"
import assert from "node:assert/strict"
import { createHash } from "node:crypto"
import { createRequire } from "node:module"
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises"
import { tmpdir } from "node:os"
import { basename, dirname, join, resolve } from "node:path"

const require = createRequire(import.meta.url)
const root = resolve(tmpdir())
const scratch = await mkdtemp(join(root, "harness-coding-"))
const profile = join(scratch, "profile")
const source = join(scratch, "price.ts")
const before = "export const price = 2;\n"
const expectedDiff = "--- a/price.ts\n+++ b/price.ts\n@@ -1,1 +1,1 @@\n-export const price = 2;\n+export const price = 3;\n"
const expectedHash = createHash("sha256").update(expectedDiff).digest("hex")
const goal = "把常量 price 的值从 2 改为 3，保留 export、变量名和分号。"
const fragment = "price = 3"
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
    p.setDefaultTimeout(7000)
    p.on("pageerror", (e) => errors.push(e.message))
    p.on("request", (r) => {
      if (/^https?:/.test(r.url())) errors.push("external request")
    })
    const path = await app.evaluate(({ app, BrowserWindow, dialog }, { file, hash }) => {
      BrowserWindow.getAllWindows()[0].setContentSize(1360, 830)
      dialog.showOpenDialog = async () => ({ canceled: false, filePaths: [file] })
      dialog.showMessageBox = async (_win, options) => ({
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
    }, { file: source, hash: expectedHash })
    assert.equal(resolve(path), profile)
    await p.getByRole("button", { name: "无限画布", exact: true }).click()
    await p.getByText("已保存", { exact: true }).waitFor()
    await test(p)
    assert.deepEqual(errors, [])
    assert.equal(await readFile(source, "utf8"), before)
  } finally {
    await app.close()
  }
}

async function start(p) {
  await button(p, "AI 改代码").click()
  const dialog = p.getByRole("dialog", { name: "AI 改代码" })
  assert.equal(await dialog.getByLabel("源码基线").textContent(), before)
  await dialog.getByLabel("修改要求").fill(goal)
  // Commas inside one fragment must not count as multiple requirements.
  await dialog.getByLabel("必含代码片段").fill("f(1, 2, 3, 4)")
  assert.ok(await button(dialog, "开始修改").isEnabled())
  await dialog.getByLabel("必含代码片段").fill(fragment)
  await button(dialog, "开始修改").click()
  await button(p, "停止任务").waitFor()
}

try {
  await writeFile(source, before)
  await session(async (p) => {
    assert.equal((await state(p)).modelsReady, true, "Both bundled local models are required")
    await button(p, "Coding").click()
    await button(p, "AI 改代码").click()
    const dialog = p.getByRole("dialog", { name: "AI 改代码" })
    await dialog.getByLabel("修改要求").fill(goal)
    assert.ok(await button(dialog, "开始修改").isDisabled())
    assert.match(await dialog.innerText(), /只选中一份源码或笔记/)
    await button(dialog, "取消").click()
    await button(p, "导入资料").click()
    await p.locator(".pick").waitFor()
    await start(p)
    await button(p, "停止任务").click()
    await p.locator(".ai-card").getByText("已停止", { exact: true }).waitFor({ timeout: 15000 })
    const cancelled = await state(p)
    assert.equal(cancelled.runs.length, 1)
    assert.equal(cancelled.runs[0].coding, true)
    assert.equal(cancelled.runs[0].state, "cancelled")
    assert.equal(cancelled.runs[0].mode_task, null)
    assert.equal(cancelled.mode_tasks.length, 0)
    assert.ok(!cancelled.assets.some((a) => a.origin === "output"))

    await button(p, "无限画布").click()
    await start(p)
    await button(p, "停止任务").waitFor({ state: "hidden", timeout: 300000 })
    const snapshot = await state(p)
    const run = snapshot.runs.find((r) => r.state === "delivered")
    assert.ok(run?.coding, await p.locator(".tasks").innerText())
    assert.equal(run.task.goal, goal)
    assert.deepEqual(run.task.required, [fragment])
    assert.deepEqual(run.task.inputs, [snapshot.assets.find((a) => a.name === "price.ts").id])
    assert.equal(run.job, null)
    assert.ok(run.progress.plan)
    assert.ok(run.progress.calls >= 4)
    assert.equal(run.progress.history.at(-1).disposition, "approve")
    assert.equal(run.progress.history.at(-1).failures, 0)
    assert.equal(snapshot.jobs.length, 0)
    assert.equal(snapshot.mode_tasks.length, 1)
    const task = snapshot.mode_tasks[0]
    assert.equal(task.id, run.mode_task)
    assert.equal(task.task_mode, "coding")
    assert.equal(task.action, "patch")
    assert.equal(task.outcome, "pending")
    assert.equal(task.hash, expectedHash)
    assert.deepEqual(task.inputs, run.task.inputs)
    assert.equal(task.added, 1)
    assert.equal(task.removed, 1)

    const job = p.locator(".mode-job")
    assert.match(await job.locator(".ai-line").innerText(), /已通过模型审查/)
    await job.locator(".ai-details summary").click()
    const round = job.locator(".ai-round").last()
    await round.waitFor()
    assert.equal(await round.locator(".bad").count(), 0)
    assert.ok((await round.locator(".ok").count()) > 0)
    assert.match(await round.innerText(), /price = 3/)
    await button(job, "查看成果").click()
    const result = p.getByRole("dialog", { name: "资料预览" })
    await result.locator(".patch-row.add").waitFor()
    assert.match(await result.innerText(), /测试未运行/)
    assert.equal((await result.locator(".patch-row code").allTextContents()).join("\n"), expectedDiff)
    await button(result, "验收通过").click()
    await result.waitFor({ state: "hidden" })
    await job.getByText("已验收", { exact: true }).waitFor()
  })
  await session(async (p) => {
    await button(p, "任务中心").click()
    await p.getByLabel("工作方式筛选").selectOption("coding")
    await p.locator(".mode-job").getByText("已验收", { exact: true }).waitFor()
    const saved = await state(p)
    assert.deepEqual(saved.runs.map((r) => r.state).sort(), ["cancelled", "delivered"])
    assert.equal(saved.mode_tasks.length, 1)
    assert.equal(saved.mode_tasks[0].outcome, "accepted")
    assert.equal(saved.mode_tasks[0].hash, expectedHash)
    assert.equal(saved.runs.find((r) => r.state === "delivered").mode_task, saved.mode_tasks[0].id)
  })
  console.log("Real local coding, cancellation, review, exact diff, manual acceptance and restart passed")
} finally {
  if (dirname(scratch) === root && basename(scratch).startsWith("harness-coding-"))
    await rm(scratch, { recursive: true, maxRetries: 4, retryDelay: 250 })
}
