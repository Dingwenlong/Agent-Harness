// The actual React panel runs in a sandboxed Electron window. All harness
// data, host replies and decisions are synthetic. No daemon or credentials.
import assert from "node:assert/strict"
import {copyFile,mkdtemp,rm,writeFile} from "node:fs/promises"
import {createRequire} from "node:module"
import {tmpdir} from "node:os"
import {dirname,join,resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {build} from "esbuild"
import {_electron} from "playwright-core"

const root=await mkdtemp(join(tmpdir(),"centaurus-learning-ui-"))
const profile=join(root,"profile")
const space="1".repeat(32),session="2".repeat(32),task="3".repeat(32)
const note="4".repeat(32),source="5".repeat(32),proof="6".repeat(32),member="7".repeat(32)

async function launch(){
  await copyFile("web/index.html",join(root,"index.html"))
  await build({stdin:{resolveDir:process.cwd(),loader:"tsx",contents:`
    import React from "react"
    import {createRoot} from "react-dom/client"
    import {flushSync} from "react-dom"
    import {applyLocale} from "./shared/uiLocale"
    import "./web/styles/style.css"
    import {LocalLearning} from "./web/features/learning/localLearning"
    const app=createRoot(document.querySelector("#root"))
    const space="1".repeat(32),session="2".repeat(32),task="3".repeat(32)
    const subscriptions=new Set()
    window.lost=()=>subscriptions.forEach(fn=>fn())
    window.calls=[]
    window.harness={
      projects:{console:{onDisconnect(fn){subscriptions.add(fn);return ()=>subscriptions.delete(fn)}}},
      learning:{
        available:async()=>window.mode,
        clear:async()=>{window.calls.push({action:"clear"})},
        read:async(owner,q)=>{
          window.calls.push({owner,...q})
          if(window.delay===q.domain){
            window.delay=null
            await new Promise(resolve=>{window.finish=resolve})
          }
          if(q.action==="learning.preview")return {title:"synthetic evidence",count:2,kind:"task",expected:0,preview:"6".repeat(32)}
          const item=(id,kind,revision)=>({target:id.repeat(32),revision,kind,usage:"note",
            content:window.mode.enabled?q.domain+" "+kind:""})
          return {items:[item("4","memory",2),...(owner?[item("5","attribution",1)]:[])]}
        },
        recover:async owner=>{window.calls.push({action:"recover",owner});return "cleared"},
        apply:async(owner,q)=>{
          window.calls.push({owner,...q})
          if(window.answer==="cancel")throw Error("ERR_LEARNING_CANCELLED")
          if(window.answer==="unknown")throw Error("ERR_LEARNING_UNKNOWN")
          if(window.answer==="delay")await new Promise(resolve=>{window.finishWrite=resolve})
          return {status:"accepted",revision:3}
        },
      }
    }
    let generation=0
    window.mount=(locale="zh-CN",bot,enabled=true,lookupOnly=false)=>{
      applyLocale(locale)
      window.answer=""
      window.mode={enabled,maintenance:!lookupOnly,bots:true,lookupOnly}
      flushSync(()=>app.render(<LocalLearning key={++generation} space={space} session={session} task={task} bot={bot}/>))
    }
    window.mount()
  `},define:{"process.env.NODE_ENV":'"production"'},bundle:true,outfile:join(root,"app.js")})
  const main=join(root,"main.cjs")
  await writeFile(main,`
    const {app,BrowserWindow,screen}=require("electron")
    let win
    app.whenReady().then(()=>{
      const x=Math.min(...screen.getAllDisplays().map(d=>d.bounds.x))-2300
      win=new BrowserWindow({x,y:0,width:1200,height:830,frame:false,show:false,skipTaskbar:true,
        webPreferences:{backgroundThrottling:false,sandbox:true,contextIsolation:true,nodeIntegration:false}})
      win.showInactive()
      win.loadURL("about:blank")
    })
  `)
  return _electron.launch({executablePath:createRequire(import.meta.url)("electron"),args:[
    main,"--user-data-dir="+profile,"--disable-gpu","--disable-background-networking",
    "--disable-renderer-backgrounding","--disable-backgrounding-occluded-windows","--host-resolver-rules=MAP * ~NOTFOUND"]})
}

async function check(page){
  const head=page.locator(".ll-head")
  const tabs=page.locator(".ll-tabs button")
  const editor=page.locator(".ll-body textarea")
  const ready=()=>page.locator('.ll-body[aria-busy="false"]').waitFor()
  const issue=act=>page.locator('[data-learning-action="'+act+'"]')
  const status=page.locator('.ll-body [role="status"]')
  const calls=action=>page.evaluate(action=>window.calls.filter(c=>c.action===action),action)
  const last=async action=>(await calls(action)).at(-1)
  const answer=choice=>page.evaluate(c=>{window.answer=c},choice)
  assert.equal(await head.getAttribute("aria-expanded"),"false")
  assert.equal(await editor.count(),0)
  await head.focus()
  await page.keyboard.press("Enter")
  await ready()
  assert.equal(await head.getAttribute("aria-expanded"),"true")
  assert.deepEqual(await tabs.allTextContents(),["个人","项目","当前会话"])
  assert.deepEqual(await last("memory.list"),{owner:space,action:"memory.list",domain:"project"})
  await editor.fill("not for personal memory")
  await page.evaluate(()=>{window.delay="personal"})
  await tabs.nth(0).click()
  await page.waitForFunction(()=>!!window.finish)
  assert.equal(await editor.inputValue(),"")
  assert.deepEqual(await last("memory.list"),{owner:null,action:"memory.list",domain:"personal"})
  assert.equal(await page.getByText("核对整组依据").count(),0)
  await tabs.nth(2).click()
  await ready()
  await page.evaluate(()=>window.finish())
  await page.getByText("session memory").waitFor()
  assert.equal(await page.getByText("personal memory").count(),0)
  assert.deepEqual(await last("memory.list"),{owner:space,action:"memory.list",domain:"session",session})
  assert.ok((await calls("clear")).length>=2)

  // Cancel and retry must keep the same draft, selection and revision.
  await page.getByRole("button",{name:"修改"}).click()
  assert.equal(await editor.inputValue(),"session memory")
  await editor.fill(" revised text ")
  await answer("cancel")
  await issue("memory.correct").last().click()
  await ready()
  assert.equal(await editor.inputValue()," revised text ")
  assert.equal(await status.count(),0)
  const edit={owner:space,domain:"session",session,action:"memory.correct",target:note,expected:2,content:"revised text"}
  assert.deepEqual(await calls("memory.correct"),[edit])
  await answer("ok")
  await issue("memory.correct").last().click()
  await ready()
  assert.deepEqual(await calls("memory.correct"),[edit,edit])
  assert.equal(await editor.inputValue(),"")
  assert.equal(await status.textContent(),"操作已核实。")
  await page.getByText("核对整组依据").click()
  await page.getByText("synthetic evidence").waitFor()
  assert.deepEqual(await last("learning.preview"),{owner:space,domain:"session",session,task,action:"learning.preview"})
  assert.equal((await calls("learning.propose")).length,0)
  await issue("learning.propose").click()
  await ready()
  assert.deepEqual(await last("learning.propose"),{owner:space,domain:"session",session,action:"learning.propose",expected:0,preview:proof})
  await issue("memory.correct").first().click()
  await ready()
  const adopted=await last("memory.correct")
  assert.equal(adopted.source,source)
  assert.equal(adopted.source_rev,1)
  assert.equal(adopted.usage,"detail")

  await answer("unknown")
  await issue("memory.revoke").click()
  await ready()
  assert.match(await status.textContent(),/核实/)
  assert.equal((await calls("recover")).length,0)
  await issue("recover").click()
  await ready()
  assert.deepEqual(await last("recover"),{action:"recover",owner:space})
  assert.equal((await calls("memory.revoke")).length,1)
  // Folding and switching domains are both unavailable while a native
  // decision is outstanding. A successful reply re-enables navigation.
  await editor.fill("in flight")
  await answer("delay")
  const prior=(await calls("clear")).length
  await issue("memory.correct").last().click()
  await page.waitForFunction(()=>!!window.finishWrite)
  assert.ok(await head.isDisabled())
  assert.equal(await page.locator(".ll-tabs button:disabled").count(),3)
  await page.evaluate(()=>{document.querySelector(".ll-tabs button").click();document.querySelector(".ll-head").click()})
  assert.equal(await editor.inputValue(),"in flight")
  assert.equal((await calls("clear")).length,prior)
  await page.evaluate(()=>{window.finishWrite();delete window.finishWrite})
  await ready()
  assert.ok(await head.isEnabled())
  assert.equal(await page.locator(".ll-tabs button:disabled").count(),0)
  await head.click()
  assert.equal(await editor.count(),0)
  for(const [lang,title] of [["en","Local memory"],["zh-TW","本機記憶"],["zh-CN","本机记忆"]]){
    await page.evaluate(lang=>window.mount(lang),lang)
    await page.getByRole("button",{name:title}).click()
    await ready()
    for(const width of [1440,1024,390,320]){
      await page.setViewportSize({width,height:820})
      const overflow=await page.locator(".ll-panel").evaluate(async el=>{
        await new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))
        const edge=el.getBoundingClientRect().right+1
        const clipped=Array.from(el.querySelectorAll("*"))
          .filter(e=>e.getBoundingClientRect().right>edge||e.clientWidth&&e.scrollWidth>e.clientWidth+1)
          .map(e=>[e.className||e.tagName,e.clientWidth,e.scrollWidth])
        if(el.scrollWidth>el.clientWidth+1)clipped.push(["scroll",el.scrollWidth,el.clientWidth])
        return clipped
      })
      assert.deepEqual(overflow,[],lang+" at "+width)
    }
  }

  // With learning disabled, only tracking and revocation are available.
  await page.evaluate(()=>window.mount("en",undefined,false))
  await head.click()
  await ready()
  assert.equal(await editor.count(),0)
  assert.equal(await issue("memory.correct").count(),0)
  assert.equal(await page.locator(".ll-row p").count(),0)
  await issue("learning.withdraw").click()
  await ready()
  assert.deepEqual(await last("learning.withdraw"),{owner:space,domain:"project",action:"learning.withdraw",target:source,expected:1})

  // No native host: receipt lookup must not require a list or a write.
  const reads=(await calls("memory.list")).length
  await page.evaluate(()=>window.mount("en",undefined,false,true))
  await head.click()
  await ready()
  await page.getByText(/Confirmation unavailable/).waitFor()
  await issue("recover").click()
  await page.getByText(/Local tracking cleared/).waitFor()
  assert.equal((await calls("memory.list")).length,reads)
  assert.equal(await editor.count(),0)
  assert.equal(await issue("learning.withdraw").count(),0)

  await page.evaluate(()=>window.mount("en"))
  await head.click()
  await ready()
  await editor.fill("offline draft")
  const priorReads=(await calls("memory.list")).length
  await page.evaluate(()=>window.lost())
  await page.getByText("Disconnected.").waitFor()
  assert.ok(await head.isDisabled())
  assert.equal(await page.locator(".ll-tabs button:disabled").count(),3)
  await page.evaluate(()=>{document.querySelector(".ll-head").click();document.querySelector(".ll-tabs button").click()})
  assert.ok(await editor.isDisabled())
  assert.equal(await editor.inputValue(),"")
  assert.equal((await calls("memory.list")).length,priorReads)
  await page.evaluate(id=>window.mount("en",id),member)
  await ready()
  assert.equal(await tabs.count(),0)
  assert.equal(await issue("memory.correct").count(),1)
  assert.deepEqual(await last("memory.list"),{owner:space,action:"memory.list",domain:"bot",bot_id:member})
  await editor.fill("do not retain after disconnect")
  await answer("delay")
  await issue("memory.correct").click()
  await page.waitForFunction(()=>!!window.finishWrite)
  const before=(await calls("memory.list")).length
  await page.evaluate(()=>{window.lost();window.finishWrite()})
  await page.getByText("Disconnected.").waitFor()
  assert.equal(await editor.inputValue(),"")
  assert.ok(await editor.isDisabled())
  assert.equal(await page.locator(".ll-row p").count(),0)
  assert.equal((await calls("memory.list")).length,before)
}

let app
try{
  app=await launch()
  assert.equal(await app.evaluate(({app})=>app.getPath("userData")),profile)
  const page=await app.firstWindow()
  page.setDefaultTimeout(5000)
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.goto(pathToFileURL(join(root,"index.html")).href)
  await check(page)
  assert.deepEqual(errors,[])
  console.log("B3 local learning renderer: scope changes, cancellation, evidence, recovery, maintenance, disconnect, 3 locales and 4 widths passed")
}finally{
  await app?.close()
  assert.equal(dirname(root),resolve(tmpdir()))
  await rm(root,{recursive:true,force:true,maxRetries:5,retryDelay:100})
}
