// Same TEMP and arguments as runtimeAttach.mjs. This runs the distributed
// renderer and the real application writer against disposable data only.
import assert from "node:assert/strict"
import {mkdtemp,rm} from "node:fs/promises"
import {tmpdir} from "node:os"
import {basename,dirname,resolve,join} from "node:path"
import {DatabaseSync} from "node:sqlite"
import {setTimeout as delay} from "node:timers/promises"
import {_electron} from "playwright-core"
import {nativeRuntime} from "./nativeRuntime.mjs"

const base=await mkdtemp(join(tmpdir(),"r14-attach-"))
const draft="会议草稿 · English / 繁體 🌱"
function read(file,sql){
  const db=new DatabaseSync(file,{readOnly:true})
  try{return {...db.prepare(sql).get()}}finally{db.close()}
}
const expected={
  "zh-CN":["设置","外观","软件语言"],
  "en":["Settings","Appearance","App language"],
  "zh-TW":["設定","外觀","軟體語言"],
}
const workspace={
  "zh-CN":["任务记录","待确认","任务归属","任务模式","项目","已选","主题","阅读字号"],
  "en":["Task history","Pending review","Task source","Task mode","Project","Applied","Theme","Text size"],
  "zh-TW":["任務紀錄","待確認","任務歸屬","任務模式","專案","已套用","佈景主題","閱讀字級"],
}
const appearance=page=>page.locator(".appearance").evaluate(root=>({
  mode:root.querySelector('[data-mode][aria-pressed="true"]').dataset.mode,
  theme:root.querySelector(".theme-picker select").value,
  size:root.querySelector('input[name="reading"]:checked').value,
}))
async function invalidColors(page){
  const messages={
    "zh-CN":["请输入 6 位十六进制颜色","前景和背景太接近，请换一个颜色"],
    en:["Enter a 6-digit hex color","Text and background colors are too similar. Choose another color."],
    "zh-TW":["請輸入 6 位十六進位色碼","前景與背景顏色太接近，請改用其他顏色"],
  }
  const stored=()=>page.evaluate(()=>localStorage.getItem("centaurus.appearance.v1"))
  const before=await stored()
  assert(before)
  const color=name=>page.locator(`.color-field[data-field="${name}"]`)
  const hex=name=>color(name).locator('input[type="text"]')
  const fields=["accent","ink"]
  const original=await Promise.all(fields.map(name=>hex(name).inputValue()))
  // Keep both validation errors visible across locale changes. Each failed
  // commit should revert to its previous value without changing preferences.
  await hex("accent").fill("#ZZZZZZ")
  await hex("accent").press("Enter")
  await hex("ink").fill(await hex("paper").inputValue())
  await hex("ink").press("Enter")
  return async lang=>{
    for(const [i,name] of fields.entries()){
      const status=color(name).getByRole("status")
      assert.equal(await status.innerText(),messages[lang][i])
      assert.equal(await hex(name).inputValue(),original[i])
    }
    assert.equal(await stored(),before)
  }
}
try{
  // Exercise the production first-profile path. Only this process sees the
  // disposable LOCALAPPDATA. Do not pre-create the profile or ledger.
  const {profile,config,exe,env}=await nativeRuntime(base,true)
  const prefs=join(config,"preferences-v1.sqlite3")
  const tasks=join(profile,"project-tasks","tasks.sqlite3")
  const data=()=>read(prefs,`SELECT ui_locale,revision,legacy_state,
    (SELECT count(*) FROM locale_receipts) AS receipts,
    (SELECT count(*) FROM app_clients WHERE state='active') AS grants FROM locale_settings`)
  const ledger=()=>read(tasks,`SELECT (SELECT count(*) FROM tasks) AS roots,
    (SELECT sum(revision) FROM tasks) AS revisions,
    (SELECT count(*) FROM console_changes) AS events,
    (SELECT count(*) FROM task_operations) AS operations`)
  const check=async(page,code)=>{
    await page.waitForFunction(async lang=>{
      const state=await window.harness.locale({action:"current"})
      return state.language===lang&&state.connected&&!state.temporary&&!state.saving&&!state.issue&&
        document.documentElement.lang===lang
    },code)
    const [nav,tab,option]=expected[code]
    await page.locator('[data-locale-action="revoke"]:enabled').waitFor({state:"visible"})
    assert.deepEqual(await page.locator("[data-locale-action]").evaluateAll(nodes=>nodes.map(n=>n.dataset.localeAction)),
      ["revoke"],"saved language should expose only the active registration in "+code)
    assert.equal(await page.locator(".settings-entry").getAttribute("aria-label"),nav)
    assert.equal((await page.locator("#settings-tab-appearance").innerText()).trim(),tab)
    assert.equal(await page.locator("select[data-locale]").getAttribute("aria-label"),option)
    assert.equal(await page.locator("select[data-locale]").inputValue(),code)
    assert.equal(await page.locator(".theme-picker select").getAttribute("aria-label"),workspace[code][6])
    assert.equal(await page.locator(".pref-choice").getAttribute("aria-label"),workspace[code][7])
  }
  async function verifyWorkspace(app,page){
    async function selectLanguage(lang){
      await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].focus())
      await page.waitForFunction(()=>document.hasFocus())
      await page.locator(".settings-entry").click()
      await page.locator("select[data-locale]").selectOption(lang)
      await check(page,lang)
      await page.keyboard.press("Escape")
      await page.locator("select[data-locale]").waitFor({state:"detached"})
    }
    // Create a real local checklist in a different project. Only accept this
    // specific synthetic preview in the disposable Electron process.
    const name="清單 · Lang",goal="核对资料；发送邀请；核对资料"
    const click=label=>page.getByRole("button",{name:label,exact:true}).click()
    const list=()=>page.evaluate(()=>window.harness.projects.list())
    const persisted=data()
    await page.keyboard.press("Escape")
    await click("添加项目")
    await page.getByLabel("项目名称",{exact:true}).fill(name)
    await click("创建项目")
    await page.locator(".project-inline-create").waitFor({state:"detached"})
    await page.locator(".session-line .project-active").filter({hasText:name}).waitFor()
    assert.deepEqual(data(),persisted)
    await app.evaluate(({dialog},goal)=>{
      const original=dialog.showMessageBox
      dialog.showMessageBox=async function(_window,options){
        dialog.showMessageBox=original
        if(options.title!=="任务预览"||options.defaultId!==0||options.cancelId!==0||
           options.buttons[1]!=="确认执行"||!options.detail.includes(goal))throw Error("unexpected task confirmation")
        return {response:1,checkboxChecked:false}
      }
    },goal)
    await page.locator(".ct-composer textarea:enabled").first().fill(goal)
    await click("发送")
    await page.locator(".project-detail").getByText("待确认",{exact:true}).first().waitFor()
    const {tasks:[task],home}=await list()
    assert.notEqual(task.space,home)
    assert.equal(task.action,"checklist")
    assert.equal(task.outcome,"pending")
    await click("任务记录")
    await page.locator(".filter-pills").getByText("待确认",{exact:true}).click()
    await click("更多筛选")
    const source="p/"+task.space
    const filters=page.locator(".secondary-filters select")
    await filters.first().selectOption(source)
    await filters.last().selectOption("work")
    const baseline=ledger()
    for(const lang of ["en","zh-TW","zh-CN"]){
      await selectLanguage(lang)
      const [title,pending,scope,mode,project,selected]=workspace[lang]
      await page.getByRole("main",{name:title,exact:true}).waitFor()
      assert.equal(await page.locator('.filter-pills [aria-pressed="true"]').innerText(),pending)
      assert.equal(await filters.first().getAttribute("aria-label"),scope)
      assert.equal(await filters.first().inputValue(),source)
      assert.equal(await filters.first().locator("option:checked").textContent(),project+" · "+name)
      assert.equal(await filters.last().getAttribute("aria-label"),mode)
      assert.equal(await filters.last().inputValue(),"work")
      assert((await page.locator(".filters .active-filter").innerText()).includes(selected))
      const row=page.locator(".project-row[data-task]")
      assert.equal(await row.getAttribute("data-task"),task.id)
      assert.equal(await row.locator(".ct-status").innerText(),pending)
      const timestamp=await page.evaluate(({lang,created})=>new Date(created).toLocaleString(lang,
        {month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit",hour12:false}),{lang,created:task.created})
      assert.equal(await row.locator("time").textContent(),timestamp)
      const [action,stage]={"zh-CN":["整理清单","待验收"],en:["Create checklist","Awaiting acceptance"],
        "zh-TW":["整理清單","待驗收"]}[lang]
      await page.locator('.bot-face[data-state="review"]').last().hover()
      const preview=page.locator(".bot-pop .bot-item").first()
      assert((await preview.innerText()).includes(action))
      assert.equal(await preview.locator(".bot-note").innerText(),stage)
      await row.hover()
      assert.deepEqual((await list()).tasks,[task])
      assert.deepEqual(ledger(),baseline)
    }
    // A real checklist finishes too quickly to guarantee an in-flight state.
    // Replace only the read projection with deterministic managed rows. The
    // live polling loop must survive language changes without a new dispatch.
    const projection=await list()
    projection.tasks=Array.from({length:21},(_,index)=>({
      ...task,id:(index+1).toString(16).padStart(32,"0"),goal:goal+" #"+index,
      state:"running",managed:true,created:task.created-index,hash:"",
    }))
    await app.evaluate(({app,ipcMain},state)=>{
      app.testListReads=0
      app.testTaskWrites=[]
      ipcMain.removeHandler("project-list")
      ipcMain.handle("project-list",()=>{app.testListReads++;return state})
      for(const channel of ["project-run","project-plan-run","project-loop-run","project-control","project-review"]){
        ipcMain.removeHandler(channel)
        ipcMain.handle(channel,()=>{app.testTaskWrites.push(channel);throw Error("unexpected write")})
      }
    },projection)
    await click("任务记录")
    await page.locator(".filter-pills").getByText("执行中",{exact:true}).click()
    await click("下一页")
    const last=projection.tasks.at(-1)
    const current=page.locator(".project-row[data-task]")
    const polling=()=>app.evaluate(({app})=>app.testListReads)
    const initial=await polling()
    for(const [lang,run,prev,next] of [
      ["en","Running","Previous page","Next page"],
      ["zh-TW","執行中","上一頁","下一頁"],
      ["zh-CN","执行中","上一页","下一页"],
    ]){
      await selectLanguage(lang)
      await page.getByRole("button",{name:prev,exact:true}).waitFor()
      assert(await page.getByRole("button",{name:next,exact:true}).isDisabled())
      assert.equal(await current.getAttribute("data-task"),last.id)
      assert.equal(await current.locator(".ct-status").innerText(),run)
      assert.equal(await page.locator('.filter-pills [aria-pressed="true"]').innerText(),run)
    }
    for(let i=0;i<40&&await polling()===initial;i++)await delay(50)
    assert(await polling()>initial,"managed task polling stopped")
    assert.deepEqual(await app.evaluate(({app})=>app.testTaskWrites),[])
    assert.deepEqual(ledger(),baseline)
  }
  for(const start of ["zh-CN","zh-TW"]){
    const app=await _electron.launch({executablePath:exe,env,timeout:45000,
      args:["--disable-gpu","--window-position=-2200,0"]})
    try{
      const page=await app.firstWindow()
      const faults=[]
      page.on("pageerror",error=>faults.push(error.message))
      page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))faults.push("network")})
      page.setDefaultTimeout(20000)
      assert.equal(await app.evaluate(({app})=>app.getPath("userData")),profile)
      const box=page.locator(".ct-composer textarea:enabled").first()
      await box.waitFor()
      await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].focus())
      await page.waitForFunction(()=>document.hasFocus())
      if(start==="zh-CN")await box.fill(draft)
      await page.locator(".settings-entry").click()
      const select=page.locator("select[data-locale]")
      await select.waitFor()
      const baseline=ledger()
      if(start==="zh-CN"){
        assert.deepEqual(data(),{ui_locale:"zh-CN",revision:1,legacy_state:"absent",receipts:0,grants:0})
        await page.locator('[data-locale-action="pair"]').click()
        await check(page,"zh-CN")
        const field=await select.elementHandle()
        const defaults=await appearance(page)
        await page.locator('[data-mode="dark"]').click()
        await page.locator(".theme-picker select").selectOption({index:1})
        await page.locator(".pref-choice label").last().click()
        const customized=await appearance(page)
        assert.notEqual(customized.theme,defaults.theme)
        assert.notEqual(customized.size,defaults.size)
        const checkColors=await invalidColors(page)
        await checkColors("zh-CN")
        for(const lang of ["en","zh-TW"]){
          await select.selectOption(lang)
          await check(page,lang)
          assert(await field.evaluate(node=>node.isConnected))
          assert.deepEqual(await appearance(page),customized)
          await checkColors(lang)
        }
        const saved=data()
        await page.locator(".pref-reset").click()
        assert.deepEqual(await appearance(page),defaults)
        await check(page,"zh-TW")
        assert.deepEqual(data(),saved)
        // Escape returns to this draft. Alt+N intentionally starts a new one.
        await page.keyboard.press("Escape")
        await box.waitFor()
        assert.equal(await box.inputValue(),draft)
      }else{
        await check(page,"zh-TW")
        await select.selectOption("zh-CN")
        await check(page,"zh-CN")
        // Stub only Electron's revoke question in the disposable host. The
        // replacement registration goes through the regular Win32 test driver.
        await app.evaluate(({dialog})=>{
          const original=dialog.showMessageBox
          dialog.showMessageBox=async function(_window,options){
            dialog.showMessageBox=original
            if(options.message!=="撤销这台电脑上的设置授权？"||options.defaultId!==0)
              throw Error("unexpected confirmation")
            return {response:1,checkboxChecked:false}
          }
        })
        await page.locator('[data-locale-action="revoke"]').click()
        const pair=page.locator('[data-locale-action="pair"]:enabled')
        await pair.waitFor()
        assert.equal(await pair.innerText(),"重新配对")
        assert.equal(data().grants,0)
        await pair.click()
        await check(page,"zh-CN")
        assert.deepEqual(read(prefs,`SELECT count(DISTINCT registration_id) AS ids,
          count(DISTINCT public_key) AS keys FROM app_clients`),{ids:2,keys:2})
      }
      const n=start==="zh-CN"?2:3
      assert.deepEqual(data(),{ui_locale:n===2?"zh-TW":"zh-CN",revision:n+1,legacy_state:"absent",receipts:n,grants:1})
      assert.deepEqual(ledger(),baseline)
      if(start==="zh-TW")await verifyWorkspace(app,page)
      assert.deepEqual(faults,[])
    }finally{await app.close()}
    let clean=false
    for(let i=0;i<100&&!clean;i++){
      await delay(50)
      clean=read(prefs,"SELECT clean_shutdown FROM app_writer_state").clean_shutdown===1
    }
    assert(clean,"application writer did not drain")
  }
  console.log("Application locale: first profile, native pairing, persistence, direct re-pair, appearance reset, draft, project, task filters, accessible labels, localized dates, unchanged task events and simulated running task pagination passed")
}finally{
  assert.equal(dirname(resolve(base)),resolve(tmpdir()))
  assert.match(basename(base),/^r14-attach-[a-zA-Z0-9]+$/)
  await rm(base,{recursive:true,force:true,maxRetries:8,retryDelay:250})
}
