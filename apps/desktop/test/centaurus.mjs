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
    const resize = async (w,h) => {
      const size=await app.evaluate(({BrowserWindow}, [w,h]) => {
        const win=BrowserWindow.getAllWindows()[0]
        win.setContentSize(w,h)
        return win.getContentSize()
      },[w,h])
      // The native resize arrives asynchronously. Dragging before it is
      // delivered cancels pointer capture in the sidebar.
      await page.waitForFunction(([w,h])=>Math.abs(innerWidth-w)<=1&&Math.abs(innerHeight-h)<=1,size)
      await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve()))))
    }
    const userData = await app.evaluate(({app})=>app.getPath("userData"))
    assert.equal(resolve(userData),profile)
    // Keep native pointer movement out of the isolated automation window.
    // Playwright still drives the renderer, including pointer capture.
    const park = ()=>app.evaluate(({BrowserWindow,screen})=>{
      const left=Math.min(...screen.getAllDisplays().map(display=>display.bounds.x))
      BrowserWindow.getAllWindows()[0].setPosition(left-1800, 20)
    })
    await park()
    const button = name=>page.getByRole("button",{name,exact:true})
    const click = name=>button(name).click()
    const state = ()=>page.evaluate(()=>window.harness.command({op:"state"}))
    const shot = async name=>{
      if (snapshot) await page.screenshot({path:join(snapshot,name+".png"), animations:"disabled"})
    }
    await page.getByLabel("任务目标").waitFor()
    // Read the label even when the rail is collapsed on restart.
    const newTaskLabel = page.locator('nav .menu [aria-keyshortcuts="Alt+N"]')
    assert.equal((await newTaskLabel.textContent()).trim(),"新建任务")
    await page.locator(".ct-composer textarea:enabled").waitFor()
    const menu=page.locator("nav .menu")
    assert.equal(await page.getByText("返回项目任务",{exact:true}).count(),0)
    assert.equal(await menu.locator('[aria-label="新建任务"]').count(),1)
    assert.equal(await menu.locator('[aria-label="任务中心"]').count(),1)
    await page.getByRole("heading",{name:"今天想完成什么？"}).waitFor()
    assert.equal(await page.title(),"Centaurus")
    assert.equal(await page.locator("nav .menu button > svg").count(),6)
    assert.equal((await newTaskLabel.textContent()).trim(),"新建任务")
    assert.equal(await page.locator("nav .menu").getByText("搜索").count(),0)
    assert.equal(await page.getByRole("button",{name:"收起侧栏"}).count(),0)
    assert.equal(await page.locator(".frame-actions").count(), 0)
    assert.equal(await page.evaluate(() => "windowAction" in window.harness), false)
    assert.equal(await page.locator(".centaurus-mark").evaluate(i=>i.complete&&i.naturalWidth>0),true)
    await test({app,page,click,button,state,resize,shot,park})
    assert.deepEqual(errors,[])
  } finally {
    await app.close()
  }
}

try {
  await session(async ({app,page,click,button,state,resize,shot,park})=>{
    await resize(1440,900)
    const rail=page.getByRole("navigation",{name:"主菜单"})
    const dragRail=async x=>{
      const grip=await page.locator("[data-left-grip]").boundingBox()
      await page.mouse.move(grip.x+grip.width/2,200)
      await page.mouse.down()
      await page.mouse.move(x,200,{steps:8})
      await page.mouse.up()
    }
    await dragRail(304)
    assert.equal((await rail.boundingBox()).width,304)
    await dragRail(110)
    await rail.waitFor({state:"hidden"})
    const peek=page.locator('.desktop[data-sidebar="peek"]')
    // Real mouse movements can interrupt the dwell in a headed Electron window.
    for(let attempt=0;attempt<3;attempt++){
      await page.mouse.move(8,190)
      try {await peek.waitFor({timeout:1200});break}
      catch (e) {
        const stillAtEdge=await page.evaluate(()=>document.elementFromPoint(8,190)?.matches(":hover"))
        if(stillAtEdge || attempt===2) throw e
      }
    }
    const content=await page.locator("main").boundingBox()
    assert.equal(content.x,0)
    await page.mouse.move(620,190)
    await rail.waitFor({state:"hidden"})
    await click("展开侧栏")
    assert.equal((await rail.boundingBox()).width,304)
    await page.locator("[data-left-grip]").dblclick()
    assert.equal((await rail.boundingBox()).width,244)
    await click("选择画布")
    await click("启用画布")
    await page.locator(".ct-board").first().waitFor()
    await click("收件提醒")
    await page.getByRole("dialog",{name:"收件提醒"}).waitFor()
    await page.keyboard.press("Escape")
    await click("全局搜索")
    const search=page.getByRole("dialog",{name:"全局搜索"})
    await search.getByText("画布",{exact:true}).first().waitFor()
    await search.getByText("资料",{exact:true}).first().waitFor()
    const initial=await state()
    await page.getByLabel("搜索目标").fill(initial.assets[0].name)
    await page.keyboard.press("Enter")
    await page.locator(".viewer").waitFor()
    await page.keyboard.press("Escape")
    await click("新建任务")
    if (process.platform === "win32") {
      await page.waitForFunction(() => navigator.windowControlsOverlay?.visible)
      for (const maximized of [true, false]) {
        await app.evaluate(({BrowserWindow}, next) => {
          const win = BrowserWindow.getAllWindows()[0]
          return new Promise(resolve => {
            if (win.isMaximized() === next) return resolve()
            win.once(next ? "maximize" : "unmaximize", () => resolve())
            if (next) win.maximize()
            else win.unmaximize()
          })
        }, maximized)
        await page.waitForFunction(() => {
          const rect = navigator.windowControlsOverlay.getTitlebarAreaRect()
          const bell = document.querySelector(".shell-inbox").getBoundingClientRect()
          return rect.right < innerWidth && bell.right <= rect.right && bell.bottom <= rect.bottom
        })
      }
    }
    await park()
    const font = selector => page.locator(selector).first().evaluate(el => getComputedStyle(el).fontSize)
    assert.equal(await font(".ct-composer textarea"), "16px")
    await click("设置")
    const sizes = page.getByRole("region", {name:"设置"})
    await sizes.getByRole("heading", {name:"模型选择"}).waitFor()
    assert.equal(await page.locator(".shell-location").innerText(), "Centaurus")
    assert.equal(await sizes.getByLabel("标准").isChecked(), true)
    const theme = sizes.getByLabel("主题", {exact:true})
    await click("浅色")
    await theme.selectOption("xcode")
    await sizes.getByLabel("界面字体").selectOption("song")
    await sizes.getByLabel("强调色预设").selectOption("#8651CB")
    await click("深色")
    assert.equal(await theme.inputValue(),"xcode")
    assert.ok(await sizes.locator(".appearance").evaluate(panel =>
      getComputedStyle(panel).backgroundColor === getComputedStyle(panel.closest(".settings-page")).backgroundColor
    ))
    assert.notEqual(await sizes.getByLabel("强调色 HEX").inputValue(),"#8651CB")
    await click("浅色")
    assert.equal(await sizes.getByLabel("强调色 HEX").inputValue(),"#8651CB")
    assert.equal(await sizes.getByLabel("界面字体").inputValue(),"song")
    await click("重置外观")
    assert.equal(await theme.inputValue(),"centaurus")
    await click("浅色")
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
    await click("设置")
    await click("深色")
    await click("返回")
    assert.equal(await page.locator(".ct-start").evaluate(el=>getComputedStyle(el).backgroundColor===getComputedStyle(document.body).backgroundColor),true)
    // Check the conversation surface in the active theme without sending a task.
    assert.ok(await page.locator(".workspace").evaluate(workspace=>{
      const panel=document.createElement("section")
      panel.className="turn-page"
      workspace.append(panel)
      try {
        return getComputedStyle(panel).backgroundColor===getComputedStyle(workspace).backgroundColor
      } finally { panel.remove() }
    }), "Conversation background must match the workspace gutters")
    await shot("compact")
    await click("无限画布")
    await page.getByText("已保存",{exact:true}).waitFor()
    await shot("canvas")
    await click("新建任务")
    await click("设置")
    await click("浅色")
    await click("返回")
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
    for(const option of ["权限范围","本机能力","Work","Coding","选择任务类型","新建待办","返回首页","查看示例结果"])
      assert.equal(await button(option).count(),0)
    await prompt.fill("待办：确认新品排期")
    await click("选择画布")
    await page.locator(".choice-menu button").first().click()
    assert.equal(await prompt.inputValue(),"")
    await prompt.fill("检查订单接口")
    await click("选择画布")
    await page.locator(".choice-menu button").last().click()
    assert.equal(await prompt.inputValue(),"待办：确认新品排期")
    await prompt.press("Enter")
    await click("取消")
    const bubble=page.locator(".goal-message")
    await bubble.hover()
    await click("编辑消息")
    const inline=page.getByLabel("编辑最后一条消息")
    assert.equal(await inline.inputValue(),"待办：确认新品排期")
    await inline.fill("待办：确认新品排期和预算")
    await click("提交修改并重新执行")
    assert.equal((await state()).jobs.length,0)
    await click("确认提交")
    await button("完成待办").waitFor()
    const first=await state()
    assert.equal(first.jobs.filter(j=>j.title==="待办：确认新品排期和预算").length,1)
    await click("新建任务")
    assert.equal(await prompt.inputValue(),"")
    await click("添加资料")
    await page.getByRole("dialog").getByRole("button",{name:/创意方向/}).click()
    await click("完成")
    await prompt.fill("生成资料简报，核对发布主题")
    await click("发送")
    await click("确认提交")
    await page.locator(".ct-result-body pre").filter({hasText:"海岸线"}).waitFor()
    assert.equal(await font(".ct-result-body pre"), "16px")
    assert.equal(await font(".ct-branch button"), "14px")
    await shot("work")
    await click("验收通过")
    await page.locator(".ct-decisions").getByText("已验收").waitFor()
    await click("新建任务")
    await page.locator(".project-shell nav:not([inert])").waitFor()
    await page.keyboard.press("Control+k")
    await page.getByLabel("搜索目标").fill("确认新品")
    await page.keyboard.press("Enter")
    await button("完成待办").waitFor()
    await click("完成待办")
    await page.locator(".ct-decisions").getByText("已验收").waitFor()
    await click("新建任务")
    await prompt.fill("检查定价入口的源码")
    await click("添加资料")
    await page.getByRole("dialog").getByRole("button",{name:/创意方向/}).click()
    await click("完成")
    await click("发送")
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
    await page.locator(".toast").filter({hasText:"已取消操作"}).waitFor()
    await page.locator(".ct-decisions button.primary:enabled").waitFor({state:"visible"})
    assert.equal((await state()).mode_tasks[0].outcome,"pending")
    await click("新建任务")
    await page.locator(".ct-composer textarea").waitFor()
    await page.locator(".toast").waitFor({state:"hidden"})
    await click("设置")
    await click("深色")
    await click("返回")
    await page.locator(".ct-composer textarea").waitFor()
    await shot("pending")
    await click("设置")
    await sizes.getByLabel("大号").check()
    assert.equal(await font(".type-preview"),"18px")
    await click("返回")
    assert.equal(await font(".ct-composer textarea"), "18px")
    const handle=page.getByRole("separator",{name:"调整左侧栏宽度"})
    await handle.focus()
    await page.keyboard.press("Home")
    await click("展开侧栏")
    await click("任务中心")
    await page.getByLabel("任务状态或工作方式").selectOption("work")
    assert.equal(await page.locator(".unified-center .ct-line").count(),2)
    await shot("jobs")
    await resize(1440,900)
    await handle.focus()
    await page.keyboard.press("Shift+ArrowRight")
    await page.keyboard.press("Home")
    await button("展开侧栏").waitFor()
  })
  await session(async({page,button,click,state,shot})=>{
    assert.equal(await page.locator("html").getAttribute("data-theme"),"dark")
    await page.locator('.desktop[data-sidebar="closed"]').waitFor()
    await click("展开侧栏")
    assert.equal((await page.locator("[data-left-rail]").boundingBox()).width,284)
    await page.locator("[data-left-grip]").dblclick()
    await page.keyboard.press("Control+,")
    await page.getByRole("region", {name:"设置"}).waitFor()
    assert.equal(await page.getByLabel("大号", {exact:true}).isChecked(), true)
    await page.getByLabel("标准", {exact:true}).check()
    await page.keyboard.press("Escape")
    const s=await state()
    assert.equal(s.jobs.filter(j=>j.state==="accepted").length,2)
    assert.equal(s.mode_tasks.length,1)
    assert.equal(s.mode_tasks[0].outcome,"pending")
    assert.equal(await page.locator(".ct-resume").count(),0)
    await click("任务中心")
    await page.locator(".unified-center .ct-line").filter({hasText:"检查定价入口"}).waitFor()
    await click("新建任务")
    assert.equal(await page.getByLabel("任务目标").inputValue(),"")
    if (s.modelsReady) {
      await click("设置")
      await click("浅色")
      await click("返回")
      await click("选择画布")
      await page.locator(".choice-menu button").last().click()
      await click("添加资料")
      await page.getByRole("dialog").getByRole("button",{name:/创意方向/}).click()
      await click("完成")
      await page.getByLabel("任务目标").fill("参考资料，写一段不超过80字的潮汐发布会邀请文案。")
      await click("发送")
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
    assert.equal(await button("返回项目任务").count(),0)
    await page.locator(".project-shell").getByLabel("任务目标").waitFor()
    const projects=await page.evaluate(()=>window.harness.projects.list())
    assert.equal(projects.tasks.length,0)
    await click("任务中心")
    await page.locator(".unified-center").waitFor()
    assert.equal((await state()).mode_tasks.length,1)
  })
  console.log("Centaurus home, inputs, real tasks, evidence, native denial, restart and theme passed")
} finally {
  if (dirname(scratch)===parent && basename(scratch).startsWith("centaurus-ui-"))
    await rm(scratch,{recursive:true,maxRetries:4,retryDelay:250})
}
