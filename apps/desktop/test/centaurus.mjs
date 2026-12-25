import assert from "node:assert/strict"
import { initializeDesktopProfile } from "./runtimeFixture.mjs"
import { _electron } from "playwright-core"
import { createRequire } from "node:module"
import { mkdtemp, rm } from "node:fs/promises"
import { basename, dirname, join, resolve } from "node:path"
import { tmpdir } from "node:os"

const {version} = createRequire(import.meta.url)("../package.json")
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
    assert.equal((await newTaskLabel.textContent()).trim(),"新对话")
    await page.locator(".ct-composer textarea:enabled").waitFor()
    const menu=page.locator("nav .menu")
    assert.equal(await page.getByText("返回项目任务",{exact:true}).count(),0)
    assert.equal(await menu.locator('[aria-label="新对话"]').count(),1)
    assert.equal(await menu.locator('[aria-label="任务记录"]').count(),1)
    await page.getByRole("heading",{name:"今天想完成什么？"}).waitFor()
    assert.equal(await page.title(),"Centaurus")
    assert.equal(await menu.locator("button > svg").count(),5)
    assert.equal(await menu.locator('[aria-label="Agent 控制台"]').count(),1)
    assert.equal(await menu.locator('[aria-label="资料库"]').count(),1)
    assert.equal(await menu.locator('[aria-label="我的文件"],[aria-label="知识笔记"]').count(),0)
    assert.equal(await menu.locator('[aria-label="记忆与技能"]').count(),0)
    assert.equal(await page.locator('nav footer button[aria-label="个人空间"]').count(),1)
    assert.equal(await menu.locator('[aria-label="无限画布"]').count(),0)
    assert.equal((await newTaskLabel.textContent()).trim(),"新对话")
    assert.equal(await page.locator("nav .menu").getByText("搜索").count(),0)
    assert.equal(await page.getByRole("banner").getByRole("button",{name:/^(收起|展开)侧栏$/}).count(),1)
    assert.equal(await page.locator(".frame-actions").count(), 0)
    assert.equal(await page.evaluate(() => "windowAction" in window.harness), false)
    assert.equal(await page.locator(".shell-logo img").evaluate(i=>i.complete&&i.naturalWidth>0),true)
    await test({app,page,click,button,state,resize,shot,park})
    assert.deepEqual(errors,[])
  } finally {
    await app.close()
  }
}

async function checkBrand(page) {
  const badge = page.locator(".shell-location > .shell-beta")
  assert.equal(await badge.isVisible(),true)
  const [release] = version.split(/[+-]/)
  assert.equal(await badge.textContent(),"Preview v"+release)
  assert.equal(await badge.locator(".shell-version").isVisible(),true)
  assert.equal(await badge.evaluate(el => {
    const style = getComputedStyle(el)
    const bounds = el.getBoundingClientRect()
    const label = el.querySelector(".shell-version").getBoundingClientRect()
    const logo = document.querySelector(".shell-logo").getBoundingClientRect()
    const toggle = document.querySelector(".shell-toggle").getBoundingClientRect()
    const find = document.querySelector(".shell-find")
    const search = find.getBoundingClientRect()
    return el.parentElement.textContent.trim()===el.textContent && find.childElementCount===1 &&
      find.firstElementChild.matches("svg") && find.getAttribute("aria-keyshortcuts").includes("Control+K") &&
      logo.right < toggle.left && toggle.right < search.left && search.right < bounds.left &&
      search.width===toggle.width && search.height===toggle.height && search.width===search.height &&
      Math.abs(logo.top+logo.height/2-search.top-search.height/2)<1 &&
      getComputedStyle(find).getPropertyValue("-webkit-app-region")==="no-drag" &&
      ["Top","Right","Bottom","Left"].every(edge =>
        style["border"+edge+"Width"] === "1px" && style["border"+edge+"Style"] === "solid") &&
      bounds.left > 0 && bounds.right < innerWidth/2 &&
      bounds.left < label.left && label.right < bounds.right &&
      label.top >= bounds.top && label.bottom <= bounds.bottom
  }),true)
}

async function checkSurface(page) {
  // Navigation buttons animate color changes. Compare the settled theme.
  await page.waitForFunction(()=>!document.querySelector(".menu button:not(.active):not(:hover)")
    .getAnimations().some(a=>a.transitionProperty==="color"&&a.playState==="running"))
  const surface=await page.evaluate(()=>{
    const clear="rgba(0, 0, 0, 0)"
    const frame=document.querySelector(".desktop")
    const main=frame.querySelector(".shell>main")
    const style=getComputedStyle(main)
    const box=main.getBoundingClientRect()
    const rail=document.querySelector("[data-left-rail]")
    const bots=frame.querySelector(".bot-rail")
    const label=rail.querySelector(".menu button:not(.active):not(:hover)")
    const logo=frame.querySelector(".shell-logo")
    const light=document.documentElement.dataset.theme==="light"
    const glyph=logo.querySelector("svg")
    const icons=[...bots.querySelectorAll("svg")]
    const reduced=matchMedia("(prefers-reduced-transparency: reduce), (forced-colors: active)").matches
    const ctx=document.createElement("canvas").getContext("2d")
    function sample(color) {
      ctx.clearRect(0,0,1,1)
      ctx.fillStyle=color
      ctx.fillRect(0,0,1,1)
      return [...ctx.getImageData(0,0,1,1).data]
    }
    return {
      logo:logo.querySelector("img").getBoundingClientRect().width===(light?0:24)&&
        glyph.getBoundingClientRect().width===(light?24:0)&&
        getComputedStyle(glyph.querySelector("path")).fill===getComputedStyle(label).color&&
        getComputedStyle(glyph.querySelector("path:last-child")).fill.includes("#shell-spark"),
      clear:["html","body",".shell-bar",".shell"].every(s=>getComputedStyle(document.querySelector(s)).backgroundColor===clear),
      frame:sample(getComputedStyle(frame).backgroundColor),paper:sample(style.backgroundColor),light,
      corners:["TopLeft","TopRight","BottomLeft","BottomRight"].map(c=>parseFloat(style["border"+c+"Radius"])),
      clipped:style.overflow==="clip",reduced,top:box.top,
      right:innerWidth-box.right,bottom:innerHeight-box.bottom,left:box.left,
      botWidth:innerWidth<=1100?36:44,
      bots:bots.getBoundingClientRect().left===box.right&&bots.getAttribute("role")==="group"&&
        bots.querySelectorAll("button.bot-face[aria-label]").length===3&&icons.length===3&&
        icons.every(icon=>getComputedStyle(icon).stroke===getComputedStyle(label).color&&icon.getBoundingClientRect().width===17),
      rail:frame.dataset.sidebar==="open"?rail.getBoundingClientRect().right:0,
    }
  })
  assert(surface.clear&&surface.clipped)
  assert(surface.logo,"Light title bar uses the navigation text color and a gradient star. Dark keeps the original logo.")
  assert.deepEqual(surface.corners,[8,8,8,8])
  assert.equal(surface.top,40)
  assert(surface.bots&&surface.right===surface.botWidth)
  assert.equal(surface.bottom,0)
  assert.equal(surface.left,surface.rail)
  if(surface.reduced){
    assert.equal(surface.frame[3],255)
    assert.equal(surface.paper[3],255)
  }else{
    const opacity=surface.light?0.74:0.81
    assert(Math.abs(surface.frame[3]-255*opacity)<=1,"The theme veil halves backdrop bleed")
    assert(surface.frame[3]<surface.paper[3])
    assert(surface.paper[3]>225&&surface.paper[3]<255)
  }
  return surface
}

async function checkScrollButtons(page) {
  if(await page.evaluate(()=>matchMedia("(forced-colors:active)").matches))return
  const pane=page.locator(".settings-main")
  const box=await pane.boundingBox()
  const limit=await pane.evaluate(el=>{
    el.scrollTop=0
    return el.scrollHeight-el.clientHeight
  })
  assert(limit>40,"Large text in the compact window should overflow the settings page")
  const x=box.x+box.width-3.5
  const top=box.y+7,bottom=box.y+box.height-7
  await page.mouse.click(x,bottom)
  await page.waitForFunction(()=>document.querySelector(".settings-main").scrollTop>0)
  await page.mouse.move(x,bottom)
  await page.mouse.down()
  try {
    await page.waitForFunction(()=>{
      const el=document.querySelector(".settings-main")
      return el.scrollTop>=el.scrollHeight-el.clientHeight-1
    })
  } finally {await page.mouse.up()}
  await page.mouse.click(x,top)
  await page.waitForFunction(()=>{
    const el=document.querySelector(".settings-main")
    return el.scrollTop<el.scrollHeight-el.clientHeight-1
  })
  await page.mouse.down()
  try {await page.waitForFunction(()=>document.querySelector(".settings-main").scrollTop===0)}
  finally {await page.mouse.up()}
}

async function checkSearchBackdrop(finder) {
  assert(await finder.evaluate(dialog=>{
    const top=document.querySelector(".shell-bar").getBoundingClientRect().bottom
    const shade=getComputedStyle(dialog,"::backdrop")
    return top>0 && parseFloat(shade.top)===top && shade.bottom==="0px" &&
      shade.backdropFilter.includes("blur(") && dialog.getBoundingClientRect().top>=top
  }),"Search must blur only the workspace below the title bar")
}

try {
  await initializeDesktopProfile(scratch, profile)
  await session(async ({app,page,click,button,state,resize,shot,park})=>{
    await resize(1440,900)
    const rail=page.getByRole("navigation",{name:"主菜单"})
    const pageTitle=async name=>{
      const title=page.getByRole("banner").getByRole("heading",{name,exact:true})
      await title.waitFor()
      assert(await title.evaluate(el=>{
        const box=el.getBoundingClientRect()
        const version=document.querySelector(".shell-beta").getBoundingClientRect()
        const canvas=document.querySelector(".shell>main").getBoundingClientRect()
        return Math.abs(box.left-Math.max(canvas.left,version.right+12))<1&&Math.abs(box.top+box.height/2-canvas.top/2)<1
      }))
      assert.equal(await page.locator("main").getByRole("heading",{name,exact:true}).count(),0)
    }
    await pageTitle("新对话")
    await checkSurface(page)
    const footer=rail.locator("footer")
    assert.equal((await footer.innerText()).trim(),"")
    assert.equal(await footer.locator("button").count(),2)
    for(const name of ["个人空间","设置"]){
      const control=footer.getByRole("button",{name,exact:true})
      assert(await control.locator("svg").isVisible())
      assert((await control.getAttribute("title")).includes(name))
    }
    const assistants=page.locator(".bot-face")
    assert.deepEqual(await assistants.evaluateAll(nodes=>nodes.map(b=>b.dataset.state)),["idle","idle","idle"])
    await assistants.first().hover()
    await page.locator(".bot-pop[role=tooltip]").getByText("代码助手").waitFor()
    await assistants.first().click()
    await page.getByRole("dialog",{name:"代码助手工作详情"}).waitFor()
    await page.keyboard.press("Escape")
    await page.locator(".bot-pop").waitFor({state:"detached"})
    await assistants.nth(1).press("Enter")
    await page.getByRole("dialog",{name:"规划助手工作详情"}).waitFor()
    await page.getByLabel("任务目标").click()
    await page.locator(".bot-pop").waitFor({state:"detached"})
    // Exercise the accessibility fallback without changing Windows settings.
    const media=await page.context().newCDPSession(page)
    try {
      await media.send("Emulation.setEmulatedMedia",{features:[{name:"prefers-reduced-transparency",value:"reduce"}]})
      assert((await checkSurface(page)).reduced)
    } finally {
      await media.send("Emulation.setEmulatedMedia",{features:[]})
      await media.detach()
    }
    const handle=page.getByRole("separator",{name:"调整左侧栏宽度"})
    const dragRail=async (x,cancel=false)=>{
      const grip=await handle.boundingBox()
      const canvas=await page.locator(".shell>main").boundingBox()
      assert(grip.width>=12 && Math.abs(grip.height-canvas.height)<1)
      assert.equal(grip.x+grip.width/2,canvas.x)
      // Start near the edge of the hit area, well above the visible handle.
      const offset=grip.width/2-2
      await page.mouse.move(canvas.x+offset,200)
      await page.mouse.down()
      await page.mouse.move(x+offset,200,{steps:8})
      await pageTitle("新对话")
      const hint=await handle.evaluate(el=>{
        const bar=getComputedStyle(el,"::before")
        return {height:parseFloat(bar.height),width:parseFloat(bar.width),top:parseFloat(bar.top),
          radius:parseFloat(bar.borderRadius),text:getComputedStyle(el,"::after").content}
      })
      assert(hint.height>=28 && hint.height<=64 && hint.width<=5 && hint.radius>=hint.width/2)
      assert(Math.abs(hint.top-grip.height/2)<1)
      assert(hint.text.includes(x<=144?"松开隐藏侧栏":x+" 像素"),hint.text)
      if(cancel) await page.keyboard.press("Escape")
      await page.mouse.up()
    }
    await dragRail(304)
    assert.equal((await rail.boundingBox()).width,304)
    await dragRail(230,true)
    assert.equal((await rail.boundingBox()).width,304)
    await pageTitle("新对话")
    await checkBrand(page)
    const toggle=page.locator(".shell-toggle")
    const position=await toggle.boundingBox()
    assert.equal(await toggle.getAttribute("aria-expanded"),"true")
    assert.equal(await toggle.locator(".rail-close").isVisible(),true)
    await click("收起侧栏")
    await rail.waitFor({state:"hidden"})
    await pageTitle("新对话")
    await checkBrand(page)
    assert.deepEqual(await toggle.boundingBox(),position)
    assert.equal(await toggle.getAttribute("aria-expanded"),"false")
    assert.equal(await toggle.locator(".rail-open").isVisible(),true)
    await page.keyboard.press("Control+k")
    const finder=page.getByRole("dialog",{name:"全局搜索"})
    await finder.waitFor()
    await checkSearchBackdrop(finder)
    await page.keyboard.press("Escape")
    await finder.waitFor({state:"detached"})
    assert.equal(await rail.isVisible(),false)
    await button("展开侧栏").press("Space")
    assert.equal((await rail.boundingBox()).width,304)
    assert.deepEqual(await toggle.boundingBox(),position)
    await dragRail(110)
    await rail.waitFor({state:"hidden"})
    const closed=await page.locator("main").boundingBox()
    await checkSurface(page)
    const peek=page.locator('.desktop[data-sidebar="peek"]')
    // Real mouse movements can interrupt the dwell in a headed Electron window.
    for(let attempt=0;attempt<3;attempt++){
      await page.mouse.move(8,closed.y+2)
      try {await peek.waitFor({timeout:1200});break}
      catch (e) {
        const stillAtEdge=await page.evaluate(y=>document.elementFromPoint(8,y)?.matches(":hover"),closed.y+2)
        if(stillAtEdge || attempt===2) throw e
      }
    }
    const content=await page.locator("main").boundingBox()
    assert.deepEqual(content,closed)
    await pageTitle("新对话")
    assert(await rail.evaluate(el=>el.getBoundingClientRect().bottom===innerHeight))
    assert(await rail.evaluate(el=>matchMedia("(prefers-reduced-transparency: reduce), (forced-colors: active)").matches||
      getComputedStyle(el).backdropFilter.includes("blur(")))
    await page.mouse.move(620,190)
    await rail.waitFor({state:"hidden"})
    await click("展开侧栏")
    assert.equal((await rail.boundingBox()).width,304)
    await page.locator("[data-left-grip]").dblclick()
    assert.equal((await rail.boundingBox()).width,244)
    await pageTitle("新对话")
    await click("选择画布")
    await click("启用画布")
    const expandBoards=async()=>{
      const project=button("项目 · 个人项目")
      if(await project.getAttribute("aria-expanded")!=="true")await project.click()
      const boards=page.locator(".project-boards-head button[aria-expanded]")
      if(await boards.getAttribute("aria-expanded")!=="true")await boards.click()
      await page.locator(".ct-board").first().waitFor()
    }
    await expandBoards()
    await click("收件提醒")
    await page.getByRole("dialog",{name:"收件提醒"}).waitFor()
    await page.keyboard.press("Escape")
    await click("全局搜索")
    const search=page.getByRole("dialog",{name:"全局搜索"})
    await checkSearchBackdrop(search)
    await search.getByText("画布",{exact:true}).first().waitFor()
    await search.getByText("资料",{exact:true}).first().waitFor()
    const initial=await state()
    await page.getByLabel("搜索目标").fill(initial.assets[0].name)
    await page.keyboard.press("Enter")
    await page.getByRole("tab", {name:"文件与成果",selected:true}).waitFor()
    await pageTitle("资料库")
    await page.locator(".ao-current").waitFor()
    assert.equal(await page.locator(".ao-current h2").innerText(),initial.assets[0].name.replace(/\.[^.]+$/,""))
    await page.keyboard.press("Escape")
    await click("新对话")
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
        const caption=await page.evaluate(()=>navigator.windowControlsOverlay.getTitlebarAreaRect().height)
        assert.equal(caption,40)
        await checkSurface(page)
      }
    }
    await park()
    const font = selector => page.locator(selector).first().evaluate(el => getComputedStyle(el).fontSize)
    assert.equal(await font(".ct-composer textarea"), "16px")
    await click("设置")
    const sizes = page.getByRole("region", {name:"设置"})
    await sizes.getByRole("tab", {name:"模型与授权"}).waitFor()
    await checkBrand(page)
    assert.equal(await sizes.getByLabel("标准").isChecked(), true)
    const theme = sizes.getByLabel("主题", {exact:true})
    await click("浅色")
    const light=await checkSurface(page)
    if(!light.reduced)assert(light.paper[0]>=250&&light.paper[0]>light.paper[2])
    await theme.selectOption("pine")
    const pine=await checkSurface(page)
    if(!pine.reduced)assert(pine.paper[1]>pine.paper[0])
    await theme.selectOption("xcode")
    await sizes.getByLabel("界面字体").selectOption("song")
    await sizes.getByLabel("强调色预设").selectOption("#8651CB")
    await click("深色")
    const dark=await checkSurface(page)
    if(!dark.reduced)assert(dark.paper[0]<50)
    if(process.platform==="win32")assert.equal(await app.evaluate(({nativeTheme})=>nativeTheme.themeSource),"dark")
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
    if(process.platform==="win32")assert.equal(await app.evaluate(({nativeTheme})=>nativeTheme.themeSource),"system")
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
    await checkBrand(page)
    await checkSurface(page)
    assert.equal(await page.locator(".ct-start").evaluate(el=>el.scrollWidth<=el.clientWidth),true)
    await click("设置")
    await sizes.getByLabel("大号").check()
    assert(await page.locator(".settings-build").evaluate(el=>el.scrollWidth<=el.clientWidth),
      "Build information must stay inside the settings navigation")
    await checkScrollButtons(page)
    await sizes.getByLabel("标准").check()
    await click("深色")
    await page.keyboard.press("Escape")
    await page.keyboard.press("Control+k")
    await finder.getByRole("button",{name:"搜索语法"}).click()
    await checkSearchBackdrop(finder)
    await page.keyboard.press("Escape")
    await finder.waitFor({state:"detached"})
    assert.equal(await page.locator(".ct-start").evaluate(el=>getComputedStyle(el).backgroundColor),"rgba(0, 0, 0, 0)")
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
    await expandBoards()
    await page.locator("nav .ct-board").getByRole("button",{name:"潮汐发布会 · 示例",exact:true}).click()
    await page.getByText("已保存",{exact:true}).waitFor()
    await pageTitle("无限画布")
    assert.equal(await page.locator("nav .menu .active").count(),0)
    assert.equal(await page.locator("nav .ct-board button.current").count(),1)
    assert.equal(await page.locator("nav .session-tree").isVisible(),true)
    const nodesBefore=(await state()).boards[0].scene.nodes.length
    const tile=page.locator(".canvas-shell .tile").first()
    await tile.press("Space")
    await page.locator(".canvas-shell .tile.chosen").waitFor()
    // The session rail and the hidden canvas share the same window.
    await button("最近对话").press("Delete")
    assert.equal(await tile.getAttribute("aria-pressed"),"true")
    await click("设置")
    await page.getByRole("region",{name:"设置"}).waitFor()
    await pageTitle("设置")
    await page.evaluate(()=>document.activeElement?.blur())
    await page.keyboard.press("Delete")
    await page.keyboard.press("Escape")
    assert.equal((await state()).boards[0].scene.nodes.length,nodesBefore)
    assert.equal(await tile.getAttribute("aria-pressed"),"true")
    await page.keyboard.press("Escape")
    await page.locator(".canvas-shell .tile.chosen").waitFor({state:"detached"})
    await shot("canvas")
    await click("个人空间")
    await page.getByRole("heading",{name:"个人空间"}).waitFor()
    assert.equal(await page.locator(".canvas-shell").count(),0)
    await click("新对话")
    await click("设置")
    await click("浅色")
    await page.keyboard.press("Escape")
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
    assert.equal(await page.locator(".ct-starter").count(),0)
    await prompt.fill("整理待办清单")
    assert.equal(await button("发送").isEnabled(),true)
    await prompt.fill("待办：确认新品排期")
    await click("选择画布")
    await page.locator(".choice-menu button").first().click()
    // Since preview.15 the session owns the draft. Changing an optional
    // canvas keeps its goal while clearing obsolete canvas selections.
    assert.equal(await prompt.inputValue(),"待办：确认新品排期")
    await prompt.fill("检查订单接口")
    await click("选择画布")
    await page.locator(".choice-menu button").last().click()
    assert.equal(await prompt.inputValue(),"检查订单接口")
    await prompt.fill("")
    await click("设置")
    await click("深色")
    await page.keyboard.press("Escape")
    await page.locator(".ct-composer textarea").waitFor()
    await checkBrand(page)
    await shot("home-dark")
    await click("设置")
    await sizes.getByLabel("大号").check()
    assert.equal(await font(".type-preview"),"18px")
    await page.keyboard.press("Escape")
    assert.equal(await font(".ct-composer textarea"), "18px")
    assert.equal(await font(".session-tabs button"), "15px")
    await click("会话偏好")
    const popover=page.locator(".learning-popover")
    await popover.waitFor()
    assert.equal(await popover.locator('.learning-pills button[aria-pressed="true"]').count(),0)
    const visiblePopover=async()=>{
      const box=await popover.boundingBox()
      const viewport=await page.evaluate(()=>({w:innerWidth,h:innerHeight}))
      assert.ok(box&&box.x>=0&&box.y>=44&&box.x+box.width<=viewport.w&&box.y+box.height<=viewport.h)
    }
    await visiblePopover()
    await shot("learning-popover")
    await popover.getByRole("button",{name:/管理本会话/}).click()
    const learningPage=page.locator(".learning-page")
    await learningPage.waitFor()
    assert.equal(await learningPage.locator('.learning-pills button[aria-pressed="true"]').count(),0)
    await shot("learning-page")
    await click("返回当前会话")
    await prompt.fill("保留会话草稿")
    await click("个人空间")
    await page.getByRole("heading",{name:"个人空间"}).waitFor()
    await page.locator('nav footer .personal-space-entry[aria-current=page]').waitFor()
    await shot("personal-space")
    await click("最近对话")
    await click("打开会话 · 保留会话草稿")
    assert.equal(await prompt.inputValue(),"保留会话草稿")
    await prompt.fill("")
    await resize(970,680)
    await click("会话偏好")
    await popover.waitFor()
    await visiblePopover()
    await page.keyboard.press("Escape")
    await popover.waitFor({state:"detached"})
    assert.ok(await page.locator(".learning-trigger").evaluate(el=>el===document.activeElement))
    await resize(1440,920)
    const previous = await page.locator(".ct-composer textarea").elementHandle()
    await click("新对话")
    // Start navigation replaces the composer and schedules focus for the next frame.
    await page.waitForFunction(el=>!el.isConnected,previous)
    await page.locator(".ct-composer textarea:enabled").waitFor()
    await page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done))))
    await handle.press("Home")
    await click("展开侧栏")
    await click("任务记录")
    const taskRecords=page.locator(".unified-center")
    await taskRecords.waitFor()
    await pageTitle("任务记录")
    assert.equal(await taskRecords.getByRole("button",{name:"云端模型记录"}).count(),0)
    await taskRecords.getByRole("button",{name:"更多筛选"}).click()
    assert.equal(await taskRecords.locator(".secondary-filters select").count(),2)
    assert.equal(await taskRecords.getByLabel("任务归属").count(),1)
    assert.equal(await taskRecords.getByLabel("任务模式").count(),1)
    assert.equal(await page.getByLabel("任务状态或工作方式").count(),0)
    assert.equal(await page.locator(".unified-center .ct-line").count(),0)
    if (process.platform === "win32") {
      const rejectedLook = await page.evaluate(async () => {
        const bad = [
          { accent: "#FFFFFF", fill: "#EEEEEE", paper: "#FFFFFF", ink: "#FAFAFA" },
          { accent: "red", fill: "#3066EB", paper: "#FFFFFF", ink: "#191D27" },
        ]
        const results = []
        for (const colors of bad) {
          try { await window.harness.setCaptionTheme("light", "standard", colors); results.push("accepted") }
          catch { results.push("rejected") }
        }
        return results
      })
      assert.deepEqual(rejectedLook, ["rejected", "rejected"])
    }
    await shot("jobs")
    await resize(1440,900)
    await expandBoards()
    await handle.focus()
    await page.keyboard.press("Shift+ArrowRight")
    await click("收起侧栏")
    await button("展开侧栏").waitFor()
  })
  await session(async({page,button,click,state,shot})=>{
    assert.equal(await page.locator("html").getAttribute("data-theme"),"dark")
    await page.locator('.desktop[data-sidebar="closed"]').waitFor()
    await click("展开侧栏")
    assert.equal((await page.locator("[data-left-rail]").boundingBox()).width,284)
    assert.equal(await button("项目 · 个人项目").getAttribute("aria-expanded"),"true")
    await page.locator("nav .ct-board").getByText("潮汐发布会 · 示例",{exact:true}).waitFor()
    await page.locator("[data-left-grip]").dblclick()
    await page.keyboard.press("Control+,")
    await page.getByRole("region", {name:"设置"}).waitFor()
    assert.equal(await page.getByLabel("大号", {exact:true}).isChecked(), true)
    await page.getByLabel("标准", {exact:true}).check()
    await page.keyboard.press("Escape")
    const s=await state()
    assert.deepEqual(s.jobs, [])
    assert.deepEqual(s.mode_tasks, [])
    assert.equal(await button("返回项目任务").count(),0)
    await page.locator(".project-shell").getByLabel("任务目标").waitFor()
    const projects=await page.evaluate(()=>window.harness.projects.list())
    assert.equal(projects.tasks.length,0)
    await click("任务记录")
    await page.locator(".unified-center").waitFor()
    assert.equal((await state()).mode_tasks.length,0)
    await page.locator("nav .ct-board").getByRole("button",{name:"潮汐发布会 · 示例",exact:true}).click()
    await page.locator("nav .ct-board button.current").waitFor()
    await page.locator(".project-boards-head button[aria-expanded]").click()
    await click("项目 · 个人项目")
    await page.reload()
    await page.getByText("已保存",{exact:true}).waitFor()
    assert.equal(await button("项目 · 个人项目").getAttribute("aria-expanded"),"false")
    await click("项目 · 个人项目")
    const group=page.locator(".project-boards-head button[aria-expanded]")
    assert.equal(await group.getAttribute("aria-expanded"),"false")
    await group.click()
    assert.equal(await page.locator("nav .ct-board button.current").innerText(),"潮汐发布会 · 示例")
    assert.equal((await state()).boards.length,s.boards.length)
  })
  console.log("Centaurus home, session drafts across canvas changes, native denial, restart and theme passed")
} finally {
  if (dirname(scratch)===parent && basename(scratch).startsWith("centaurus-ui-"))
    await rm(scratch,{recursive:true,maxRetries:4,retryDelay:250})
}
