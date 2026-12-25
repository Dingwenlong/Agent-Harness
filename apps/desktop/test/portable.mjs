import { _electron } from "playwright-core"
import { openCurrentBoard } from "./boardNavigation.mjs"
import { createRequire } from "node:module"
import { mkdtemp, mkdir, rm, writeFile, readFile, symlink, cp } from "node:fs/promises"
import { tmpdir } from "node:os"
import { basename, dirname, join, resolve } from "node:path"
import assert from "node:assert/strict"
import { initializeDesktopProfile } from "./runtimeFixture.mjs"

const root = resolve(tmpdir())
const scratch = await mkdtemp(join(root, "agent-portable-"))
const profile = join(scratch, "profile")
const sample = join(scratch, "example")
const inbox = join(scratch, "incoming")
const example = process.argv[2]
  ? join(dirname(resolve(process.argv[2])), "examples", "portable")
  : resolve("examples/portable")
const click = (p, name) => p.getByRole("button", { name, exact: true }).click()
const state = (p) => p.evaluate(() => window.harness.command({ op: "state" }))
async function session(check) {
  const app = await _electron.launch({
    executablePath: process.argv[2]
      ? resolve(process.argv[2])
      : createRequire(import.meta.url)("electron"),
    args: [...(process.argv[2] ? [] : ["."]), "--user-data-dir=" + profile, "--disable-gpu"],
    timeout: 30000,
  })
  try {
    const p = await app.firstWindow()
    p.setDefaultTimeout(8000)
    const errors = []
    p.on("pageerror", (e) => errors.push(e.message))
    p.on("request", (r) => {
      if (/^(https?|wss?):/.test(r.url())) errors.push("external request")
    })
    assert.equal(resolve(await app.evaluate(({ app }, home) => {
      app.setPath("home", home)
      return app.getPath("userData")
    }, scratch)), profile)
    const choose = (path, consent = true) =>
      app.evaluate(
        ({ dialog }, { path, consent }) => {
          globalThis.nativePrompts = 0
          dialog.showOpenDialog = async () => {
            globalThis.nativePrompts++
            return { canceled: !path, filePaths: path ? [path] : [] }
          }
          dialog.showMessageBox = async () => {
            globalThis.nativePrompts++
            return { response: consent ? 1 : 0, checkboxChecked: false }
          }
        },
        { path, consent },
      )
    await openCurrentBoard(p)
    await check(p, choose, () => app.evaluate(() => globalThis.nativePrompts))
    assert.deepEqual(errors, [])
  } finally {
    await app.close()
  }
}
const preview = (p) => p.evaluate(() => window.harness.previewBundle(1, "folder"))
const list = (p) => p.evaluate(() => window.harness.listBundles(1))
const invoke = (p, token) => p.evaluate((token) => window.harness.saveBundle(token), token)
try {
  await initializeDesktopProfile(scratch, profile)
  await cp(example, sample, { recursive: true })
  await mkdir(inbox)
  const meta = join(sample, "plugin.json")
  const manifest = JSON.parse(await readFile(meta, "utf8"))
  const skill = join(sample, "skills/review/SKILL.md")
  const original = await readFile(skill, "utf8")
  const put = async (data) => writeFile(meta, JSON.stringify(data))
  await session(async (p, choose, nativePrompts) => {
    await choose(sample)
    const review = await preview(p)
    assert.equal(review.bundle.files.length, 2)
    assert.equal((await list(p)).length, 0)
    await writeFile(skill, original + "\nmodified")
    await assert.rejects(invoke(p, review.token))
    assert.equal((await list(p)).length, 0)
    await writeFile(skill, original)
    await writeFile(meta, '{"name":"one","n\\u0061me":"two"}')
    await assert.rejects(preview(p))
    await put({ ...manifest, skills: "../outside" })
    await assert.rejects(preview(p))
    const legacy = join(sample, ".codex-plugin")
    await mkdir(legacy)
    await writeFile(join(legacy, "plugin.json"), JSON.stringify({ ...manifest, version: "9.0" }))
    await put(manifest)
    const conflict = await preview(p)
    assert.equal(conflict.blocked, true)
    await assert.rejects(invoke(p, conflict.token))
    await rm(meta)
    assert.equal((await preview(p)).bundle.origin, "legacy")
    await rm(join(legacy, "plugin.json"))
    await put({
      ...manifest,
      extensions: {
        "com.openai": {
          hooks: "./hooks.json",
          mcpServers: { example: { command: "untrusted", env: { KEY: "NEVER_SAVE_ME" } } },
        },
      },
    })
    await writeFile(join(sample, "entry.js"), 'throw new Error("MUST_NOT_EXECUTE")')
    const contained = await preview(p)
    assert.equal(contained.bundle.connections.length, 1)
    assert.doesNotMatch(JSON.stringify(contained), /NEVER_SAVE_ME|untrusted|MUST_NOT_EXECUTE/)
    assert.match(contained.notes.join(" "), /Hooks/)
    await writeFile(join(sample, "cordis.yml"), "entry: untrusted")
    const dsh = await preview(p)
    assert.equal(dsh.bundle.origin, "dsh")
    assert.equal(dsh.bundle.connections.length, 0)
    assert.doesNotMatch(JSON.stringify(dsh), /untrusted|NEVER_SAVE_ME/)
    await rm(join(sample, "cordis.yml"))
    const linked = join(sample, "skills", "alias")
    await symlink(inbox, linked, process.platform === "win32" ? "junction" : "dir")
    await assert.rejects(preview(p))
    await rm(linked)
    await choose(skill)
    const standalone = await p.evaluate(() => window.harness.previewBundle(1, "file"))
    assert.equal(standalone.bundle.files.length, 1)
    assert.doesNotMatch(standalone.bundle.files[0].body, /description:/)
    await choose(sample, false)
    assert.equal(await invoke(p, standalone.token), null)
    assert.equal((await list(p)).length, 0)
    await writeFile(join(sample, "skills/review/references/private.txt"), "token=SECRET_MUST_BE_DROPPED")
    await choose(sample)
    await click(p, "扩展中心")
    await p.getByRole("tab", { name: "插件", exact: true }).click()
    await click(p, "导入插件目录")
    await p.getByText("外部 MCP · 待配置，未连接", { exact: true }).waitFor()
    await click(p, "确认导入")
    const plugins = p.getByRole("region", {name:"插件"})
    await plugins.getByRole("listitem").first().waitFor()
    assert.equal(await plugins.getByRole("listitem").count(), 1)
    await click(plugins, "查看内容")
    await plugins.getByText("外部 MCP · 待配置，未连接", { exact: true }).waitFor()
    await p.getByRole("tab", { name: "技能", exact: true }).click()
    await p.getByRole("button", { name: "启用技能", exact: true }).waitFor()
    const skills = p.getByRole("region", {name:"技能"})
    assert.equal(await skills.getByRole("listitem").count(), 1)
    await click(skills, "查看技能")
    await skills.getByText("skills/review/SKILL.md", {exact:true}).waitFor()
    assert.equal(await skills.locator(".bundle-content > details > summary").filter({hasText:"references/"}).count(), 0)
    const row = (await list(p))[0]
    assert.equal(row.enabled, false)
    await assert.rejects(p.evaluate(() => window.harness.useSkill(1, 1, 1, 0)))
    await assert.rejects(p.evaluate(() => window.harness.command({ op: "portable_save", board: 1 })))
    await click(p, "启用技能")
    await p.getByRole("button", { name: "停用技能" }).waitFor()
    assert.equal((await list(p))[0].enabled, true)
    const boards = p.locator(".project-boards-head button[aria-expanded]")
    if (await boards.getAttribute("aria-expanded") !== "true") await boards.click()
    await click(p, "潮汐发布会 · 示例")
    if ((await state(p)).modelsReady) {
      await click(p, "多模型写作")
      await p.getByText("引用个人技能").click()
      await p.getByLabel("选择技能包").selectOption(String(row.id))
      await click(p, "插入到目标")
      await p.waitForFunction(() =>
        document.querySelector('[aria-label="交付目标"]').value.includes("验收证据"),
      )
      await click(p, "关闭写作")
    }
    await click(p, "收件提醒")
    await click(p, "打开收件箱")
    await p.getByRole("main", {name:"本地资料收件箱"}).waitFor()
    assert.equal(await p.getByRole("tablist").count(), 0)
    await writeFile(join(inbox, "review.md"), "first")
    await writeFile(join(inbox, "ignore.js"), "untrusted")
    await choose(inbox, false)
    await click(p, "连接本机文件夹")
    await p.getByText("review.md", { exact: true }).waitFor()
    const current = () => p.evaluate(() => window.harness.inboxStatus())
    const first = await current()
    assert.equal(first.watch, "manual")
    assert.equal(first.entries.length, 1)
    const beforeSearch = (await state(p)).assets.length
    const prompts = await nativePrompts()
    await click(p, "扩展中心")
    await p.keyboard.press("Control+k")
    const finder = p.getByRole("dialog", { name: "全局搜索" })
    const field = finder.getByRole("combobox", { name: "搜索目标" })
    await field.fill("type:收件箱")
    const hit = finder.getByRole("option").filter({ hasText: "review.md" })
    await hit.waitFor()
    assert.equal(await finder.getByRole("option").count(), 1)
    assert.ok(!(await finder.innerText()).includes(scratch))
    assert.doesNotMatch(await finder.innerText(), /ignore\.js|first/)
    await field.fill("type:收件箱 first")
    await finder.getByText("没有匹配的内容", { exact: true }).waitFor()
    await field.fill("type:收件箱 ext:md")
    await hit.click()
    await p.locator(".inbox-row:focus").filter({ hasText: "review.md" }).waitFor()
    assert.deepEqual(await current(), first)
    assert.equal((await state(p)).assets.length, beforeSearch)
    assert.equal(await nativePrompts(), prompts)
    await click(p, "开启监听")
    assert.equal((await current()).watch, "manual")
    await choose(inbox)
    await click(p, "开启监听")
    await p.getByRole("button", { name: "停止监听" }).waitFor()
    const base = (await state(p)).assets.length
    await writeFile(join(inbox, "review.md"), "second version")
    await p.getByText("文件夹有变化，刷新后查看最新版本。").waitFor()
    assert.equal((await state(p)).assets.length, base)
    await click(p, "扩展中心")
    await click(p, "收件提醒，有变化")
    assert.equal((await current()).session, first.session)
    await click(p, "打开收件箱")
    await p.getByText("文件夹有变化，刷新后查看最新版本。").waitFor()
    assert.equal((await current()).changed, true)
    await p.keyboard.press("Control+k")
    await field.fill("type:收件箱")
    await finder.getByText("收件箱已变化，请刷新后再搜索。").waitFor()
    assert.equal(await finder.getByRole("option").count(), 0)
    await p.keyboard.press("Escape")
    const stale = () =>
      p.evaluate((f) => window.harness.inboxImport(f.session, f.revision, f.entries[0].id), first)
    await assert.rejects(stale())
    await click(p, "停止监听")
    await click(p, "刷新列表")
    await p.waitForFunction(async () => !(await window.harness.inboxStatus()).changed)
    await assert.rejects(stale())
    await click(p, "导入资料库")
    await p.getByText("已导入 review.md", { exact: true }).waitFor()
    assert.equal((await state(p)).assets[0].excerpt, "second version")
    await click(p, "开启监听")
    await p.getByRole("button", { name: "停止监听" }).waitFor()
    await click(p, "收件提醒")
    await click(p, "断开收件箱")
    await p.getByRole("dialog", { name: "收件提醒" }).waitFor({ state: "hidden" })
    await p.waitForFunction(async () => !(await window.harness.inboxStatus()))
    assert.equal(await current(), null)
    await assert.rejects(p.evaluate((f) => window.harness.inboxAction(f.session, "watch"), first))
    await p.keyboard.press("Control+k")
    await field.fill("type:收件箱")
    await finder.getByText("没有匹配的内容", { exact: true }).waitFor()
    await p.keyboard.press("Escape")
    await click(p, "连接本机文件夹")
    await click(p, "开启监听")
    await p.getByRole("button", { name: "停止监听" }).waitFor()
    await click(p, "断开连接")
    await p.waitForFunction(async () => !(await window.harness.inboxStatus()))
    await click(p, "连接本机文件夹")
    await click(p, "开启监听")
    await p.getByRole("button", { name: "停止监听" }).waitFor()
    await click(p, "新建画布 · 个人项目")
    await p.getByPlaceholder("画布名称").fill("新画布")
    await click(p, "保存")
    await p.waitForFunction(async () => !(await window.harness.inboxStatus()))
    const shared = await p.evaluate(() => window.harness.listBundles(2))
    assert.equal(shared.length, 1)
    assert.equal(shared[0].digest, row.digest)
    assert.equal(shared[0].enabled, false)
    await assert.rejects(p.evaluate(() => window.harness.useSkill(2, 1, 2, 0)))
    await assert.rejects(p.evaluate(() => window.harness.useSkill(2, 1, 1, 0)))
    await choose(inbox, false)
    assert.equal(await p.evaluate(() => window.harness.switchBundle(2, 1, 1, true)), null)
    await choose(inbox)
    await p.evaluate(() => window.harness.switchBundle(2, 1, 1, true))
    assert.equal((await list(p))[0].enabled, true)
  })
  await session(async (p, choose) => {
    assert.equal(await p.evaluate(() => window.harness.inboxStatus()), null)
    assert.equal((await list(p))[0].enabled, true)
    const row = (await list(p))[0]
    await p.evaluate((r) => window.harness.switchBundle(1, r.id, r.revision, false), row)
    await assert.rejects(p.evaluate((r) => window.harness.useSkill(1, r.id, r.revision, 0), row))
    assert.equal((await p.evaluate(() => window.harness.listBundles(2)))[0].enabled, true)
    assert.equal((await list(p))[0].enabled, false)
    if (process.platform === "win32") {
      const space = await p.evaluate(async () => (await window.harness.projects.list()).home)
      const directory = input => p.evaluate(input => window.harness.projects.directory(input), { space, ...input })
      const { page } = await directory({ op: "list" })
      const previous = page.items.filter(r => r.origin === "portable" && r.digest === row.digest)
      assert.equal(previous.length, 2)
      assert(previous.every(r => !r.access))
      const ref = previous.find(r => r.kind === "plugins").ref
      await choose(sample, true)
      const enabled = await directory({ op: "enable", ref, access: "index" })
      assert.equal(enabled.page.items.filter(r => r.access).length, 1)
      assert(!enabled.page.items.find(r => r.provider && r.digest === row.digest).access)
      assert.equal((await p.evaluate(() => window.harness.listBundles(2)))[0].enabled, true)
      assert.equal((await list(p))[0].enabled, false)
      assert.equal((await list(p))[0].revision, row.revision + 1)
    }
    const bundle = await p.evaluate((r) => window.harness.readBundle(1, r.id, r.revision + 1), row)
    assert.doesNotMatch(
      JSON.stringify(bundle),
      /NEVER_SAVE_ME|untrusted|MUST_NOT_EXECUTE|SECRET_MUST_BE_DROPPED/,
    )
    await choose(skill)
    await click(p, "扩展中心")
    await p.getByRole("tab", { name: "技能", exact: true }).click()
    await click(p, "导入技能")
    await click(p, "确认导入")
    const skills = p.getByRole("region", {name:"技能"})
    await skills.getByText(/独立导入/).waitFor()
    assert.equal(await skills.getByRole("listitem").count(), 2)
    await p.getByRole("tab", { name: "插件", exact: true }).click()
    const plugins=p.getByRole("region", {name:"插件"}).getByRole("listitem")
    await plugins.first().waitFor()
    assert.equal(await plugins.count(), 1)
  })
  if (process.platform === "win32") await session(async (p, choose) => {
    const links = "参考 https://example.org/guide 和 http://example.org/docs"
    const file = join(scratch, "SKILL.md")
    for (const [name, body] of [
      ["web-links", links],
      ["local-drive", links + "\nC:\\work\\notes.md"],
      ["local-slash", "路径 (d:/work/notes.md)"],
    ]) {
      await writeFile(file, "---\nname: " + name + "\n---\n" + body)
      await choose(file)
      const review = await p.evaluate(() => window.harness.previewBundle(1, "file"))
      await invoke(p, review.token)
    }
    // The root Skill inherits the plugin slug. Its normalized key must not
    // shadow (or be shadowed by) the same name in a child folder.
    const duplicate = join(scratch, "duplicate")
    await mkdir(join(duplicate, "skills", "Same-Name"), { recursive: true })
    await writeFile(join(duplicate, "plugin.json"), JSON.stringify({ name: "same-name", version: "1" }))
    await writeFile(join(duplicate, "SKILL.md"), "根说明")
    await writeFile(join(duplicate, "skills", "Same-Name", "SKILL.md"), "附带说明")
    await choose(duplicate)
    const review = await preview(p)
    assert.equal(review.bundle.files.length, 2)
    await invoke(p, review.token)
    const library = await list(p)
    const imported = ["web-links", "local-drive", "local-slash", "same-name"]
    assert(imported.every(slug => library.some(r => r.slug === slug)))
    const { page } = await p.evaluate(async () => {
      const api = window.harness.projects
      return api.directory({ op: "list", space: (await api.list()).home })
    })
    const rows = page.items.filter(r => r.origin === "portable" && imported.includes(r.slug))
    assert.deepEqual(rows.map(r => r.slug), ["web-links"])
    assert(!rows[0].access)
    assert(page.issues.some(issue => issue.includes("旧包无法核验")))
    assert.doesNotMatch(JSON.stringify(page), /example\.org|notes\.md|根说明|附带说明/)
  })
  console.log(
    "Personal library, per-board grants, Codex/DSH isolation, explicit skill use, folder consent, revocation and restart passed",
  )
} finally {
  if (dirname(scratch) === root && basename(scratch).startsWith("agent-portable-"))
    await rm(scratch, { recursive: true, maxRetries: 4, retryDelay: 250 })
}
