import assert from "node:assert/strict"
import { _electron } from "playwright-core"
import { createRequire } from "node:module"
import { mkdtemp, rm } from "node:fs/promises"
import { basename, dirname, join, resolve } from "node:path"
import { tmpdir } from "node:os"

const parent = resolve(tmpdir())
const scratch = await mkdtemp(join(parent, "centaurus-ui-"))
const profile = join(scratch, "profile")
const packaged = process.argv[2]
const snapshot = process.env.CENTAURUS_SNAPSHOTS
async function session(test) {
  const app = await _electron.launch({
    executablePath: packaged ? resolve(packaged) : createRequire(import.meta.url)("electron"),
    args: [...(packaged ? [] : ["."]), "--user-data-dir=" + profile, "--disable-gpu"],
    timeout: 30000,
  })
  try {
    const page = await app.firstWindow()
    page.setDefaultTimeout(7000)
    const errors = []
    page.on("pageerror",e=>errors.push(e.message))
    page.on("request", r=>{if (/^(https?|wss?):/.test(r.url())) errors.push("external request")})
    const resize = (w,h) => app.evaluate(({BrowserWindow}, [w,h]) => {
      BrowserWindow.getAllWindows()[0].setContentSize(w,h)
    },[w,h])
    const userData = await app.evaluate(({app})=>app.getPath("userData"))
    assert.equal(resolve(userData),profile)
    const button = name=>page.getByRole("button",{name,exact:true})
    const click = name=>button(name).click()
    const state = ()=>page.evaluate(()=>window.harness.command({op:"state"}))
    const shot = async name=>{
      if (snapshot) await page.screenshot({path:join(snapshot,name+".png"), animations:"disabled"})
    }
    await page.getByRole("heading",{name:"今天想完成什么？"}).waitFor()
    assert.equal(await page.title(),"Centaurus")
    assert.equal(await page.locator("nav svg,nav img,main>header svg,main>header img").count(),0)
    assert.equal(await page.locator(".centaurus-mark").evaluate(i=>i.complete&&i.naturalWidth>0),true)
    await test({app,page,click,button,state,resize,shot})
    assert.deepEqual(errors,[])
  } finally {
    await app.close()
  }
}

try {
  await session(async ({app,page,click,button,state,resize,shot})=>{
    await resize(1440,900)
    const font = selector => page.locator(selector).first().evaluate(el => getComputedStyle(el).fontSize)
    assert.equal(await font(".ct-composer textarea"), "16px")
    await click("字号设置")
    const sizes = page.getByRole("dialog", {name:"字号设置"})
    assert.equal(await sizes.getByLabel("标准").isChecked(), true)
    for (const [name, body, code, meta] of [
      ["紧凑", "14px", "13px", "12px"], ["大号", "18px", "16px", "15px"], ["标准", "16px", "14px", "13px"],
    ]) {
      await sizes.getByLabel(name).check()
      assert.equal(await font(".type-preview"), body)
      assert.equal(await font(".type-preview code"), code)
      assert.equal(await font(".type-preview small"), meta)
    }
    await page.keyboard.press("Escape")
    await shot("desktop")
    await resize(960,660)
    assert.equal(await page.locator(".ct-start").evaluate(el=>el.scrollWidth<=el.clientWidth),true)
    await click("深色")
    assert.equal(await page.locator(".ct-start").evaluate(el=>getComputedStyle(el).backgroundColor===getComputedStyle(document.body).backgroundColor),true)
    await shot("compact")
    await click("无限画布")
    await page.getByText("已保存",{exact:true}).waitFor()
    await shot("canvas")
    await click("新建任务")
    await click("浅色")
    await resize(1360,840)
    const prompt=page.getByLabel("任务目标")
    const denied = await page.evaluate(async () => {
      const rejected = []
      for (const op of ["project.submit","project.write.submit","approval.decide"]) {
        try { await window.harness.command({op,role:"admin"}) }
        catch { rejected.push(op) }
      }
      return rejected
    })
    assert.deepEqual(denied,["project.submit","project.write.submit","approval.decide"])
    await click("权限范围")
    await page.getByRole("dialog").getByText(/原目录写回和自动发布均未开放/).waitFor()
    await page.keyboard.press("Escape")
    await prompt.fill("确认新品排期")
    if ((await state()).modelsReady) {
      await click("继续任务")
      assert.equal(await page.getByLabel("交付目标",{exact:true}).inputValue(),"确认新品排期")
      await click("关闭写作")
    }
    await click("Coding")
    await click("继续任务")
    await button("关闭项目工作区").waitFor()
    await click("关闭项目工作区")
    await prompt.fill("检查定价入口")
    await click("Work")
    assert.equal(await prompt.inputValue(),"确认新品排期")
    await click("选择任务类型")
    await page.getByRole("dialog").getByRole("button",{name:"新建待办"}).click()
    await prompt.fill("长".repeat(91))
    await prompt.press("Enter")
    assert.equal(await page.getByRole("dialog").count(),0)
    assert.equal(await button("继续任务").isDisabled(),true)
    await prompt.fill("确认新品排期")
    await click("继续任务")
    await click("返回编辑")
    assert.equal((await state()).jobs.length,0)
    await prompt.press("Enter")
    await click("确认提交")
    await button("完成待办").waitFor()
    const first=await state()
    assert.equal(first.jobs.filter(j=>j.title==="确认新品排期").length,1)
    await click("新建任务")
    await click("Coding")
    assert.equal(await prompt.inputValue(),"检查定价入口")
    await click("Work")
    await click("资料简报")
    await click("添加资料")
    await page.getByRole("dialog").getByRole("button",{name:/创意方向/}).click()
    await click("完成")
    await prompt.fill("核对发布主题")
    await click("继续任务")
    await click("确认提交")
    await page.locator(".ct-result-body pre").filter({hasText:"海岸线"}).waitFor()
    assert.equal(await font(".ct-result-body pre"), "16px")
    assert.equal(await font(".ct-branch button"), "14px")
    await shot("work")
    await click("验收通过")
    await page.locator(".ct-decisions").getByText("已验收").waitFor()
    await click("新建任务")
    await page.keyboard.press("Control+k")
    await page.getByLabel("搜索目标").fill("确认新品")
    await page.keyboard.press("Enter")
    await button("完成待办").waitFor()
    await click("完成待办")
    await page.locator(".ct-decisions").getByText("已验收").waitFor()
    await click("新建任务")
    await click("Coding")
    await click("源码检查")
    await click("添加资料")
    await page.getByRole("dialog").getByRole("button",{name:/创意方向/}).click()
    await click("完成")
    await click("继续任务")
    await page.getByRole("dialog",{name:"任务预览"}).waitFor()
    await click("确认提交")
    await page.locator(".ct-note").filter({hasText:"工程未运行 · 未写回"}).first().waitFor()
    await page.locator(".toast").waitFor({state:"hidden"})
    await shot("coding")
    await page.getByRole("button",{name:"验收通过",exact:true}).waitFor()
    await app.evaluate(({dialog})=>{
      dialog.showMessageBox=async()=>({response:0,checkboxChecked:false})
    })
    await click("验收通过")
    await page.locator(".ct-decisions button.primary").waitFor({state:"visible"})
    assert.equal((await state()).mode_tasks[0].outcome,"pending")
    await click("新建任务")
    await page.locator(".toast").waitFor({state:"hidden"})
    await click("深色")
    await shot("pending")
    await click("字号设置")
    await sizes.getByLabel("大号").check()
    await sizes.getByRole("button",{name:"关闭"}).click()
    assert.equal(await font(".ct-composer textarea"), "18px")
    await click("收起侧栏")
    await click("菜单")
    await click("任务中心")
    await page.getByLabel("工作方式筛选").selectOption("work")
    assert.equal(await page.locator(".job").count(),2)
    await shot("jobs")
  })
  await session(async({page,button,click,state,shot})=>{
    await button("浅色").waitFor()
    await click("字号设置")
    assert.equal(await page.getByRole("dialog").getByLabel("大号").isChecked(), true)
    await page.getByRole("dialog").getByLabel("标准").check()
    await page.keyboard.press("Escape")
    const s=await state()
    assert.equal(s.jobs.filter(j=>j.state==="accepted").length,2)
    assert.equal(s.mode_tasks.length,1)
    assert.equal(s.mode_tasks[0].outcome,"pending")
    await page.locator(".ct-resume .ct-line").filter({hasText:"检查定价入口"}).waitFor()
    assert.equal(await page.getByLabel("任务目标").inputValue(),"")
    if (s.modelsReady) {
      await click("浅色")
      await click("本机写作")
      await click("添加资料")
      await page.getByRole("dialog").getByRole("button",{name:/创意方向/}).click()
      await click("完成")
      await page.getByLabel("任务目标").fill("参考资料，写一段不超过80字的潮汐发布会邀请文案。")
      await click("继续任务")
      await page.getByLabel("正文必含词").fill("潮汐，海蓝")
      await page.getByLabel("字数上限").fill("80")
      await click("开始写作")
      await page.locator(".ct-thread").getByRole("button",{name:"停止任务"}).waitFor()
      const copy=page.locator(".ct-result-body pre")
      await copy.waitFor({timeout:240000})
      const body=await copy.innerText()
      assert.match(body,/海蓝/)
      assert.match(body,/潮汐/)
      assert.ok([...body].length<=80)
      await page.locator(".toast").waitFor({state:"hidden"})
      await shot("writing")
      const delivered=await state()
      assert.equal(delivered.jobs.length,3)
      assert.equal(delivered.runs.length,1)
      assert.equal(delivered.jobs.find(j=>j.id===delivered.runs[0].job)?.state,"pending")
      await click("验收通过")
      await page.locator(".ct-decisions").getByText("已验收").waitFor()
      await click("新建任务")
      assert.equal(await page.getByLabel("任务目标").inputValue(),"")
      assert.equal(await page.locator(".ct-branch button").count(),4)
      console.log("Offline model delivery to the same task detail and manual acceptance passed")
    }
  })
  console.log("Centaurus home, inputs, real tasks, evidence, native denial, restart and theme passed")
} finally {
  if (dirname(scratch)===parent && basename(scratch).startsWith("centaurus-ui-"))
    await rm(scratch,{recursive:true,maxRetries:4,retryDelay:250})
}
