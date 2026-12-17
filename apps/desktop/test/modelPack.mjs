// Run against a packaged lite binary and a verified offline model directory.
// Every write goes into a unique test profile. The selected source remains read-only.
import { _electron } from "playwright-core"
import assert from "node:assert/strict"
import { tmpdir } from "node:os"
import { basename, dirname, join, resolve } from "node:path"
import { mkdtemp, readdir, mkdir, writeFile, rm, readFile } from "node:fs/promises"
const exe = resolve(process.argv[2])
const pack = resolve(process.argv[3])
const root = resolve(tmpdir())
const scratch = await mkdtemp(join(root, "harness-pack-test-"))
const profile = join(scratch, "profile")
const local = join(profile, "qwen-pack-v1")
const button = (p, name) => p.getByRole("button", { name, exact: true })
const state = (p) => p.evaluate(() => window.harness.command({ op: "state" }))
const select = (p, name) => p.evaluate((name) => window.harness.modelPack(name), name)
async function session(test) {
  const app = await _electron.launch({
    executablePath: exe,
    args: ["--user-data-dir=" + profile, "--disable-gpu"],
    timeout: 30000,
  })
  try {
    assert.equal(resolve(await app.evaluate(({ app }) => app.getPath("userData"))), profile)
    const p = await app.firstWindow()
    p.setDefaultTimeout(10000)
    const errors = []
    p.on("pageerror", (e) => errors.push(e.message))
    await p.getByRole("button", { name: "无限画布", exact: true }).click()
    await p.getByText("已保存", { exact: true }).waitFor()
    await button(p, "Mini App").click()
    const choose = (folder) =>
      app.evaluate(({ dialog }, path) => {
        dialog.showOpenDialog = async () => ({ canceled: !path, filePaths: path ? [path] : [] })
      }, folder)
    await test(p, choose)
    assert.deepEqual(errors, [])
  } finally {
    await app.close()
  }
}
try {
  await session(async (p, choose) => {
    assert.equal((await state(p)).modelsReady, false)
    await assert.rejects(
      p.evaluate(() => window.harness.command({ op: "model_select", source: "bundled" })),
    )
    await assert.rejects(select(p, "other"))
    await choose(null)
    assert.equal(await select(p, "import"), null)
    const invalid = join(scratch, "invalid")
    await mkdir(invalid)
    await choose(invalid)
    await assert.rejects(select(p, "import"))
    assert.equal((await state(p)).modelPack.installed, false)
    await choose(pack)
    await button(p, "导入模型包").click()
    await button(p, "取消导入").click()
    await button(p, "导入模型包").waitFor()
    assert.equal((await state(p)).modelPack.installed, false)
    assert.equal(
      (await readdir(profile)).some((name) => name.startsWith(".qwen-import-")),
      false,
    )
    await button(p, "导入模型包").click()
    await button(p, "停用模型").waitFor({ timeout: 120000 })
    const using = await state(p)
    assert.equal(using.modelsReady, true)
    assert.equal(using.modelPack.source, "installed")
    await button(p, "停用模型").click()
    await button(p, "启用导入包").waitFor()
    assert.equal((await state(p)).modelsReady, false)
  })
  await session(async (p) => {
    assert.equal((await state(p)).modelPack.source, "off")
    await button(p, "启用导入包").click()
    await button(p, "停用模型").waitFor({ timeout: 60000 })
    const st = await state(p)
    assert.equal(st.modelsReady, true)
    const task = {
      key: "pack-proof",
      board: 1,
      revision: st.boards[0].revision,
      goal: "写一句问候。",
      required: [],
      retries: 0,
      max_chars: 80,
      inputs: [],
      atoms: [],
    }
    // Replace one file only in the disposable imported copy. No model may launch.
    const file = join(local, "ggml-base.dll")
    const original = await readFile(file)
    await writeFile(file, "invalid")
    const launch = await p.evaluate((task) => window.harness.command({ op: "chief_start", task }), task)
    assert.equal(launch.runs[0].state, "running")
    await p.waitForFunction(
      async () => (await window.harness.command({ op: "state" })).runs[0].state === "failed",
    )
    const denied = await state(p)
    assert.equal(denied.modelPack.blocked, true)
    assert.equal(denied.modelsReady, false)
    assert.equal(denied.jobs.length, 0)
    await assert.rejects(select(p, "installed"))
    await writeFile(file, original)
    const fixed = await select(p, "installed")
    assert.equal(fixed.modelsReady, true)
    await writeFile(join(local, "unexpected.dll"), "not a module")
    await assert.rejects(select(p, "installed"))
    assert.equal((await state(p)).modelPack.blocked, true)
  })
  console.log(
    "Picker cancellation, verified import, persistence, disable, tamper and unexpected file rejection passed",
  )
} finally {
  if (dirname(scratch) === root && basename(scratch).startsWith("harness-pack-test-"))
    await rm(scratch, { recursive: true, maxRetries: 5, retryDelay: 250 })
}
