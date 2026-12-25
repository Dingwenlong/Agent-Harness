// The production app, project permissions, embedded view, renderer IPC and
// disclosure are exercised offline. Only the paired personal daemon is replaced.
// Native credential storage and the actual wire protocols have Rust tests.
import assert from "node:assert/strict"
import { initializeDesktopProfile } from "./runtimeFixture.mjs"
import {copyFile,cp,mkdir,mkdtemp,readFile,readdir,rm,writeFile} from "node:fs/promises"
import {createRequire} from "node:module"
import {join,resolve} from "node:path"
import {tmpdir} from "node:os"
import {setTimeout as delay} from "node:timers/promises"
import {build} from "esbuild"
import {_electron} from "playwright-core"

const ids=["OpenAI","Claude","Gemini","DeepSeek"]
const urls=["https://api.openai.com/v1/chat/completions","https://api.anthropic.com/v1/messages","https://generativelanguage.googleapis.com/v1beta/openai/chat/completions","https://api.deepseek.com/chat/completions"]
const profiles=ids.map((id,i)=>({id,url:urls[i],revision:0,model:"",models:[]}))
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
        const decision=p.accept?"accepted":"rejected"
        if(item.outcome!=="pending"&&item.outcome!==decision)throw "ERR_IDEMPOTENCY_CONFLICT"
        item.outcome=decision
        return {private:"not for renderer"}
      }
      const config=profiles.find(c=>c.id===(p.endpoint_id??p.provider))
      if(!config||config.revision!==p.expected_config_revision)throw "ERR_POLICY_CHANGED"
      if(method==="credential.prompt"){
        if(app.cancel)return {cancelled:true}
        config.model=p.operation==="save"?p.model:""
        config.models=config.model?[config.model]:[]
        config.revision++
        return {saved:true,private:"not for renderer"}
      }
      if(method!=="provider.send"||p.model!==config.model||!permit)throw "ERR_INVALID_REQUEST"
      const yes=await confirmText(textOwner(),{account:config.id,vendor:config.id,model:p.model,
        text:p.text,instructions:config.url,seconds:120,maxBytes:65536,tools:true,
        toolPolicy:p.projection?.policy??"ask",guidance:"",
        selection:{files:p.projection?.files.map(f=>f.name)??[],directory:p.projection?.directory??[],
          knowledgeLocal:p.projection?.knowledgeLocal??false}},live)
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
  await initializeDesktopProfile(root, profile)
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
  await app.evaluate(({app,BrowserWindow,dialog})=>{
    app.windowForTest=BrowserWindow.getAllWindows()[0]
    app.requests=0
    app.picks=[]
    dialog.showOpenDialog=async(owner,opts)=>{
      if(owner!==app.windowForTest)throw Error("wrong picker owner")
      app.picks.push(opts.properties.includes("openFile")?"files":"directory")
      return {canceled:true,filePaths:[]}
    }
    globalThis.fetch=async()=>{app.requests++;throw Error("unexpected fetch")}
    app.windowForTest.focus()
  })
  const button=name=>page.getByRole("button",{name,exact:true})
  await page.waitForFunction(()=>document.hasFocus())
  await button("设置").click()
  await page.getByRole("tab",{name:"模型与授权",exact:true}).click()
  await button("Token Plan 授权").waitFor()
  assert.equal(await button("配置 API Key").count(),ids.length)
  assert(!/导入模型包|本机模型|个人模型/.test(await page.locator("body").innerText()))
  await page.locator(".setting-model").filter({hasText:"OpenAI"}).getByRole("button",{name:"配置 API Key",exact:true}).click()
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
    // The previous native modal may still be returning focus to the owner.
    // Wait for both parts of the production IPC check before dispatching.
    for(let i=0;i<80;i++){
      if(await app.evaluate(({app})=>{
        const win=app.windowForTest
        const contents=win.contentView.children[0]?.webContents
        if(!contents||!win.isEnabled())return false
        if(!win.isFocused())win.focus()
        if(!contents.isFocused())contents.focus()
        return win.isFocused()&&contents.isFocused()
      })&&await view(()=>document.hasFocus()))return
      await delay(60)
    }
    assert.fail("The isolated model view did not regain focus")
  }
  const toolState=()=>view(()=>{
    const boxes=document.querySelectorAll('.custom-model input[type="checkbox"]')
    return {policy:document.querySelector('[aria-label="本次工具权限"]')?.value,
      checked:[...boxes].map(box=>box.checked)}
  })
  const defaults={policy:"ask",checked:[false,false,false]}
  const setPolicy=async policy=>{
    await view(policy=>{
      const menu=document.querySelector(".custom-model details")
      if(!menu.open)menu.querySelector("summary").click()
      const field=menu.querySelector("select")
      field.value=policy
      field.dispatchEvent(new Event("change",{bubbles:true}))
    },policy)
    await wait(policy=>document.querySelector(".custom-model select:enabled")?.value===policy,policy)
  }
  const draft=async text=>{
    await view(value=>{
      const field=document.querySelector("textarea")
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype,"value").set.call(field,value)
      field.dispatchEvent(new Event("input",{bubbles:true}))
    },text)
    await wait(()=>document.querySelectorAll(".custom-actions .primary")[1]?.disabled===false)
  }
  const submit=()=>view(()=>document.querySelectorAll(".custom-actions .primary")[1].click())
  const rpc=(op,p={})=>view((op,p)=>window.personalText.request(op,p),op,p)
  // A previous click or history read does not pin native focus for a later
  // mutation. Check focus immediately before each IPC, never retry a write.
  const foregroundRpc=async(op,p)=>{
    await focus()
    return rpc(op,p)
  }
  const trace=()=>app.evaluate(({app})=>app.trace)
  await wait(count=>document.querySelectorAll("nav section button:enabled").length===count,ids.length)
  assert.deepEqual(await rpc("custom_list"),{profiles})
  assert.deepEqual(await rpc("custom_history"),{items:[]})
  assert.equal(await view(()=>document.querySelectorAll("input").length),1)
  assert.equal(await view(()=>!!document.querySelector('input[type="password"]')),false)
  assert.ok(await view(()=>document.body.innerText.includes("密钥仅加密保存在这台电脑")))
  assert.ok(await view(()=>document.body.innerText.includes("在 Windows 安全窗口输入 API Key")))
  await focus()
  const before=await trace()
  const save={provider:"Claude",model:"sample",expected_config_revision:0}
  const send={...save,text:"test",expected_config_revision:1}
  const options={policy:"allow",files:true,directory:false,knowledge:false}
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
    ["custom_send",{...send,projection:{files:[{name:"untrusted",text:"forged"}]}}],
    ["custom_send",{...send,tools:{...options,files:["filename"]}}],
    ["custom_send",{...send,tools:{...options,policy:"deny"}}],
    ["custom_send",{...send,tools:{...options,policy:"automatic"}}],
    ["custom_send",{...send,tools:{...options,knowledgeLocal:false}}],
    ["custom_send",{...send,tools:{...options,arguments:{}}}],
    ["custom_send",{...send,tools:{...options,approved:true}}],
    ["custom_send",{...send,tools:{...options,knowledge:0}}],
    ["custom_save",{...save,tools:options}],
  ])assert.deepEqual(await rpc(method,p),{error:"ERR_INVALID_REQUEST"})
  assert.deepEqual(await trace(),before)
  assert.deepEqual(await foregroundRpc("custom_review",{id:"f".repeat(32),accept:true}),{error:"ERR_SCOPE_INVALID"})
  await app.evaluate(({app})=>{app.cancel=true})
  assert.deepEqual(await foregroundRpc("custom_save",save),{cancelled:true})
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
    await wait(()=>document.querySelector(".custom-actions button.primary")?.disabled===false)
    await focus()
    await view(()=>document.querySelector(".custom-actions button.primary").click())
    await wait(()=>document.querySelector("textarea")?.disabled===false)
    assert.deepEqual(await toolState(),defaults)
    assert.deepEqual((await trace()).calls.at(-2),{method:"credential.prompt",
      p:{operation:"save",endpoint_id:provider,model,expected_config_revision:0}})
    assert.deepEqual((await rpc("custom_list")).profiles[idx],{id:provider,model,models:[model],url:urls[idx],revision:1})
    assert.deepEqual(await foregroundRpc("custom_save",{...args,expected_config_revision:0}),{error:"ERR_POLICY_CHANGED"})
    assert.deepEqual((await trace()).calls.at(-1),{method:"credential.prompt",
      p:{operation:"save",endpoint_id:provider,model,expected_config_revision:0}})
    if(idx===0){
      // Cancelling the native picker retains the draft but must consume all
      // tool choices without issuing a provider.send or disclosing a path.
      await draft(text)
      await setPolicy("allow")
      await view(()=>document.querySelector('.custom-model input[type="checkbox"]').click())
      assert.deepEqual(await toolState(),{policy:"allow",checked:[true,false,false]})
      await focus()
      await submit()
      await wait(()=>document.querySelector(".custom-model [role=status]")?.textContent==="已取消。"&&
        document.querySelector("textarea")?.disabled===false)
      assert.deepEqual(await app.evaluate(({app})=>app.picks),["files"])
      assert.equal((await trace()).calls.some(c=>c.method==="provider.send"),false)
      assert.equal(await view(()=>document.querySelector("textarea").value),text)
      assert.deepEqual(await toolState(),defaults)
    }
    const policy=["ask","allow","deny","ask"][idx]
    for(const accepted of [false,true]){
      const viaView=accepted||idx!==0
      if(viaView){
        await draft(text)
        if(policy==="deny"){
          await setPolicy("allow")
          for(const i of [0,1,2])await view(i=>document.querySelectorAll('.custom-model input[type="checkbox"]')[i].click(),i)
          assert.deepEqual(await toolState(),{policy:"allow",checked:[true,true,true]})
        }
        await setPolicy(policy)
        assert.deepEqual(await toolState(),{policy,checked:policy==="deny"?[]:defaults.checked})
      }
      await focus()
      const pending=app.waitForEvent("window",{timeout:10000})
      let reply
      if(viaView)await submit()
      else reply=rpc("custom_send",{...args,text})
      const preview=await pending
      preview.setDefaultTimeout(8000)
      await preview.waitForFunction(()=>document.getElementById("text")?.textContent)
      assert.equal(await preview.locator("#text").textContent(),text)
      assert.equal(await preview.locator("#account").textContent(),provider)
      assert.equal(await preview.locator("#billing").textContent(),"API Key · 厂商独立计费")
      assert.equal(await preview.locator("#instructions").textContent(),urls[idx])
      assert.match(await preview.locator("#meter").innerText(),policy==="deny"?/仅发送一次/:/最多 6 轮/)
      assert.match(await preview.locator("#scope").innerText(),
        {ask:/每次调用工具前会请你确认/,allow:/本次允许自动计算/,deny:/不提供工具/}[policy])
      assert.match(await preview.locator("#retention").innerText(),/保存输入、回答和用量记录/)
      assert(!(await preview.locator("body").innerText()).includes("not for renderer"))
      await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows().find(w=>w.isModal()).focus())
      await preview.waitForFunction(()=>document.hasFocus())
      await preview.locator("#disclosure").evaluate(el=>el.scrollTop=el.scrollHeight)
      await preview.locator(accepted?"#yes":"#no").click()
      if(accepted){
        await wait(()=>document.querySelector("footer .decision b")?.textContent==="待确认")
        assert.deepEqual(await view(()=>[...document.querySelectorAll(".result pre")].map(el=>el.textContent)),[text,"answer "+model])
        assert.match(await view(()=>document.querySelector(".usage").textContent),/10 .*12 .*22 Token/)
      }else if(viaView){
        await wait(()=>document.querySelector(".custom-model [role=status]")?.textContent==="已取消。"&&
          document.querySelector("textarea")?.disabled===false)
        assert.deepEqual(await toolState(),defaults)
        assert.equal(await view(()=>document.querySelector("textarea").value),text)
      }else assert.deepEqual(await reply,{cancelled:true})
      assert.equal((await trace()).sent.length,idx+Number(accepted))
    }
    const req=(await trace()).sent[idx]
    assert.match(req.permit,/^[a-f0-9]{64}$/)
    assert.deepEqual(req,{...args,text,permit:req.permit,...(policy==="ask"?{}:{
      projection:{policy,files:[],directory:[],knowledge:[],knowledgeLocal:false}
    })})
    await focus()
    const {items}=await rpc("custom_history")
    assert.equal(items.length,idx+1)
    assert.equal(items[0].account,provider)
    assert(!JSON.stringify(items).includes("not for renderer"))
    const accept=idx!==1
    await focus()
    await view(accept=>[...document.querySelectorAll("footer button")].find(el=>
      el.textContent===(accept?"采纳回答":"不采纳")).click(),accept)
    await wait(status=>document.querySelector("footer .decision b")?.textContent===status,accept?"已采纳":"未采纳")
    const decision={id:items[0].id,accept}
    const opposite={...decision,accept:!accept}
    assert.deepEqual((await trace()).calls.at(-2),{method:"provider.review",p:decision})
    // Same choice is idempotent, the opposite conflicts. Both must reach the
    // paired API ledger rather than failing an earlier foreground check.
    assert.deepEqual(await foregroundRpc("custom_review",decision),{})
    assert.deepEqual(await foregroundRpc("custom_review",opposite),{error:"ERR_IDEMPOTENCY_CONFLICT"})
    assert.deepEqual((await trace()).calls.slice(-2),[decision,opposite].map(p=>({method:"provider.review",p})))
    assert.equal((await rpc("custom_history")).items[0].outcome,accept?"accepted":"rejected")
    assert.deepEqual(await foregroundRpc("custom_remove",args),{saved:true})
    assert.deepEqual((await trace()).calls.at(-1),{method:"credential.prompt",
      p:{operation:"remove",endpoint_id:provider,model,expected_config_revision:1}})
    assert.equal((await rpc("custom_list")).profiles[idx].model,"")
    await view(()=>document.querySelector("footer>button").click())
    await wait(()=>document.querySelector("textarea")?.value==="")
    assert.deepEqual(await toolState(),defaults)
  }
  assert.deepEqual(await app.evaluate(({app})=>app.picks),["files"])
  await view(()=>document.querySelector("nav section:last-of-type button:last-of-type").click())
  await wait(()=>document.querySelector(".result .question")?.textContent==="input 0")
  assert.equal(await view(()=>document.querySelector("footer .decision b").textContent),"已采纳")
  assert.equal(await view(()=>document.querySelectorAll("footer .primary,textarea").length),0)
  assert.equal((await trace()).sent.length,ids.length)
  assert.equal(await app.evaluate(({app})=>app.requests),0)
  assert(!(await readdir(profile)).some(name=>/^custom-.*\.bin/.test(name)))

  // If the project policy changes while confirmation is open, revoke the
  // permit. A genuine click must not turn a stale snapshot into permission.
  const {outputFiles}=await build({entryPoints:["electron/models/customModels.ts"],bundle:true,
    platform:"node",format:"esm",write:false})
  const {customRequest,projectionRecheck}=await import("data:text/javascript;base64,"+Buffer.from(outputFiles[0].contents).toString("base64"))
  let token="a".repeat(64)
  const selected={...send,tools:options}
  const projection={policy:"allow",files:[{name:"one",text:"native selection only"}],directory:[],knowledge:[]}
  // Recheck every egress that can contain approved material, even when the
  // current action is a pure automatic computation. Never touch a new lease.
  const live=()=>true
  const check=(permit=async()=>true)=>projectionRecheck("provider.send","original",{projection},permit)
  const round=n=>({request_id:"original",round:n})
  assert.equal(projectionRecheck("provider.send","original",{projection:{...projection,files:[]}},live),undefined)
  assert.equal(projectionRecheck("provider.history","original",{projection},live),undefined)
  assert.equal(projectionRecheck("provider.send","original",{projection}),undefined)
  const ok=check()
  for(let i=1;i<=6;i++)assert.equal(await ok(round(i),live),1)
  assert.equal(await ok(round(7),live),0)
  for(const d of [null,round(2),{...round(1),request_id:"other"},{...round(1),extra:true}]){
    const stale=check()
    assert.equal(await stale(d,live),0)
    assert.equal(await stale(round(1),live),0)
  }
  let old=true
  assert.equal(await check(async()=>{old=false;return true})(round(1),()=>old),0)
  let changed=false
  const automatic=check(async()=>!changed)
  assert.equal(await automatic(round(1),live),1)
  changed=true
  assert.equal(await automatic(round(2),live),0)
  changed=false
  assert.equal(await automatic(round(2),live),0)
  assert.equal(await check(async()=>{throw Error()})(round(1),live),0)
  assert.equal(await check()(round(1),()=>false),0)
  const deniedRpc=async()=>assert.fail("failed selection reached provider")
  assert.deepEqual(await customRequest("custom_send",selected,deniedRpc,()=>true,async()=>token,async()=>null),{cancelled:true})
  await assert.rejects(customRequest("custom_send",selected,deniedRpc,()=>true,async()=>token),e=>e==="ERR_POLICY_CHANGED")
  for(const changed of [
    {...projection,policy:"ask"},
    {...projection,directory:["unselected"]},
    {...projection,knowledge:[{name:"x",text:"not granted"}]},
  ])await assert.rejects(customRequest("custom_send",selected,deniedRpc,()=>true,async()=>token,
    async()=>({projection:changed,recheck:async()=>true})),e=>e==="ERR_POLICY_CHANGED")
  let present=true
  const pick=async requested=>{
    assert.deepEqual(requested,options)
    return {projection,recheck:async()=>present}
  }
  const response=await customRequest("custom_send",selected,async(method,p,recheck)=>{
    assert.equal(method,"provider.send")
    assert.deepEqual(p,{...send,permit:token,projection})
    assert.equal(await recheck(),true)
    return {answer:"done",id:"a".repeat(32),projection}
  },()=>true,async()=>token,pick)
  assert.deepEqual(response,{answer:"done",id:"a".repeat(32)})
  await assert.rejects(customRequest("custom_send",selected,async(_,p,recheck)=>{
    assert.equal(await recheck(),true)
    present=false
    assert.equal(await recheck(),false)
    present=true
    assert.equal(await recheck(),false)
    throw "ERR_PLAN_CANCELLED"
  },()=>true,async()=>token,pick),e=>e==="ERR_POLICY_CHANGED")
  const knowledge={...send,tools:{...options,files:false,knowledge:true}}
  await assert.rejects(customRequest("custom_send",knowledge,deniedRpc,()=>true,async()=>token,
    async()=>({projection:{...projection,files:[],knowledge:[{name:"x",text:"local"}]},recheck:async()=>true})),
    e=>e==="ERR_POLICY_CHANGED")
  const noPermit=async()=>assert.fail("local history/review requested a send permit")
  const staleDecision={id:"a".repeat(32),accept:false}
  await assert.rejects(customRequest("custom_review",staleDecision,deniedRpc,()=>false,noPermit),
    e=>e==="ERR_POLICY_CHANGED")
  await assert.rejects(customRequest("custom_review",staleDecision,async(method,p)=>{
    assert.equal(method,"provider.review")
    assert.deepEqual(p,staleDecision)
    throw "ERR_IDEMPOTENCY_CONFLICT"
  },live,noPermit),e=>e==="ERR_IDEMPOTENCY_CONFLICT")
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
  console.log("Four providers passed isolated metadata, revisions, disclosure, cancellation, policy recheck, removal, history and human review")
}finally{
  await app?.close()
  await rm(root,{recursive:true,force:true,maxRetries:5})
}
