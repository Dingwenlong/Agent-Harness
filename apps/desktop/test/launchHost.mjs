// B1 launch integration. Keep all builds, user data, SQLite files and the
// delayed-reply transport inside one temporary tree. Never edit dist.
import assert from "node:assert/strict"
import {EventEmitter} from "node:events"
import {spawn} from "node:child_process"
import {randomUUID} from "node:crypto"
import {once} from "node:events"
import {copyFile,mkdir,mkdtemp,readFile,rm,writeFile} from "node:fs/promises"
import {createInterface} from "node:readline"
import {createRequire} from "node:module"
import {tmpdir} from "node:os"
import {dirname,join,resolve} from "node:path"
import {setTimeout as delay} from "node:timers/promises"
import {build} from "esbuild"
import {_electron} from "playwright-core"
import {initializeDesktopProfile,isolated} from "./runtimeFixture.mjs"

const binary=process.platform==="win32"?"agent-daemon.exe":"agent-daemon"
const electron=createRequire(import.meta.url)("electron")

async function links(root){
  const file=join(root,"links.cjs")
  await build({entryPoints:["web/shell/centerLink.ts"],outfile:file,bundle:true,platform:"node"})
  const {centerLink}=createRequire(import.meta.url)(file)
  const id="a".repeat(32),centerRef="b".repeat(32)
  const spaces=[{id,centerRef}]
  const read=hash=>centerLink(hash)(spaces,id)
  for(const unknown of ["#unknown","#tasks/legacy","#console-other","#task-center2"])assert.equal(centerLink(unknown),undefined)
  for(const bad of [
    "space=","space=all","space="+centerRef,"space="+id+"&space="+id,
    "mode=debug","group=pending","source=board","source=all&source=removed",
    "query=one&query=two","query=%FE","query=%","query=%0Atest","query=%E2%80%AE",
    "query="+"x".repeat(49),"legacyStatus=已完成","legacyStatus=queued&legacyStatus=queued",
    "board=3","cursor=0","task=1","__proto__=a","mode=work&"
  ])assert.equal(read("#tasks?"+bad).scope,"",bad)
  assert.equal(centerLink("#console")(spaces).scope,"")
  assert.equal(centerLink("#tasks?space="+id)([{id}]).scope,"")
  assert.equal(read("#task-center?legacyStatus=accepted").legacyStatus,"accepted")
  assert.equal(read("#tasks?query="+encodeURIComponent("😀".repeat(48))).query,"😀".repeat(48))
  const once=centerLink("#console?source=removed&query=a+b%26c&group=attention&mode=coding&legacyStatus=needs_review")
  assert.deepEqual(once(spaces,id),{scope:centerRef+"/removed",query:"a b&c",group:"attention",mode:"coding",
    legacyStatus:"needs_review",cursor:null})
  assert.equal(once(spaces,id).scope,"")
}

// Test the handshake state machine independently of the OS handoff. Only the
// native transport is a fixture. desktopWindow and desktopBrowser are real.
async function handshake(root){
  const file=join(root,"transport.cjs")
  await build({entryPoints:["electron/runtime/desktopWindow.ts"],outfile:file,bundle:true,platform:"node",
    external:["electron"],define:{__LAUNCH__:"true"},plugins:[{name:"transport",setup(build){
      build.onLoad({filter:/[\\/]daemon\.ts$/},()=>({contents:`
        export function startDaemon(profile,requireOwned){
          if(profile!==undefined||!requireOwned)throw Error("Unverified ownership")
          return {mode:Promise.resolve("owned")}
        }
      `}))
    }}]})
  for(const mode of ["owned","reattached","runtime_attached","unavailable"]){
    const require=createRequire(import.meta.url)
    delete require.cache[file]
    const {desktopWindow}=require(file)
    const win=Object.assign(new EventEmitter(),{isDestroyed:()=>false,isVisible:()=>true,isFocused:()=>true,
      isEnabled:()=>true,contentView:{children:[]},webContents:new EventEmitter()})
    let runtime,loaded
    const register=(name,fn)=>{assert.equal(name,"runtime");runtime=fn}
    const pending=new Promise(r=>{loaded=r})
    const requests=[]
    const caller={mode:Promise.resolve(mode),closed:new Promise(()=>{}),independent:()=>({
      request:async action=>{requests.push(action);return {type:"handoff.ready"}}
    })}
    const starting=desktopWindow(win,caller,register,async()=>loaded())
    const read=()=>runtime({action:"mode"})
    if(mode==="runtime_attached"){
      await pending
      assert.deepEqual(await read(),{mode})
      const transfer=runtime({action:"handoff"})
      await (await starting).ready()
      assert.deepEqual(await transfer,{ready:true})
      assert.deepEqual(requests,["desktop.handoff"])
      assert.deepEqual(await read(),{mode:"owned"})
      assert.deepEqual(await read(),{mode:"owned"})
    }else{
      const host=await starting
      if(host)await host.ready()
      assert.deepEqual(await read(),mode==="owned"?{mode,coldStart:true}:{mode})
      assert.deepEqual(await read(),{mode})
    }
    const reopened=await desktopWindow(win,{mode:Promise.resolve("owned")},register,async()=>{})
    await reopened.ready()
    assert.deepEqual(await read(),{mode:"owned"})
  }
  console.log("desktopWindow handshake replay passed · owned once, reattached, attached handoff without review, unavailable, second window")
}

// Stop only the final read reply. Each attempt has already completed normal
// authentication, task-space negotiation and recovery against the scratch DB.
const barrier=`
{
  const {app,ipcMain,BrowserWindow}=require("electron")
  const handle=ipcMain.handle.bind(ipcMain)
  const state=app.launchTest={modes:[],reads:0,firstPages:0,open:0,start:0,board:0,pages:[]}
  // Count private pipe frames, not just IPC invocations. The rail lookup
  // and legacy listing must not each read the same first page at startup.
  const socket=process.getBuiltinModule("node:net").Socket.prototype
  const write=socket.write
  socket.write=function(frame,...args){
    if(typeof frame==="string"&&frame.startsWith('{"lane":"tasks",')&&frame.includes('"op":"space.page"')){
      const {payload}=JSON.parse(frame)
      if(payload.op==="space.page"&&!payload.view&&payload.after===null)state.firstPages++
    }
    return write.call(this,frame,...args)
  }
  ipcMain.handle=(name,fn)=>handle(name,async(event,value)=>{
    if(name==="project-release-session")state.start++
    if(name==="project-open-session")state.open++
    const reply=await fn(event,value)
    if(name==="runtime"&&value?.action==="mode")state.modes.push(reply)
    if(name==="project-list"&&value?.view==="center")state.pages.push(reply?.ok?.rows?.length)
    if(name==="workspace"&&value.op==="state")state.board++
    if(name!=="project-list"||value!==undefined)return reply
    if(state.finish)throw Error("Concurrent initialization")
    state.reads++
    if(hash)return reply
    await new Promise((resolve,reject)=>{
      state.finish=error=>{delete state.finish;error?reject(Error(error)):resolve()}
    })
    return reply
  })
  const hash=app.commandLine.getSwitchValue("launch-test-hash")
  if(hash){
    const load=BrowserWindow.prototype.loadFile
    BrowserWindow.prototype.loadFile=function(file){return load.call(this,file,{hash})}
  }
}`

async function workspace(root,profile,dir){
  await initializeDesktopProfile(root,profile,isolated??resolve("../../target/debug",binary))
  const release=join(root,"target","release")
  await mkdir(release,{recursive:true})
  await copyFile(resolve("../../target/release",binary),join(release,binary))
  await mkdir(dir,{recursive:true})
  await writeFile(join(dir,"package.json"),JSON.stringify({name:"centaurus-launch",main:"main.cjs"}))
  await copyFile("web/index.html",join(dir,"index.html"))
  await copyFile("web/assets/centaurus.ico",join(dir,"centaurus.ico"))
  await build({entryPoints:["web/app.tsx"],bundle:true,outfile:join(dir,"app.js"),loader:{".svg":"dataurl"},
    target:"chrome136",define:{"process.env.NODE_ENV":'"production"',__APP_VERSION__:'"0.2.2"',__BUILD_LABEL__:'"Test"'}})
  await build({entryPoints:["electron/preload.ts"],bundle:true,platform:"node",external:["electron"],
    outfile:join(dir,"preload.cjs")})
}

// One queued row in each project exposes a flash of global results on the
// legacy #console route. Neither task is advanced or sent to a model.
async function seedRoutes(root,profile){
  const id=()=>randomUUID().replaceAll("-","")
  const owner=await readFile(join(profile,"project-tasks","owner"),"utf8")
  const child=spawn(join(root,"target","release",binary),["desktop",profile],{
    windowsHide:true,stdio:["pipe","pipe","ignore"],env:{SystemRoot:process.env.SystemRoot},timeout:30000})
  const closed=once(child,"close")
  const replies=createInterface({input:child.stdout})[Symbol.asyncIterator]()
  async function send(op,body={}){
    const key=randomUUID()
    child.stdin.write(JSON.stringify({lane:"tasks",id:key,payload:{op,...body}})+"\n")
    const reply=JSON.parse((await replies.next()).value)
    assert.equal(reply.id,key)
    assert("ok" in reply.payload,op)
    return reply.payload.ok
  }
  try{
    await send("task_space_v1",{owner,create:false})
    const {home}=await send("space.list")
    const other=id()
    await send("space.create",{id:other,name:"直达验证项目"})
    for(const space of [home,other]){
      const session=id(),goal=space===home?"默认项目清单":"直达项目清单"
      const generation=await send("session.save",{input:{space,id:session,generation:0,model:"auto",
        goal:"",kind:"",sources:[],message:{goal,response:"检查交付",edit:false}}})
      const draft={space,session,id:id(),revision:1,generation,goal,mode:"work",action:"checklist",sources:[]}
      const {digest}=await send("task.mode.preview",{draft})
      await send("task.mode.submit",{draft,digest})
    }
    await send("plan.save",{plan:{origin:"a".repeat(64),goal:"核对直达计划",
      answer:JSON.stringify([["checklist","核对清单",["复核文案","确认时间"]]])}})
    return {home,other,unavailable:id()}
  }finally{
    child.stdin.end()
    assert.equal((await closed)[0],0)
  }
}

async function desktop(dir,profile,{center,launch,restore=false,hash="",sample,denied=false}){
  await build({entryPoints:["electron/main.ts"],bundle:true,platform:"node",target:"node22",external:["electron"],
    define:{__TASK_CENTER__:JSON.stringify(center),__LAUNCH__:JSON.stringify(launch)},
    banner:{js:barrier},outfile:join(dir,"main.cjs")})
  const app=await _electron.launch({executablePath:electron,args:[dir,"--user-data-dir="+profile,
    "--launch-test-hash="+hash,"--disable-gpu","--disable-background-networking","--host-resolver-rules=MAP * ~NOTFOUND",
    "--window-position=-2600,0"],timeout:30000})
  try{
    const page=await app.firstWindow()
    const errors=[]
    page.on("pageerror",e=>errors.push(e.message))
    page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("external request")})
    page.setDefaultTimeout(15000)
    assert.equal(await app.evaluate(({app,BrowserWindow})=>{
      BrowserWindow.getAllWindows()[0].setPosition(-2600,0)
      return app.getPath("userData")
    }),profile)
    const state=()=>app.evaluate(({app})=>{
      const {finish,...rest}=app.launchTest
      return {...rest,pending:!!finish}
    })
    const pending=async animated=>{
      const end=Date.now()+15000
      while(!(await state()).pending){
        assert(Date.now()<end,"Project list was not requested")
        await delay(40)
      }
      const {firstPages,reads}=await state()
      assert.equal(firstPages,reads,"one first page per attempt including retry and reload")
      await page.waitForSelector("#launch[open][aria-busy=true][data-scene="+animated+"]")
      assert.equal(await page.locator(".workspace").count(),0)
    }
    const complete=async error=>app.evaluate(({app},error)=>app.launchTest.finish(error),error)
    const entered=async()=>{
      await page.waitForSelector(restore?".canvas-shell":".ct-start")
      assert.equal(await page.locator("#launch,#replay").count(),0)
      const nav=await page.locator('nav .menu').first().innerText()
      assert.equal(nav.includes("驾驶舱"),center)
      assert.equal(nav.includes("任务记录"),!center)
    }
    if(hash){
      await page.waitForSelector(".task-center[aria-busy=false]")
      assert.equal(await page.evaluate(()=>location.hash),"")
      const scoped=hash==="console"
      const {pages,...before}=await state()
      assert.deepEqual(before,{modes:[{mode:"owned",coldStart:true}],reads:0,firstPages:1,open:0,start:0,board:0,pending:false})
      if(denied){
        assert.deepEqual(pages,[])
        assert.match(await page.textContent(".task-center [role=alert]"),/无法核实当前范围的权限/)
        assert.equal(await page.locator("#launch,.tc-line,.tc-tabs span,.tc-retry,.tc-clear,.tc-legacy").count(),0)
        assert.deepEqual(errors,[])
        console.log("Invalid or unavailable route denied without global or fallback project reads")
        return
      }
      if(hash.includes("?")){
        const consoleLink=hash.startsWith("console?")
        const key=consoleLink?sample.home:sample.other
        const keyword=consoleLink?"默认":"直达"
        const rowsBefore=consoleLink?0:1
        assert(pages.length&&pages.every(size=>size===rowsBefore))
        const ref=await page.evaluate(async id=>(await window.harness.projects.center.initial()).spaces
          .find(p=>p.id===id)?.centerRef,key)
        assert(ref&&ref!==key)
        const filters=async()=>{
          assert.equal(await page.inputValue(".tc-scope"),ref)
          assert.equal(await page.inputValue(".tc-source"),"conversation")
          assert.equal(await page.inputValue(".tc-mode"),"work")
          assert.equal(await page.inputValue(".tc-search input"),keyword)
          assert.equal(await page.getAttribute(".tc-tabs [aria-pressed=true]","data-group"),"active")
        }
        await filters()
        assert.equal(await page.locator(".tc-line").count(),rowsBefore)
        const legacy=page.locator(".tc-legacy")
        assert.equal(await legacy.textContent(),consoleLink?"原状态 · 待确认":"原状态 · 排队中")
        await legacy.click()
        await page.waitForSelector(".task-center[aria-busy=false] .tc-line")
        await filters()
        assert.equal(await legacy.count(),0)
        assert.deepEqual(await page.locator(".tc-info b").allTextContents(),[keyword+"项目清单"])
        assert.deepEqual(errors,[])
        console.log("Scoped legacy route passed · opaque project, source, mode, keyword, group, removable original status")
        return
      }
      const expected=scoped?["直达项目清单"]:["默认项目清单","直达项目清单","核对直达计划"]
      assert(pages.length&&pages.every(size=>size===expected.length))
      assert.deepEqual((await page.locator(".tc-info b").allTextContents()).sort(),expected.sort())
      assert.equal(await page.textContent(".tc-scope option:checked"),scoped?"直达验证项目":"全部项目")
      assert.equal(await page.locator("#launch").count(),0)
      if(!scoped){
        await page.locator('.tc-line[data-kind="plan"]').click()
        await page.locator(".project-plan").waitFor()
        assert.equal((await state()).reads,1)
      }
      await page.locator(".menu").getByRole("button",{name:"新对话",exact:true}).click()
      await entered()
      // A direct visit starts with the index only. Opening a plan above
      // already loaded its backing list, so only one read is needed either way.
      assert.equal((await state()).reads,1)
      assert.equal((await state()).start,1)
      await page.evaluate(({home,space})=>{
        localStorage.setItem("centaurus.projectRail.v1."+home,JSON.stringify({expanded:[space],space}))
      },{home:sample.home,space:scoped?sample.unavailable:sample.other})
      assert.deepEqual(errors,[])
      console.log("Desktop direct #"+hash+" scoped correctly, zero session starts or full legacy reads, returned home")
      return
    }
    await pending(launch&&!restore)
    const first=launch?{mode:"owned",coldStart:true}:{mode:"owned"}
    assert.deepEqual((await state()).modes,[first])
    assert.deepEqual(await page.evaluate(()=>window.harness.runtime({action:"mode"})),{mode:"owned"})
    assert.equal(await page.evaluate(()=>window.harness.projects.center.available()),center)
    if(launch&&!restore){
      assert(await page.locator(".launch-skip").evaluate(el=>el.getBoundingClientRect().top>=40))
      await page.click(".launch-skip")
      await page.waitForSelector(".launch-wait [role=status]")
      if(center){
        await page.waitForTimeout(3100)
        assert.equal(await page.getAttribute("#launch","aria-busy"),"true")
        for(const failure of ["Test read 1","Test read 2"]){
          await complete(failure)
          assert.equal(await page.textContent(".launch-wait [role=alert]"),failure)
          await page.click(".launch-wait button")
          await pending(false)
        }
        const last=await state()
        assert.deepEqual(last.modes,[first,{mode:"owned"}])
        assert.equal(last.reads,3)
        assert.equal(last.open,0)
      }
    }
    await complete()
    await entered()
    if(center&&launch&&!restore){
      await page.reload()
      await pending(false)
      assert.deepEqual((await state()).modes,[first,{mode:"owned"},{mode:"owned"}])
      await complete()
      await entered()
      await page.evaluate(async()=>{
        const board=await window.harness.command({op:"board",name:"Launch fixture"})
        const {home}=await window.harness.projects.center.initial()
        if(!board.result||!home)throw Error("Board not available")
        localStorage.setItem("centaurus.projectRail.v1."+home,JSON.stringify({expanded:[home],space:home,board:board.result}))
      })
    }
    if(restore){
      assert((await state()).board>0)
      await page.getByRole("button",{name:"新对话",exact:true}).first().click()
      await page.waitForSelector(".ct-start")
      assert.equal(await page.locator("#launch").count(),0)
    }
    assert.deepEqual(errors,[])
    console.log("Desktop entry passed",{center,launch,restore})
  }finally{await app.close()}
}

const root=await mkdtemp(join(tmpdir(),"centaurus-launch-host-"))
const profile=join(root,"profile"),dir=join(root,"apps","desktop")
try{
  await links(root)
  await handshake(root)
  await workspace(root,profile,dir)
  for(const center of [false,true])for(const launch of [false,true])await desktop(dir,profile,{center,launch})
  await desktop(dir,profile,{center:true,launch:true,restore:true})
  const sample=await seedRoutes(root,profile)
  const direct=(hash,denied=false)=>desktop(dir,profile,{center:true,launch:true,hash,sample,denied})
  const filters="&source=conversation&mode=work&group=active&query="
  await direct("tasks?space="+sample.other+filters+encodeURIComponent("直达")+"&legacyStatus=queued")
  await direct("console?space="+sample.home+filters+encodeURIComponent("默认")+"&legacyStatus=pending")
  await direct("tasks")
  await direct("console")
  await direct("console",true)
  await direct("tasks?space="+sample.unavailable,true)
  await direct("console?space="+sample.home+"&space="+sample.other,true)
  await direct("tasks?legacyStatus=unknown",true)
}finally{
  assert.equal(dirname(root),resolve(tmpdir()))
  await rm(root,{recursive:true,force:true,maxRetries:8,retryDelay:200})
}
