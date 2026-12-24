// Run with --isolated <isolated-debug-daemon> <isolated-unit-test-exe>.
// The libtest binary supplies the real Win32 UI driver under cfg(test) only.
import assert from "node:assert/strict"
import {spawn} from "node:child_process"
import {once} from "node:events"
import {copyFile,mkdtemp,readFile,rm,writeFile} from "node:fs/promises"
import {tmpdir} from "node:os"
import {basename,dirname,join,resolve} from "node:path"
import {createInterface} from "node:readline"
import {_electron} from "playwright-core"
import {isolated,pairedDesktop} from "./runtimeFixture.mjs"

assert(isolated&&process.argv[4],"expected paired isolated binaries")
const driver=resolve(process.argv[4])
assert.match(basename(driver),/^agent_daemon-[a-f0-9]+\.exe$/)
const base=await mkdtemp(join(tmpdir(),"r14-attach-"))
const profile=join(base,"profile")
const env={...process.env,CENTAURUS_ATTACH_FIXTURE:profile}

// Adapt libtest's invocation and status line. No changes to desktop startup,
// pipe authentication, pairing, IPC, rendering or the user's handoff gesture.
function libtestBridge(){
  const childProcess=require("node:child_process")
  const {PassThrough}=require("node:stream")
  const spawn=childProcess.spawn
  childProcess.spawn=function(file,args,options){
    if(args?.[0]!=="desktop-resident")return spawn.apply(this,arguments)
    if(args.length!==2||args[1]!==process.env.CENTAURUS_ATTACH_FIXTURE)throw Error("unexpected profile")
    const child=spawn(file,["--exact","runtime::protocol::attach::tests::desktop_helper",
      "isolated-package-flow","--nocapture","--test-threads=1"],options)
    const raw=child.stdout,frames=new PassThrough()
    let started=false
    raw.on("data",chunk=>{
      const index=started?0:chunk.indexOf(123)
      if(index>=0){started=true;frames.write(chunk.subarray(index))}
    })
    raw.on("end",()=>frames.end())
    raw.on("error",error=>frames.destroy(error))
    Object.defineProperty(child,"stdout",{value:frames})
    return child
  }
}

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
  const fixture=await pairedDesktop(base,profile)
  const daemon=join(dirname(fixture.app),"agent-daemon.exe")
  const main=join(fixture.app,"dist","main.cjs")
  await copyFile(driver,daemon)
  await writeFile(main,";("+libtestBridge.toString()+")();\n"+await readFile(main,"utf8"))
  await fixture.seal()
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
