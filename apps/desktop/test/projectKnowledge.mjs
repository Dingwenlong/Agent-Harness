// Exercise the actual Electron worker, native project session and Studio store.
// Only the OS dialogs use synthetic choices, under a fresh temporary profile.
import assert from "node:assert/strict"
import { initializeDesktopProfile } from "./runtimeFixture.mjs"
import { createHash } from "node:crypto"
import { copyFile, cp, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import { _electron } from "playwright-core"
import { utils, write } from "@e965/xlsx"

const scratch = await mkdtemp(join(tmpdir(), "centaurus-project-knowledge-"))
const workbook = utils.book_new()
utils.book_append_sheet(workbook, utils.aoa_to_sheet([["地点","限额"],["北京","500 元"]]), "差旅")
const bytes = Buffer.from(write(workbook, { bookType: "xlsx", type: "buffer" }))
const filename = "报销标准.xlsx"
const input = join(scratch, filename), exported = join(scratch, "副本.xlsx")
const packaged = process.argv[2] === "--daemon" ? undefined : process.argv[2]
const desktop = process.argv[2] === "--daemon" ? join(scratch, "apps", "desktop") : "."

async function test(attachmentFirst) {
  const profile = join(scratch, attachmentFirst ? "file-first" : "goal-first")
  await initializeDesktopProfile(scratch, profile)
  await writeFile(input, bytes)
  const app = await _electron.launch({
    executablePath: packaged ? resolve(packaged) : createRequire(import.meta.url)("electron"),
    args: [...(packaged ? [] : [desktop]), "--user-data-dir=" + profile, "--disable-gpu"],
  })
  try {
    const page = await app.firstWindow()
    page.setDefaultTimeout(12000)
    const errors = []
    page.on("pageerror", error => errors.push(error.message))
    page.on("request", request => { if (/^https?:|^wss?:/.test(request.url())) errors.push("unexpected network request") })
    const actual = await app.evaluate(({ app, dialog }, { input, exported }) => {
      app.decisions = []
      dialog.showOpenDialog = async () => ({ canceled: false, filePaths: [input] })
      dialog.showSaveDialog = async () => ({ canceled: false, filePath: exported })
      dialog.showMessageBox = async (_, options) => {
        app.decisions.push(options)
        return { response: app.decisions.length === 2 && options.buttons[1] === "保存并前往资料库" ? 1 : 0 }
      }
      return app.getPath("userData")
    }, { input, exported })
    assert.equal(resolve(actual), profile)
    const click = name => page.getByRole("button", { name, exact: true }).click()
    const goal = page.getByLabel("任务目标", { exact: true })
    await goal.waitFor()
    if (attachmentFirst) {
      await click("添加项目")
      await page.getByLabel("项目名称",{exact:true}).fill("资料项目")
      await click("创建项目")
      await page.getByRole("button",{name:"项目 · 资料项目",exact:true}).waitFor()
    }
    const request = attachmentFirst ? "请把这份文件存入知识笔记" : "帮我把这份文件整理成知识，存入项目知识库"
    if (!attachmentFirst) await goal.fill(request)
    await click("添加资料")
    await page.locator(".ct-attachments").getByText(filename, { exact: true }).waitFor()
    await writeFile(input, "changed after selection")
    if (attachmentFirst) await goal.fill(request)
    await click("发送")
    await page.getByText("已取消导入，附件仍保留在会话中。", { exact: true }).waitFor()
    assert.equal(await page.evaluate(() => window.harness.hasStudio()), false)
    await click("前往资料库提炼")
    await page.locator(".kh-picked").getByText(filename + " · v1", { exact: true }).waitFor()
    const decisions = await app.evaluate(({ app }) => app.decisions)
    assert.equal(decisions.length, 2)
    assert.ok(decisions.every(p => p.defaultId === 0 && p.cancelId === 0 && p.detail.includes(filename) && !p.detail.includes(input)))
    const { home: defaultSpace, spaces, tasks } = await page.evaluate(() => window.harness.projects.list())
    const home = attachmentFirst ? spaces.find(p=>p.name==="资料项目").id : defaultSpace
    assert.equal(tasks.length, 0)
    assert.equal(await page.getByLabel("知识适用范围").inputValue(), home)
    assert.deepEqual(await page.evaluate(scope => window.harness.library.list(scope), home), [])
    const state = await page.evaluate(() => window.harness.command({ op: "state" }))
    const docs = state.assets.filter(a => a.name === filename)
    assert.equal(docs.length, 1)
    const [asset] = docs
    assert.equal(asset.space ?? defaultSpace, home)
    assert.equal(asset.original_hash, createHash("sha256").update(bytes).digest("hex"))
    const raw = await page.evaluate(id => window.harness.read(id), asset.id)
    assert.match(Buffer.from(raw, "base64").toString(), /【差旅 A2:B2】地点=北京 \| 限额=500 元/)
    if (attachmentFirst) {
      assert.equal(await page.evaluate(id => window.harness.exportFile(id), asset.id), true)
      assert.deepEqual(await readFile(exported), bytes)
    }
    // Leaving Studio must not briefly remount the files page. Its outcome
    // query would contend with releasing the previous project session.
    const sessions = () => page.evaluate(space => window.harness.projects.sessions(space, false), home)
    const previous = (await sessions()).entries.map(row => row.id)
    assert.ok(previous.length)
    await click("资料库")
    await page.locator(".ao-catalog").waitFor()
    await page.getByRole("tab",{name:"知识笔记"}).click()
    await page.getByRole("tabpanel", { name: "知识笔记", exact: true }).waitFor()
    await click(attachmentFirst ? "新对话" : "新对话 · 个人项目")
    await page.locator("#left-navigation:not([inert])").waitFor()
    assert.deepEqual(await page.getByRole("alert").allTextContents(), [])
    assert.equal(await goal.inputValue(), "")
    assert.equal(await page.locator(".ct-attachments").count(), 0)
    assert.deepEqual((await sessions()).entries.map(row => row.id), previous)
    await page.getByRole("button", { name: /^打开会话 · / }).first().click()
    await page.getByText(request, { exact: true }).waitFor()
    await page.locator(".ct-attachments").getByText(filename, { exact: true }).waitFor()
    assert.deepEqual(errors, [])
  } finally {
    await app.close()
  }
}
try {
  if (process.argv[2] === "--daemon") {
    // Allow an isolated Cargo target without replacing a running dev build.
    const release = join(scratch, "target", "release")
    await mkdir(release, { recursive: true })
    await cp("dist", join(desktop, "dist"), { recursive: true })
    await copyFile("package.json", join(desktop, "package.json"))
    await copyFile(process.argv[3], join(release, "agent-daemon.exe"))
  }
  await test(true)
  await test(false)
  console.log("Project knowledge import, original export, new chat navigation and session restoration passed")
} finally {
  await rm(scratch, { recursive: true, force: true, maxRetries: 4, retryDelay: 200 })
}
