// Exercise the read boundary with delayed replies, then the real Electron
// window and daemon in an isolated profile. No user data or provider is used.
import assert from "node:assert/strict"
import {mkdtemp,rm,readdir} from "node:fs/promises"
import {tmpdir} from "node:os"
import {join,resolve} from "node:path"
import {createRequire} from "node:module"
import {build} from "esbuild"
import {_electron} from "playwright-core"
import {isolated,pairedDesktop} from "./runtimeFixture.mjs"

const filter={group:"all",mode:"all",query:""}
const query=space=>({space,filter,cursor:null})
const target=page=>({snapshot:page.snapshot,ref:page.rows[0].ref})

async function boundary(){
  const {outputFiles}=await build({entryPoints:["electron/tasks/agentConsole.ts"],platform:"node",bundle:true,
    format:"esm",write:false,define:{"performance.now":"globalThis.consoleClock"}})
  let now=0
  globalThis.consoleClock=()=>now
  const {consoleReader,supportsConsole}=await import("data:text/javascript;base64,"+Buffer.from(outputFiles[0].contents).toString("base64"))
  assert(!supportsConsole(undefined))
  assert(!supportsConsole(["task_space_v1"]))
  assert(!supportsConsole("agent_console_read_v1"))
  assert(supportsConsole(["agent_console_read_v1"]))
  const a="a".repeat(32),b="b".repeat(32),id="c".repeat(32)
  const calls=[]
  let hold
  const send=async request=>{
    calls.push(request)
    if(hold)await hold
    if(request.op==="console.detail")return {steps:[],evidence:[],usage:{token:"private"},goal:"private"}
    assert.equal(request.op,"console.snapshot")
    return {snapshot:"e".repeat(64),rows:[{id,title:"已获权标题",goal:"private"}],more:!request.cursor,
      offset:request.cursor?.offset??0,counts:{all:51},at:1}
  }
  const original=async()=>assert.fail("unexpected original task read")
  const first=consoleReader(send,original),other=consoleReader(send,original)
  const page=(await first.snapshot(query(a))).ok
  assert(!JSON.stringify(page).includes(id))
  assert(!JSON.stringify(page).includes("e".repeat(64)))
  assert(!JSON.stringify(page).includes("private"))
  assert.equal((await other.detail(target(page))).error,"changed")
  const second=(await first.snapshot({...query(a),cursor:page.next})).ok
  assert.equal(second.offset,50)
  const refreshed=(await first.snapshot({...query(a),cursor:second.current})).ok
  assert.equal(refreshed.offset,50)
  assert.equal(calls.at(-1).cursor.offset,50)
  assert.notEqual(refreshed.snapshot,second.snapshot)
  assert.notEqual(refreshed.rows[0].ref,second.rows[0].ref)
  assert.equal((await first.detail(target(second))).error,"denied")
  await first.snapshot(query(a))
  assert.equal((await first.detail(target(page))).error,"denied")
  assert.equal((await first.snapshot({...query(b),cursor:page.next})).error,"changed")
  const n=calls.length
  for(const extra of [{path:"demo"},{op:"task.review"},{role:"owner"},{limit:999}]){
    assert.equal((await first.snapshot({...query(a),...extra})).error,"denied")
  }
  assert.equal(calls.length,n)
  const mismatch=consoleReader(async input=>{
    const value=await send(input)
    if(input.cursor)value.rows[0].id="d".repeat(32)
    return value
  },original)
  const mismatchPage=(await mismatch.snapshot(query(a))).ok
  assert.deepEqual(await mismatch.snapshot({...query(a),cursor:mismatchPage.current}),{error:"changed"})
  const old=(await first.snapshot(query(a))).ok
  let release
  hold=new Promise(resolve=>release=resolve)
  const late=first.detail(target(old))
  hold=undefined
  await first.snapshot(query(b))
  const again=(await first.snapshot(query(a))).ok
  release()
  assert.equal((await late).error,"changed")
  const detail=(await first.detail(target(again))).ok
  assert.deepEqual(detail.steps,[])
  assert(!JSON.stringify(detail).includes("private"))
  const revoked=consoleReader(async input=>{
    if(input.op==="console.detail")throw Error("ERR_CONSOLE_STALE")
    return send(input)
  },async()=>({id,space:a,goal:"已撤权内容"}))
  const prior=(await revoked.snapshot(query(a))).ok
  assert.deepEqual(await revoked.openTask(target(prior)),{error:"changed"})
  assert.deepEqual(await revoked.detail(target(prior)),{error:"changed"})
  now=120001
  assert.equal((await first.openTask(target(again))).error,"changed")
  first.close()
  delete globalThis.consoleClock
}
await boundary()
const root=await mkdtemp(join(tmpdir(),"centaurus-console-"))
const profile=join(root,"profile")
let app
try{
  const fixture=isolated?await pairedDesktop(root,profile):undefined
  await fixture?.seal()
  const packed=fixture?.exe??process.argv.slice(2).find(arg=>arg!=="--check-renewal")
  app=await _electron.launch({executablePath:packed?resolve(packed):createRequire(import.meta.url)("electron"),
    args:[...(packed?[]:["."]),"--user-data-dir="+profile,"--disable-gpu","--window-position=-2600,0"],timeout:30000})
  const page=await app.firstWindow()
  page.setDefaultTimeout(12000)
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("external request")})
  assert.equal(await app.evaluate(({app,BrowserWindow,dialog})=>{
    const win=BrowserWindow.getAllWindows()[0]
    win.setPosition(-2600,0)
    win.setSize(1440,900)
    app.prompts=[]
    dialog.showMessageBox=async(_win,opts)=>{
      app.prompts.push(opts.buttons[1])
      return {response:["确认执行","验收通过"].includes(opts.buttons[1])?1:0}
    }
    return app.getPath("userData")
  }),profile)
  const click=name=>page.getByRole("button",{name,exact:true}).click()
  const list=()=>page.evaluate(()=>window.harness.projects.list())
  const consolePage=page.locator(".agent-console")
  const rows=consolePage.locator(".ac-row")
  async function refreshInPlace(manual){
    // Observe the complete busy cycle, including a fast reply between frames.
    const state=await consolePage.evaluateHandle(el=>{
      const state={list:el.querySelector(".ac-rows"),detail:el.querySelector(".ac-detail"),done:false}
      const observer=new MutationObserver(records=>{
        if(records.some(r=>r.oldValue==="true")&&el.getAttribute("aria-busy")==="false"){
          observer.disconnect()
          state.done=true
        }
      })
      observer.observe(el,{attributes:true,attributeFilter:["aria-busy"],attributeOldValue:true})
      return state
    })
    if(manual)await click("刷新")
    else await page.evaluate(()=>window.dispatchEvent(new Event("focus")))
    await page.waitForFunction(s=>s.done,state)
    const retained=()=>state.evaluate(s=>s.list.isConnected&&s.detail.isConnected)
    assert(await retained(),manual?"manual refresh discarded selection":"focus discarded selection")
    // The snapshot's busy cycle can finish before re-subscription and the
    // associated detail read. Check the same nodes after both have settled.
    await consolePage.getByText(/实时更新/).waitFor({state:"attached"})
    await page.waitForFunction(()=>document.querySelector(".agent-console")?.getAttribute("aria-busy")==="false")
    assert(await retained(),"lost evidence after subscription")
    await state.dispose()
  }
  const open=async()=>{await click("Agent 控制台");await consolePage.getByText(/上次核对/).waitFor()}
  const submit=async text=>{
    await click("新对话")
    await page.getByLabel("任务目标",{exact:true}).fill(text)
    await click("发送")
    await page.locator(".project-outcome.pending").waitFor()
  }
  await page.getByLabel("任务目标",{exact:true}).waitFor()
  await open()
  await consolePage.getByText("当前项目还没有任务").waitFor()
  await consolePage.getByText(/实时更新/).waitFor()
  await submit("整理清单；核对三月库存；确认到货日期")
  await click("满意，收下结果")
  await page.locator(".project-outcome.accepted").waitFor()
  await submit("整理清单；核对四月库存\n只在原任务内显示的备注")
  const before=await list()
  assert.equal(before.tasks.length,2)
  const snap=await page.evaluate(args=>window.harness.projects.console.snapshot(args),query(before.home))
  assert.equal(snap.ok.live,true)
  assert.equal(snap.ok.counts.acceptance,1)
  assert.equal(snap.ok.counts.ended,1)
  const output=JSON.stringify(snap)
  for(const text of [before.home,...before.tasks.map(t=>t.id),"只在原任务","goal","sources","hash","anchor","epoch","stream","subscription","deadline"])assert(!output.includes(text))
  const denied=await page.evaluate(args=>window.harness.projects.console.detail(args),{...target(snap.ok),approve:true})
  assert.equal(denied.error,"denied")
  await open()
  assert.equal(await rows.count(),2)
  await consolePage.getByRole("button",{name:/已结束/}).click()
  await rows.filter({hasText:"三月"}).waitFor()
  assert.equal(await rows.count(),1)
  await consolePage.getByRole("button",{name:/全部/}).click()
  await rows.filter({hasText:"四月"}).waitFor()
  const mode=consolePage.getByLabel("控制台任务模式")
  await mode.selectOption("coding")
  await consolePage.getByText("没有匹配的任务").waitFor()
  await page.locator(".bot-face[data-state=idle]").nth(2).waitFor()
  await mode.selectOption("work")
  await rows.nth(1).waitFor()
  const search=consolePage.getByLabel("搜索任务标题")
  assert((await search.boundingBox()).width>100)
  await search.fill("四月")
  await search.press("Enter")
  await rows.filter({hasText:"三月"}).waitFor({state:"detached"})
  const documents=page.locator(".bot-face").nth(2)
  await documents.click()
  const botDetails=page.locator(".bot-pop[role=dialog]")
  await botDetails.getByText(/四月/).waitFor()
  assert(!/三月|只在原任务/.test(await botDetails.innerText()))
  await botDetails.getByRole("button",{name:"查看任务详情"}).click()
  await consolePage.getByText("Token、费用与余额",{exact:true}).waitFor()
  assert(!((await consolePage.innerText()).includes("只在原任务")))
  assert.equal(await consolePage.locator(".ac-proof").count(),1)
  const digest=await consolePage.locator(".ac-proof code").getAttribute("title")
  await refreshInPlace(true)
  assert.equal(await search.inputValue(),"四月")
  assert.equal(await consolePage.locator(".ac-proof code").getAttribute("title"),digest)
  assert.equal(await consolePage.getByRole("button",{name:/授权|暂停|停止|重试|收下|继续执行/}).count(),0)
  assert.deepEqual(await list(),before)
  const fits=()=>consolePage.evaluate(el=>[el,...el.querySelectorAll(".ac-list,.ac-detail,.ac-tools")].every(e=>e.scrollWidth<=e.clientWidth+1))
  assert(await fits())
  await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].setSize(960,700))
  await page.locator(".ac-list").waitFor({state:"hidden"})
  await refreshInPlace(false)
  assert.equal(await consolePage.locator(".ac-proof code").getAttribute("title"),digest)
  assert(await fits())
  await click("关闭执行详情")
  await search.fill("")
  await rows.filter({hasText:"三月"}).waitFor()
  await rows.filter({hasText:"四月"}).click()
  await click("打开原任务")
  await page.locator(".project-outcome.pending").waitFor()
  assert((await page.locator(".project-detail").innerText()).includes("只在原任务"))
  assert.deepEqual(await list(),before)
  assert.deepEqual(await app.evaluate(({app})=>app.prompts),["确认执行","验收通过","确认执行"])
  await click("新对话")
  await click("添加项目")
  await page.getByLabel("项目名称",{exact:true}).fill("第二项目")
  await click("创建项目")
  await page.getByLabel("项目名称",{exact:true}).waitFor({state:"hidden"})
  await open()
  await consolePage.getByText("当前项目还没有任务").waitFor()
  await consolePage.getByLabel("控制台项目").selectOption(before.home)
  await rows.filter({hasText:"三月"}).waitFor()
  await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].setSize(1440,900))
  // Add 49 distinct tasks outside the console, then open the 51st result.
  await page.evaluate(async space=>{
    const api=window.harness.projects
    for(let n=0;n<49;n++){
      await api.releaseSession()
      const session=crypto.randomUUID().replaceAll("-",""),goal="整理清单；复核库存 "+n
      const generation=await api.saveSession({space,id:session,generation:0,model:"auto",goal:"",kind:"",
        sources:[],message:{goal,response:"整理清单",edit:false}})
      await api.run(await api.draft(),{space,session,generation,goal,sources:[],action:"checklist"})
    }
    await api.releaseSession()
  },before.home)
  await page.waitForFunction(async()=>{
    const {tasks}=await window.harness.projects.list()
    return tasks.length===51&&tasks.every(t=>t.state==="completed")
  })
  // The stream must refresh inserts, counts and pagination without focus or a manual click.
  await consolePage.getByText(/1–50 \/ 51/).waitFor()
  await consolePage.getByText(/实时更新/).waitFor()
  await click("下一页")
  await rows.filter({hasText:"三月"}).click()
  await consolePage.locator(".ac-proof").waitFor()
  await refreshInPlace(false)
  await refreshInPlace(true)
  assert.match(await consolePage.locator(".ac-pages").innerText(),/51–51 \/ 51/)
  assert.match(await consolePage.locator(".ac-detail h2").innerText(),/三月/)
  if(process.argv.includes("--check-renewal")){
    // One real lease cycle. No artificial clock, focus event or manual
    // refresh. Keep the actual evidence node, not just its parent panel.
    await consolePage.getByText(/实时更新/).waitFor()
    const retained=await consolePage.evaluateHandle(el=>({
      rows:el.querySelector(".ac-rows"),proof:el.querySelector(".ac-proof code"),
      status:el.querySelector(".ac-context [role=status]").textContent,start:performance.now(),
    }))
    await page.waitForFunction(s=>{
      const current=document.querySelector(".ac-context [role=status]")?.textContent
      return performance.now()-s.start>105000&&current?.includes("实时更新")&&current!==s.status
    },retained,{timeout:135000})
    const duration=await retained.evaluate(s=>{
      if(!s.rows.isConnected||!s.proof.isConnected)return -1
      return performance.now()-s.start
    })
    assert(duration>105000&&duration<120000,"renew before the old references expire")
    await retained.dispose()
    assert.match(await consolePage.locator(".ac-pages").innerText(),/51–51 \/ 51/)
    assert.match(await consolePage.locator(".ac-detail h2").innerText(),/三月/)
    assert(!((await consolePage.innerText()).includes("记录已变化")))
    console.log("Same-page lease renewed with evidence intact in",Math.round(duration),"ms")
  }
  // An actual revision change must invalidate the old binding and detail.
  const april=before.tasks.find(t=>t.goal.includes("四月"))
  await page.evaluate(async({space,id})=>{
    const api=window.harness.projects
    const {revision,hash}=await api.detail({space,id})
    await api.review({space,id,revision,hash,decision:"accept"})
  },april)
  // No manual refresh. A decision on another page must invalidate this detail.
  await rows.nth(49).waitFor()
  await consolePage.getByText(/实时更新/).waitFor()
  assert.equal(await consolePage.locator(".ac-detail").count(),0)
  assert.match(await consolePage.locator(".ac-pages").innerText(),/1–50 \/ 51/)
  // Fail the session change in this isolated main process, after the previous
  // project has been cleared. The same mounted console must recover.
  const projects=consolePage.getByLabel("控制台项目")
  const other=(await list()).spaces.find(p=>p.id!==before.home)
  await app.evaluate(({ipcMain,app})=>{
    ipcMain.removeHandler("project-release-session")
    const gate=new Promise(resolve=>{app.rejectSwitch=resolve})
    ipcMain.handle("project-release-session",async()=>{
      await gate
      throw Error("项目切换测试失败")
    })
  })
  await projects.selectOption(other.id)
  await consolePage.getByText("正在切换项目…").waitFor()
  assert(await projects.isDisabled())
  assert.equal(await rows.count(),0)
  await app.evaluate(({app})=>app.rejectSwitch())
  await rows.nth(1).waitFor()
  assert.equal(await projects.inputValue(),before.home)
  assert(await consolePage.getByRole("button",{name:"刷新"}).isEnabled())
  await click("刷新")
  await rows.filter({hasText:"四月"}).waitFor()
  await documents.click()
  await botDetails.getByText(/复核库存/).first().waitFor()
  assert(!/三月|四月/.test(await botDetails.innerText()),"omit other pages and accepted history")
  await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].webContents.send("project-console-disconnected"))
  await consolePage.getByText(/本机服务已断开/).waitFor()
  await botDetails.waitFor({state:"detached"})
  await page.locator(".bot-face[data-state=unknown]").nth(2).waitFor()
  assert.equal(await rows.count(),0)
  assert.equal(await consolePage.locator(".ac-tabs button span").count(),0)
  assert.deepEqual(errors,[])
  assert.deepEqual((await readdir(profile)).filter(n=>n==="content"||n.startsWith("studio.sqlite3")),[])
  console.log("Agent console: scoped titles, read-only evidence, page retention, stale resets, failed switch and navigation passed")
}finally{
  if(app)await app.close()
  await rm(root,{recursive:true,force:true,maxRetries:5})
}
