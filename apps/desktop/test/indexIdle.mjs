// Accelerate only the host's five-minute idle timer inside this disposable test process.
import assert from "node:assert/strict"
import { initializeDesktopProfile } from "./runtimeFixture.mjs"
import { _electron } from "playwright-core"
import { openCurrentBoard } from "./boardNavigation.mjs"
import { createRequire } from "node:module"
import { mkdtemp, mkdir, writeFile, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join, resolve, dirname, basename } from "node:path"
const root = resolve(tmpdir())
const scratch = await mkdtemp(join(root, "harness-idle-"))
const profile = join(scratch, "profile")
const sample = join(scratch, "sample")
let app
try {
  await initializeDesktopProfile(scratch, profile)
  await mkdir(sample)
  await writeFile(join(sample, "total.ts"), "export function total(n:number){return n}")
  app = await _electron.launch({
    executablePath: process.argv[2]
      ? resolve(process.argv[2])
      : createRequire(import.meta.url)("electron"),
    args: [...(process.argv[2] ? [] : ["."]), "--user-data-dir=" + profile, "--disable-gpu"],
  })
  const page = await app.firstWindow()
  await openCurrentBoard(page)
  const data = await app.evaluate(({ app, dialog }, dir) => {
    const later = globalThis.setTimeout
    globalThis.setTimeout = (fn, ms, ...args) => later(fn, ms === 300000 ? 1200 : ms, ...args)
    dialog.showOpenDialog = async () => ({ canceled: false, filePaths: [dir] })
    return app.getPath("userData")
  }, sample)
  assert.equal(resolve(data), profile)
  const open = () => page.evaluate(() => window.harness.indexOpen(1))
  const search = (id) => page.evaluate((id) => window.harness.indexSearch(id, "total"), id)
  const names = (session, board = 1) =>
    page.evaluate(({ session, board }) => window.harness.indexNames(session, board), { session, board })
  await page.evaluate(() => {
    window.retiredIndexes = []
    window.unsubscribeIndex = window.harness.onIndexClosed(session => window.retiredIndexes.push(session))
  })
  const first = await open()
  await assert.rejects(names(first.session, 2), /失效/)
  await search(first.session)
  await new Promise((resolve) => setTimeout(resolve, 710))
  await search(first.session)
  await new Promise((resolve) => setTimeout(resolve, 710))
  await search(first.session)
  await new Promise((resolve) => setTimeout(resolve, 710))
  assert.deepEqual(await names(first.session), [{ id: 1, path: "total.ts" }])
  // Filename lookups do not keep an idle source grant alive.
  await new Promise((resolve) => setTimeout(resolve, 790))
  await assert.rejects(search(first.session), /失效/)
  await assert.rejects(names(first.session), /失效/)
  assert.deepEqual(await page.evaluate(() => window.retiredIndexes), [first.session])
  const second = await open()
  assert.notEqual(second.session, first.session)
  await search(second.session)
  await page.evaluate((id) => window.harness.indexClose(id), second.session)
  await assert.rejects(search(second.session))
  assert.deepEqual(await page.evaluate(() => {
    window.unsubscribeIndex()
    return window.retiredIndexes
  }), [first.session, second.session])
  console.log("Index lease renewal, idle expiry, new grant and explicit close passed")
} finally {
  await app?.close()
  if (dirname(scratch) === root && basename(scratch).startsWith("harness-idle-"))
    await rm(scratch, { recursive: true, maxRetries: 5, retryDelay: 250 })
}
