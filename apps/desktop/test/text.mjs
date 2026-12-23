// Exercise the real Centaurus main window and its isolated task view offline.
import assert from "node:assert/strict"
import {mkdtemp,rm} from "node:fs/promises"
import {tmpdir} from "node:os"
import {join} from "node:path"
import {setTimeout as delay} from "node:timers/promises"
import {launchMain,sendPlain} from "./embeddedMain.mjs"

const scratch=await mkdtemp(join(tmpdir(),"centaurus-text-ui-"))
function backend(app,parent,textHost,confirmText){
  const state={config:1,account:"ChatGPT 0001",model:"example",auth:"authorized",quota:"unknown",run:null,
    delivery:{name:"测试项目",session:"12345678",ticket:"a".repeat(32),granted:true,instructions:"只输出文本"}}
  const items=[]
  const headers={status:200,protocol:"HTTP/2",content_types:["text/event-stream","text/event-stream"],
    fields:2,encoding:"absent",transfer:"absent",length:null,body:"validated_sse"}
  const host=textHost(async(w,method,p)=>{
    if(w!==parent)throw Error("Unexpected task owner")
    if(method==="status")return state
    if(method==="history")return {items}
    if(method==="send"||method==="send_plain"){
      const direct=method==="send_plain"
      if(direct){
        if(p.ticket!==state.delivery.ticket)throw Error("wrong disclosure")
        const {ticket,...request}=p
        p=request
      }
      const yes=direct||await confirmText(w,{text:p.text,instructions:"只输出文本",model:state.model,
        account:state.account,seconds:120,maxBytes:65536},()=>host.owner()===parent)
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
  app.fixture={parent,host}
}
let app
try{
  app=await launchMain(scratch,backend)
  await app.evaluate(({app})=>{
    const {parent,host}=app.fixture
    void host.open(parent,"work",{theme:"light",size:"standard"})
  })
  async function until(test,description){
    const end=Date.now()+10000
    do {
      if(await test())return
      await delay(40)
    } while(Date.now()<end)
    assert.fail("Timed out waiting for "+description)
  }
  await until(()=>app.evaluate(({app})=>{
    const {parent,host}=app.fixture
    const [view]=parent.contentView.children
    return host.owner()===parent && view?.webContents.getURL().endsWith("/text.html") && !view.webContents.isLoadingMainFrame()
  }),"embedded text task")
  assert.equal(await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows().length),1)
  // The WebContentsView has its own isolated DOM, separate from the parent page.
  const view=(fn,...args)=>app.evaluate(({app},js)=>
    app.fixture.parent.contentView.children[0].webContents.executeJavaScript(js),
    "("+fn.toString()+")(..."+JSON.stringify(args)+")")
  async function focus(){
    await app.evaluate(({app})=>{
      const {parent}=app.fixture
      if(!parent.isVisible())parent.show()
      parent.focus()
      parent.contentView.children[0].webContents.focus()
    })
    await until(()=>app.evaluate(({app})=>{
      const {parent}=app.fixture
      return parent.isFocused()&&parent.contentView.children[0].webContents.isFocused()
    }),"focus in the embedded task")
  }
  const click=async name=>{
    await focus()
    await until(()=>view(label=>{
      const button=[...document.querySelectorAll("button")].find(b=>b.textContent.trim()===label)
      if(!button||button.disabled)return false
      button.click()
      return true
    },name),name)
  }
  const hasText=text=>until(()=>view(expected=>document.body.innerText.includes(expected),text),text)
  const summary=()=>view(()=>document.querySelector(".response-info summary")?.innerText)
  const facts=()=>view(()=>[...document.querySelectorAll(".response-info dd")].map(el=>el.textContent))
  const historyCount=()=>view(()=>document.querySelectorAll("nav section button").length)
  const factsVisible=()=>view(()=>!!document.querySelector(".response-info[open] dl")?.getClientRects().length)
  const expand=async()=>{
    await view(()=>document.querySelector(".response-info summary").click())
    await until(factsVisible,"expanded response details")
  }
  const button=(page,name)=>page.getByRole("button",{name,exact:true})
  await focus()
  await until(()=>view(()=>!!document.querySelector("textarea:enabled")),"task input")
  assert.equal(await view(()=>window.personalText.surface),"work")
  assert.equal(await view(()=>typeof window.harness),"undefined")
  for(const params of [{approved:true},{url:"x"},{history:[]},{text:"x".repeat(16385)}]){
    const reply=await view(x=>window.personalText.request("send",{
      id:"a".repeat(32),text:"x",expected_config_revision:1,...x}),params)
    assert.equal(reply.error,"ERR_INVALID_REQUEST")
  }
  const fill=async text=>{
    await until(()=>view(()=>!!document.querySelector("textarea:enabled")),"new task input")
    await view(value=>{
      const field=document.querySelector('textarea[aria-label="本次输入"]')
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype,"value").set.call(field,value)
      field.dispatchEvent(new Event("input",{bubbles:true}))
    },text)
    await until(()=>view(()=>!document.querySelector(".box button").disabled),"enabled submit")
  }
  const preview=async text=>{
    await click("规划任务")
    await fill(text)
    const next=app.waitForEvent("window",{timeout:10000})
    await click("核对并发送")
    const page=await next
    page.setDefaultTimeout(8000)
    await page.waitForFunction(()=>document.getElementById("text")?.textContent)
    assert.equal(await page.locator("#text").textContent(),await view(()=>document.querySelector(".plan-raw pre").textContent))
    assert.equal(await page.locator("#disclosure").evaluate(el=>el.scrollWidth<=el.clientWidth+2),true)
    assert.equal(await page.evaluate(()=>typeof window.personalText),"undefined")
    assert(await app.evaluate(({app,screen})=>{
      const [modal]=app.fixture.parent.getChildWindows()
      if(!modal?.isModal()||modal.getParentWindow()!==app.fixture.parent)return false
      const ownerDisplay=screen.getDisplayMatching(app.fixture.parent.getBounds())
      if(screen.getDisplayMatching(modal.getBounds()).id!==ownerDisplay.id)return false
      modal.focus()
      return true
    }))
    return page
  }
  const long="<b>hello</b>\n"+"核对正文\n".repeat(250)
  const first=await preview(long)
  assert(await button(first,"确认发送一次").isDisabled())
  await first.locator("main").evaluate(e=>e.scrollTop=e.scrollHeight)
  await first.waitForFunction(()=>!document.querySelector("#yes").disabled)
  assert.equal(await first.locator("#text b").count(),0)
  await first.locator("#yes").evaluate(e=>e.click())
  assert(!first.isClosed())
  await button(first,"取消").click()
  await hasText("已取消，未发送")
  assert.equal(await view(()=>document.querySelector("textarea").value),long)
  assert.equal(await historyCount(),0)
  await click("文本任务")
  const unexpected=[]
  app.on("window",w=>unexpected.push(w))
  const direct=async text=>{
    await fill(text)
    await focus()
    await sendPlain(app)
  }
  await direct("<b>hello</b>")
  await until(summary,"successful response details")
  assert.equal(await summary(),"网络详情")
  assert(!await factsVisible())
  await expand()
  assert.deepEqual(await facts(),
    ["200","text/event-stream × 2 · SSE 事件流（已核验）","HTTP/2","2","未提供","未提供","未提供"])
  await click("不采纳")
  await until(()=>view(()=>document.querySelector("footer b")?.textContent==="未采纳"),"rejected response")
  assert(!await view(()=>!!document.querySelector(".result pre b")))
  assert.equal(await historyCount(),1)
  await click("新建任务")
  await direct("interrupt")
  await hasText("未收到完成事件")
  assert.match(await view(()=>document.body.innerText),/诊断代码.*ERR_STREAM_EOF/)
  await hasText("合计 未知 Token")
  assert(!await view(()=>[...document.querySelectorAll("button")].some(b=>b.textContent==="采纳回答")))
  assert.equal(await historyCount(),2)
  assert.equal(await summary(),"网络详情")
  assert(!await factsVisible())
  await expand()
  assert.equal((await facts())[1],"未提供 · SSE 事件流")
  await click("新建任务")
  await direct("json")
  await hasText("ERR_STREAM_BODY")
  assert.match(await view(()=>document.body.innerText),/诊断代码.*ERR_STREAM_BODY/)
  assert.equal(await summary(),"网络详情")
  await expand()
  assert.equal((await facts())[1],"application/json; charset=utf-8 · JSON")
  assert(await view(()=>document.querySelector(".response-info dl").innerText.includes("128 字节")))
  await view(()=>[...document.querySelectorAll("nav section button")].find(b=>b.textContent.includes("旧记录")).click())
  await hasText("旧版未通过响应头检查")
  assert(!await view(()=>!!document.querySelector(".response-info summary")))
  assert(!await view(()=>[...document.querySelectorAll("button")].some(b=>b.textContent==="采纳回答")))
  assert.equal(await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows().length),1)
  assert.equal(unexpected.length,0,"plain sends must not open windows")
  await click("返回工作台")
  await until(()=>app.evaluate(({app,BrowserWindow})=>{
    const {parent,host}=app.fixture
    const windows=BrowserWindow.getAllWindows()
    return !host.owner()&&!parent.contentView.children.length&&windows.length===1&&windows[0]===parent
  }),"same main window after leaving text")
  console.log("Main window: embedded text isolation, disclosure, cancellation, rendering, review and response diagnostics passed")
}finally{
  if(app){
    for(const w of app.windows().reverse())if(!w.isClosed())await w.close().catch(()=>{})
    await app.close()
  }
  await rm(scratch,{recursive:true,maxRetries:5})
}
