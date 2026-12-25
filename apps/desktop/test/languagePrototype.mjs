// Run from apps/desktop. Each context starts with empty storage and no network.
import assert from "node:assert/strict"
import {existsSync} from "node:fs"
import {chromium} from "playwright-core"

const entry=new URL("../../../docs/ui/v0.2.1/index.html",import.meta.url).href
const key="centaurus.prototype.v0.2.1.uiLocale"
const names=["简体中文","English","繁體中文（台灣）"]
const locales=["zh-CN","en","zh-TW"]
const browser=await chromium.launch(process.argv[2]?{executablePath:process.argv[2]}:
  !existsSync(chromium.executablePath())&&process.platform==="win32"?{channel:"msedge"}:{})
const issues=[]
async function clean(locale){
  const context=await browser.newContext({locale,offline:true,viewport:{width:1024,height:720}})
  context.on("request",r=>{if(!r.url().startsWith("file:"))issues.push(r.url())})
  const page=await context.newPage()
  page.on("pageerror",e=>issues.push(e.message))
  page.setDefaultTimeout(4000)
  await page.goto(entry)
  assert.equal(await page.evaluate(()=>navigator.language),locale)
  await language(page,0)
  return page
}
async function language(page,index){
  assert.equal(await page.locator("html").getAttribute("lang"),locales[index])
  for(const selector of ["#language","#quick-language"]){
    assert.equal(await page.inputValue(selector),locales[index])
    assert.deepEqual(await page.locator(selector+" option").allTextContents(),names)
  }
}
async function visibleButtons(page,selector){
  const obscured=await page.locator(selector).evaluateAll(elements=>elements.filter(el=>{
    const lines=[...el.getClientRects()]
    return !lines.length||lines.some(r=>!r.width||r.left<0||r.right>innerWidth+1||r.top<0||r.bottom>innerHeight+1||
      !el.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2)))
  }).map(el=>el.id||el.textContent))
  assert.deepEqual(obscured,[],selector)
}
try {
  // LANG-01–03. The four task titles, expanded row, filter and draft belong to the user.
  await (await clean("zh-TW")).context().close()
  const p=await clean("en-US")
  const nav=async id=>{
    await p.click('.rail a[href="#'+id+'"]')
    await p.waitForSelector("#"+id+":visible")
  }
  const choose=async(index,selector="#language")=>{
    await p.selectOption(selector,locales[index])
    await language(p,index)
  }
  const titles=await p.locator("#records b").allTextContents()
  assert.equal(titles.length,4)
  const draft="简体 / 繁體，English 24.5% 🙂\n  保留空格  "
  await nav("chat")
  await p.fill("#draft",draft)
  await nav("settings")
  for(const i of [1,2,0]){
    await choose(i)
    assert.equal(await p.textContent("#settings-title"),["设置","Settings","設定"][i])
    await p.click("#replay")
    assert.equal(await p.textContent("#launch-message"),await p.textContent("#sample-message"))
    assert.equal(await p.textContent("#launch-message"),["正在加注燃料，准备前往半人马座…",
      "Fueling up for the flight to Centaurus…","正在加注燃料，準備前往半人馬座…"][i])
    assert.equal((await p.textContent("#launch button")).trim(),["跳过","Skip","略過"][i])
    await p.keyboard.press("Enter")
    await p.waitForSelector("#launch",{state:"hidden"})
    await nav("cockpit")
    if(i===1){
      await p.click('[data-value="review"]')
      await p.click("#brief summary")
    }
    assert.equal(await p.textContent("#cockpit-title"),["驾驶舱","Cockpit","駕駛艙"][i])
    assert.deepEqual(await p.locator("#records b").allTextContents(),titles)
    assert.equal(await p.locator("#records details:visible").count(),1)
    assert(await p.isVisible("#brief[open] time"))
    assert(await p.locator("#brief time").evaluate(el=>el.textContent===new Intl.DateTimeFormat(
      document.documentElement.lang,{dateStyle:"medium",timeStyle:"short"}).format(new Date(el.dateTime))))
    await nav("chat")
    assert.equal(await p.inputValue("#draft"),draft)
    assert.equal(await p.getAttribute("#draft","aria-label"),["对话草稿","Chat draft","對話草稿"][i])
    await nav("settings")
  }
  await p.click("#size [data-value=large]")
  await p.click("#theme [data-value=dark]")
  await choose(2)
  await p.click("#reset")
  await language(p,2)
  // LANG-04–05. Inject storage failures only into this disposable document.
  await p.reload()
  await language(p,2)
  await p.evaluate(k=>localStorage.setItem(k,"invalid"),key)
  await p.reload()
  await language(p,0)
  await p.setViewportSize({width:320,height:640})
  await p.evaluate(()=>{window.restoreStorage=Storage.prototype.setItem;Storage.prototype.setItem=()=>{throw new DOMException("Denied","SecurityError")}})
  await choose(1)
  assert.match(await p.textContent("#notice"),/Couldn't save/)
  assert.equal(await p.evaluate(k=>localStorage.getItem(k),key),"invalid")
  await p.click("#checks summary")
  await p.click("#sample-open")
  await p.locator("main").evaluate(el=>el.scrollTop=el.scrollHeight)
  await visibleButtons(p,"#retry,#sample-cancel,#sample-confirm,#checks a")
  await p.keyboard.press("Escape")
  await p.evaluate(()=>{Storage.prototype.setItem=window.restoreStorage})
  await p.click("#retry")
  assert.equal(await p.evaluate(k=>localStorage.getItem(k),key),"en")
  await p.reload()
  await language(p,1)
  // LANG-06. Keyboard focus, text fallback, blocked and frozen groups.
  await p.click("#checks summary")
  for(const i of [0,1,2]){
    await p.keyboard.press("Control+,")
    await p.keyboard.press("Home")
    for(let j=0;j<i;j++)await p.keyboard.press("ArrowDown")
    await language(p,i)
    assert(await p.locator("#language").evaluate(el=>el.matches(":focus-visible")&&getComputedStyle(el).outlineStyle!=="none"))
    await visibleButtons(p,"#quick-language,.rail a:visible,#guide")
    for(const mode of ["partial","missing"]){
      await p.selectOption("#sample-fault",mode)
      assert.deepEqual(await p.locator('[data-text="chat"]').evaluate(el=>[el.textContent,el.closest("[lang]").lang]),["新对话","zh-CN"])
      await choose((i+1)%3,"#quick-language")
      await choose(i,"#quick-language")
      assert.equal(await p.evaluate(k=>localStorage.getItem(k),key),locales[i])
    }
    for(const mode of ["blocked","version","unknown","fallback","none"]){
      await p.selectOption("#sample-fault",mode)
      await p.focus("#sample-fault")
      await p.keyboard.press("Tab")
      await p.keyboard.press("Enter")
      assert(await p.isVisible("#sample-review"))
      const blocked=["blocked","version","unknown"].includes(mode)
      const group=mode==="fallback"?0:i
      assert.equal(await p.getAttribute("#sample-review","lang"),locales[group])
      assert(await p.isDisabled("#sample-confirm"))
      const focused=blocked?"#sample-cancel":"#sample-copy"
      assert(await p.locator(focused).evaluate(el=>el.matches(":focus-visible")&&el.getAttribute("aria-describedby")==="sample-warning"))
      if(!blocked){
        assert.equal(await p.textContent("#sample-cancel"),["取消","Cancel","取消"][group])
        await p.keyboard.press("End")
        await p.waitForSelector("#sample-confirm:enabled")
      }
      const frozen=()=>p.locator("#sample-review").evaluate(el=>[el.lang,el.innerText,el.querySelector("#sample-copy").scrollTop])
      const before=await frozen()
      await choose((i+1)%3,"#quick-language")
      assert.deepEqual(await frozen(),before)
      assert.equal(await p.isDisabled("#sample-confirm"),blocked)
      await p.keyboard.press("Escape")
      assert(await p.isHidden("#sample-review"))
      assert(await p.locator("#sample-open").evaluate(el=>el===document.activeElement))
      await choose(i,"#quick-language")
    }
  }
  await p.setViewportSize({width:1024,height:640})
  await choose(1)
  await p.click("#sample-open")
  await p.keyboard.press("End")
  await p.waitForSelector("#sample-confirm:enabled")
  await p.setViewportSize({width:320,height:640})
  await p.waitForSelector("#sample-confirm:disabled")
  await p.keyboard.press("End")
  await p.waitForSelector("#sample-confirm:enabled")
  await p.click("#sample-confirm")
  assert.match(await p.textContent("#sample-result"),/Nothing was sent/)
  await nav("chat")
  await p.click("#try-history")
  await p.click("#pick-history")
  await p.locator("#history-picker .history-row").filter({hasText:"侧栏方案"}).locator("button").last().click()
  await choose(2,"#quick-language")
  assert.equal(await p.locator("#history-list .history-row").count(),1)
  assert.match(await p.textContent("#history-list"),/侧栏方案/)
  assert.deepEqual(issues,[])
  console.log("LANG-01–06: clean locales, navigation, launch, draft, storage, keyboard, fallback, review and offline isolation passed",browser.version())
}finally{
  await browser.close()
}
