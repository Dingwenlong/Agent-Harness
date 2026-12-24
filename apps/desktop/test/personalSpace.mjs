// Isolated desktop + real tasks daemon. Only the native confirmation response is stubbed.
import {fixtureExecutable} from "./runtimeFixture.mjs"
import assert from "node:assert/strict"
import {mkdtemp,rm} from "node:fs/promises"
import {createRequire} from "node:module"
import {tmpdir} from "node:os"
import {basename,dirname,join,resolve} from "node:path"
import {_electron} from "playwright-core"

const root=resolve(tmpdir())
const temp=await mkdtemp(join(root,"centaurus-personal-space-"))
const profile=join(temp,"profile")
const packed=await fixtureExecutable(temp,profile)
const snapshots=process.env.CENTAURUS_SNAPSHOTS
let app
try{
  app=await _electron.launch({
    executablePath:packed?resolve(packed):createRequire(import.meta.url)("electron"),
    args:[...(packed?[]:["."]),"--user-data-dir="+profile,"--disable-gpu"],timeout:30000,
  })
  const page=await app.firstWindow()
  page.setDefaultTimeout(12000)
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("external request")})
  const actual=await app.evaluate(({app,dialog,BrowserWindow,screen})=>{
    const win=BrowserWindow.getAllWindows()[0]
    win.setPosition(Math.min(...screen.getAllDisplays().map(d=>d.bounds.x))-1800,20)
    app.prompts=[]
    dialog.showMessageBox=async(owner,options)=>{
      if(owner!==win||options.defaultId!==0||options.cancelId!==0||options.buttons[0]!=="取消")
        throw Error("Invalid confirmation")
      const response=app.allow===options.buttons[1]?1:0
      app.allow=null
      app.prompts.push({detail:options.detail,response})
      return {response}
    }
    return app.getPath("userData")
  })
  assert.equal(resolve(actual),profile)
  const allow=()=>app.evaluate(({app})=>{app.allow="确认"})
  const prompts=()=>app.evaluate(({app})=>app.prompts)
  const button=(name,scope=page)=>scope.getByRole("button",{name,exact:true})
  const click=(name,scope)=>button(name,scope).click()
  const panel=page.locator(".personal-space")
  const form=panel.locator(".ps-form")
  const editor=form.getByLabel("记忆内容")
  const draft=page.getByLabel("任务目标",{exact:true})
  const personal=input=>page.evaluate(input=>window.harness.projects.personalMemory(input),input)
  const read=()=>personal({action:"read"})
  const context=({space,id})=>page.evaluate(ref=>window.harness.projects.learning({
    ...ref,kind:"memory",input:{action:"context"},
  }),{space,session:id})
  async function layout(width,height,shot){
    const size=await app.evaluate(({BrowserWindow},[w,h])=>{
      const win=BrowserWindow.getAllWindows()[0]
      win.setContentSize(w,h)
      return win.getContentSize()
    },[width,height])
    await page.waitForFunction(([w,h])=>Math.abs(innerWidth-w)<=1&&Math.abs(innerHeight-h)<=1,size)
    assert(await panel.evaluate(el=>[el,...el.querySelectorAll("h1,.ps-body,.ps-option,.ps-list li")].every(
      item=>item.scrollWidth<=item.clientWidth+1)))
    if(snapshots&&shot)await page.screenshot({path:join(snapshots,"personal-space-"+shot+".png"),animations:"disabled"})
  }
  await draft.waitFor()
  // The global recent list hides untitled sessions. Include the home project's
  // initial session so opening the page cannot create an invisible blank one.
  const home=await page.evaluate(async()=> (await window.harness.projects.list()).home)
  const sessions=()=>page.evaluate(async id=> (await window.harness.projects.sessions(id,false)).entries,home)
  const baseline=await sessions()
  const newSessions=async()=> (await sessions()).filter(row=>!baseline.some(old=>old.id===row.id))
  await click("个人空间")
  await panel.locator(".ps-empty").waitFor()
  assert.equal(await button("个人空间").getAttribute("aria-current"),"page")
  assert.equal(await panel.getByRole("button",{name:/^返回/}).count(),0)
  assert.equal(await button("带入会话").count(),0)
  await layout(1360,840,"empty")
  const initial=await read()
  assert.deepEqual(initial,{revision:0,verbosity:null,format:null,items:[]})

  const item={id:"a".repeat(32),text:"核对交付日期"}
  const save={action:"save",...initial,items:[item]}
  for(const request of [
    {action:"read",space:item.id},{action:"save",revision:0,items:[]},{...save,session:item.id},
    {...save,remote:true},{...save,verbosity:"list"},{...save,format:"detailed"},{...save,revision:-1},
    {...save,items:[item,item]},{...save,items:[{...item,id:"a".repeat(31)}]},
    {...save,items:[{...item,remote:true}]},{...save,items:[{...item,text:"  "}]},
    {...save,items:[{...item,text:"a\nb"}]},{...save,items:[{...item,text:"🌱".repeat(241)}]},
    {...save,items:Array.from({length:33},(_,i)=>({...item,id:i.toString(16).padStart(32,"0")}))},
  ])await assert.rejects(personal(request))
  assert.deepEqual(await read(),initial)

  // A competing write must not be overwritten by this page's stale snapshot.
  const saved=await personal(save)
  await assert.rejects(personal(save))
  await click("先给结论",panel)
  await panel.getByRole("alert").waitFor()
  assert.deepEqual(await read(),saved)
  await click("重新读取",panel)
  await panel.getByText(item.text,{exact:true}).waitFor()
  await click("移除记忆",panel)
  await click("取消",form)
  assert.deepEqual(await read(),saved)
  await click("移除记忆",panel)
  await click("确认移除",form)
  await panel.locator(".ps-empty").waitFor()
  assert.deepEqual((await read()).items,[])

  await click("添加记忆",panel)
  await editor.fill("🌱".repeat(241))
  assert(await button("保存记忆",form).isDisabled())
  await editor.fill("给产品经理写周报")
  await click("保存记忆",form)
  await form.waitFor({state:"detached"})
  const added=(await read()).items[0]
  const note="我的读者是产品经理，技术术语请附上解释。"
  await click("编辑记忆",panel)
  assert.equal(await editor.inputValue(),added.text)
  await editor.fill(note)
  await click("保存记忆",form)
  await form.waitFor({state:"detached"})
  assert.deepEqual((await read()).items,[{id:added.id,text:note}])
  for(const name of ["先给结论","清单"]){
    await click(name,panel)
    await panel.getByRole("button",{name,exact:true,pressed:true}).waitFor()
  }
  await layout(960,660)
  await layout(1360,840,"populated")
  assert.deepEqual(await sessions(),baseline)
  assert.deepEqual(await prompts(),[])

  const goal="整理周报，保留尚未提交的草稿"
  await click("新对话")
  await draft.fill(goal)
  await click("个人空间")
  await button("带入会话",panel).waitFor()
  assert.equal(await panel.getByRole("button",{name:/^返回/}).count(),0)
  await click("打开会话 · "+goal)
  assert.equal(await draft.inputValue(),goal)
  await click("个人空间")
  await button("带入会话",panel).waitFor()
  await layout(1360,840,"session")
  const [first]=await newSessions()
  assert(first)
  const defaults=await context(first)
  assert.deepEqual(defaults.personal,["concise","list"])
  assert.deepEqual(defaults.local,[])
  assert.deepEqual(defaults.remote,[])
  await click("带入会话",panel)
  const drawer=page.locator("dialog.ct-drawer")
  const prefill=drawer.getByLabel("本机偏好",{exact:true})
  assert.equal(await prefill.inputValue(),note)
  assert.deepEqual((await context(first)).local,[])
  await click("保存本机偏好",drawer)
  await drawer.getByText(/已取消，本次设置未变更/).waitFor()
  assert.deepEqual((await context(first)).local,[])
  assert((await prompts()).at(-1).detail.includes(note))
  await allow()
  await click("保存本机偏好",drawer)
  await drawer.getByText(/偏好已保存/).waitFor()
  await click("关闭",drawer)
  await click("会话偏好与技能",panel)
  await page.locator(".learning-item-title").filter({hasText:note}).waitFor()
  await click("返回当前会话")
  assert.equal(await draft.inputValue(),goal)
  await click("会话偏好")
  await allow()
  await click("详细说明步骤与依据",page.locator(".learning-popover"))
  await page.getByText("已应用到当前会话",{exact:true}).waitFor()
  const explicit=await context(first)
  assert.deepEqual(explicit.personal,["list"])
  assert.deepEqual(explicit.local,["详细说明步骤与依据",note])
  assert.deepEqual(explicit.remote,[])
  await page.locator(".learning-pop-manage").click()
  await page.locator(".learning-page .learning-item-title").filter({hasText:note}).waitFor()
  await click("返回当前会话")
  await click("新对话")
  await page.waitForFunction(()=>document.querySelector(".ct-composer textarea:enabled")?.value==="")
  await draft.fill("另一份独立的草稿")
  await click("个人空间")
  await button("带入会话",panel).waitFor()
  const second=(await newSessions()).find(row=>row.id!==first.id)
  assert(second)
  await assert.rejects(context(first))
  const fresh=await context(second)
  assert.deepEqual(fresh.personal,["concise","list"])
  assert.deepEqual(fresh.local,[])
  assert.deepEqual(fresh.remote,[])
  assert.deepEqual((await prompts()).map(p=>p.response),[0,1,1])
  // Switching projects inherits the two local defaults only. A note saved to
  // a specific session must still be there when its owner returns.
  await app.evaluate(({app})=>{app.allow="创建项目"})
  const other=await page.evaluate(async()=>{
    const api=window.harness.projects
    const state=await api.create("外部项目样例")
    const project=state.spaces.find(p=>p.name==="外部项目样例")
    const key={space:project.id,id:project.session}
    await api.openSession(key)
    return key
  })
  assert.notEqual(other.space,first.space)
  await assert.rejects(context(second))
  const elsewhere=await context(other)
  assert.deepEqual(elsewhere.personal,["concise","list"])
  assert.deepEqual(elsewhere.local,[])
  assert.deepEqual(elsewhere.remote,[])
  await page.evaluate(({space,id})=>window.harness.projects.openSession({space,id}),first)
  assert.deepEqual((await context(first)).local,explicit.local)
  assert.deepEqual(errors,[])
  console.log("Personal space, owner-local notes, session defaults, explicit confirmation and IPC isolation passed")
}finally{
  await app?.close()
  if(dirname(temp)===root&&basename(temp).startsWith("centaurus-personal-space-"))
    await rm(temp,{recursive:true,force:true,maxRetries:5,retryDelay:250})
}
