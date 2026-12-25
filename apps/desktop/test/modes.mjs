// Real Electron + local Rust stdio. Only native file pickers and user decisions are simulated.
import { _electron } from "playwright-core"
import { openCurrentBoard } from "./boardNavigation.mjs"
import { createRequire } from "node:module"
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises"
import { tmpdir } from "node:os"
import { basename, dirname, join, resolve } from "node:path"
import assert from "node:assert/strict"
import { initializeDesktopProfile } from "./runtimeFixture.mjs"

const require = createRequire(import.meta.url)
const root = resolve(tmpdir())
const scratch = await mkdtemp(join(root, "harness-modes-"))
const profile = join(scratch, "profile")
const project = join(scratch, "sample")
const base = join(scratch, "price.ts")
const candidate = join(scratch, "candidate.ts")
const before = "// TODO round\nexport const price = 2.99\n"
const after = "export const price = 3\n"
const errors = []
const button = (p, name) => p.getByRole("button", { name, exact: true })
async function session(test) {
  const app = await _electron.launch({
    executablePath: process.argv[2] ? resolve(process.argv[2]) : require("electron"),
    args: [...(process.argv[2] ? [] : ["."]), "--user-data-dir=" + profile, "--disable-gpu"],
    timeout: 20000,
  })
  try {
    const p = await app.firstWindow({ timeout: 12000 })
    p.setDefaultTimeout(7000)
    p.on("pageerror", (e) => errors.push(e.message))
    p.on("request", (r) => { if (/^https?:/.test(r.url())) errors.push("external request") })
    const store = await app.evaluate(({ app, dialog, BrowserWindow }, paths) => {
      BrowserWindow.getAllWindows()[0].setContentSize(1360, 830)
      globalThis.directoryPicks = 0
      dialog.showOpenDialog = async (_win, options) => {
        if (options.properties?.includes("openDirectory")) {
          globalThis.directoryPicks++
          return { canceled: false, filePaths: [paths.project] }
        }
        return { canceled: false, filePaths: [paths.base, paths.candidate] }
      }
      return app.getPath("userData")
    }, { base, candidate, project })
    assert.equal(resolve(store), profile)
    await openCurrentBoard(p)
    await test(p, (name) => button(p, name).click(), () => app.evaluate(() => globalThis.directoryPicks))
    assert.deepEqual(errors, [])
  } finally {
    await app.close()
  }
}

try {
  await initializeDesktopProfile(scratch, profile)
  await writeFile(base, before)
  await writeFile(candidate, after)
  await session(async (p, click) => {
    await click("导入资料")
    const files=p.locator(".picked p")
    await files.nth(1).waitFor()
    assert.match(await files.first().innerText(), /price\.ts/)
    await click("交换顺序")
    assert.match(await files.first().innerText(), /candidate\.ts/)
    await click("对比两个版本")
    assert.equal(await p.getByLabel("画布任务目标").inputValue(), "对比两个版本")
    assert.deepEqual((await p.evaluate(()=>window.harness.command({op:"state"}))).mode_tasks, [])
  })
  await mkdir(join(project, "src"), { recursive: true })
  await writeFile(join(project, "main.ts"), "export const main = 1\n")
  await writeFile(join(project, "src", "subtotal.ts"), "export const bodyOnlyMarker = 2\n")
  await session(async (p, click, directoryPicks) => {
    assert.equal(await p.getByLabel("画布任务目标").inputValue(),"")
    const finder = p.getByRole("dialog", { name: "全局搜索" })
    const field = finder.getByRole("combobox", { name: "搜索目标" })
    const empty = finder.getByText("没有匹配的内容", { exact: true })
    const assetIds = () => p.evaluate(async () => (await window.harness.command({ op: "state" })).assets.map(a => a.id))
    const beforeSearch = await assetIds()
    await p.keyboard.press("Control+k")
    await field.fill("type:源码 ext:ts")
    await empty.waitFor()
    assert.equal(await directoryPicks(), 0)
    await p.keyboard.press("Escape")

    await click("更多")
    await click("浏览项目源码目录")
    await click("选择项目目录")
    const browser = p.getByRole("dialog", { name: "项目工作区" })
    await browser.locator('button[data-hit="src/subtotal.ts"]').waitFor()
    await click("关闭项目工作区")
    // The authorized snapshot is fixed. A later file and body-only terms stay out.
    await writeFile(join(project, "later.ts"), "export const later = 3\n")
    await p.keyboard.press("Control+k")
    await field.fill("type:源码 ext:ts")
    const hit = finder.getByRole("option").filter({ hasText: "subtotal.ts" })
    await hit.waitFor()
    assert.equal(await finder.getByRole("option").count(), 2)
    assert.ok(!(await finder.innerText()).includes(scratch))
    assert.doesNotMatch(await finder.innerText(), /bodyOnlyMarker|later\.ts/)
    await field.fill("type:源码 bodyOnlyMarker")
    await empty.waitFor()
    await field.fill("type:源码 ext:ts path:src/subtotal.ts")
    await hit.click()
    await browser.locator(".index-preview").getByText("src/subtotal.ts", { exact: true }).waitFor()
    assert.equal(await browser.getByLabel("文件用途").inputValue(), "other")
    assert.ok(await button(browser, "带入 AI 改代码").isDisabled())
    assert.deepEqual(await assetIds(), beforeSearch)
    assert.equal(await directoryPicks(), 1)
    // Large folders stay keyboard-accessible without mounting every match.
    await Promise.all(Array.from({ length: 63 }, (_, i) =>
      writeFile(join(project, "src", "entry-" + i + ".js"), "export default " + i + "\n")))
    await click("重新索引")
    await browser.getByText(/已索引 66 份/).waitFor()
    await click("关闭项目工作区")
    await p.keyboard.press("Control+k")
    await field.fill("src\\*.js")
    const selected = finder.getByRole("option", { selected: true })
    await selected.waitFor()
    assert.equal(await finder.getByRole("option").count(), 60)
    await field.press("PageDown")
    assert.equal(await selected.getAttribute("aria-posinset"), "61")
    assert.equal(await finder.getByRole("option").count(), 3)
    await field.press("ArrowUp")
    assert.equal(await selected.getAttribute("aria-posinset"), "60")
    await p.keyboard.press("Escape")
    const state=await p.evaluate(()=>window.harness.command({op:"state"}))
    assert.deepEqual(state.mode_tasks, [])
    assert.deepEqual(state.jobs, [])
    assert.deepEqual(await assetIds(),beforeSearch)
  })
  assert.equal(await readFile(base, "utf8"), before)
  assert.equal(await readFile(candidate, "utf8"), after)
  console.log("Canvas version selection, scoped search, fixed snapshot and keyboard paging passed")
} finally {
  if (dirname(scratch) === root && basename(scratch).startsWith("harness-modes-"))
    await rm(scratch, { recursive: true, maxRetries: 4, retryDelay: 250 })
}
