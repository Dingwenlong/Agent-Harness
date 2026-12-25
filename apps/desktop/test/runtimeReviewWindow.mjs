// A disposable Electron owner and the real isolated review preload. No daemon,
// account, real prompt data or transport. The sole output is a local decision.
import assert from "node:assert/strict"
import {createRequire} from "node:module"
import {basename,dirname,join,resolve} from "node:path"
import {tmpdir} from "node:os"
import {copyFile,mkdir,mkdtemp,rm} from "node:fs/promises"
import {setTimeout as delay} from "node:timers/promises"
import {build} from "esbuild"
import {_electron} from "playwright-core"

const scratch=await mkdtemp(join(tmpdir(),"centaurus-review-window-"))
const userData=join(scratch,"profile")
const script=join(scratch,"main.cjs")
const source=[
  'import {app,BrowserWindow,Tray} from "electron"',
  'import {join} from "node:path"',
  'import {localizeTray,exitQuestion} from "./electron/window/backgroundUi"',
  'import {applyLocale} from "./shared/uiLocale"',
  'import {confirmText} from "./electron/window/textHost"',
  'app.whenReady().then(async()=>{',
  '  const owner=new BrowserWindow({width:880,height:780,show:true,webPreferences:{sandbox:true,contextIsolation:true,nodeIntegration:false}})',
  '  const decisions=[]',
  '  const begin=details=>{',
  '    owner.focus()',
  '    void confirmText(owner,details,()=>true).then(value=>decisions.push(value))',
  '  }',
  '  const tray=new Tray(join(__dirname,"centaurus.ico"))',
  '  const state={}',
  '  const stop=localizeTray({',
  '    setToolTip(value){state.tip=value;tray.setToolTip(value)},',
  '    setContextMenu(menu){state.labels=menu.items.map(item=>item.label);tray.setContextMenu(menu)}',
  '  },()=>owner.show(),()=>app.quit())',
  '  app.once("before-quit",()=>{stop();tray.destroy()})',
  '  app.reviewFixture={owner,begin,applyLocale,decisions,state,exitQuestion}',
  '  await owner.loadURL("data:text/html,<title>Local review test</title>")',
  '})'
].join("\n")
const labels={
  "zh-CN":["确认发送一次","取消","ChatGPT 套餐"],
  en:["Send once","Cancel","ChatGPT plan"],
  "zh-TW":["確認傳送一次","取消","ChatGPT 方案"]
}
const text="Synthetic review · <b>不执行</b> · 繁體\n"+"A long local review. 这一行仅供本地核对。\n".repeat(160)
const details={text,model:"test-model",account:"synthetic account",instructions:"Literal <pre> 中文 / English",seconds:120,maxBytes:65536}
let desktop
try{
  await mkdir(userData)
  for(const file of ["centaurus.ico","review.css","review.html","reviewPreload.cjs"])await copyFile(join("dist",file),join(scratch,file))
  await build({stdin:{contents:source,resolveDir:process.cwd(),loader:"js"},outfile:script,format:"cjs",platform:"node",bundle:true,external:["electron"]})
  desktop=await _electron.launch({executablePath:createRequire(import.meta.url)("electron"),
    args:[script,"--user-data-dir="+userData,"--disable-gpu"],timeout:30000})
  const owner=await desktop.firstWindow()
  await owner.waitForFunction(()=>document.title==="Local review test")
  assert.equal(await desktop.evaluate(({app})=>app.getPath("userData")),userData)
  const choose=locale=>desktop.evaluate(({app},value)=>app.reviewFixture.applyLocale(value),locale)
  const open=async data=>{
    const next=desktop.waitForEvent("window",{timeout:10000})
    await desktop.evaluate(({app},value)=>app.reviewFixture.begin(value),data)
    const modal=await next
    modal.setDefaultTimeout(10000)
    await modal.locator("#disclosure").waitFor()
    assert(await desktop.evaluate(({app})=>{
      const {owner}=app.reviewFixture
      const [child]=owner.getChildWindows()
      if(!child?.isModal()||child.getParentWindow()!==owner)return false
      child.focus()
      return true
    }))
    await modal.waitForFunction(()=>document.hasFocus())
    return modal
  }
  const decisions=()=>desktop.evaluate(({app})=>app.reviewFixture.decisions)
  async function finish(modal,trigger,expected){
    const prior=await decisions()
    const closed=modal.waitForEvent("close",{timeout:10000})
    await trigger()
    await closed
    for(let i=0;i<100&&(await decisions()).length===prior.length;i++)await delay(20)
    assert.deepEqual(await decisions(),[...prior,expected])
  }
  const bottom=async page=>{
    await page.locator("#disclosure").evaluate(el=>el.scrollTop=el.scrollHeight)
    await page.locator("#yes:enabled").waitFor()
  }
  await choose("zh-CN")
  for(const [locale,next] of [["zh-CN","en"],["en","zh-TW"],["zh-TW","zh-CN"]]){
    const [tip,show,quit,stop]={
      "zh-CN":["打开查看任务","打开 Centaurus","退出并中断后台任务","停止任务并退出"],
      en:["View tasks","Open Centaurus","Quit and interrupt background tasks","Stop task and quit"],
      "zh-TW":["開啟以檢視任務","開啟 Centaurus","結束並中斷背景任務","停止任務並結束"]
    }[locale]
    const {state,question}=await desktop.evaluate(({app})=>({
      state:app.reviewFixture.state,question:app.reviewFixture.exitQuestion()
    }))
    assert.deepEqual(state,{tip:"Centaurus · "+tip,labels:[show,quit]})
    assert.equal(question.buttons[question.defaultId],labels[locale][1])
    assert.equal(question.buttons[2],stop)
    const modal=await open(details)
    await modal.waitForFunction(()=>document.getElementById("text")?.textContent)
    const controls=()=>modal.evaluate(()=>["yes","no","billing"].map(id=>document.getElementById(id).textContent))
    assert.equal(await modal.evaluate(()=>document.documentElement.lang),locale)
    assert.deepEqual(await controls(),labels[locale])
    assert.equal(await modal.locator("#text").textContent(),text)
    assert.equal(await modal.locator("#text b").count(),0)
    assert.equal(await modal.locator("#instructions").textContent(),details.instructions)
    assert(await modal.locator("#yes").isDisabled())
    const panel=modal.locator("#disclosure")
    const position=await panel.evaluate(el=>{el.scrollTop=100;return el.scrollTop})
    assert(position>0)
    await choose(next)
    assert.deepEqual(await controls(),labels[locale])
    assert.equal(await panel.evaluate(el=>el.scrollTop),position)
    await bottom(modal)
    await desktop.evaluate(({app})=>app.reviewFixture.owner.getChildWindows()[0].setSize(520,540))
    await modal.waitForFunction(()=>innerWidth<=520&&innerHeight<=540)
    await bottom(modal)
    assert(await modal.evaluate(()=>["yes","no","meter","retention","badge"].every(id=>{
      const rect=document.getElementById(id).getBoundingClientRect()
      return rect.height>0&&rect.top>=0&&rect.bottom<=innerHeight&&rect.left>=0&&rect.right<=innerWidth
    })),"required fields clipped in the minimum-size approval window")
    await modal.locator("#yes").evaluate(el=>el.click())
    assert(!modal.isClosed())
    await finish(modal,()=>modal.locator("#yes").click(),1)
  }
  const cancelled=await open(details)
  await finish(cancelled,()=>cancelled.locator("#no").click(),0)
  const unsupported=await open({...details,unknown_fee:4})
  await unsupported.waitForFunction(()=>document.getElementById("hint")?.textContent.includes("更新"))
  assert(await unsupported.locator("#yes").isDisabled())
  await finish(unsupported,()=>unsupported.locator("#no").click(),0)
  const locked=await open(details)
  await locked.waitForFunction(()=>document.getElementById("text")?.textContent)
  await bottom(locked)
  // Deliver the application event only. Never change the actual Windows session.
  await finish(locked,()=>desktop.evaluate(({powerMonitor})=>{powerMonitor.emit("lock-screen")}),0)
  console.log("Desktop review window: native tray labels, exit options, zh-CN/en/zh-TW, frozen originals, minimum size, scroll, trusted input, cancel, unsupported risk and simulated lock invalidation passed")
}finally{
  if(desktop)await desktop.close()
  assert.equal(dirname(resolve(scratch)),resolve(tmpdir()))
  assert.match(basename(scratch),/^centaurus-review-window-[a-zA-Z0-9]+$/)
  await rm(scratch,{recursive:true,force:true,maxRetries:8,retryDelay:250})
}
