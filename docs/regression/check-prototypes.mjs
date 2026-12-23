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
  for (const test of [language, members, connections, exportView]) {
    await test()
    assert.deepEqual(errors, [])
    console.log(test.name + " OK")
  }
} finally {
  await browser.close()
}
