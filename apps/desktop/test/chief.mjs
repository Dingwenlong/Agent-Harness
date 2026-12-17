// Optional integration test for the packaged Windows app with both real local models.
import { _electron } from "playwright-core"
import { mkdtemp, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join, resolve, dirname, basename } from "node:path"
import assert from "node:assert/strict"

const executablePath = resolve(process.argv[2])
const root = resolve(tmpdir())
const scratch = await mkdtemp(join(root, "agent-chief-e2e-"))
const profile = join(scratch, "profile")
const errors = []
const button = (p, name) => p.getByRole("button", { name, exact: true })
async function session(test) {
  const app = await _electron.launch({
    executablePath,
    args: ["--user-data-dir=" + profile, "--disable-gpu"],
    timeout: 20000,
  })
  try {
    const p = await app.firstWindow({ timeout: 12000 })
    p.setDefaultTimeout(6500)
    p.on("pageerror", (e) => errors.push(e.message))
    p.on("request", (r) => {
      if (/^https?:/.test(r.url())) errors.push("external request")
    })
    const data = await app.evaluate(({ app, BrowserWindow }) => {
      BrowserWindow.getAllWindows()[0].setContentSize(1360, 830)
      return app.getPath("userData")
    })
    assert.equal(resolve(data), profile)
    await p.getByRole("button", { name: "无限画布", exact: true }).click()
    await p.getByText("已保存", { exact: true }).waitFor()
    await test(p)
    assert.deepEqual(errors, [])
  } finally {
    await app.close()
  }
}
try {
  await session(async (p) => {
    await button(p, "创意方向").click()
    await button(p, "多模型写作").click()
    await p.getByLabel("交付目标").fill("参考资料，写一段不超过80字的潮汐发布会邀请文案。")
    await p.getByLabel("正文必含词").fill("潮汐，海蓝")
    await p.getByLabel("字数上限").fill("80")
    assert.match(await p.locator(".ai-inputs").textContent(), /创意方向/)
    await button(p, "开始写作").click()
    await button(p, "停止任务").waitFor()
    await button(p, "停止任务").waitFor({ state: "hidden", timeout: 240000 })
    assert.equal(await p.locator(".job").count(), 1, await p.locator(".tasks").innerText())
    assert.match(await p.locator(".job .ai-line").textContent(), /已通过模型审查/)
    await p.locator(".job .ai-details summary").click()
    const last = p.locator(".job .ai-round").last()
    assert.match(await last.innerText(), /本机校验通过 4\/4/)
    assert.equal(await last.locator(".ok").count(), 4)
    await button(p, "查看成果").click()
    const result = await p.locator(".viewer pre").filter({ hasText: "海蓝" }).textContent()
    assert.match(result, /潮汐/)
    assert.ok([...result].length <= 80)
    console.log(
      "Checked",
      [...result].length,
      "characters,",
      await p.locator(".job .ai-line").textContent(),
    )
    await button(p, "验收通过").click()
    await p.locator(".job small").getByText("已验收").waitFor()
  })
  await session(async (p) => {
    assert.equal(await p.locator(".tile").count(), 5)
    await button(p, "多模型写作").click()
    await p.getByLabel("交付目标").fill("写一句邀请语。")
    await button(p, "开始写作").click()
    await button(p, "停止任务").click()
    await p.locator(".ai-card").getByText("已停止", { exact: true }).waitFor({ timeout: 15000 })
    assert.equal(await p.locator(".job").count(), 1)
    await p.locator(".job small").getByText("已验收").waitFor()
  })
  console.log(
    "Real local planning, writing, review, delivery, user acceptance, restart and cancellation passed",
  )
} finally {
  if (dirname(scratch) === root && basename(scratch).startsWith("agent-chief-e2e-"))
    await rm(scratch, { recursive: true, maxRetries: 4, retryDelay: 250 })
}
