// In apps/desktop after node build.mjs --task-center. Use --performance
// separately for release samples. --idle adds ten minutes of observation.
// --idle-only watches a fresh 1,000-task ledger without any reviews.
import assert from "node:assert/strict"
import {readFile,unlink,writeFile} from "node:fs/promises"
import {join} from "node:path"
import {setTimeout as delay} from "node:timers/promises"
import {fixture,ledger} from "./taskCenterFixture.mjs"

const menu=(page,name)=>page.locator(".menu").getByRole("button",{name,exact:true})
const groupNames=["all","attention","acceptance","active","ended"]
const cockpit=page=>page.locator('.task-center[aria-busy="false"]')
const tabs=page=>cockpit(page).locator(".tc-tabs")
const rows=page=>cockpit(page).locator(".tc-line")
async function counts(page,expect,visible=Math.min(50,expect[0])){
  assert.equal(expect[0],expect.slice(1).reduce((sum,n)=>sum+n,0))
  await page.waitForFunction(({expect,visible})=>{
    const root=document.querySelector('.task-center[aria-busy="false"]')
    if(!root)return false
    const totals=Array.from(root.querySelectorAll(".tc-tabs span"),el=>Number(el.textContent.replaceAll(",","")))
    return totals.join(",")===expect.join(",") && root.querySelectorAll(".tc-line").length===visible
  },{expect,visible})
  assert.deepEqual(await tabs(page).locator("button").evaluateAll(items=>items.map(b=>b.dataset.group)),groupNames)
}
async function choose(app,page,code){
  // Language changes require the native owner to be in the foreground.
  await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].focus())
  await page.waitForFunction(()=>document.hasFocus())
  await page.locator(".settings-entry").click()
  await page.locator("select[data-locale]").selectOption(code)
  await page.waitForFunction(lang=>document.documentElement.lang===lang,code)
  await page.keyboard.press("Escape")
  await page.locator("select[data-locale]").waitFor({state:"detached"})
}
async function noOtherTasks(page){
  await page.locator(".bot-face[data-state=unknown]").nth(2).waitFor()
  await page.locator(".bot-face").last().click()
  assert.equal(await page.locator(".bot-rail .bot-view").count(),0)
  assert.doesNotMatch(await page.locator(".bot-rail").innerText(),/库存|隔离项目|发货准备/)
  await page.keyboard.press("Escape")
}
async function createdProjectScope(page,homeName,otherName){
  const tree=page.locator("nav .session-tree")
  const button=name=>tree.getByRole("button",{name,exact:true})
  const scope=cockpit(page).locator(".tc-scope")
  const name="新项目观察"
  await button("添加项目").click()
  const input=tree.getByLabel("项目名称",{exact:true})
  await input.fill(name)
  await button("创建项目").click()
  await input.waitFor({state:"detached"})
  await tree.locator(".project-active").filter({hasText:name}).waitFor()
  // Enter directly from the create response. A full project-list refresh
  // would repair missing aliases and hide a broken project-create reply.
  await menu(page,"驾驶舱").click()
  await scope.selectOption({label:name})
  await counts(page,[0,0,0,0,0])
  await page.locator('.bot-face[data-state="idle"]').nth(2).waitFor()
  await page.locator(".bot-face").last().click()
  await page.locator(".bot-scope").filter({hasText:name}).waitFor()
  assert.equal(await page.locator(".bot-view").count(),0)
  await page.keyboard.press("Escape")

  const options=await scope.locator("option").evaluateAll(items=>items.map(o=>[o.label,o.value]))
  const refs=new Map(options)
  const spaces=await page.evaluate(async()=>(await window.harness.projects.center.initial()).spaces)
  assert.deepEqual(spaces.map(p=>p.name).sort(),[homeName,otherName,name].sort())
  assert.equal(new Set(spaces.map(p=>p.centerRef)).size,spaces.length)
  for(const p of spaces){
    assert.match(p.centerRef,/^[0-9a-f]{32}$/)
    assert(!spaces.some(s=>s.id===p.centerRef))
    assert.equal(refs.get(p.name),p.centerRef)
  }
  for(const previous of [otherName,homeName]){
    await scope.selectOption(refs.get(previous))
    await rows(page).first().filter({hasText:previous}).waitFor()
    await noOtherTasks(page)
  }
  // Both old projects in the same create response must remain observable
  // once active again. Leave home selected for the legacy run.
  for(const previous of [otherName,homeName]){
    await button("新对话 · "+previous).click()
    await tree.locator(".project-active").filter({hasText:previous}).waitFor()
    await menu(page,"驾驶舱").click()
    await scope.selectOption(refs.get(previous))
    await cockpit(page).locator(".tc-reading").filter({hasText:"实时更新"}).waitFor()
    await page.locator('.bot-face[data-state="review"]').first().waitFor()
  }
}
async function filters({app,page,profile,homeName,otherName,ready,calls,permit}){
  const before=ledger(profile)
  const center=cockpit(page)
  const all=[57,1,54,2,0],home=[56,1,53,2,0],inventory=[52,0,52,0,0]
  const project=center.locator(".tc-scope")
  const source=center.locator(".tc-source")
  const mode=center.locator(".tc-mode")
  const search=center.locator('input[type="search"]')
  const group=name=>tabs(page).locator('[data-group="'+name+'"]')
  const nav=menu(page,"驾驶舱")
  const back=()=>page.locator(".project-detail .detail-navigation button").first().click()
  await nav.click()
  await counts(page,all)
  assert.equal(await nav.count(),1)
  for(const old of ["任务记录","Agent 控制台"])assert.equal(await menu(page,old).count(),0)
  await noOtherTasks(page)
  for(const [lang,title,label,state] of [
    ["en","Cockpit","Project scope","Awaiting acceptance"],
    ["zh-TW","駕駛艙","專案範圍","待驗收"],
    ["zh-CN","驾驶舱","项目范围","待验收"],
  ]){
    await choose(app,page,lang)
    await counts(page,all)
    await menu(page,title).waitFor()
    assert.equal(await project.getAttribute("aria-label"),label)
    assert((await group("acceptance").innerText()).includes(state))
    assert.equal(await center.getAttribute("aria-label"),title)
  }
  await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].setSize(960,700))
  await page.waitForFunction(()=>innerWidth<=960)
  assert(await center.evaluate(el=>[el,...el.querySelectorAll(".tc-content,.tc-title,.tc-filter")]
    .every(n=>n.scrollWidth<=n.clientWidth+1)))
  await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].setSize(1440,900))
  await page.waitForFunction(()=>innerWidth>1300)
  await search.fill("库存 000")
  await search.press("Enter")
  await counts(page,[2,0,2,0,0])
  const matches=await rows(page).allInnerTexts()
  for(const label of [homeName,otherName])assert.equal(matches.filter(m=>m.includes(label)).length,1)
  await project.selectOption({label:otherName})
  await counts(page,[1,0,1,0,0])
  assert((await rows(page).innerText()).includes(otherName))
  await noOtherTasks(page)
  await center.locator(".tc-clear").click()
  await counts(page,all)
  await project.selectOption({label:homeName})
  await counts(page,home)
  await center.locator(".tc-reading").filter({hasText:"实时更新"}).waitFor()
  await page.locator('.bot-face[data-state="review"]').first().waitFor()
  // An orphan WAL invalidates the absence proof even without a CTSK write.
  // The app must neither repair it nor keep showing complete totals.
  const sidecar=join(profile,"studio.sqlite3-wal")
  await writeFile(sidecar,"orphan",{flag:"wx"})
  await center.locator(".tc-partial").waitFor()
  assert.equal(await tabs(page).locator("span").count(),0)
  assert.equal(await nav.locator("em").count(),0)
  await noOtherTasks(page)
  assert.equal(await readFile(sidecar,"utf8"),"orphan")
  await unlink(sidecar)
  await center.locator(".tc-refresh").click()
  await counts(page,home)
  await center.locator(".tc-reading").filter({hasText:"实时更新"}).waitFor()
  await source.selectOption("removed")
  await counts(page,[0,0,0,0,0])
  await center.locator(".tc-empty").waitFor()
  await source.selectOption("conversation")
  await counts(page,home)
  await mode.selectOption("work")
  await counts(page,[55,1,52,2,0])
  await search.fill("库存")
  await search.press("Enter")
  await counts(page,inventory)
  await group("acceptance").click()
  await tabs(page).locator('[data-group=acceptance][aria-pressed=true]').waitFor()
  await center.locator(".tc-next").click()
  await counts(page,inventory,2)
  await rows(page).filter({hasText:"库存 000"}).click()
  await page.locator(".project-detail .project-outcome.pending").waitFor()
  assert((await page.locator(".project-detail-meta").innerText()).includes(homeName))
  await back()
  await counts(page,inventory,2)
  assert.equal(await source.inputValue(),"conversation")
  assert.equal(await mode.inputValue(),"work")
  assert.equal(await search.inputValue(),"库存")
  assert.equal(await group("acceptance").getAttribute("aria-pressed"),"true")
  await page.waitForFunction(()=>document.activeElement?.matches(".tc-line")&&document.activeElement.textContent.includes("库存 000"))
  await center.locator(".tc-previous").click()
  await counts(page,inventory)
  await center.locator(".tc-clear").click()
  await counts(page,all)
  await group("attention").click()
  await counts(page,all,1)
  await rows(page).filter({hasText:"准备发布计划"}).click()
  await page.locator(".project-plan").waitFor()
  await page.locator(".project-plan").getByRole("button",{name:/^返回/}).click()
  await counts(page,all,1)
  await center.locator(".tc-clear").click()
  await counts(page,all)
  assert.deepEqual(ledger(profile),before)
  assert.deepEqual(await calls(),[])

  // One window, two callers. The losing stale decision must reread the same
  // bundle without a second confirmation or another decision in the ledger.
  await mode.selectOption("coding")
  await counts(page,[1,0,1,0,0])
  await rows(page).click()
  const detail=page.locator(".project-detail")
  await detail.locator(".project-outcome.pending").waitFor()
  assert.equal(await detail.locator(".ao-delivery").count(),2)
  await permit("验收通过")
  const winner=await page.evaluate(input=>window.harness.projects.review(input),ready.at(-1))
  assert.equal(winner.outcome,"accepted")
  await detail.getByRole("button",{name:"不满意",exact:true}).click()
  await detail.locator(".project-outcome.accepted").waitFor()
  assert.deepEqual(await calls(),["验收通过"])
  assert.equal(ledger(profile).feedback_events,before.feedback_events+1)
  await detail.locator(".ao-delivery").last().click()
  await permit("撤回验收")
  await detail.getByRole("button",{name:"撤回验收",exact:true}).click()
  await detail.getByText(/本次验收已撤回/).waitFor()
  await back()
  await center.locator(".tc-state").filter({hasText:"已撤回"}).waitFor()
  assert.equal(await rows(page).count(),1)
  assert.equal(await mode.inputValue(),"coding")
  assert.deepEqual(await calls(),["验收通过","撤回验收"])
  const current=ledger(profile)
  assert.equal(current.feedback_events,before.feedback_events+2)
  for(const key of ["task_units","dispatch_receipts","personal_inference","api_rounds","tool_journal"])
    assert.equal(current[key],before[key],key)

  // The selected root leaves this group after a single effective review.
  // Restore the active filter, never move focus to an adjacent task.
  await center.locator(".tc-clear").click()
  await group("acceptance").click()
  await rows(page).filter({hasText:"库存 051"}).click()
  await detail.locator(".project-outcome.pending").waitFor()
  await permit("验收通过")
  await detail.getByRole("button",{name:/满意，收下结果/}).click()
  await detail.locator(".project-outcome.accepted").waitFor()
  await back()
  await page.waitForFunction(()=>document.activeElement?.matches('.tc-tabs [data-group=acceptance][aria-pressed=true]'))
  assert.equal(await rows(page).filter({hasText:"库存 051"}).count(),0)
  assert.equal(ledger(profile).feedback_events,current.feedback_events+1)

  const tree=page.locator("nav .session-tree")
  const folder=tree.getByRole("button",{name:"项目 · "+homeName,exact:true})
  if(await folder.getAttribute("aria-expanded")!=="true")await folder.click()
  const originalChat=tree.getByRole("button",{name:/打开会话 · .*库存 051/}).first()
  await originalChat.click()
  const bar=page.locator(".session-status")
  await bar.locator(".learning-trigger").waitFor()
  assert.equal(await bar.locator(".session-folder").innerText(),homeName)
  assert.equal(await bar.locator(".session-folder button").count(),0)
  const input=page.getByLabel("继续对话",{exact:true})
  await input.fill("保留复核草稿")
  await nav.click()
  await center.waitFor()
  await originalChat.click()
  assert.equal(await input.inputValue(),"保留复核草稿")
  for(const [i,kind] of ["tokens","context"].entries()){
    await bar.locator(".usage-slot button").nth(i).click()
    const values=await bar.locator('.usage-pop[data-kind="'+kind+'"] dd').allTextContents()
    assert.deepEqual(values,Array(i?3:6).fill("—"))
    await page.keyboard.press("Escape")
  }
  await createdProjectScope(page,homeName,otherName)

  // A changed binding must block reads, but the host must still be able
  // to unsubscribe the one handle it already owns on this transport.
  await app.evaluate(({app})=>{
    const socket=process.getBuiltinModule("node:net").Socket.prototype
    const write=socket.write
    app.retired=0
    socket.write=function(frame,...args){
      if(typeof frame==="string"&&frame.includes('"op":"console.unsubscribe"'))app.retired++
      return write.call(this,frame,...args)
    }
  })
  const binding=join(profile,"project-tasks","binding")
  const original=await readFile(binding)
  try{
    await writeFile(binding,"0".repeat(64),{flag:"r+"})
    await center.locator(".tc-refresh").click()
    await center.getByRole("alert").waitFor()
    assert.equal(await rows(page).count(),0)
    assert.equal(await nav.locator("em").count(),0)
    assert.equal(await app.evaluate(({app})=>app.retired),1)
  }finally{
    await writeFile(binding,original)
    assert.deepEqual(await readFile(binding),original)
  }
  // An ordinary read error can be retried. A lost connection cannot:
  // neither retry nor clearing a filter may replace the disconnect notice.
  await center.locator(".tc-retry").click()
  await center.locator(".tc-reading").filter({hasText:"实时更新"}).waitFor()
  await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].webContents.send("project-console-disconnected"))
  const offline=center.getByRole("alert").filter({hasText:"连接已断开"})
  await offline.waitFor()
  assert.equal(await center.locator(".tc-retry,.tc-clear:enabled,.tc-refresh:enabled").count(),0)
  await page.evaluate(()=>window.dispatchEvent(new Event("focus")))
  await page.locator(".bot-face[data-state=unknown]").nth(2).waitFor()
  assert.equal(await rows(page).count(),0)
  assert.equal(await tabs(page).locator("span").count(),0)
  assert.match(await offline.innerText(),/连接已断开/)
}

async function legacy({page,profile,calls}){
  const before=ledger(profile)
  assert.equal(await menu(page,"驾驶舱").count(),0)
  await menu(page,"任务记录").click()
  await page.locator(".unified-center .project-row").first().waitFor()
  await menu(page,"Agent 控制台").click()
  await page.locator(".agent-console .ac-row").first().waitFor()
  assert.equal(await page.locator(".task-center").count(),0)
  assert.deepEqual(await calls(),[])
  assert.deepEqual(ledger(profile),before)
}

const idle=process.argv.includes("--idle")
const idleOnly=process.argv.includes("--idle-only")

// Stop at the layout of 50 actionable rows with matching counts. The
// single-project measurement additionally requires the watch acknowledgement.
async function measure(page,{home,review,ended,live=false}={}){
  return page.evaluate(async({home,review,ended,live})=>{
    const root=()=>document.querySelector('.task-center[aria-busy="false"]')
    const previous=root()?.querySelector(".tc-line")
    let start
    const rendered=new Promise((resolve,reject)=>{
      const timeout=setTimeout(()=>{observer.disconnect();reject(Error("page timeout"))},15000)
      const observer=new MutationObserver(()=>{
        const center=root()
        if(!center)return
        const items=center.querySelectorAll(".tc-line")
        const first=items[0]
        if(items.length!==50||first===previous||first.getAttribute("aria-disabled")!=="false")return
        if(live&&!center.querySelector(".tc-reading")?.textContent.includes("实时更新"))return
        const values=Array.from(center.querySelectorAll(".tc-tabs span"),n=>Number(n.textContent.replaceAll(",","")))
        if(values.length!==5||values[0]!==1002||values[1]!==0||values[3]!==2||values[2]+values[4]!==1000)return
        if(ended!==undefined&&values[4]!==ended)return
        if(!first.getBoundingClientRect().height||first.closest("[inert]"))return
        observer.disconnect()
        clearTimeout(timeout)
        resolve(performance.now()-start)
      })
      observer.observe(document.body,{childList:true,attributes:true,characterData:true,subtree:true})
    })
    start=performance.now()
    const write=review&&window.harness.projects.review(review)
    if(home){
      const scope=root().querySelector(".tc-scope")
      scope.value=Array.from(scope.options).find(opt=>opt.textContent===home).value
      scope.dispatchEvent(new Event("change",{bubbles:true}))
    }else if(!live){
      document.querySelector('.menu button[aria-label="驾驶舱"]').click()
    }
    const [time,result]=await Promise.all([rendered,write])
    if(review&&result?.outcome!=="accepted")throw Error("review did not settle")
    return time
  },{home,review,ended,live})
}
const missed=[]
function report(name,samples,threshold){
  const ordered=[...samples].sort((a,b)=>a-b)
  const at=q=>ordered[Math.ceil(ordered.length*q)-1]
  console.log(name,"n",ordered.length,"p50",at(.5).toFixed(1),"p95",at(.95).toFixed(1),
    "max",at(1).toFixed(1),"ms",samples.map(n=>n.toFixed(1)).join(" "))
  if(at(.95)>threshold)missed.push(name+" p95 exceeded "+threshold+" ms")
}

async function performanceRun({page,app,profile,permit,homeName,ready},name){
  const single=name==="single"
  const before=ledger(profile)
  const leave=async()=>{
    await menu(page,"新对话").click()
    await page.locator(".task-center").waitFor({state:"detached"})
  }
  await menu(page,"驾驶舱").waitFor()
  await app.evaluate(({app})=>{
    // Only count actions, never retain payloads in this disposable process.
    const socket=process.getBuiltinModule("node:net").Socket.prototype
    const write=socket.write
    const ops=app.observed={start:0,stop:0,state:0}
    socket.write=function(frame,...args){
      if(typeof frame==="string"&&frame.startsWith('{"lane":"tasks",')){
        if(frame.includes('"op":"console.subscribe"'))ops.start++
        if(frame.includes('"op":"console.unsubscribe"'))ops.stop++
      }else if(typeof frame==="string"&&frame.startsWith('{"lane":"studio",')&&frame.includes('"op":"state"'))ops.state++
      return write.call(this,frame,...args)
    }
  })
  const actions=()=>app.evaluate(({app})=>app.observed)
  async function observeIdle(ended){
    const unchanged=ledger(profile),start=performance.now()
    console.log("idle baseline",unchanged)
    for(let minute=1;minute<=10;minute++){
      await delay(60000)
      // The two unclaimed approvals expire 120s after seeding. Their
      // projected state must change without a claim, write or focus event.
      const expired=minute>=2?2:0
      try{await counts(page,[1002,expired,1000-ended,2-expired,ended])}
      catch(error){
        console.log("idle status",minute,await actions(),await page.locator(".tc-tabs,.tc-reading,.tc-empty").allTextContents())
        throw error
      }
      await cockpit(page).locator(".tc-reading").filter({hasText:"实时更新"}).waitFor()
      assert.deepEqual(ledger(profile),unchanged)
      const progress=await actions()
      assert.equal(progress.start-progress.stop,1)
      console.log("idle minute",minute,"subscriptions",progress)
    }
    assert(performance.now()-start>=600000)
    console.log("idle seconds",Math.floor((performance.now()-start)/1000),"unchanged ledger",unchanged)
  }
  if(idleOnly){
    await measure(page,{ended:0})
    await measure(page,{home:homeName,live:true,ended:0})
    assert.deepEqual(ledger(profile),before)
    await observeIdle(0)
    await leave()
    const closed=await actions()
    assert.equal(closed.start,closed.stop)
    assert.equal(closed.state,0)
    assert.deepEqual(ledger(profile),before)
    console.log("idle closed",closed)
    return
  }
  const opens=[],selections=[],overlap=[],events=[]
  for(let n=0;n<53;n++){
    const time=await measure(page,{ended:0})
    const selection=single?await measure(page,{home:homeName,live:true,ended:0}):null
    if(n===0)console.log(name,"first open ms",time.toFixed(1),"first selection ms",selection?.toFixed(1)??"n/a")
    if(n>=3){
      opens.push(time)
      if(single)selections.push(selection)
    }
    await leave()
  }
  const ops=await actions()
  console.log(name,"after 53 visits",ops)
  if(single)assert(ops.start>=53)
  assert.equal(ops.start,ops.stop)
  assert.equal(ops.state,0)
  assert.deepEqual(ledger(profile),before)
  report(name+" open",opens,300)
  if(single)report("single select through watch",selections,300)
  // The two renderer intents overlap. This is not a second database writer.
  for(const review of ready.slice(0,20)){
    await permit("验收通过")
    overlap.push(await measure(page,{review}))
    await leave()
  }
  report(name+" in-flight review + open",overlap,300)
  await measure(page,{ended:20})
  if(single){
    await measure(page,{home:homeName,live:true,ended:20})
    for(const review of ready.slice(20,40)){
      await permit("验收通过")
      events.push(await measure(page,{review,live:true,ended:21+events.length}))
    }
    report("single review through live reread",events,1000)
    if(idle)await observeIdle(40)
  }
  await leave()
  const closed=await actions()
  assert.equal(closed.start,closed.stop)
  const after=ledger(profile)
  assert.equal(after.feedback_events,before.feedback_events+overlap.length+events.length)
  assert.equal(after.personal_inference,before.personal_inference)
  assert.equal(after.api_rounds,before.api_rounds)
}
if(process.argv.includes("--performance")||idle||idleOnly){
  const cases=["single","cross","studio"]
  const selected=idleOnly?"single":process.argv.find(arg=>arg.startsWith("--case="))?.slice(7)
  if(selected)assert(cases.includes(selected))
  for(const name of selected?[selected]:cases){
    await fixture({size:1000,across:name==="cross",studio:name==="studio"},
      session=>session(true,ctx=>performanceRun(ctx,name)))
  }
  assert.deepEqual(missed,[],"latency targets missed: "+missed.join(", "))
}else{
  await fixture({},async session=>{
    await session(true,filters)
    await session(false,legacy)
  })
  console.log("Task center: unified and legacy navigation, scoped pages, original detail, conflict, withdrawal and three locales passed")
}
