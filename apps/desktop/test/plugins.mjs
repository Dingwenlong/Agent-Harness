// Exercise the actual isolated bridge, storage and package. The profile contains test data only.
import { _electron } from "playwright-core"
import { createRequire } from "node:module"
import { mkdtemp, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { basename, dirname, join, resolve } from "node:path"
import assert from "node:assert/strict"
import { initializeDesktopProfile } from "./runtimeFixture.mjs"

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
    await p.locator(".ct-composer textarea:enabled").waitFor()
    assert.equal(await p.locator("nav").getByText("Mini App", {exact:true}).count(), 0)
    await button(p, "扩展中心").click()
    const tabs = p.getByRole("tablist", {name:"扩展分类"})
    await tabs.waitFor()
    assert.deepEqual(await tabs.getByRole("tab").allTextContents(), ["插件", "技能", "迷你应用", "小工具"])
    const pluginsTab = tabs.getByRole("tab", {name:"插件", exact:true})
    const skillTab = tabs.getByRole("tab", {name:"技能", exact:true})
    const mini = tabs.getByRole("tab", {name:"迷你应用", exact:true})
    assert.equal(await pluginsTab.getAttribute("aria-selected"), "true")
    await p.getByText("尚未导入插件", {exact:true}).waitFor()
    await pluginsTab.press("ArrowRight")
    await p.getByRole("tabpanel", {name:"技能", exact:true}).waitFor()
    assert.equal(await skillTab.getAttribute("aria-selected"), "true")
    await p.getByText("尚未导入技能", {exact:true}).waitFor()
    await skillTab.press("ArrowRight")
    await p.getByRole("tabpanel", {name:"迷你应用", exact:true}).waitFor()
    assert.equal(await mini.getAttribute("aria-selected"), "true")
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
  await initializeDesktopProfile(scratch, profile)
  let binding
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
    await p.getByLabel("查找迷你应用").fill("查重")
    const row = p.locator(".plugin-tool")
    await row.waitFor()
    await row.getByRole("button").click()
    await p.getByText("开发者信息（工具标识、参数格式与校验摘要）").click()
    await p.getByText("asset.metadata.selected", { exact: true }).waitFor()
    assert.match(await row.locator("pre").innerText(), /additionalProperties/)
    assert.equal(await p.evaluate(() => document.documentElement.scrollWidth > innerWidth), false)
    await button(p, "代码检查").click()
    await p.getByText("没有匹配的已启用迷你应用").waitFor()
    assert.equal(await row.count(), 0)
    assert.deepEqual(await p.evaluate(() => window.harness.toolSearch(1, "coding", "")), [])
    await button(p, "文档与整理").click()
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
    await assert.rejects(command(p, cmd), /新建任务/)
    assert.deepEqual((await state(p)).jobs, [])
    await button(p, "停用").click()
    await button(p, "启用").waitFor()
    assert.deepEqual(await find(p), [])
    await assert.rejects(p.evaluate((b) => window.harness.toolDescribe(b), binding))
    await assert.rejects(command(p, cmd), /新建任务/)
    assert.ok(await button(p, "在画布中使用").isDisabled())
  })
  await session(async (p) => {
    await button(p, "启用").waitFor()
    const s = await state(p)
    assert.equal(s.inspect, false)
    assert.deepEqual(s.jobs, [])
    await button(p, "启用").click()
    await button(p, "停用").waitFor()
    assert.notEqual((await find(p))[0].binding.revision, binding.revision)
    await assert.rejects(p.evaluate((b) => window.harness.toolDescribe(b), binding))
  })
  console.log("Plugin discovery, capability boundaries, submission fence and restart passed")
} finally {
  if (dirname(scratch) === root && basename(scratch).startsWith("agent-plugins-"))
    await rm(scratch, { recursive: true, maxRetries: 4, retryDelay: 250 })
}
