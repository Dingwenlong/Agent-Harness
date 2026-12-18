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
        const headers={status:200,protocol:"HTTP/2",content_types:["text/event-stream","text/event-stream"],
          fields:2,encoding:"absent",transfer:"absent",length:null,body:"validated_sse"}
        const host=textHost(async(w,method,p)=>{
          if(method==="status")return state
          if(method==="history")return {items}
          if(method==="send"){
            const yes=await confirmText(w,{text:p.text,instructions:"只输出文本",model:state.model,
              account:state.account,seconds:120,maxBytes:65536},()=>true)
            if(!yes)return {error:"ERR_PLAN_CANCELLED"}
            if(p.text==="interrupt"){
              items.push({...p,status:"failed",outcome:"pending",answer:null,created_at_ms:1001,
                model:state.model,account:state.account,error:"ERR_STREAM_EOF",input:null,output:null,total:null,
                response_info:{...headers,fields:0,content_types:[],body:"sse"}})
              return {...state,run:{id:p.id,partial:"",stopping:false}}
            }
            if(p.text==="json"){
              items.push({...p,status:"failed",outcome:"pending",answer:null,created_at_ms:1002,
                model:state.model,account:state.account,error:"ERR_STREAM_BODY",input:null,output:null,total:null,
                response_info:{...headers,fields:1,content_types:["application/json; charset=utf-8"],body:"json",length:128}})
              items.push({id:"old",text:"旧记录",status:"failed",outcome:"pending",answer:null,created_at_ms:900,
                model:state.model,account:state.account,error:"ERR_STREAM_MIME",input:null,output:null,total:null})
              return {...state,run:{id:p.id,partial:"",stopping:false}}
            }
            items.push({...p,status:"completed",outcome:"pending",answer:"<b>literal</b>",created_at_ms:1000,
              model:state.model,account:state.account,input:2,output:3,total:5,response_info:headers})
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
  const summary=work.locator(".response-info summary")
  const facts=work.locator(".response-info dl")
  await summary.waitFor()
  assert.match(await summary.innerText(),/HTTP 200.*Content-Type text\/event-stream × 2.*正文 SSE 事件流（已核验）/)
  assert(!await facts.isVisible())
  await summary.click()
  await facts.waitFor()
  assert.deepEqual(await facts.locator("dd").allTextContents(),["HTTP/2","2","未提供","未提供","未提供"])
  await button(work,"不采纳").click()
  await work.locator("footer b").getByText("未采纳").waitFor()
  assert.equal(await work.locator(".result pre b").count(),0)
  assert.equal(await work.locator("nav section button").count(),1)
  await button(work,"新建文本任务").click()
  const third=await preview("interrupt")
  await button(third,"确认发送一次").click()
  await work.getByText(/诊断代码.*ERR_STREAM_EOF/).waitFor()
  await work.getByText(/未收到完成事件/).waitFor()
  await work.getByText(/合计 未知 Token/).waitFor()
  assert.equal(await button(work,"采纳回答").count(),0)
  assert.equal(await work.locator("nav section button").count(),2)
  assert.match(await summary.innerText(),/Content-Type 未提供.*正文 SSE 事件流/)
  assert(!await facts.isVisible())
  await button(work,"新建文本任务").click()
  const fourth=await preview("json")
  await button(fourth,"确认发送一次").click()
  await work.getByText(/诊断代码.*ERR_STREAM_BODY/).waitFor()
  assert.match(await summary.innerText(),/Content-Type application\/json; charset=utf-8.*正文 JSON/)
  await summary.click()
  await facts.getByText("128 字节").waitFor()
  await work.locator("nav section button").filter({hasText:"旧记录"}).click()
  await work.getByText(/旧版未通过响应头检查/).waitFor()
  assert.equal(await summary.count(),0)
  assert.equal(await button(work,"采纳回答").count(),0)
  console.log("Text window isolation, disclosure, cancellation, rendering, review and response diagnostics passed")
}finally{
  if(app){
    for(const w of app.windows().reverse())if(!w.isClosed())await w.close().catch(()=>{})
    await app.close()
  }
  await rm(scratch,{recursive:true,maxRetries:5})
}
