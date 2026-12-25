// Exercise both real settings hosts. Substitute only personal status and the
// embedded view's exit. workSurface.mjs checks the isolated WebContentsView.
import assert from "node:assert/strict"
import { initializeDesktopProfile } from "./runtimeFixture.mjs"
import { mkdtemp, readdir, rm, writeFile } from "node:fs/promises"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { _electron } from "playwright-core"
import { openCurrentBoard } from "./boardNavigation.mjs"

const scratch=await mkdtemp(join(tmpdir(),"centaurus-settings-"))
const profile=join(scratch,"profile")
let app
try{
  await initializeDesktopProfile(scratch, profile)
  app=await _electron.launch({
    executablePath:createRequire(import.meta.url)("electron"),
    args:[".","--user-data-dir="+profile,"--disable-gpu"],timeout:25000
  })
  const page=await app.firstWindow()
  page.setDefaultTimeout(10000)
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  page.on("request",r=>{if(/^https?:/.test(r.url()))errors.push("unexpected network")})
  app.on("window",()=>errors.push("unexpected task window"))
  await app.evaluate(({app,ipcMain},profile)=>{
    if(app.isPackaged||app.getPath("userData")!==profile)throw Error("isolated profile required")
    const fixture=app.personalFixture={auth:"ready",opened:[],revision:0,next:null}
    ipcMain.removeHandler("personal-plan")
    ipcMain.handle("personal-plan",(_event,{action})=>{
      if(action==="cancel")fixture.auth="ready"
      else if(action!=="status")throw Error("unexpected account action")
      const auth=fixture.auth
      return {
        auth_state:auth==="ready"||auth==="unconfigured"?"authorized":auth,
        selected:auth==="ready"?{slug:"fixture",display_name:"本机测试模型"}:undefined,
        configured:auth==="ready",quota_state:"unknown",config_revision:++fixture.revision,
        flow:auth==="authorizing"?"pending":undefined
      }
    })
    ipcMain.removeHandler("personal-work-open")
    ipcMain.handle("personal-work-open",(_event,...args)=>{
      fixture.opened.push(args)
      const next=fixture.next
      if(!next)throw Error("unexpected task")
      fixture.next=null
      fixture.auth=next.auth
      return next.exit
    })
  },profile)
  assert.equal(await page.evaluate(()=>typeof window.harness.openText),"undefined")
  assert.equal(await page.evaluate(()=>typeof window.personalText),"undefined")
  const button=name=>page.getByRole("button",{name,exact:true})
  const click=name=>button(name).click()
  const panel=page.getByRole("dialog",{name:"ChatGPT 账号与模型"})
  const start=async()=>{
    await click("设置")
    await page.getByRole("tab",{name:"模型与授权"}).click()
    await click("Token Plan 授权")
    await panel.waitFor()
  }
  const back=async()=>{
    await click("关闭 ChatGPT 账号与模型")
    await panel.waitFor({state:"hidden"})
    await page.keyboard.press("Escape")
  }
  const history="查看本机文本记录"
  const launch=async(label,auth,exit={status:"closed"})=>{
    await app.evaluate(({app},next)=>{app.personalFixture.next=next},{auth,exit})
    await click(label)
  }

  const goal=page.getByLabel("任务目标",{exact:true})
  await goal.fill("留在个人项目中的草稿")
  await start()
  assert.equal(await button("ChatGPT 文本任务").count(),0)
  await launch(history,"disconnected")
  await panel.getByText("未连接",{exact:true}).waitFor()
  await launch(history,"ready")
  await panel.locator("dl").getByText("本机测试模型",{exact:true}).waitFor()
  await back()
  assert.equal(await goal.inputValue(),"留在个人项目中的草稿")
  assert.deepEqual((await readdir(profile)).filter(name=>name==="content"||name.startsWith("studio.sqlite3")),[])

  await openCurrentBoard(page)
  const title=page.getByLabel("画布任务目标",{exact:true})
  await title.fill("留在画布的标题")
  await start()
  await launch(history,"unconfigured",{status:"setup"})
  await panel.getByText("尚未关联",{exact:true}).waitFor()
  await launch(history,"authorizing")
  await panel.getByText("等待授权",{exact:true}).waitFor()
  assert.equal(await button(history).count(),0)
  await click("取消授权")
  await button(history).waitFor()
  await back()
  assert.equal(await title.inputValue(),"留在画布的标题")

  // Simulate a saved answer that was not in the canvas's previous snapshot.
  const file=join(scratch,"answer.txt")
  const answer="已确认保存的回答副本"
  await writeFile(file,answer)
  await app.evaluate(({dialog},file)=>{
    dialog.showOpenDialog=async()=>({canceled:false,filePaths:[file]})
  },file)
  const asset=await page.evaluate(async()=> (await window.harness.importFiles()).ids[0])
  await start()
  await launch(history,"ready",{status:"closed",asset})
  await page.getByLabel("资料正文").filter({hasText:answer}).waitFor()
  assert.equal(await panel.count(),0)
  const calls=await app.evaluate(({app})=>app.personalFixture.opened)
  assert.deepEqual(calls,Array.from({length:5},()=>["history"]))
  assert.deepEqual(errors,[])
  console.log("Settings open history only, refresh status, preserve drafts and reopen saved answers")
}finally{
  await app?.close()
  await rm(scratch,{recursive:true,maxRetries:5,retryDelay:200})
}
