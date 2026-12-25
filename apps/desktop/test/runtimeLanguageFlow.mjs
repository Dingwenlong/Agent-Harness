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
    (SELECT count(*) FROM console_changes) AS events,
    (SELECT count(*) FROM task_operations) AS operations`)
  const check=async(page,code)=>{
    await page.waitForFunction(async lang=>{
      const state=await window.harness.locale({action:"current"})
      return state.language===lang&&state.connected&&!state.temporary&&!state.saving&&!state.issue&&
        document.documentElement.lang===lang
    },code)
    const [nav,tab,option]=expected[code]
    await page.locator('[data-locale-action="revoke"]:enabled').waitFor()
    assert.equal(await page.locator(".settings-entry").getAttribute("aria-label"),nav)
    assert.equal((await page.locator("#settings-tab-appearance").innerText()).trim(),tab)
    assert.equal(await page.locator("select[data-locale]").getAttribute("aria-label"),option)
    assert.equal(await page.locator("select[data-locale]").inputValue(),code)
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
        for(const lang of ["en","zh-TW"]){
          await select.selectOption(lang)
          await check(page,lang)
          assert(await field.evaluate(node=>node.isConnected))
        }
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
      assert.deepEqual(faults,[])
    }finally{await app.close()}
    let clean=false
    for(let i=0;i<100&&!clean;i++){
      await delay(50)
      clean=read(prefs,"SELECT clean_shutdown FROM app_writer_state").clean_shutdown===1
    }
    assert(clean,"application writer did not drain")
  }
  console.log("Application locale: first profile, native pairing, three languages, persisted restart, direct re-pair, preserved draft and unchanged task events passed")
}finally{
  assert.equal(dirname(resolve(base)),resolve(tmpdir()))
  assert.match(basename(base),/^r14-attach-[a-zA-Z0-9]+$/)
  await rm(base,{recursive:true,force:true,maxRetries:8,retryDelay:250})
}
