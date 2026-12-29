// Real main window, private daemon and isolated local storage. File drags
// use Chromium's native input path, never the user's system clipboard.
import assert from "node:assert/strict"
import {mkdtemp,rm,writeFile,readFile} from "node:fs/promises"
import {createRequire} from "node:module"
import {tmpdir} from "node:os"
import {join,resolve} from "node:path"
import {runInNewContext} from "node:vm"
import {DatabaseSync} from "node:sqlite"
import {_electron} from "playwright-core"
import {fixtureExecutable} from "./runtimeFixture.mjs"

const root=await mkdtemp(join(tmpdir(),"centaurus-turn-"))
const profile=join(root,"profile")
const files=[join(root,"first.txt"),join(root,"second.txt")]
const indexPath=join(profile,"project-tasks","conversation-private.sqlite3")
let packed
const first="旧规则🙂 旧规则"
// Dispatch directly to the bundled isolated-world handler with a clipboard
// fixture. A renderer-created event in the real window is checked separately.
async function clipboardFixture(){
  const handlers={},invocations=[],offers=[]
  let api
  class Element{closest(selector){return selector===".ct-composer.unified"?{querySelector:()=>input}:null}}
  class ClipboardEvent{}
  const input=new Element(),document={activeElement:input}
  const electron={contextBridge:{exposeInMainWorld:(_,value)=>{api=value.projects}},
    webUtils:{getPathForFile:file=>file.path},
    ipcRenderer:{on:(event,handler)=>{handlers[event]=handler},invoke:async(channel,input)=>invocations.push([channel,input])}}
  runInNewContext(await readFile("dist/preload.cjs","utf8"),{require:()=>electron,document,
    window:{addEventListener:(event,handler)=>{handlers[event]=handler}},Element,ClipboardEvent,crypto,setTimeout:()=>{}})
  const off=api.onFiles(offer=>offers.push(offer))
  function paste(paths,active=input){
    document.activeElement=active
    let prevented=false
    handlers.paste(Object.assign(new ClipboardEvent(),{type:"paste",isTrusted:true,target:input,
      clipboardData:{files:paths.map(path=>({path})),types:["Files","text/plain"]},
      preventDefault(){prevented=true},stopPropagation(){}}))
    return prevented
  }
  assert(!paste([]))
  assert(!paste([""]))
  assert(!paste(files,new Element()))
  input.disabled=true
  assert(!paste(files))
  input.disabled=false
  assert(paste(["",files[0],"",files[1],""]))
  assert.equal(offers.length,1)
  const [offer]=offers
  assert.deepEqual(Object.keys(offer).sort(),["count","token"])
  assert.equal(offer.count,2)
  await api.attachFiles(offer.token,{})
  await assert.rejects(api.attachFiles(offer.token,{}))
  assert.equal(invocations[0][0],"project-attach")
  assert.deepEqual(Array.from(invocations[0][1].paths),files)
  assert.equal(invocations.length,1)
  off()
}
async function session(test){
  const app=await _electron.launch({executablePath:packed?resolve(packed):createRequire(import.meta.url)("electron"),
    args:[...(packed?[]:["."]),"--user-data-dir="+profile,"--disable-gpu","--window-position=-2800,0"],timeout:30000})
  try{
    const page=await app.firstWindow()
    const errors=[]
    page.on("pageerror",e=>errors.push(e.message))
    page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("unexpected network request")})
    page.setDefaultTimeout(9000)
    assert.equal(await app.evaluate(({app,BrowserWindow,dialog})=>{
      const win=BrowserWindow.getAllWindows()[0]
      win.setPosition(-2800,0)
      app.prompts=[]
      dialog.showMessageBox=async(owner,options)=>{
        if(owner!==win||options.defaultId!==0)throw Error("unexpected confirmation")
        app.prompts.push(options)
        if(options.title==="任务预览"&&app.waitForPlan)await new Promise(resolve=>{app.releasePlan=resolve})
        return {response:app.allow===options.buttons[1]?1:0}
      }
      dialog.showOpenDialog=async()=>{throw Error("unexpected file picker")}
      return app.getPath("userData")
    }),profile)
    const click=name=>page.getByRole("button",{name,exact:true}).click()
    const composer=page.locator(".ct-composer textarea")
    async function resize(width,height){
      // The Windows frame can clamp the requested size at the native minimum.
      const size=await (await app.browserWindow(page)).evaluate((win,[w,h])=>{
        win.setSize(w,h)
        return win.getContentSize()
      },[width,height])
      await page.waitForFunction(([w,h])=>Math.abs(innerWidth-w)<=1&&Math.abs(innerHeight-h)<=1,size)
      if(width===960)assert(size[0]<1000&&size[1]<=700)
    }
    const allow=label=>app.evaluate(({app},label)=>{app.allow=label},label)
    const list=()=>page.evaluate(()=>window.harness.projects.list())
    const cdp=await page.context().newCDPSession(page)
    async function drag(paths,drop=true){
      const box=await composer.boundingBox()
      const event=type=>cdp.send("Input.dispatchDragEvent",{type,x:box.x+20,y:box.y+10,
        data:{items:[],files:paths,dragOperationsMask:1}})
      await event("dragEnter")
      await event("dragOver")
      await page.getByText("松开以添加文件").waitFor()
      if(!drop)await page.keyboard.press("Escape")
      await event(drop?"drop":"dragCancel")
      await page.locator(".attachment-drop").waitFor({state:"hidden"})
    }
    async function select(start,end,selector=".turn-page .goal-body"){
      await page.locator(selector).first().click()
      await page.locator(selector).first().evaluate((body,[start,end])=>{
        const range=document.createRange()
        range.setStart(body.firstChild,start)
        range.setEnd(body.firstChild,end)
        const selection=getSelection()
        selection.removeAllRanges()
        selection.addRange(range)
      },[start,end])
      await page.locator(".excerpt-menu").waitFor()
    }
    await composer.waitFor()
    await test({page,app,click,composer,allow,list,drag,select,resize})
    assert.deepEqual(errors,[])
  }finally{await app.close()}
}
try{
  packed=await fixtureExecutable(root,profile)
  await clipboardFixture()
  await Promise.all(files.map((f,i)=>writeFile(f,"本机样本 "+i)))
  await session(async({page,app,click,composer,allow,list,drag,select,resize})=>{
    const tags=page.locator(".ct-attachments button")
    await composer.fill("资料报告")
    await composer.evaluate(el=>el.setSelectionRange(1,3))
    await drag(files,false)
    assert.equal(await tags.count(),0)
    await drag(files)
    await tags.nth(1).waitFor()
    assert.deepEqual(await tags.allTextContents(),["first.txt","second.txt"])
    assert.equal(await composer.inputValue(),"资料报告")
    await page.waitForFunction(()=>document.activeElement===document.querySelector(".ct-composer textarea"))
    assert.deepEqual(await composer.evaluate(e=>[e.selectionStart,e.selectionEnd]),[1,3])
    await drag([root])
    await page.getByRole("alert").filter({hasText:"文件夹"}).waitFor()
    assert.equal(await tags.count(),2)
    await drag(Array(7).fill(files[0]))
    await page.getByRole("alert").filter({hasText:"最多选择 8 份"}).waitFor()
    assert.equal(await tags.count(),2)
    assert.equal((await list()).tasks.length,0)
    await assert.rejects(page.evaluate(()=>window.harness.projects.attachFiles("made-up",{})))
    await tags.last().click();await tags.first().click()
    const synthetic=await composer.evaluate(input=>{
      const data=new DataTransfer()
      data.items.add(new File(["example"],"synthetic.txt"))
      input.dispatchEvent(new ClipboardEvent("paste",{clipboardData:data,bubbles:true,cancelable:true}))
      data.clearData()
      data.setData("text/plain","D:/资料/普通路径")
      return input.dispatchEvent(new ClipboardEvent("paste",{clipboardData:data,bubbles:true,cancelable:true}))
    })
    assert.equal(synthetic,true)
    assert.equal(await tags.count(),0)
    await composer.fill(first)
    await click("发送")
    await page.locator(".chat-reply-note").waitFor()
    assert.equal(await page.locator(".turn-execution").count(),0)
    await page.locator(".history-open").click()
    await page.locator(".history-previous").click()
    await page.locator(".history-reader [role=status]").filter({hasText:"无法核实上一轮完整问答"}).waitFor()
    assert.equal(await page.locator(".history-item").count(),0)
    await page.locator(".history-only").click()
    await composer.fill("保留我的草稿")
    await drag([files[0]])
    await tags.first().waitFor()
    await select(6,9)
    await page.keyboard.press("Control+l")
    await page.locator(".excerpt-card").getByText("旧规则",{exact:true}).waitFor()
    assert.equal(await composer.inputValue(),"保留我的草稿")
    assert.equal(await tags.count(),1)
    await click("移除引用 1")
    await tags.first().click()
    for(const start of [6,6,0]){
      await select(start,start+3)
      await click("加入标记清单")
      await page.waitForFunction(n=>document.querySelector(".open-marks b")?.textContent===n,start===0?"2":"1")
    }
    await click("个人标记清单")
    const marks=page.locator(".personal-mark")
    assert.equal(await marks.count(),2)
    await marks.first().getByText("标为已核对").click()
    await marks.first().getByText("重新打开").waitFor()
    if(process.env.CONVERSATION_SHOTS)await page.screenshot({path:join(process.env.CONVERSATION_SHOTS,"marks.png")})
    assert.match(await marks.first().locator("small").innerText(),/\d{2}:\d{2}/)
    assert(!(await readFile(indexPath)).includes(Buffer.from("旧规则")))
    await marks.last().getByText("定位").click()
    await page.waitForFunction(()=>CSS.highlights.has("conversation-source"))
    assert.equal(await page.evaluate(()=>[...CSS.highlights.get("conversation-source")][0].startOffset),6)
    await select(0,5)
    await page.keyboard.press("Control+e")
    await page.getByLabel("侧问草稿").fill("第一问")
    await select(0,3,".chat-reply-note")
    await page.keyboard.press("Control+e")
    await page.locator(".side-question .mark-filters button").nth(1).waitFor()
    await page.getByLabel("侧问草稿").fill("第二问")
    await click("侧问 1")
    assert.equal(await page.getByLabel("侧问草稿").inputValue(),"第一问")
    assert.equal(await composer.inputValue(),"保留我的草稿")
    await click("收起")
    assert.equal(await app.evaluate(({app})=>app.prompts.length),0)
    await click("新对话")
    await composer.fill("整理清单；检查计划")
    await allow("确认执行")
    await app.evaluate(({app})=>{app.waitForPlan=true})
    await click("发送")
    await page.getByText("等待确认执行").waitFor()
    assert.equal(await page.locator(".exec-list li").count(),1)
    assert.equal((await list()).tasks.length,0)
    await app.evaluate(({app})=>app.releasePlan())
    await page.locator(".project-detail .exec-strip").getByText("执行完成").waitFor()
    assert.equal(await page.locator(".project-detail .exec-list").count(),0)
    assert.equal(await page.locator(".project-detail .delivery-sheet .project-outcome").innerText(),"待确认")
    if(process.env.CONVERSATION_SHOTS)await page.screenshot({path:join(process.env.CONVERSATION_SHOTS,"result.png")})
    await resize(960,680)
    assert(await page.locator(".project-detail .ct-decisions .primary").evaluate(button=>button.getBoundingClientRect().bottom<=innerHeight))
    if(process.env.CONVERSATION_SHOTS)await page.screenshot({path:join(process.env.CONVERSATION_SHOTS,"narrow.png")})
    await page.emulateMedia({colorScheme:"dark"})
    await page.waitForFunction(()=>document.documentElement.dataset.theme==="dark")
    await click("排版")
    await page.locator(".md-checklist").waitFor()
    assert.equal(await page.locator(".project-detail").evaluate(el=>el.scrollWidth>el.clientWidth),false)
    if(process.env.CONVERSATION_SHOTS)await page.screenshot({path:join(process.env.CONVERSATION_SHOTS,"dark.png")})
    await page.emulateMedia({colorScheme:"light"})
    await click("原文")
    await resize(1440,920)
    await page.locator(".project-detail .exec-title").click()
    assert.equal(await page.locator(".exec-list li[data-state=completed]").count(),1)
    await page.locator(".project-detail .exec-title").click()
    const before=await list()
    await assert.rejects(page.evaluate(({space,id})=>window.harness.projects.execution(
      {space,id,session:id,turn:null,records:true,advance:true}),before.tasks[0]))
    await click("执行记录")
    await page.locator(".exec-log").getByText(/已使用授权/).waitFor()
    if(process.env.CONVERSATION_SHOTS)await page.screenshot({path:join(process.env.CONVERSATION_SHOTS,"detail.png")})
    await click("执行记录")
    assert.deepEqual(await list(),before)
    await click("打开会话 · 整理清单；检查计划")
    await page.locator(".turn-page .exec-strip").getByText("待验收").waitFor()
    await page.locator(".exec-title").click()
    await resize(960,680)
    await click("个人标记清单")
    await click("本项目")
    await page.locator(".personal-mark").first().getByText("添加到输入框").click()
    await page.locator(".selection-panel").waitFor({state:"hidden"})
    await page.waitForFunction(()=>document.activeElement===document.querySelector(".ct-composer textarea"))
    await click("移除引用 1")
    await page.locator(".exec-title").click()
    await resize(1440,920)
    const wrong=await page.evaluate(async({id,space})=>{
      const session=document.querySelector(".turn-page").dataset.session
      try{await window.harness.projects.execution({space,id,session,turn:[1,2],records:true});return false}
      catch{return true}
    },before.tasks[0])
    assert(wrong)
    await composer.fill("另一份草稿")
    await page.locator(".exec-title").click()
    assert.equal(await page.locator(".exec-list").count(),0)
    assert.equal(await composer.inputValue(),"另一份草稿")
    await page.waitForFunction(async()=> (await window.harness.projects.sessions(null,false)).entries.some(t=>t.draft&&t.title.includes("检查计划")))
    // Delay the records read after a summary has rendered. Until then neither
    // a partial log nor a false empty state should replace the loading status.
    const records=await page.evaluate(({space,id})=>window.harness.projects.execution({
      space,id,session:document.querySelector(".turn-page").dataset.session,turn:[1,1],records:true
    }),before.tasks[0])
    await app.evaluate(({ipcMain,app},value)=>{
      ipcMain.removeHandler("project-execution")
      const gate=new Promise(resolve=>{app.releaseRecords=resolve})
      const reread=new Promise(resolve=>{app.releaseReread=resolve})
      let started
      app.rereading=new Promise(resolve=>{started=resolve})
      ipcMain.removeHandler("project-console-watch")
      ipcMain.handle("project-console-watch",()=>true)
      let reads=0
      ipcMain.handle("project-execution",async(_,request)=>{
        if(request.records){
          const attempt=++reads
          if(attempt===1)await gate
          if(attempt===2){started(true);await reread}
          if(attempt>2)throw Error("ERR_SCOPE_INVALID")
          return {...value,stage:attempt===1?"running":"receipt",observation:"a".repeat(32)}
        }
        return {...value,attempts:[]}
      })
    },records)
    await click("执行记录")
    const log=page.locator(".turn-page .exec-log")
    await log.getByText("正在读取执行记录…").waitFor()
    assert.equal(await log.innerText(),"正在读取执行记录…")
    await app.evaluate(({app})=>app.releaseRecords())
    await log.getByText(/已使用授权/).waitFor()
    const title=page.locator(".turn-page .exec-title")
    const folded=await title.elementHandle()
    assert.equal(await title.getAttribute("aria-expanded"),"false")
    const invalidate=()=>app.evaluate(({BrowserWindow})=>
      BrowserWindow.getAllWindows()[0].webContents.send("project-console-update","a".repeat(32),true))
    await invalidate()
    assert(await app.evaluate(({app})=>Promise.race([
      app.rereading,new Promise(resolve=>setTimeout(()=>resolve(false),3000)),
    ])),"expected a bound reread")
    assert(await folded.evaluate(el=>el.isConnected),"checklist unmounted during reread")
    assert.match(await log.innerText(),/已使用授权/)
    await app.evaluate(({app})=>app.releaseReread())
    await page.locator(".turn-page .exec-strip").getByText(/等待模型回执/).waitFor()
    assert(await folded.evaluate(el=>el.isConnected))
    await folded.dispose()
    assert.equal(await title.getAttribute("aria-expanded"),"false")
    await log.getByText(/已使用授权/).waitFor()
    await invalidate()
    await page.getByText("进度待核对 · 重新读取").waitFor()
    assert.equal(await title.count(),0)
    assert.equal(await log.count(),0)
  })
  await session(async({page,app,click,composer,allow,list,select})=>{
    await click("打开会话 · 整理清单；检查计划")
    await click("个人标记清单")
    await click("本项目")
    const checked=page.locator(".personal-mark").filter({hasText:"重新打开"})
    await checked.waitFor()
    for(let i=0;i<2;i++)await checked.getByText("添加到输入框").click()
    await page.locator(".excerpt-card").getByText("旧规则",{exact:true}).waitFor()
    assert.equal(await page.locator(".excerpt-card").count(),1)
    if(process.env.CONVERSATION_SHOTS)await page.screenshot({path:join(process.env.CONVERSATION_SHOTS,"turn.png")})
    assert.equal(await composer.inputValue(),"另一份草稿")
    await checked.getByLabel("移除标记").click()
    await checked.waitFor({state:"hidden"})
    await click("收起")
    await click("发送")
    await page.getByRole("alert").filter({hasText:"取消发送"}).waitFor()
    assert.equal(await page.locator(".excerpt-card").count(),1)
    assert.equal(await composer.inputValue(),"另一份草稿")
    await allow("确认发送")
    await click("发送")
    await page.locator(".excerpt-card").waitFor({state:"hidden"})
    assert.equal(await app.evaluate(({app})=>app.prompts.at(-1).detail),"另一份草稿\n\n> 旧规则")
    assert.equal((await list()).tasks.length,1)
    await click("新对话")
    await composer.fill("后续安排")
    await click("发送")
    await page.locator(".chat-reply-note").waitFor()
    await page.locator(".goal-body").first().click()
    const old=await page.evaluate(async()=>{
      const api=window.harness.projects,space=(await api.list()).home,id=document.querySelector(".turn-page").dataset.session
      const [item]=await api.excerpts({space,id,action:"resolve",ranges:[{session:id,position:1,version:1,role:"user",start:0,end:2}]})
      await api.marks({space,id,action:"add",ref:item.ref})
      return {space,id,ref:item.ref}
    })
    await page.locator(".goal-message").hover()
    await click("编辑消息")
    const edit=page.getByLabel("编辑最后一条消息")
    await edit.fill("/learn 不应覆盖原文")
    await edit.press("Control+Enter")
    await page.locator(".goal-turn [role=alert]").filter({hasText:"/learn"}).waitFor()
    assert.equal(await edit.inputValue(),"/learn 不应覆盖原文")
    assert.ok(await page.evaluate(async({space,id,ref})=>(await window.harness.projects.excerpts({space,id,action:"resolve",ranges:[ref]}))[0],old))
    await edit.fill("后续安排更正")
    await click("提交修改并重新执行")
    await page.locator(".goal-body").filter({hasText:"更正"}).waitFor()
    assert.deepEqual(await page.evaluate(({space,id,ref})=>window.harness.projects.excerpts({space,id,action:"resolve",ranges:[ref]}),old),[null])
    await assert.rejects(page.evaluate(item=>window.harness.projects.marks({...item,action:"add"}),old))
    await assert.rejects(page.evaluate(item=>window.harness.projects.marks({...item,action:"check",checked:true,revision:1}),old))
    const remove=item=>page.evaluate(input=>window.harness.projects.marks({...input,action:"remove"}),item)
    await assert.rejects(remove({...old,id:"0".repeat(32),revision:1}))
    await assert.rejects(remove({...old,revision:2}))
    const writer=new DatabaseSync(indexPath)
    try{
      const count=()=>writer.prepare("SELECT count(*) AS n FROM marks WHERE digest=?").get(old.ref.digest).n
      assert.equal(count(),1)
      writer.exec("BEGIN IMMEDIATE")
      const release=setTimeout(()=>writer.exec("ROLLBACK"),150)
      try{await remove({...old,revision:1})}finally{clearTimeout(release)}
      assert.equal(count(),0)
    }finally{writer.close()}
    await assert.rejects(remove({...old,revision:1}))
    // Neither restoring an archived session nor a disconnect should bring
    // back a private question or cached excerpt from that window.
    async function draftSide(){
      await select(0,2)
      await page.keyboard.press("Control+l")
      await page.locator(".excerpt-card").getByText("后续",{exact:true}).waitFor()
      await select(0,2)
      await page.keyboard.press("Control+e")
      await page.getByLabel("侧问草稿").fill("仅在当前窗口显示")
    }
    async function cleared(){
      await page.locator(".selection-panel").waitFor({state:"hidden"})
      assert.equal(await page.locator(".excerpt-card").count(),0)
      assert.equal(await page.getByRole("button",{name:"侧问 1",exact:true}).count(),0)
    }
    await draftSide()
    const current=page.getByRole("button",{name:"打开会话 · 后续安排更正",exact:true})
    await current.click({button:"right"})
    await page.getByRole("menuitem",{name:"归档对话"}).click()
    await current.waitFor({state:"hidden"})
    await cleared()
    await click("对话列表选项")
    await page.getByRole("menuitem",{name:"查看已归档对话"}).click()
    await click("恢复会话 · 后续安排更正")
    await click("退出归档视图")
    await current.click()
    await page.locator(".turn-page .goal-body").waitFor()
    await cleared()
    await draftSide()
    await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].webContents.send("project-console-disconnected"))
    await cleared()
  })
  await session(async({page,app,click,composer,select,list})=>{
    await page.locator(".turn-page .goal-body").filter({hasText:"后续安排更正"}).waitFor()
    assert.equal(await page.locator(".selection-panel,.excerpt-card").count(),0)
    await click("新对话")
    await page.getByLabel("任务目标",{exact:true}).waitFor()
    // Turn 3 is outside the last page of 20. The first commit after opening
    // this conversation cannot contain the marked passage.
    const source=await page.evaluate(async space=>{
      const api=window.harness.projects,id=crypto.randomUUID().replaceAll("-","")
      let generation=0
      for(let i=1;i<=24;i++){
        generation=await api.saveSession({space,id,generation,model:"auto",kind:"",goal:"",sources:[],
          message:{edit:false,goal:"来源消息 "+i,response:"原句🙂\n跨页定位内容 "+i}})
      }
      const [entry]=await api.excerpts({space,id,action:"resolve",ranges:[
        {session:id,position:3,version:1,role:"assistant",start:5,end:11}]})
      await api.marks({space,id,action:"add",ref:entry.ref})
      const page=await api.openSession({space,id})
      await api.releaseSession()
      return {id,before:page.before}
    },(await list()).home)
    assert(source.before>3)
    // A blank reader is scoped to the project. Selecting a local original
    // never saves a session, fills the composer, or issues a sendable quote.
    const sessions=()=>page.evaluate(()=>window.harness.projects.sessions(null,false))
    const beforeHistory=await sessions()
    await page.locator(".history-open").click()
    const reader=page.locator(".history-reader")
    await reader.waitFor()
    assert.equal(await reader.locator(".history-previous").count(),0)
    const term=reader.locator("input")
    await term.fill("跨页定位内容 3")
    await term.press("Enter")
    const row=reader.locator(".history-item")
    await row.getByText("来源未核实").waitFor()
    assert.equal(await row.count(),1)
    await row.getByRole("button",{name:"定位原文"}).click()
    const selected=reader.locator(".history-selection")
    await selected.waitFor()
    assert.equal(await selected.locator("p").textContent(),"原句🙂\n跨页定位内容 3")
    await selected.getByRole("button",{name:"移除"}).click()
    await selected.waitFor({state:"detached"})
    assert.equal(await row.count(),0)
    await reader.locator(".history-only").click()
    assert.deepEqual(await sessions(),beforeHistory)
    assert.equal(await composer.inputValue(),"")
    assert.equal(await page.locator(".excerpt-card").count(),0)
    assert(await page.evaluate(async()=>{
      const api=window.harness.projects,space=(await api.list()).home
      for(const query of [{mode:"previous",session:"1".repeat(32)},{mode:"search",query:"",ticket:true},
        {mode:"search",source_ref:"d".repeat(64)}]){
        try{await api.history({space,query});return false}catch{}
      }
      return true
    }))
    await composer.fill("整理清单；取消预览")
    await click("发送")
    await page.getByRole("button",{name:"继续执行",exact:true}).waitFor()
    const reply=page.locator(".chat-current-turn .chat-reply-note")
    const persisted=await page.evaluate(async()=>{
      const api=window.harness.projects,id=document.querySelector(".turn-page").dataset.session
      return (await api.openSession({space:(await api.list()).home,id})).turns.at(-1).response
    })
    assert.equal(await reply.textContent(),persisted)
    await page.locator(".chat-reply-guidance").waitFor()
    await composer.fill("等待后续核对")
    await app.evaluate(({ipcMain})=>{
      const selected={display_name:"离线样本",slug:"offline-example"}
      ipcMain.removeHandler("personal-models")
      ipcMain.handle("personal-models",()=>({custom:[],plan:{config_revision:1,selected,models:[selected]}}))
    })
    await click("选择模型")
    await page.locator(".model-row").filter({hasText:"离线样本"}).click()
    await page.locator(".home-chat-hint").waitFor()
    assert.equal(await page.locator(".chat-reply-guidance").count(),0)
    await select(0,4,".chat-reply-note")
    await page.keyboard.press("Control+l")
    await page.locator(".excerpt-card").getByText(persisted.slice(0,4),{exact:true}).waitFor()
    await page.locator(".home-chat-hint").getByText(/引用仅供本机使用/).waitFor()
    assert(await page.getByRole("button",{name:"发送",exact:true}).isDisabled())
    await select(0,4,".chat-reply-note")
    await click("加入标记清单")
    await page.locator(".open-marks b").waitFor()
    assert.equal(await reply.textContent(),persisted)
    await click("个人标记清单")
    await page.locator(".personal-mark blockquote").getByText(persisted.slice(0,4),{exact:true}).waitFor()
    await click("本项目")
    const mark=page.locator(".personal-mark").filter({hasText:"跨页定位内容"})
    await mark.getByText("定位",{exact:true}).click()
    await page.waitForFunction(id=>document.querySelector(".turn-page")?.dataset.session===id&&
      CSS.highlights.has("conversation-source"),source.id)
    await page.evaluate(async()=>{
      await new Promise(requestAnimationFrame)
      await new Promise(requestAnimationFrame)
    })
    const located=await page.evaluate(()=>{
      const [range]=CSS.highlights.get("conversation-source")
      const scroll=document.querySelector(".turn-scroll"),bounds=scroll.getBoundingClientRect()
      const rect=range.getBoundingClientRect()
      return {text:range.toString(),position:range.startContainer.parentElement.closest("[data-position]").dataset.position,
        visible:rect.top>=bounds.top&&rect.bottom<=bounds.bottom,awayFromTail:scroll.scrollHeight-scroll.scrollTop>2*scroll.clientHeight}
    })
    assert.deepEqual(located,{text:"跨页定位内容",position:"3",visible:true,awayFromTail:true})
    assert.equal(await page.locator(".selection-panel").count(),0)
    await click("打开会话 · 整理清单；取消预览")
    await page.locator(".excerpt-card").getByText(persisted.slice(0,4),{exact:true}).waitFor()
    assert.equal(await composer.inputValue(),"等待后续核对")
    assert.equal(await page.evaluate(()=>CSS.highlights.has("conversation-source")),false)
  })
  await session(async({page,click,composer,allow,drag,app})=>{
    assert.equal(await composer.inputValue(),"等待后续核对")
    assert.equal(await page.locator(".excerpt-card").count(),0)
    await click("新对话")
    await page.getByLabel("任务目标",{exact:true}).waitFor()
    await composer.fill("资料报告")
    await click("选择画布")
    await click("启用画布")
    await page.locator(".meta-pill.choice-active").waitFor()
    const state=()=>page.evaluate(()=>window.harness.command({op:"state"}))
    const prior=await state()
    await drag(files)
    await page.waitForFunction(()=>!document.querySelector(".workspace[inert]"))
    assert.equal((await state()).assets.length,prior.assets.length)
    assert.equal(await page.locator(".ct-attachments button").count(),0)
    await allow("确认导入")
    await drag(files)
    await page.locator(".ct-attachments button").nth(1).waitFor()
    const result=await state()
    assert.equal(result.assets.length,prior.assets.length+2)
    assert.equal(result.boards[0].scene.nodes.length,prior.boards[0].scene.nodes.length+2)
    assert.equal(await composer.inputValue(),"资料报告")
    const prompts=await app.evaluate(({app})=>app.prompts)
    assert.equal(prompts.length,2)
    assert(prompts.every(p=>p.message.includes(result.boards[0].name)&&p.detail.includes("first.txt")&&!p.detail.includes(root)))
    for(const [name,data,reason] of [
      ["large.txt",Buffer.alloc(1024*1024+1,65),"最大 1 MiB"],
      ["broken.pdf","invalid","无法解析文件"],
      ["binary.txt",Buffer.from([0xff]),"UTF-8"],
      ["image.unknown","invalid","文件格式不受支持"],
    ]){
      const path=join(root,name)
      await writeFile(path,data)
      await drag([path])
      const alert=page.getByRole("alert").filter({hasText:reason})
      await alert.waitFor()
      assert(!(await alert.innerText()).includes(root))
      assert.equal((await state()).assets.length,result.assets.length)
      assert.equal(await page.locator(".ct-attachments button").count(),2)
    }
  })
  assert.equal(await readFile(files[0],"utf8"),"本机样本 0")
  console.log("Execution records, native drop, private marks, cross-page location, stable replies and draft cleanup passed")
}finally{await rm(root,{recursive:true,force:true,maxRetries:5})}
