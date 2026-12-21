// The production app, project permissions, embedded view, renderer IPC and
// disclosure are exercised offline. Only the paired personal daemon is replaced.
// Native credential storage and the actual wire protocols have Rust tests.
import assert from "node:assert/strict"
import {copyFile,cp,mkdir,mkdtemp,readFile,readdir,rm,writeFile} from "node:fs/promises"
import {createRequire} from "node:module"
import {join,resolve} from "node:path"
import {tmpdir} from "node:os"
import {setTimeout as delay} from "node:timers/promises"
import {build} from "esbuild"
import {_electron} from "playwright-core"

const ids=["Claude","Gemini","DeepSeek"]
const urls=["https://api.anthropic.com/v1/messages","https://generativelanguage.googleapis.com/v1beta/openai/chat/completions","https://api.deepseek.com/chat/completions"]
const profiles=ids.map((id,i)=>({id,url:urls[i],revision:0,model:""}))
const channel=`
async function packageBinary(){
  if(app.isPackaged||!app.commandLine.hasSwitch("user-data-dir"))throw Error("not isolated")
  return "fixture"
}
function attach(win,file,valid,textOwner){
  const trace=app.trace={calls:[],sent:[]}
  const profiles=${JSON.stringify(profiles)}
  const items=[]
  let active=true
  const live=()=>active&&valid()
  return {open:async()=>{},close:()=>{active=false},live,
    act:async()=>{throw Error("No ChatGPT account")},
    rpc:async(method,p,permit)=>{
      trace.calls.push({method,p})
      if(method==="provider.list")return {profiles:profiles.map(c=>({...c,private:"not for renderer"}))}
      if(method==="provider.history")return {items:items.map(item=>({...item,permit:"not for renderer"}))}
      if(method==="provider.review"){
        const item=items.find(item=>item.id===p.id)
        if(!item)throw "ERR_SCOPE_INVALID"
        if(item.outcome!=="pending")throw "ERR_IDEMPOTENCY_CONFLICT"
        item.outcome=p.accept?"accepted":"rejected"
        return {private:"not for renderer"}
      }
      const config=profiles.find(c=>c.id===(p.endpoint_id??p.provider))
      if(!config||config.revision!==p.expected_config_revision)throw "ERR_POLICY_CHANGED"
      if(method==="credential.prompt"){
        if(app.cancel)return {cancelled:true}
        config.model=p.operation==="save"?p.model:""
        config.revision++
        return {saved:true,private:"not for renderer"}
      }
      if(method!=="provider.send"||p.model!==config.model||!permit)throw "ERR_INVALID_REQUEST"
      const yes=await confirmText(textOwner(),{account:config.id,vendor:config.id,model:p.model,
        text:p.text,instructions:config.url,seconds:120,maxBytes:65536,tools:true},live)
      if(!yes||!await permit())throw "ERR_PLAN_CANCELLED"
      trace.sent.push(p)
      const id=String(trace.sent.length).padStart(32,"0"),answer="answer "+p.model
      items.unshift({id,answer,text:p.text,model:p.model,account:p.provider,status:"completed",outcome:"pending",
        created_at_ms:Date.now(),input:10,output:12,total:22})
      return {id,answer,private:"not for renderer"}
    }}
}
`

const root=await mkdtemp(join(tmpdir(),"centaurus-api-"))
const profile=join(root,"profile"),dir=join(root,"apps","desktop")
let app
try{
  const bin=process.platform==="win32"?"agent-daemon.exe":"agent-daemon"
  const release=join(root,"target","release")
  await mkdir(release,{recursive:true})
  await copyFile(resolve("../../target/release",bin),join(release,bin))
  await mkdir(dir,{recursive:true})
  await cp("dist",join(dir,"dist"),{recursive:true})
  await writeFile(join(dir,"package.json"),JSON.stringify({name:"providers-offline",version:"1.0.0",main:"dist/main.cjs"}))
  let offline=false
  await build({entryPoints:["electron/main.ts"],bundle:true,platform:"node",external:["electron"],
    outfile:join(dir,"dist","main.cjs"),plugins:[{name:"offline-providers",setup(build){
      build.onLoad({filter:/[\\/]personal\.ts$/},async({path})=>{
        const source=await readFile(path,"utf8")
        const start=source.indexOf("async function packageBinary()")
        const end=source.indexOf("async function promptUsage(")
        assert(start>0&&end>start)
        offline=true
        return {contents:source.slice(0,start)+channel+source.slice(end),loader:"ts"}
      })
    }}]})
  assert(offline)
  app=await _electron.launch({executablePath:createRequire(import.meta.url)("electron"),
    args:[dir,"--user-data-dir="+profile,"--disable-gpu"],timeout:30000})
  const page=await app.firstWindow()
  page.setDefaultTimeout(10000)
  assert.equal(await app.evaluate(({app})=>app.getPath("userData")),profile)
  await app.evaluate(({app,BrowserWindow})=>{
    app.windowForTest=BrowserWindow.getAllWindows()[0]
    app.requests=0
    globalThis.fetch=async()=>{app.requests++;throw Error("unexpected fetch")}
    app.windowForTest.focus()
  })
  const button=name=>page.getByRole("button",{name,exact:true})
  await button("设置").click()
  await button("管理 ChatGPT").waitFor()
  assert(!/导入模型包|本机模型|个人模型/.test(await page.locator("body").innerText()))
  await button("管理自定义模型").click()
  assert.equal(await page.evaluate(()=>typeof window.personalText),"undefined")
  const view=(fn,...args)=>app.evaluate(({app},script)=>
    app.windowForTest.contentView.children[0]?.webContents.executeJavaScript(script),
    "("+fn.toString()+")(..."+JSON.stringify(args)+")")
  const wait=async(fn,value)=>{
    for(let i=0;i<120;i++){
      if(await view(fn,value))return
      await delay(60)
    }
    assert.fail("Not ready: "+fn+" "+(await view(()=>document.body?.innerText)))
  }
  const focus=async()=>{
    await app.evaluate(({app})=>{
      app.windowForTest.focus()
      app.windowForTest.contentView.children[0].webContents.focus()
    })
    await wait(()=>document.hasFocus())
  }
  const rpc=(op,p={})=>view((op,p)=>window.personalText.request(op,p),op,p)
  const trace=()=>app.evaluate(({app})=>app.trace)
  await wait(()=>document.querySelectorAll("nav section button:enabled").length===3)
  assert.deepEqual(await rpc("custom_list"),{profiles})
  assert.deepEqual(await rpc("custom_history"),{items:[]})
  assert.equal(await view(()=>document.querySelectorAll("input").length),1)
  assert.equal(await view(()=>!!document.querySelector('input[type="password"]')),false)
  assert.ok(await view(()=>document.body.innerText.includes("旧版密钥不会自动导入")))
  await focus()
  const before=await trace()
  const save={provider:"Claude",model:"sample",expected_config_revision:0}
  const send={...save,text:"test",expected_config_revision:1}
  for(const [method,p] of [
    ["history",{}],["credential.prompt",save],["custom_save",{...save,provider:"Other"}],
    ["custom_history",{session:"a".repeat(32)}],["provider.history",{}],
    ["custom_review",{id:"a".repeat(32),accept:true,space:"a".repeat(32)}],
    ["custom_review",{id:"a".repeat(32),accept:"yes"}],["custom_review",{id:"bad",accept:true}],
    ["custom_save",{...save,key:"fixture"}],["custom_save",{...save,model:"invalid id"}],
    ["custom_save",{...save,expected_config_revision:-1}],["custom_list",{key:"fixture"}],
    ["custom_remove",save],["custom_send",{...send,permit:"fake"}],["custom_send",{...send,approved:true}],
    ["custom_send",{...send,url:"https://invalid.example"}],["custom_send",{...send,text:"字".repeat(5500)}],
    ["custom_send",{...send,text:"a\u200bb"}],
  ])assert.deepEqual(await rpc(method,p),{error:"ERR_INVALID_REQUEST"})
  assert.deepEqual(await trace(),before)
  assert.deepEqual(await rpc("custom_review",{id:"f".repeat(32),accept:true}),{error:"ERR_SCOPE_INVALID"})
  await app.evaluate(({app})=>{app.cancel=true})
  assert.deepEqual(await rpc("custom_save",save),{cancelled:true})
  assert.deepEqual(await rpc("custom_list"),{profiles})
  await app.evaluate(({app})=>{app.cancel=false})
  for(const [idx,provider] of ids.entries()){
    const model="sample-"+provider,text="input "+idx
    const args={provider,model,expected_config_revision:1}
    await focus()
    await view(i=>document.querySelectorAll("nav section button")[i].click(),idx)
    await wait(name=>document.querySelector("h1")?.textContent===name,provider)
    await view(value=>{
      const field=document.querySelector("input")
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(field,value)
      field.dispatchEvent(new Event("input",{bubbles:true}))
    },model)
    await wait(()=>{
      const button=document.querySelector(".custom-actions button.primary")
      if(!button||button.disabled)return false
      button.click()
      return true
    })
    await wait(()=>document.querySelector("textarea")?.disabled===false)
    assert.deepEqual((await trace()).calls.at(-2),{method:"credential.prompt",
      p:{operation:"save",endpoint_id:provider,model,expected_config_revision:0}})
    assert.deepEqual((await rpc("custom_list")).profiles[idx],{id:provider,model,url:urls[idx],revision:1})
    assert.deepEqual(await rpc("custom_save",{...args,expected_config_revision:0}),{error:"ERR_POLICY_CHANGED"})
    for(const accepted of [false,true]){
      await focus()
      const pending=app.waitForEvent("window",{timeout:10000})
      let reply
      if(accepted){
        await view(value=>{
          const field=document.querySelector("textarea")
          Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype,"value").set.call(field,value)
          field.dispatchEvent(new Event("input",{bubbles:true}))
        },text)
        await wait(()=>{
          const button=document.querySelectorAll(".custom-actions .primary")[1]
          if(!button||button.disabled)return false
          button.click()
          return true
        })
      }else reply=rpc("custom_send",{...args,text})
      const preview=await pending
      preview.setDefaultTimeout(8000)
      await preview.waitForFunction(()=>document.getElementById("text")?.textContent)
      assert.equal(await preview.locator("#text").textContent(),text)
      assert.equal(await preview.locator("#instructions").textContent(),urls[idx])
      assert.match(await preview.locator("#meter").innerText(),/最多 6 轮/)
      assert.match(await preview.locator("#scope").innerText(),/另行确认/)
      assert.match(await preview.locator("#retention").innerText(),/保存输入、回答和用量记录/)
      assert(!(await preview.locator("body").innerText()).includes("not for renderer"))
      await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows().find(w=>w.isModal()).focus())
      await preview.locator("#disclosure").evaluate(el=>el.scrollTop=el.scrollHeight)
      await preview.locator(accepted?"#yes":"#no").click()
      if(accepted){
        await wait(()=>document.querySelector("footer .decision b")?.textContent==="待验收")
        assert.deepEqual(await view(()=>[...document.querySelectorAll(".result pre")].map(el=>el.textContent)),[text,"answer "+model])
        assert.match(await view(()=>document.querySelector(".usage").textContent),/10 .*12 .*22 Token/)
      }else assert.deepEqual(await reply,{cancelled:true})
      assert.equal((await trace()).sent.length,idx+Number(accepted))
    }
    const req=(await trace()).sent[idx]
    assert.match(req.permit,/^[a-f0-9]{64}$/)
    assert.deepEqual(req,{...args,text,permit:req.permit})
    await focus()
    const {items}=await rpc("custom_history")
    assert.equal(items.length,idx+1)
    assert.equal(items[0].account,provider)
    assert(!JSON.stringify(items).includes("not for renderer"))
    const accept=idx!==1
    await view(accept=>[...document.querySelectorAll("footer button")].find(el=>
      el.textContent===(accept?"采纳回答":"不采纳")).click(),accept)
    await wait(status=>document.querySelector("footer .decision b")?.textContent===status,accept?"已采纳":"未采纳")
    assert.deepEqual((await trace()).calls.at(-2),{method:"provider.review",p:{id:items[0].id,accept}})
    assert.deepEqual(await rpc("custom_review",{id:items[0].id,accept:!accept}),{error:"ERR_IDEMPOTENCY_CONFLICT"})
    assert.deepEqual(await rpc("custom_remove",args),{saved:true})
    assert.deepEqual((await trace()).calls.at(-1),{method:"credential.prompt",
      p:{operation:"remove",endpoint_id:provider,model,expected_config_revision:1}})
    assert.equal((await rpc("custom_list")).profiles[idx].model,"")
    await view(()=>document.querySelector("footer>button").click())
    await wait(()=>document.querySelector("textarea")?.value==="")
  }
  await view(()=>document.querySelector("nav section:last-of-type button:last-of-type").click())
  await wait(()=>document.querySelector(".result .question")?.textContent==="input 0")
  assert.equal(await view(()=>document.querySelector("footer .decision b").textContent),"已采纳")
  assert.equal(await view(()=>document.querySelectorAll("footer .primary,textarea").length),0)
  assert.equal((await trace()).sent.length,3)
  assert.equal(await app.evaluate(({app})=>app.requests),0)
  assert(!(await readdir(profile)).some(name=>/^custom-.*\.bin/.test(name)))

  // If the project policy changes while confirmation is open, revoke the
  // permit. A genuine click must not turn a stale snapshot into permission.
  const {outputFiles}=await build({entryPoints:["electron/customModels.ts"],bundle:true,
    platform:"node",format:"esm",write:false})
  const {customRequest}=await import("data:text/javascript;base64,"+Buffer.from(outputFiles[0].contents).toString("base64"))
  let token="a".repeat(64)
  const noPermit=async()=>assert.fail("local history/review requested a send permit")
  for(const items of [[{account:"ChatGPT"}],[{id:"a".repeat(32),account:"Claude"}],Array(9).fill({})]){
    await assert.rejects(customRequest("custom_history",{},async()=>({items}),()=>true,noPermit),
      e=>e==="ERR_CUSTOM_HISTORY")
  }
  let active=true
  await assert.rejects(customRequest("custom_history",{},async()=>{active=false;return {items:[]}},()=>active,noPermit),
    e=>e==="ERR_POLICY_CHANGED")
  await assert.rejects(customRequest("custom_send",send,async(method,p,recheck)=>{
    assert.equal(method,"provider.send")
    assert.equal(p.permit,token)
    token="b".repeat(64)
    assert.equal(await recheck(),false)
    throw "ERR_PLAN_CANCELLED"
  },()=>true,async()=>token),e=>e==="ERR_POLICY_CHANGED")
  console.log("Three providers passed isolated metadata, revisions, disclosure, cancellation, policy recheck, removal, history and human review")
}finally{
  await app?.close()
  await rm(root,{recursive:true,force:true,maxRetries:5})
}
