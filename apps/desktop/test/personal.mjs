// Packaged Windows boundary probe. An alternate Chromium profile must never
// open the user's actual Vault. No OAuth login or internet access is needed.
import assert from "node:assert/strict"
import { _electron } from "playwright-core"
import { mkdtemp, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
const folder=await mkdtemp(join(tmpdir(),"centaurus-plan-"))
const app=await _electron.launch({
  executablePath:resolve(process.argv[2]),
  args:["--user-data-dir="+folder,"--disable-gpu"],
  timeout:30000
})
try{
  const page=await app.firstWindow()
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  page.on("request",r=>{if(/^https?:/.test(r.url()))errors.push("unexpected network")})
  page.setDefaultTimeout(12000)
  const button=name=>page.getByRole("button",{name,exact:true})
  await button("设置").click()
  await button("深色").click()
  await page.getByRole("tab",{name:"模型与授权"}).click()
  await button("Token Plan 授权").waitFor()
  assert.equal(await page.evaluate(()=>typeof window.personalText),"undefined")
  assert.equal(await page.evaluate(()=>typeof window.harness.openText),"undefined")
  for (const action of ["text.send","text.review","text.status","plan.callback","https://invalid.example","approve",{url:"bad"}]){
    const v=await page.evaluate(k=>window.harness.personal(k),action)
    assert.equal(v.notice,"ERR_INVALID_REQUEST")
  }
  for (const method of ["connect","disconnect","configure","cancel"]){
    const v=await page.evaluate(k=>window.harness.personal(k),method)
    assert.equal(v.notice,"ERR_INVALID_REQUEST")
  }
  const view=await page.evaluate(()=>window.harness.personal("status"))
  assert.equal(view.notice,"ERR_ISOLATED_PROFILE")
  await button("Token Plan 授权").click()
  const pane=page.getByRole("dialog",{name:"ChatGPT 账号与模型"})
  await pane.getByText(/自定义数据目录/).waitFor()
  // A sensitive account panel keeps an opaque sheet over the translucent rail.
  assert.ok(await pane.locator("section").evaluate(card=>{
    const style=getComputedStyle(card)
    const ctx=document.createElement("canvas").getContext("2d")
    ctx.fillStyle=style.backgroundColor
    return ctx.fillStyle===style.getPropertyValue("--sheet").trim().toLowerCase()&&
      getComputedStyle(document.getElementById("left-navigation")).backgroundColor==="rgba(0, 0, 0, 0)"
  }))
  assert.equal(await pane.getByRole("button",{name:"Continue with ChatGPT"}).count(),0)
  await button("关闭 ChatGPT 账号与模型").click()
  assert.equal(await pane.count(),0)
  await page.keyboard.press("Escape")
  const goal=page.getByLabel("任务目标")
  await goal.fill("本机草稿不可外发")
  for(const value of [null,"window","send",{mode:"work",text:"must not pass"},{surface:"history",id:"x"},
    {mode:"project",goal:"must not pass"},{surface:"project",sources:[]}]){
    assert.deepEqual(await page.evaluate(v=>window.harness.openWork(v),value),{status:"unavailable"})
  }
  // Work and history intentionally refuse a background window.
  const foreground=async()=>{
    await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].focus())
    await page.waitForFunction(()=>document.hasFocus())
    assert(await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].isEnabled()))
  }
  await foreground()
  await button("选择模型").click()
  await page.getByText("暂未配置可用模型",{exact:true}).waitFor()
  assert.equal(await page.locator(".model-list .model-row").count(),0)
  await button("选择模型").click()
  // An isolated profile cannot select a live model. Reopen a draft saved
  // with the ChatGPT choice to verify that both entry points still deny it.
  await button("打开会话 · 本机草稿不可外发").waitFor()
  await page.evaluate(async()=>{
    const api=window.harness.projects
    const {space,id,generation,title}= (await api.sessions(null,false)).entries[0]
    await api.saveSession({space,id,generation,goal:title,model:"chatgpt",sources:[],kind:"",message:null})
  })
  await button("打开会话 · 本机草稿不可外发").click()
  await button("写给 ChatGPT").waitFor()
  assert.equal(await goal.inputValue(),"本机草稿不可外发")
  await button("发送").click()
  assert.ok(await page.locator(".workspace > .turn-page").evaluate(panel =>
    getComputedStyle(panel).backgroundColor === getComputedStyle(panel.parentElement).backgroundColor
  ))
  await button("打开 ChatGPT").click()
  await button("连接或配置模型").click()
  await page.locator('main[aria-label="设置"]').waitFor({state:"attached"})
  await pane.getByText(/自定义数据目录/).waitFor()
  assert.equal(await pane.getByRole("button",{name:"ChatGPT 文本任务"}).count(),0)
  assert.equal(await page.evaluate(()=>typeof window.harness.openText),"undefined")
  await button("关闭 ChatGPT 账号与模型").click()
  await page.keyboard.press("Escape")
  assert.equal(await page.locator(".goal-message .goal-body").innerText(),"本机草稿不可外发")
  await foreground()
  await button("ChatGPT 规划").click()
  await button("连接或配置模型").click()
  await pane.getByText(/自定义数据目录/).waitFor()
  assert.equal(await pane.getByRole("button",{name:"Continue with ChatGPT"}).count(),0)
  await button("关闭 ChatGPT 账号与模型").click()
  await page.keyboard.press("Escape")
  assert.equal(await page.locator(".goal-message .goal-body").innerText(),"本机草稿不可外发")
  await button("新对话").click()
  assert.equal(await button("ChatGPT").count(),0)
  await button("任务记录").click()
  await foreground()
  await page.locator(".unified-center").waitFor()
  assert.equal(await button("云端模型记录").count(),0)
  await button("设置").click()
  await page.getByRole("tab",{name:"模型与授权"}).click()
  await button("Token Plan 授权").click()
  await pane.getByText(/自定义数据目录/).waitFor()
  await button("关闭 ChatGPT 账号与模型").click()
  assert.deepEqual(errors,[])
  console.log("Personal package pairing, input limits and isolation passed")
}finally{
  await app.close()
  await rm(folder,{recursive:true,maxRetries:5})
}
