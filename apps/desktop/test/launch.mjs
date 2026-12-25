// LAUNCH-01–10. Exercise the design and production component in a disposable
// offline renderer, without a daemon, private data or an application bridge.
import assert from "node:assert/strict"
import {copyFile,mkdtemp,readFile,rm,writeFile} from "node:fs/promises"
import {createRequire} from "node:module"
import {tmpdir} from "node:os"
import {dirname,join,resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {build} from "esbuild"
import {_electron} from "playwright-core"

const designURL=pathToFileURL(resolve("../../docs/ui/v0.2.2/index.html")).href
const direct=pathToFileURL(resolve("../../docs/ui/v0.2.2/task-center.html")).href
const root=await mkdtemp(join(tmpdir(),"centaurus-launch-"))
const profile=join(root,"profile")
const sizes=[[320,640],[390,844],[600,800],[601,800],[900,680],[901,680],[568,320],[1920,640],[1440,920]]
const copy=[
  ["zh-CN","正在加注燃料，准备前往半人马座…","跳过","正在打开本机项目…","重试"],
  ["en","Fueling up for Centaurus…","Skip","Opening local project…","Retry"],
  ["zh-TW","正在補充燃料，準備前往半人馬座…","略過","正在開啟本機專案…","重試"]
]

async function fixture(){
  assert.deepEqual(await readFile("web/assets/centaurus.svg"),await readFile("../../docs/ui/centaurus.svg"))
  await copyFile("web/index.html",join(root,"index.html"))
  await build({stdin:{loader:"tsx",resolveDir:process.cwd(),contents:`
    import React from "react"
    import {createRoot} from "react-dom/client"
    import {flushSync} from "react-dom"
    import "./web/styles/style.css"
    import "./web/shell/centaurus.css"
    import "./web/shell/shell.css"
    import {captionHeight} from "./shared/desktop"
    import {Launch} from "./web/shell/launch"
    import {applyLocale} from "./shared/uiLocale"
    const root=createRoot(document.querySelector("#root"))
    window.retries=0
    window.render=({animate=true,locale="zh-CN",ready,error}={})=>{
      applyLocale(locale)
      flushSync(()=>root.render(<div className="desktop" style={{"--bar-height":captionHeight+"px"}}>
        <button id="behind">Underlying command</button>
        {!ready&&<Launch animate={animate} retry={()=>window.retries++} error={error}/>}
      </div>))
    }
    window.render()
  `},loader:{".svg":"dataurl"},define:{"process.env.NODE_ENV":'"production"'},
    bundle:true,outfile:join(root,"app.js")})
  const main=join(root,"main.cjs")
  await writeFile(main,`
    const {app,BrowserWindow,screen}=require("electron")
    let win
    app.whenReady().then(()=>{
      const x=Math.min(...screen.getAllDisplays().map(d=>d.bounds.x))-2300
      win=new BrowserWindow({x,y:0,width:1024,height:700,frame:false,show:false,
        webPreferences:{backgroundThrottling:false}})
      win.showInactive()
      win.loadURL("about:blank")
    })
  `)
  return _electron.launch({executablePath:createRequire(import.meta.url)("electron"),
    args:[main,"--user-data-dir="+profile,"--disable-gpu","--disable-renderer-backgrounding",
      "--disable-backgrounding-occluded-windows","--disable-background-networking","--host-resolver-rules=MAP * ~NOTFOUND"]})
}

async function scene(page,prefix){
  const state=await page.locator("#launch[open]").evaluate((el,p)=>{
    const timing=selector=>{
      const a=el.querySelector(selector).getAnimations()[0]
      const {delay,duration}=a.effect.getTiming()
      return [a.animationName.replace(/^launch-/,""),delay,duration]
    }
    return {message:el.querySelector("#launch-message").textContent,
      mark:el.querySelector("img").naturalWidth>0,mask:!!el.querySelector("g[mask] ."+p+"bubbles"),
      stops:["wave","ignition","traveller","arrival"].map(s=>timing("."+p+s)),
      text:[timing("span:first-child"),timing("span:last-child")]}
  },prefix)
  assert.deepEqual(state,{message:copy[0][1],mark:true,mask:true,
    stops:[["refuel",0,1350],["pulse",1190,660],["depart",1460,1000],["pulse",2440,520]],
    text:[["accent",0,1400],["accent",1400,1500]]})
  for(const [width,height] of sizes){
    if(!prefix)await page.evaluate(()=>document.querySelector("#replay").click())
    await page.setViewportSize({width,height})
    const metrics=await page.evaluate(async p=>{
      await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))
      const box=selector=>document.querySelector("#launch "+selector).getBoundingClientRect()
      const tank=box("."+p+"tank"),target=box("."+p+"landing")
      const text=box("#launch-message"),button=box("button")
      const path=document.getElementById(p+"course")
      const start=path.getPointAtLength(0),end=path.getPointAtLength(path.getTotalLength())
      const inside=r=>r.width>0&&r.height>0&&r.left>=0&&r.top>=0&&r.right<=innerWidth&&r.bottom<=innerHeight
      const overlaps=r=>r.left<target.right&&r.right>target.left&&r.top<target.bottom&&r.bottom>target.top
      return {size:[innerWidth,innerHeight],inside:[tank,target,text,button].every(inside),
        overlap:overlaps(text)||overlaps(button)||!!p&&button.top<parseFloat(getComputedStyle(document.querySelector("#launch")).getPropertyValue("--bar-height")||0),
        alignment:Math.max(Math.abs(start.x-tank.left-tank.width*52.7/80),Math.abs(start.y-tank.top-tank.height*39.7/80),
          Math.abs(end.x-target.left-target.width/2),Math.abs(end.y-target.top-target.height/2))}
    },prefix)
    assert.deepEqual(metrics.size,[width,height])
    assert(metrics.inside&&!metrics.overlap&&metrics.alignment<1,JSON.stringify(metrics))
  }
}

async function still(page){
  assert.deepEqual(await page.locator("#launch[open]").evaluate(el=>[
    el.getAnimations({subtree:true}).filter(a=>a.animationName).length,
    getComputedStyle(el.querySelector("img")).opacity,
    getComputedStyle(el).getPropertyValue("--sky").trim()
  ]),[0,"1","#080f22"])
}

async function design(page){
  const launch=page.locator("#launch[open]")
  const replay=()=>page.evaluate(()=>document.querySelector("#replay").click())
  await page.goto(direct)
  assert.equal(await launch.count(),0)
  const icons=await page.locator('.navitem[href="#tasks"] path,.tc-line[href="#tasks/brief"] .tc-icon path,.tc-line[href="#tasks/plan"] .tc-icon path')
    .evaluateAll(paths=>paths.map(p=>p.getAttribute("d")))
  assert.equal(new Set(icons).size,3)
  assert.match(icons[0],/a10 10/)
  for(const expanded of ["false","true"]){
    await page.click("#fold")
    assert.equal(await page.getAttribute("#fold","aria-expanded"),expanded)
  }
  await page.goto(designURL)
  await scene(page,"")
  await page.keyboard.press("Tab")
  assert(await page.evaluate(()=>document.activeElement===document.body||!!document.activeElement.closest("#launch")))
  await page.keyboard.press("Escape")
  await launch.waitFor({state:"hidden"})
  // An old timer must never cut a new replay short.
  await replay()
  await page.waitForTimeout(550)
  await page.evaluate(()=>{
    document.querySelector("#launch button").click()
    document.querySelector("#replay").click()
    window.began=performance.now()
  })
  await page.waitForFunction(()=>!document.querySelector("#launch").open)
  const elapsed=await page.evaluate(()=>performance.now()-window.began)
  assert(elapsed>2700&&elapsed<4500,elapsed)
  await replay()
  await page.evaluate(()=>{location.hash="tasks/brief"})
  await page.waitForSelector("[data-decision=accepted]")
  assert.equal(await launch.count(),0)
  await page.click("[data-decision=accepted]")
  await page.click(".tc-back")
  await page.setViewportSize({width:390,height:320})
  await page.selectOption("#tc-scope","product")
  await page.fill(".tc input","体验会")
  const current=()=>page.evaluate(()=>[location.href,document.querySelector("#tc-scope").value,
    document.querySelector(".tc input").value,document.querySelector("main").scrollTop,
    document.querySelector('.tc-line[href="#tasks/brief"] .tc-state').textContent])
  await page.emulateMedia({reducedMotion:"reduce"})
  await page.evaluate(()=>{document.querySelector('[data-action="theme"]').click();document.querySelector("main").scrollTop=30})
  const before=await current()
  assert(before[3]>0)
  assert.equal(before[4],"已通过")
  await page.click("#options summary")
  await page.getByRole("button",{name:"重播启航"}).click()
  await still(page)
  await page.click("#launch button")
  assert.deepEqual(await current(),before)
  await page.fill(".tc input","No matching item")
  assert.match(await page.textContent(".tc-empty"),/当前筛选/)
  await page.setViewportSize({width:1024,height:700})
  await page.goto(designURL+"#history/chief")
  assert.equal(await launch.count(),0)
  assert.equal(await page.textContent(".first-flight h3"),"第一段航程，从对话开始")
  await page.click('.first-flight a[href="#chat/chief"]')
  await page.waitForURL(designURL+"#chat/chief")
  await page.waitForSelector("#co-vision")
  assert.equal(await page.locator('.co-follow').count(),0)
  assert.equal(await launch.count(),0)
  await page.goto(designURL+"#history/chief")
  await page.selectOption("#project",{label:"个人项目"})
  assert.match(await page.textContent("main"),/个人项目未授权/)
  assert.equal(await page.locator(".first-flight").count(),0)
}

async function component(page){
  await page.emulateMedia({reducedMotion:"no-preference"})
  await page.goto(pathToFileURL(join(root,"index.html")).href)
  const launch=page.locator("#launch[open]")
  const render=opts=>page.evaluate(o=>window.render(o),opts)
  await scene(page,"launch-")
  assert.equal(await page.locator("#replay").count(),0)
  await page.evaluate(()=>{window.first=document.querySelector(".launch-traveller").getAnimations()[0]})
  for(const [locale,line,label] of copy){
    await render({locale})
    assert.equal(await page.textContent("#launch-message"),line)
    assert.equal(await page.textContent(".launch-skip"),label)
    assert(await page.evaluate(()=>window.first===document.querySelector(".launch-traveller").getAnimations()[0]))
  }
  for(const key of ["Tab","Shift+Tab"]){
    await page.keyboard.press(key)
    assert(await page.locator(".launch-skip:focus").count())
  }
  await page.keyboard.press("Escape")
  await page.waitForSelector(".launch-wait")
  await page.waitForTimeout(3100)
  assert.equal(await launch.getAttribute("aria-busy"),"true")
  for(const [locale,,,wait,retry] of copy){
    await render({locale})
    assert.equal(await page.textContent("#launch [role=status]"),wait)
    await render({locale,error:"Load failed · E101"})
    assert.equal(await page.textContent("#launch [role=alert]"),"Load failed · E101")
    assert.equal(await launch.getAttribute("aria-busy"),"false")
    assert.equal(await page.textContent("#launch button:focus"),retry)
    await page.keyboard.press("Enter")
    await render({locale})
    assert.equal(await page.textContent("#launch [role=status]"),wait)
  }
  assert.equal(await page.evaluate(()=>window.retries),3)
  await render({ready:true})
  assert.equal(await launch.count(),0)
  await render({animate:false})
  assert.equal(await launch.getAttribute("data-scene"),"false")
  await render({ready:true})
  await render({})
  await render({error:"Store unavailable"})
  assert.equal(await page.textContent("#launch [role=alert]"),"Store unavailable")
  await render({})
  assert.equal(await launch.getAttribute("data-scene"),"false")
  await render({ready:true})
  await render({})
  await page.evaluate(()=>{document.documentElement.dataset.theme="dark"})
  await page.emulateMedia({reducedMotion:"reduce"})
  await page.waitForSelector('#launch[data-motion="false"]')
  await still(page)
  await page.emulateMedia({reducedMotion:"no-preference"})
  await still(page)
  await page.click(".launch-skip")
  await page.waitForSelector(".launch-wait")
  await render({ready:true})
  await render({})
  assert.equal(await launch.getAttribute("data-scene"),"true")
  await render({ready:true})
  assert.equal(await launch.count(),0)
}

let app
try{
  app=await fixture()
  assert.equal(await app.evaluate(({app})=>app.getPath("userData")),profile)
  const page=await app.firstWindow()
  page.setDefaultTimeout(5000)
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("Unexpected network request")})
  page.on("console",m=>{if(m.type()==="error")errors.push(m.text())})
  await page.emulateMedia({reducedMotion:"no-preference"})
  await design(page)
  await component(page)
  assert.deepEqual(errors,[])
  console.log("LAUNCH-01–10 offline design + desktop component passed · 9 viewports, 3 languages, no network or CSP violations")
}finally{
  await app?.close()
  assert.equal(dirname(root),resolve(tmpdir()))
  await rm(root,{recursive:true,force:true,maxRetries:5,retryDelay:100})
}
