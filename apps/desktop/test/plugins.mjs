// Exercise the actual isolated bridge, storage and package. The profile contains test data only.
import { _electron } from "playwright-core"
import { createRequire } from "node:module"
import { mkdtemp, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { basename, dirname, join, resolve } from "node:path"
import assert from "node:assert/strict"

const root = resolve(tmpdir())
const scratch = await mkdtemp(join(root, "agent-plugins-"))
const profile = join(scratch, "profile")
const button = (p, name) => p.getByRole("button", { name, exact: true })
const command = (p, cmd) => p.evaluate((cmd) => window.harness.command(cmd), cmd)
const state = (p) => command(p, { op: "state" })
const find = (p) => p.evaluate(() => window.harness.toolSearch(1, "work", "查重"))

async function session(run) {
  const app = await _electron.launch({
    executablePath: process.argv[2]
      ? resolve(process.argv[2])
      : createRequire(import.meta.url)("electron"),
    args: [...(process.argv[2] ? [] : ["."]), "--user-data-dir=" + profile, "--disable-gpu"],
    timeout: 20000,
  })
  try {
    const p = await app.firstWindow()
    p.setDefaultTimeout(8000)
    const errors = []
    p.on("pageerror", (e) => errors.push(e.message))
    p.on("request", (r) => {
      if (/^(https?|wss?):/.test(r.url())) errors.push("external request")
    })
    assert.equal(resolve(await app.evaluate(({ app }) => app.getPath("userData"))), profile)
    await p.getByRole("button", { name: "无限画布", exact: true }).click()
    await p.getByText("已保存", { exact: true }).waitFor()
    await button(p, "Mini App").click()
    // The centered column and the gutters must share the same theme surface.
    assert.ok(await p.locator(".workspace > .plugin-center").evaluate(panel =>
      getComputedStyle(panel).backgroundColor === getComputedStyle(panel.parentElement).backgroundColor
    ))
    await run(p)
    assert.deepEqual(errors, [])
  } finally {
    await app.close()
  }
}
try {
  let binding, job
  await session(async (p) => {
    const base = await state(p)
    assert.equal(base.plugins.items.length, 2)
    assert.equal(base.plugins.items[1].card.runtime, "wasm")
    await button(p, "停用排版海报").click()
    await button(p, "启用排版海报").waitFor()
    assert.ok(await button(p, "制作海报").isDisabled())
    assert.deepEqual(await p.evaluate(() => window.harness.toolSearch(1, "work", "海报")), [])
    assert.equal((await find(p)).length, 1)
    await button(p, "启用排版海报").click()
    await button(p, "停用排版海报").waitFor()
    assert.doesNotMatch(JSON.stringify(base.plugins), /additionalProperties|SKILL|schemas\//)
    await p.getByLabel("查找工具").fill("查重")
    const row = p.locator(".plugin-tool")
    await row.waitFor()
    await row.getByRole("button").click()
    await p.getByText("asset.metadata.selected", { exact: true }).waitFor()
    await p.getByText("输入输出约束与包摘要").click()
    assert.match(await row.locator("pre").innerText(), /additionalProperties/)
    assert.equal(await p.evaluate(() => document.documentElement.scrollWidth > innerWidth), false)
    await button(p, "Coding").click()
    await p.getByText("没有匹配的已启用工具").waitFor()
    assert.equal(await row.count(), 0)
    assert.deepEqual(await p.evaluate(() => window.harness.toolSearch(1, "coding", "")), [])
    await button(p, "Work").click()
    await row.waitFor()
    binding = (await find(p))[0].binding
    await assert.rejects(command(p, { op: "plugin_exec", handler: "inspect" }))
    await assert.rejects(command(p, { op: "app", enabled: false }))
    await assert.rejects(
      command(p, {
        op: "run",
        kind: "inspect",
        key: "invalid-key",
        board: 1,
        revision: 1,
        title: "report",
        inputs: [1],
      }),
    )
    await assert.rejects(p.evaluate(() => window.harness.progress("nonexistent")))
    const cmd = {
      op: "inspect_selection",
      binding,
      key: "proof-operation",
      inputs: [1, 2],
      title: "资料核对",
    }
    const result = await command(p, cmd)
    job = result.jobs[0]
    assert.deepEqual(job.plugin, binding)
    assert.equal((await command(p, cmd)).result, result.result)
    await button(p, "停用").click()
    await button(p, "启用").waitFor()
    assert.deepEqual(await find(p), [])
    await assert.rejects(p.evaluate((b) => window.harness.toolDescribe(b), binding))
    assert.deepEqual((await command(p, cmd)).jobs, [job])
    assert.ok(await button(p, "在画布中使用").isDisabled())
  })
  await session(async (p) => {
    await button(p, "启用").waitFor()
    const s = await state(p)
    assert.equal(s.inspect, false)
    assert.deepEqual(s.jobs, [job])
    const raw = await p.evaluate((id) => window.harness.read(id), job.output)
    assert.match(Buffer.from(raw, "base64").toString("utf8"), /2 个版本/)
    await button(p, "启用").click()
    await button(p, "停用").waitFor()
    assert.notEqual((await find(p))[0].binding.revision, binding.revision)
    await assert.rejects(p.evaluate((b) => window.harness.toolDescribe(b), binding))
  })
  console.log("Plugin discovery, capability boundaries, idempotency, receipts and restart passed")
} finally {
  if (dirname(scratch) === root && basename(scratch).startsWith("agent-plugins-"))
    await rm(scratch, { recursive: true, maxRetries: 4, retryDelay: 250 })
}
