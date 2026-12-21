// Packaged Windows UI, disposable app profile, fixture keys and responses only.
import assert from "node:assert/strict"
import {mkdtemp,rm,readFile} from "node:fs/promises"
import {join,resolve} from "node:path"
import {tmpdir} from "node:os"
import {setTimeout as delay} from "node:timers/promises"
import {_electron} from "playwright-core"

const profile=await mkdtemp(join(tmpdir(),"centaurus-api-"))
const app=await _electron.launch({executablePath:resolve(process.argv[2]),
  args:["--user-data-dir="+profile,"--disable-gpu"],timeout:30000})
try{
  const page=await app.firstWindow()
  page.setDefaultTimeout(8000)
  assert.equal(await app.evaluate(({app})=>app.getPath("userData")),profile)
  await app.evaluate(({app,dialog,BrowserWindow})=>{
    app.windowForTest=BrowserWindow.getAllWindows()[0]
    app.calls=[]
    dialog.showMessageBox=async(_w,opt)=>({response:opt.title==="Centaurus · 自定义模型"?1:0})
    globalThis.fetch=async(url,options)=>{
      const body=JSON.parse(options.body)
      const {headers,redirect}=options
      app.calls.push({url,body,headers,redirect})
      const output="answer "+body.model
      return Response.json(url.includes("anthropic.com")
        ?{stop_reason:"end_turn",content:[{type:"text",text:output}]}
        :{choices:[{finish_reason:"stop",message:{role:"assistant",content:output}}]})
    }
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
    for(let i=0;i<100;i++){
      if(await view(fn,value))return
      await delay(60)
    }
    assert.fail("Not ready: "+fn+" "+(await view(()=>document.body?.innerText)))
  }
  const focus=()=>app.evaluate(({app})=>{
    app.windowForTest.focus()
    app.windowForTest.contentView.children[0].webContents.focus()
  })
  const rpc=(op,p={})=>view((op,p)=>window.personalText.request(op,p),op,p)
  await wait(()=>document.querySelectorAll("nav section button").length===3)
  const ids=["Claude","Gemini","DeepSeek"]
  const urls=["https://api.anthropic.com/v1/messages","https://generativelanguage.googleapis.com/v1beta/openai/chat/completions","https://api.deepseek.com/chat/completions"]
  assert.deepEqual((await rpc("custom_list")).profiles.map(x=>x.id),ids)
  assert.ok((await rpc("history")).error)
  await focus()
  assert.ok((await rpc("custom_save",{provider:"Other",model:"sample",key:"sample-key"})).error)
  const calls=()=>app.evaluate(({app})=>app.calls)
  for(const [idx,provider] of ids.entries()){
    const model="sample-"+provider,key="fixture-"+provider,text="input "+idx
    await focus()
    assert.equal((await rpc("custom_save",{provider,model,key})).saved,true)
    assert(!(await readFile(join(profile,"custom-"+provider+".bin"))).includes(key))
    const config=await rpc("custom_list")
    assert.equal(config.profiles[idx].model,model)
    assert(!JSON.stringify(config).includes(key))
    for(const send of [false,true]){
      await focus()
      const pending=app.waitForEvent("window",{timeout:6000})
      const reply=rpc("custom_send",{provider,model,text})
      const preview=await pending
      preview.setDefaultTimeout(5000)
      await preview.waitForFunction(()=>document.getElementById("text")?.textContent)
      assert.equal(await preview.locator("#text").textContent(),text)
      assert.equal(await preview.locator("#instructions").textContent(),urls[idx])
      assert(!(await preview.locator("body").innerText()).includes(key))
      await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows().find(w=>w.isModal()).focus())
      await preview.locator("#disclosure").evaluate(el=>el.scrollTop=el.scrollHeight)
      await preview.locator(send?"#yes":"#no").click()
      assert.deepEqual(await reply,send?{answer:"answer "+model}:{cancelled:true})
      assert.equal((await calls()).length,idx+Number(send))
    }
    const req=(await calls())[idx]
    assert.equal(req.url,urls[idx])
    assert.equal(req.redirect,"error")
    assert.equal(req.headers[idx?"Authorization":"x-api-key"],idx?"Bearer "+key:key)
    assert.deepEqual(req.body.messages,[{role:"user",content:text}])
    assert.equal(req.body.model,model)
    await focus()
    assert.equal((await rpc("custom_remove",{provider})).saved,true)
    assert.equal((await rpc("custom_list")).profiles[idx].model,"")
  }
  console.log("Three providers: isolation, encrypted credentials, payloads, cancellation, synthetic responses and removal passed")
}finally{
  await app.close()
  await rm(profile,{recursive:true,force:true,maxRetries:5})
}
