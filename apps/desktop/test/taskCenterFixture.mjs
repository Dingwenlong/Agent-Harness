// Isolated B1 fixture. A scratch desktop uses the real release daemon and
// production renderer. Test-only changes are restricted to the scratch copy.
import assert from "node:assert/strict"
import {spawn,spawnSync} from "node:child_process"
import {randomUUID} from "node:crypto"
import {once} from "node:events"
import {copyFile,cp,mkdir,mkdtemp,readdir,readFile,rm,stat,unlink} from "node:fs/promises"
import {createRequire} from "node:module"
import {tmpdir} from "node:os"
import {dirname,join,resolve} from "node:path"
import {createInterface} from "node:readline"
import {DatabaseSync} from "node:sqlite"
import {setTimeout as delay} from "node:timers/promises"
import {build} from "esbuild"
import {_electron} from "playwright-core"
import {initializeDesktopProfile,isolated,pairedDesktop} from "./runtimeFixture.mjs"

const executablePath=createRequire(import.meta.url)("electron")
const binary=process.platform==="win32"?"agent-daemon.exe":"agent-daemon"
const daemon=resolve("../../target/release",binary)
const key=()=>randomUUID().replaceAll("-","")

// Prepare evidence using public desktop operations; terminate this writer
// before starting Electron. Never copy, attach to or open an existing profile.
async function seed(profile,size,across,studio,settledOnly){
  const owner=await readFile(join(profile,"project-tasks","owner"),"utf8")
  const child=spawn(daemon,["desktop",profile],{windowsHide:true,stdio:["pipe","pipe","ignore"],
    env:{SystemRoot:process.env.SystemRoot},timeout:240000})
  const closed=once(child,"close")
  const stream=createInterface({input:child.stdout})[Symbol.asyncIterator]()
  const send=async(op,data={},lane="tasks")=>{
    const id=randomUUID()
    child.stdin.write(JSON.stringify({lane,id,payload:{op,...data}})+"\n")
    const {value,done}=await stream.next()
    assert(!done,"closed during "+op)
    const reply=JSON.parse(value)
    assert.equal(reply.id,id)
    assert.equal(reply.lane,lane)
    assert("ok" in reply.payload,op+" "+reply.payload.error)
    return reply.payload.ok
  }
  try{
    const info=await send("task_space_v1",{owner,create:false})
    assert(info.capabilities.includes("task_center_read_v1"),"rebuild the B1 release daemon")
    const {home,spaces,tasks}=await send("space.list")
    assert.equal(tasks.length,0)
    const homeName=spaces.find(s=>s.id===home).name
    const other=key(),otherName="隔离项目"
    const sample=size<1000
    if(across||sample)await send("space.create",{id:other,name:otherName})
    const ready=[]
    const enqueue=async(space,goal,advance,patch=false)=>{
      const session=key(),id=key()
      const sources=patch?[{name:"old.rs",text:"fn old() {}\n"},{name:"new.rs",text:"fn new() {}\n"}]:[]
      const generation=await send("session.save",{input:{space,id:session,generation:0,model:"auto",
        goal:"",kind:patch?"patch":"",sources,message:{goal,response:"检查交付",edit:false}}})
      const draft={space,session,id,revision:1,generation,goal,mode:patch?"coding":"work",
        action:patch?"patch":"checklist",sources}
      const {digest}=await send("task.mode.preview",{draft})
      const {revision}=await send("task.mode.submit",{draft,digest})
      if(!advance)return
      await send("task.control",{input:{space,id,revision,action:"advance",op_key:key()}})
      const deadline=Date.now()+10000
      for(;;){
        const task=await send("task.detail",{space,id})
        if(task.state==="completed"){
          ready.push({space,id,revision:task.revision,hash:task.hash,decision:"accept"})
          return
        }
        assert(Date.now()<deadline,task.state)
        await delay(4)
      }
    }
    const goal=n=>"核对清单；库存 "+String(n).padStart(3,"0")
    for(let n=0;n<size;n++)await enqueue(across&&n%2?other:home,goal(n),true)
    // CTSK 10 refuses to cross a live approval or a queued plan.
    if(settledOnly)return {homeName,otherName,ready}
    for(let n=0;n<2;n++)await enqueue(home,"核对清单；发货准备 "+n,false)
    if(sample){
      await enqueue(other,goal(0),true)
      await enqueue(home,"比较接口两个版本，生成补丁",true,true)
      await send("plan.save",{plan:{origin:"a".repeat(64),goal:"准备发布计划",
        answer:JSON.stringify([["checklist","发布准备",["复核清单","确认时间"]]])}})
    }
    if(studio){
      for(let n=0;n<20;n++)await send("note",{name:"说明"+n+".md",text:"A".repeat(4096)},"studio")
    }
    return {homeName,otherName,ready}
  }finally{
    child.stdin.end()
    const [code]=await closed
    assert.equal(code,0)
  }
}

export function ledger(profile){
  const db=new DatabaseSync(join(profile,"project-tasks","tasks.sqlite3"),{readOnly:true})
  try{
    db.exec("BEGIN")
    const counts={}
    for(const name of ["tasks","task_runs","task_units","personal_inference","api_rounds",
      "tool_journal","dispatch_receipts","feedback_events"]){
      counts[name]=db.prepare("SELECT count(*) n FROM "+name).get().n
    }
    counts.revisions=db.prepare("SELECT sum(revision) n FROM tasks").get().n
    return counts
  }finally{db.close()}
}

export async function fixture({size=52,across=false,studio=false,bots=false},run){
  const parent=resolve(tmpdir()),root=await mkdtemp(join(parent,"centaurus-center-"))
  const profile=join(root,"profile")
  try{
    // Bot maintenance also requires the desktop/daemon pairing. An unpackaged
    // dev renderer must receive neither a registration nor write capabilities.
    const paired=bots?await pairedDesktop(root,profile):undefined
    const dir=paired?.app??join(root,"apps","desktop")
    if(!paired)await initializeDesktopProfile(root,profile,isolated??resolve("../../target/debug",binary))
    const samples=await seed(profile,size,across,studio,bots)
    const migrate=bots||process.argv.includes("--ctsk9")
    const file=join(profile,"project-tasks","tasks.sqlite3")
    const identity=await stat(file,{bigint:true})
    const initial=migrate?ledger(profile):null
    if(migrate){
      // Both UI paths must use this exact disposable profile and registration
      // namespace, never a restored v8 copy or the normal application root.
      const apps=(await readdir(root)).filter(name=>/^test-app-[a-zA-Z0-9]{6}$/.test(name))
      if(!paired)assert.equal(apps.length,1)
      const config=paired?.config??join(root,apps[0])
      for(const schema of bots?[9,10]:[9]){
        const result=spawnSync(isolated??resolve("../../target/debug",binary),
          ["runtime","migrate","--to-"+schema,"--profile-stdin","--test-app-root",config],
          {input:profile+"\n",windowsHide:true,encoding:"utf8",timeout:180000})
        if(result.error)throw result.error
        assert.equal(result.status,0,"upgrade to "+schema+": "+result.stdout)
        assert.deepEqual(JSON.parse(result.stdout),{type:"verified",schema})
      }
    }
    if(!paired){
      const release=join(root,"target","release")
      await mkdir(release,{recursive:true})
      await copyFile(daemon,join(release,binary))
      await mkdir(dir,{recursive:true})
      await cp("dist",join(dir,"dist"),{recursive:true})
      await copyFile("package.json",join(dir,"package.json"))
    }
    const fresh=process.argv.includes("--idle-only")||process.argv.includes("--local-build")
    if(fresh){
      // Keep the long observation independent of concurrent default builds.
      const {version}=JSON.parse(await readFile("package.json","utf8"))
      await build({entryPoints:["web/app.tsx"],bundle:true,minify:true,loader:{".svg":"dataurl"},
        target:"chrome136",outfile:join(dir,"dist","app.js"),define:{"process.env.NODE_ENV":'"production"',
          __APP_VERSION__:JSON.stringify(version.split(/[+-]/,1)[0]),__BUILD_LABEL__:JSON.stringify(version)}})
    }
    let sealed=false
    async function session(enabled,verify,members=false){
      if(!enabled||fresh||bots){
        await build({entryPoints:["electron/main.ts"],bundle:true,platform:"node",target:"node22",
          external:["electron"],outfile:join(dir,"dist","main.cjs"),
          define:{__TASK_CENTER__:JSON.stringify(enabled),__LAUNCH__:"false",__BOTS__:JSON.stringify(bots&&enabled&&members)}})
      }
      if(paired){
        if(sealed)await unlink(join(dirname(paired.app),"personal-preview.json"))
        await paired.seal()
        sealed=true
      }
      const app=await _electron.launch({executablePath:paired?.exe??executablePath,args:[...(paired?[]:[dir]),"--user-data-dir="+profile,
        "--disable-gpu","--disable-background-networking","--host-resolver-rules=MAP * ~NOTFOUND",
        "--window-position=-2600,0"],timeout:30000})
      try{
        const page=await app.firstWindow()
        const errors=[]
        page.on("pageerror",e=>errors.push(e.message))
        page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("external request")})
        page.setDefaultTimeout(15000)
        assert.equal(await app.evaluate(({app,BrowserWindow,dialog})=>{
          const [win]=BrowserWindow.getAllWindows()
          win.setPosition(-2600,0)
          win.setSize(1440,900)
          app.prompts=[]
          dialog.showMessageBox=async(owner,options)=>{
            const action=options.buttons[1]
            if(owner!==win||options.defaultId!==0||options.cancelId!==0||options.buttons[0]!=="取消")
              throw Error("unexpected dialog")
            app.prompts.push(action)
            const response=app.permit===action?1:0
            app.permit=null
            return {response}
          }
          return app.getPath("userData")
        }),profile)
        await page.getByLabel("任务目标",{exact:true}).waitFor()
        assert.equal(await page.evaluate(()=>window.harness.projects.center.available()),enabled,
          "build the active desktop using node build.mjs --task-center")
        const permit=action=>app.evaluate(({app},name)=>{app.permit=name},action)
        const calls=()=>app.evaluate(({app})=>app.prompts)
        try{await verify({app,page,profile,permit,calls,...samples})}
        catch(cause){
          if(errors.length)throw new AggregateError([cause,...errors],"Desktop verification failed")
          throw cause
        }
        assert.deepEqual(errors,[])
      }finally{
        await app.close()
      }
    }
    await run(session)
    if(migrate){
      // The maintenance --verify command is only for an interrupted cutover.
      // Check the live ledger after returning to the old navigation.
      const after=await stat(file,{bigint:true})
      assert.deepEqual([after.dev,after.ino],[identity.dev,identity.ino])
      const db=new DatabaseSync(file,{readOnly:true})
      try{
        assert.equal(db.prepare("PRAGMA user_version").get().user_version,bots?10:9)
        if(bots)for(const name of ["bot_operation","assignment","assignment_claim","assignment_attempt","bot_trial_call"]){
          assert.equal(db.prepare("SELECT count(*) n FROM "+name).get().n,0,name)
        }
        assert.equal(db.prepare("PRAGMA integrity_check").get().integrity_check,"ok")
      }finally{db.close()}
      if(bots)assert.deepEqual(ledger(profile),initial)
      else assert.equal(ledger(profile).feedback_events,initial.feedback_events+3)
    }
  }finally{
    assert.equal(dirname(root),parent)
    await rm(root,{recursive:true,force:true,maxRetries:6})
  }
}
