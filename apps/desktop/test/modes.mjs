// Real Electron + local Rust stdio. Only native file pickers and user decisions are simulated.
import { _electron } from "playwright-core"
import { createRequire } from "node:module"
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises"
import { tmpdir } from "node:os"
import { basename, dirname, join, resolve } from "node:path"
import assert from "node:assert/strict"

const require = createRequire(import.meta.url)
const root = resolve(tmpdir())
const scratch = await mkdtemp(join(root, "harness-modes-"))
const profile = join(scratch, "profile")
const project = join(scratch, "sample")
const base = join(scratch, "price.ts")
const candidate = join(scratch, "candidate.ts")
const patch = join(scratch, "price.patch")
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
      dialog.showSaveDialog = async () => ({ canceled: false, filePath: paths.patch })
      dialog.showMessageBox = async (_window, options) => ({
        response: options.defaultId === 0 && options.title === "任务验收" &&
          options.detail.includes("SHA-256") ? 1 : 0,
      })
      return app.getPath("userData")
    }, { base, candidate, patch, project })
    assert.equal(resolve(store), profile)
    await p.getByRole("button", { name: "无限画布", exact: true }).click()
    await p.getByText("已保存", { exact: true }).waitFor()
    await test(p, (name) => button(p, name).click(), () => app.evaluate(() => globalThis.directoryPicks))
    assert.deepEqual(errors, [])
  } finally {
    await app.close()
  }
}

try {
  await writeFile(base, before)
  await writeFile(candidate, after)
  await session(async (p, click) => {
    const preview = p.getByRole("dialog", { name: "任务预览" })
    const result = p.getByRole("dialog", { name: "资料预览" })
    const submit = async () => {
      await click("预览任务")
      await preview.waitFor()
      await click("确认提交")
      await result.waitFor()
    }
    await click("导入资料")
    await p.locator(".pick").nth(1).waitFor()
    await click("Coding")
    await click("设为画布默认")
    await button(p, "已设为画布默认").waitFor()
    await p.getByLabel("任务标题").fill("检查两个版本")
    await submit()
    await p.locator(".viewer pre").filter({ hasText: "L1" }).waitFor()
    await click("不采用")
    await result.waitFor({ state: "hidden" })
    await click("生成补丁")
    await p.getByLabel("任务标题").fill("价格变更")
    await click("交换版本")
    await click("预览任务")
    assert.match(await preview.innerText(), /candidate.ts[\s\S]+price.ts/)
    await click("返回编辑")
    await click("交换版本")
    await submit()
    await p.locator(".patch-row.add").filter({ hasText: "+export const price = 3" }).waitFor()
    assert.match(await result.innerText(), /测试未运行/)
    await click("导出")
    await p.getByText("已导出新文件", { exact: true }).waitFor()
    assert.equal(await readFile(patch, "utf8"),
      "--- a/price.ts\n+++ b/price.ts\n@@ -1,2 +1,1 @@\n-// TODO round\n-export const price = 2.99\n+export const price = 3\n")
    await click("验收通过")
    await result.waitFor({ state: "hidden" })
    await p.getByLabel("要求测试通过").check()
    await p.getByLabel("任务标题").fill("需要回归")
    await submit()
    assert.match(await result.innerText(), /等待验证/)
    assert.equal(await button(result, "验收通过").count(), 0)
    await p.keyboard.press("Escape")
    await click("清空")
    await click("Work")
    await click("覆盖报告")
    await p.getByLabel("引用前置成果").selectOption({ index: 1 })
    await p.getByLabel("任务标题").fill("变更依据")
    await submit()
    await p.locator(".viewer pre").filter({ hasText: "正文覆盖 1/1" }).waitFor()
    await click("验收通过")
    await result.waitFor({ state: "hidden" })
    await click("任务中心")
    const jobs = p.locator(".unified-center .ct-line")
    await jobs.nth(3).waitFor()
    assert.equal(await jobs.count(), 4)
    await p.getByLabel("任务状态或工作方式").selectOption("work")
    assert.equal(await jobs.count(), 1)
    await jobs.getByText("变更依据", { exact: true }).waitFor()
  })
  await mkdir(join(project, "src"), { recursive: true })
  await writeFile(join(project, "main.ts"), "export const main = 1\n")
  await writeFile(join(project, "src", "subtotal.ts"), "export const bodyOnlyMarker = 2\n")
  await session(async (p, click, directoryPicks) => {
    assert.equal(await button(p, "Coding").getAttribute("aria-pressed"), "true")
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

    await click("项目工作区")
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
    await click("任务中心")
    const jobs = p.locator(".unified-center .ct-line")
    await jobs.nth(3).waitFor()
    assert.equal(await jobs.count(), 4)
    await jobs.getByText("价格变更", { exact: true }).click()
    await p.getByRole("button", { name: /查看成果/ }).click()
    const result = p.getByRole("dialog", { name: "资料预览" })
    await button(result, "撤回验收").click()
    await result.waitFor({ state: "hidden" })
    await click("全部任务")
    await jobs.filter({ hasText: "变更依据" }).getByText("前置失效", { exact: true }).waitFor()
  })
  assert.equal(await readFile(base, "utf8"), before)
  assert.equal(await readFile(candidate, "utf8"), after)
  console.log("Work/Coding preview, export, gates, evidence, restart and dependent revocation passed")
} finally {
  if (dirname(scratch) === root && basename(scratch).startsWith("harness-modes-"))
    await rm(scratch, { recursive: true, maxRetries: 4, retryDelay: 250 })
}
