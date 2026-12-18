// Desktop regression without an account. Bundle only the isolated window host
// into a throwaway Electron app. It has no daemon, credentials or network route.
import assert from "node:assert/strict"
import { mkdir, mkdtemp, copyFile, rm, writeFile } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { createRequire } from "node:module"
import { build } from "esbuild"
import { _electron } from "playwright-core"

const scratch=await mkdtemp(join(tmpdir(),"centaurus-text-ui-"))
const profile=join(scratch,"profile")
const path=join(scratch,"main.cjs")
let app
try{
  await mkdir(profile)
  await writeFile(join(scratch,"package.json"),JSON.stringify({name:"centaurus-test",version:"1.0.0",main:"main.cjs"}))
  for(const file of ["text.html","text.js","text.css","review.html","review.css","textPreload.cjs","reviewPreload.cjs","centaurus.ico"])
    await copyFile(join("dist",file),join(scratch,file))
  await build({bundle:true,platform:"node",external:["electron"],outfile:path,stdin:{
    resolveDir:process.cwd(),contents:`
      import { app, BrowserWindow } from "electron"
      import { textHost, confirmText } from "./electron/textHost"
      app.whenReady().then(()=>{
        const parent=new BrowserWindow({width:800,height:600})
        parent.loadURL("data:text/html,<title>Offline test</title>")
        const state={config:1,account:"ChatGPT 0001",model:"example",auth:"authorized",quota:"unknown",run:null}
        const items=[]
        const host=textHost(async(w,method,p)=>{
          if(method==="status")return state
          if(method==="history")return {items}
          if(method==="send"){
            const yes=await confirmText(w,{text:p.text,instructions:"只输出文本",model:state.model,
              account:state.account,seconds:120,maxBytes:65536},()=>true)
            if(!yes)return {error:"ERR_PLAN_CANCELLED"}
            items.push({...p,status:"completed",outcome:"pending",answer:"<b>literal</b>",created_at_ms:1000,
              model:state.model,account:state.account,input:2,output:3,total:5})
            return {...state,run:{id:p.id,partial:"",stopping:false}}
          }
          if(method==="review"){
            items.find(i=>i.id===p.id).outcome=p.accept?"accepted":"rejected"
            return state
          }
          throw Error("unexpected operation")
        })
        app.once("test-open",()=>host.open(parent))
      })
    `
  }})
  app=await _electron.launch({executablePath:createRequire(import.meta.url)("electron"),
    args:[scratch,"--user-data-dir="+profile,"--disable-gpu"],timeout:15000})
  const parent=await app.firstWindow()
  const opening=app.waitForEvent("window",{timeout:10000})
  await app.evaluate(({app})=>app.emit("test-open"))
  const work=await opening
  work.setDefaultTimeout(8000)
  const button=(page,name)=>page.getByRole("button",{name,exact:true})
  const field=work.getByLabel("本次输入")
  await field.waitFor()
  assert.equal(await work.evaluate(()=>typeof window.harness),"undefined")
  for(const params of [{approved:true},{url:"x"},{history:[]},{text:"x".repeat(16385)}]){
    const reply=await work.evaluate(x=>window.personalText.request("send",{
      id:"a".repeat(32),text:"x",expected_config_revision:1,...x}),params)
    assert.equal(reply.error,"ERR_INVALID_REQUEST")
  }
  const preview=async (text)=>{
    await field.fill(text)
    const next=app.waitForEvent("window",{timeout:10000})
    await button(work,"核对并发送").click()
    const page=await next
    await page.waitForFunction(()=>document.getElementById("text")?.textContent)
    assert.equal(await page.locator("#text").textContent(),text)
    assert.equal(await page.evaluate(()=>typeof window.personalText),"undefined")
    return page
  }
  const long="核对正文\n".repeat(250)
  const first=await preview(long)
  assert(await button(first,"确认发送一次").isDisabled())
  await first.locator("main").evaluate(e=>e.scrollTop=e.scrollHeight)
  await first.waitForFunction(()=>!document.querySelector("#yes").disabled)
  await button(first,"取消").click()
  await work.getByText(/已取消，未发送/).waitFor()
  assert.equal(await field.inputValue(),long)
  assert.equal(await work.locator("nav section button").count(),0)
  const second=await preview("<b>hello</b>")
  assert.equal(await second.locator("#text b").count(),0)
  await second.locator("#yes").evaluate(e=>e.click())
  assert(!second.isClosed())
  await button(second,"确认发送一次").click()
  await button(work,"不采纳").click()
  await work.locator("footer b").getByText("未采纳").waitFor()
  assert.equal(await work.locator(".result pre b").count(),0)
  assert.equal(await work.locator("nav section button").count(),1)
  console.log("Text window isolation, disclosure, cancellation, rendering and review passed")
}finally{
  if(app){
    for(const w of app.windows().reverse())if(!w.isClosed())await w.close().catch(()=>{})
    await app.close()
  }
  await rm(scratch,{recursive:true,maxRetries:5})
}
