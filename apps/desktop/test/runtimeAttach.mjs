// Run with --isolated <isolated-debug-daemon> <isolated-unit-test-exe>.
// The libtest binary supplies the real Win32 UI driver under cfg(test) only.
import assert from "node:assert/strict"
import {spawn} from "node:child_process"
import {once} from "node:events"
import {mkdtemp,rm} from "node:fs/promises"
import {tmpdir} from "node:os"
import {basename,dirname,join,resolve} from "node:path"
import {createInterface} from "node:readline"
import {_electron} from "playwright-core"
import {nativeRuntime} from "./nativeRuntime.mjs"

const base=await mkdtemp(join(tmpdir(),"r14-attach-"))

function ready(child){
  return new Promise((resolve,reject)=>{
    const lines=createInterface({input:child.stdout})
    const timer=setTimeout(()=>reject(Error("host failed to become ready")),30000)
    child.once("error",reject)
    lines.once("close",()=>{clearTimeout(timer);reject(Error("host exited before ready"))})
    lines.on("line",line=>{
      const match=line.match(/ATTACH_READY=([a-f0-9]{64})/)
      if(match){clearTimeout(timer);resolve(match[1])}
    })
  })
}

let host,closed,desktop
try{
  const fixture=await nativeRuntime(base)
  const {daemon,env,profile}=fixture
  host=spawn(daemon,["--exact","runtime::protocol::attach::tests::desktop_host",
    "isolated-package-flow","--nocapture","--test-threads=1"],
    {env,windowsHide:true,stdio:["pipe","pipe","inherit"]})
  closed=once(host,"close")
  const digest=await ready(host)
  desktop=await _electron.launch({executablePath:fixture.exe,env,
    args:["--user-data-dir="+profile,"--disable-gpu","--window-position=-2500,0"],timeout:40000})
  const page=await desktop.firstWindow()
  assert.equal(await desktop.evaluate(({app})=>app.getPath("userData")),profile)
  page.setDefaultTimeout(30000)
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  const mode=()=>page.evaluate(async()=>(await window.harness.runtime({action:"mode"})).mode)
  await page.locator(".runtime-browser").waitFor()
  assert.equal(await mode(),"runtime_attached")
  const language=page.locator(".runtime-browser header select").filter({has:page.locator('option[value="en"]')})
  await language.selectOption("en")
  await page.locator('html[lang="en"]').waitFor()
  await page.locator(".history-open").click()
  const reader=page.locator(".history-reader")
  const term=reader.locator("input")
  await term.fill("检查安装包")
  await term.press("Enter")
  await reader.getByText("Verified source",{exact:true}).waitFor()
  assert.equal(await reader.locator(".history-item").count(),1)
  await reader.getByRole("button",{name:"Locate original"}).click()
  assert.match(await reader.locator(".history-selection p").innerText(),/检查安装包/)
  await reader.locator(".history-only").click()
  await language.selectOption("zh-CN")
  await page.locator('html[lang="zh-CN"]').waitFor()
  assert.equal(await mode(),"runtime_attached")
  await page.locator(".runtime-columns nav button").first().click()
  const article=page.locator('article[aria-label="执行证据"]')
  assert.match(await article.locator("pre").innerText(),/检查安装包/)
  assert((await article.innerText()).includes(digest))
  await page.getByRole("button",{name:"回到桌面验收"}).click()
  await page.locator(".project-detail .project-outcome.pending").waitFor()
  assert.equal(await mode(),"owned")
  assert.match(await page.locator(".project-detail").innerText(),/检查安装包/)
  assert.equal(host.exitCode,0,"host must stop without stdin EOF")
  assert.deepEqual(errors,[])
  console.log("R1.4 paired desktop runtime_attached → verified artifact → owned pending review OK")
}finally{
  if(host?.exitCode===null)host.stdin.end("shutdown\n")
  await desktop?.close()
  if(closed)await closed
  assert.equal(dirname(resolve(base)),resolve(tmpdir()))
  assert.match(basename(base),/^r14-attach-[a-zA-Z0-9]+$/)
  await rm(base,{recursive:true,force:true,maxRetries:8,retryDelay:250})
}
