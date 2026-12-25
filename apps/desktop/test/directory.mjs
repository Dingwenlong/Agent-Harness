// Isolated desktop fixtures only. No user packages, accounts or network.
import assert from "node:assert/strict"
import { initializeDesktopProfile } from "./runtimeFixture.mjs"
import {createRequire} from "node:module"
import {mkdir,mkdtemp,writeFile,readFile,rm,symlink,link,rename} from "node:fs/promises"
import {tmpdir} from "node:os"
import {dirname,join,resolve} from "node:path"
import {DatabaseSync} from "node:sqlite"
import {_electron} from "playwright-core"

if(process.platform!=="win32"){
  console.log("Project directory requires the Windows file identity guard")
  process.exit(0)
}
const scratch=await mkdtemp(join(tmpdir(),"centaurus-dir-"))
const home=join(scratch,"home"),profile=join(scratch,"profile"),first=join(scratch,"a","work"),second=join(scratch,"b","work")
const shared=join(home,".centaurus")
async function put(path,data){
  await mkdir(dirname(path),{recursive:true})
  await writeFile(path,typeof data==="string"?data:JSON.stringify(data))
}
const links="参考 https://example.org/guide 与 http://example.org/docs"
const skill="---\nname: 对照检查\n---\n本机方法正文，检查原文。\n"+links
const source=join(first,".agents","skills","review","SKILL.md")
const registry=join(profile,"project-tasks","extension-directory.sqlite3")
const addTool=(version,description)=>put(join(shared,"tools","check-"+version,"tool.json"),
  {id:"check",name:"逐项核对",version,description,permissions:["read"],effects:["none"]})
let one,two
async function session(run){
  const packed=process.argv[2]
  const app=await _electron.launch({executablePath:packed?resolve(packed):createRequire(import.meta.url)("electron"),
    args:[...(packed?[]:["."]),"--user-data-dir="+profile,"--disable-gpu"],timeout:30000})
  try{
    const page=await app.firstWindow()
    page.setDefaultTimeout(12000)
    const errors=[]
    page.on("pageerror",e=>errors.push(e.message))
    page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("outbound request")})
    assert.equal(await app.evaluate(({app,dialog,BrowserWindow},home)=>{
      app.setPath("home",home)
      const win=BrowserWindow.getAllWindows()[0]
      app.prompts=[]
      dialog.showOpenDialog=async()=>({canceled:!app.root,filePaths:app.root?[app.root]:[]})
      dialog.showMessageBox=async(winArg,options)=>{
        if(winArg!==win||options.cancelId!==0||options.defaultId!==0||options.buttons[0]!=="取消")throw Error("unsafe prompt")
        app.prompts.push(options)
        const response=app.accept===options.buttons[1]?1:0
        app.accept=undefined
        if(app.delay){
          app.delay=false
          await new Promise(resolve=>{app.answer=()=>{app.answer=null;resolve()}})
        }
        return {response}
      }
      return app.getPath("userData")
    },home),profile)
    const allow=(action,root,delay=false)=>app.evaluate(({app},args)=>{
      [app.accept,app.root,app.delay]=args
    },[action,root,delay])
    const api=(space,op="list",extra={})=>page.evaluate(r=>window.harness.projects.directory(r),{space,op,...extra})
    const list=async space=>(await api(space)).page
    const click=(name,context=page)=>context.getByRole("button",{name,exact:true}).click()
    await page.locator(".ct-composer textarea:enabled").waitFor()
    await run({app,page,allow,api,list,click})
    assert.deepEqual(errors,[])
  }finally{await app.close()}
}

try{
  await initializeDesktopProfile(scratch, profile)
  const plugin=join(shared,"plugins","checks")
  await put(join(plugin,"plugin.json"),{id:"checks",name:"质量检查",version:"1.0",contributes:{
    skills:["skills/review"],tools:[{id:"sum",path:"tools/sum/tool.json"}]}})
  await put(join(plugin,"skills","review","SKILL.md"),skill)
  await put(join(plugin,"tools","sum","tool.json"),{name:"计数",version:"1.1",permissions:["network"]})
  await put(join(shared,"skills","review","SKILL.md"),skill)
  await put(join(shared,"skills","review","scripts","private.js"),'throw Error("DO_NOT_RUN")')
  await addTool("1","第一版静态说明")
  await addTool("2","第二版静态说明")
  await put(source,skill+"\n甲项目资料")
  for(const [name,path] of [["drive","C:\\work\\note.md"],["slash","d:/work/note.md"],
    ["unc","\\\\server\\share\\note.md"],["unix","/home/local/note.md"]]){
    await put(join(first,".agents","skills",name,"SKILL.md"),links+"\n来源："+path)
  }
  await put(join(second,".agents","skills","review","SKILL.md"),skill+"\n另一个来源")
  await put(join(first,".centaurus","config.toml"),'enable = true\nallowNetwork = true')
  await put(join(first,".centaurus","tools","only-a","tool.json"),{name:"甲专用",version:"1"})
  await put(join(first,".centaurus","plugins","asset-inspector","plugin.json"),{id:"asset-inspector",version:"1"})
  await put(join(first,".centaurus","plugins","escape","plugin.json"),{id:"escape",version:"1",skills:["../outside"]})
  // Read 1 MiB of assets before two invalid manifests. Later skills and
  // tools in this same project root must still reach the directory.
  for(const name of ["bad-a","bad-b"]){
    const dir=join(first,".centaurus","plugins",name)
    for(const part of ["one","two"])await put(join(dir,"assets",part),"x".repeat(256*1024))
    await put(join(dir,"plugin.json"),"{")
  }
  await put(join(first,".centaurus","tools","over","tool.json"),"a".repeat(65537))
  const ignored=join(scratch,"a",".agents","skills","outside")
  await put(join(ignored,"SKILL.md"),"外部正文")
  await symlink(ignored,join(first,".agents","skills","redirect"),"junction")
  await mkdir(join(first,".agents","skills","hard"))
  await link(join(ignored,"SKILL.md"),join(first,".agents","skills","hard","SKILL.md"))
  await session(async({app,page,allow,api,list,click})=>{
    ;[one,two]=await page.evaluate(async()=>{
      const api=window.harness.projects
      const data=await api.create("第二项目")
      return [data.home,data.spaces.find(r=>r.id!==data.home).id]
    })
    let a=await list(one)
    assert.equal(a.items.length,6,JSON.stringify(a))
    assert.equal(a.roots.length+a.log.length+a.lost.length,0)
    assert(a.items.every(r=>!r.access))
    assert.doesNotMatch(JSON.stringify(a),/DO_NOT_RUN|静态说明|本机方法正文|甲专用/)
    assert.equal(a.items.filter(r=>r.provider&&r.blocked).length,2)
    assert.equal((await list(two)).items.length,6)
    await assert.rejects(api(one,"list",{path:first}))
    await assert.rejects(api("e".repeat(32)))
    await assert.rejects(api(two,"enable",{ref:a.items[0].ref,access:"read"}))
    await list(one)
    await allow(null,first)
    assert.equal((await api(one,"bind")).page.roots.length,0)
    for(const path of [first,second]){
      await allow("授权发现",path)
      a=(await api(one,"bind")).page
    }
    assert.equal(a.roots.length,2)
    assert.equal(a.items.length,9,JSON.stringify(a))
    assert(a.items.some(r=>r.slug==="only-a"&&r.origin==="project"))
    assert.equal(a.items.filter(r=>r.name==="对照检查").length,4)
    assert(!a.items.some(r=>["drive","slash","unc","unix"].includes(r.slug)))
    assert.doesNotMatch(JSON.stringify(a),/example\.org|note\.md/)
    assert.equal(new Set(a.roots.map(r=>r.label)).size,2)
    assert(a.issues.length>=2)
    assert(!JSON.stringify(a).includes(scratch.split("\\").at(-1)))
    assert(a.items.every(r=>!r.access))
    const b=await list(two)
    assert.equal(b.log.length+b.roots.length+b.issues.length,0)
    assert.doesNotMatch(JSON.stringify(b),/甲专用|甲项目|外部正文/)
    const enable=async(space,pick,access="index")=>{
      const entry=(await list(space)).items.find(pick)
      assert(entry)
      await allow("确认授权")
      return (await api(space,"enable",{ref:entry.ref,access})).page
    }
    const tool=version=>r=>r.slug==="check"&&r.version===version
    a=await enable(one,tool("1"))
    assert.equal(a.items.filter(r=>r.access).length,1)
    const before=a.log.length
    const ref=a.items.find(tool("1")).ref
    await assert.rejects(api(one,"read",{ref}))
    await assert.rejects(api(one,"enable",{ref,access:"execute"}))
    a=await list(one)
    const cancelled=await api(one,"enable",{ref:a.items.find(tool("1")).ref,access:"read"})
    assert.equal(cancelled.page.log.length,before)
    // Fail after snapshot and audit writes. The previous grant must survive.
    const fault=new DatabaseSync(registry)
    try{
      fault.exec("CREATE TRIGGER fail_grant BEFORE INSERT ON grants BEGIN SELECT RAISE(ABORT,'test'); END")
      await allow("确认授权")
      await assert.rejects(api(one,"enable",{ref:cancelled.page.items.find(tool("1")).ref,access:"read"}))
      assert.equal(fault.prepare("SELECT count(*) AS n FROM snapshots").get().n,0)
    }finally{
      fault.exec("DROP TRIGGER IF EXISTS fail_grant")
      fault.close()
    }
    a=await list(one)
    assert.equal(a.log.length,before)
    assert.equal(a.items.find(tool("1")).access,"index")
    a=await enable(one,tool("1"),"read")
    assert.equal((await api(one,"read",{ref:a.items.find(tool("1")).ref})).note,"第一版静态说明")
    await enable(two,tool("2"))
    assert.equal((await list(one)).items.find(r=>r.access).version,"1")
    assert.equal((await list(two)).items.find(r=>r.access).version,"2")
    a=await list(one)
    const denied=(await api(one,"disable",{ref:a.items.find(tool("1")).ref})).page
    assert.equal(denied.log.length,a.log.length)
    assert.equal(denied.items.find(tool("1")).access,"read")
    const deniedChange=(await api(one,"enable",{ref:denied.items.find(tool("1")).ref,access:"index"})).page
    assert.equal(deniedChange.log.length,a.log.length)
    assert.equal(deniedChange.items.find(tool("1")).access,"read")
    await enable(one,r=>r.kind==="plugins")
    a=await enable(one,r=>r.slug==="sum","read")
    const parent=a.items.find(r=>r.kind==="plugins")
    await allow("确认停用")
    a=(await api(one,"disable",{ref:parent.ref})).page
    assert(a.items.every(r=>!r.provider||!r.access&&r.blocked))
    assert.equal(a.log[1].action,"随插件停用")
    assert.equal(a.items.find(tool("1")).access,"read")
    const waitPrompt=async()=>{
      for(let n=0;n<100;n++){
        if(await app.evaluate(({app})=>!!app.answer))return
        await page.waitForTimeout(30)
      }
      assert.fail("Missing confirmation")
    }
    const old=a.items.find(tool("1"))
    await allow("确认授权",null,true)
    const pending=api(one,"enable",{ref:old.ref,access:"index"}).then(()=>false,()=>true)
    await waitPrompt()
    await addTool("1","被修改的同版本")
    await app.evaluate(({app})=>app.answer())
    assert(await pending)
    a=await list(one)
    assert.match(a.items.find(tool("1")).blocked,/冲突/)
    assert.equal(a.lost.length,1)
    await addTool("1","第一版静态说明")
    a=await list(one)
    assert(!a.items.some(r=>r.access))
    assert.equal(a.lost.length,1)
    await enable(one,tool("1"))
    a=await enable(one,tool("2"))
    assert.equal(a.items.filter(r=>r.access).length,1)
    assert.equal(a.items.find(tool("1")).access,undefined)
    const changed=await enable(one,tool("1"))
    assert.equal(changed.items.find(tool("2")).access,undefined)
    // A concurrent decision made while the dialog is open invalidates consent.
    await allow("确认停用",null,true)
    const disable=api(one,"disable",{ref:changed.items.find(tool("1")).ref}).then(()=>false,()=>true)
    await waitPrompt()
    const writer=new DatabaseSync(registry)
    try{
      const event=writer.prepare("INSERT INTO decisions SELECT scope,revision+1,?,action,kind,key,digest FROM decisions WHERE revision=? AND digest=?")
      assert.equal(event.run(Date.now(),changed.log[0].revision,changed.log[0].digest).changes,1)
    }finally{
      writer.close()
      await app.evaluate(({app})=>app.answer())
    }
    assert(await disable)
    a=await list(one)
    assert.equal(a.items.find(tool("1")).access,"index")
    // In contrast, suspension detected by the pre-prompt scan is already
    // included in the confirmation. One click must remove the lost grant.
    await rm(join(shared,"tools","check-1","tool.json"))
    await allow("确认停用")
    a=(await api(one,"disable",{ref:a.items.find(tool("1")).ref})).page
    assert.equal(a.lost.length,0)
    assert.deepEqual(a.log.slice(0,2).map(e=>e.action),["项目停用","来源待复核"])
    await addTool("1","第一版静态说明")
    await enable(one,tool("1"))
    await enable(one,r=>r.kind==="skills"&&r.origin==="project")
    assert.equal((await readFile(source,"utf8")),skill+"\n甲项目资料")
    await click("扩展中心")
    await page.getByRole("tab",{name:"小工具",exact:true}).click()
    const pane=page.locator(".project-directory")
    await pane.locator(".dir-on").waitFor()
    await pane.getByLabel("搜索项目扩展").fill("甲专用")
    const entry=pane.locator(".dir-row")
    await entry.getByText("甲专用",{exact:true}).waitFor()
    assert.equal(await entry.count(),1)
    await click("项目启用",entry)
    await pane.locator("button:enabled").filter({hasText:"项目启用"}).waitFor()
    assert.equal(await entry.locator(".dir-on").count(),0)
    await allow("确认授权")
    await click("项目启用",entry)
    await entry.getByText("仅登记版本").waitFor()
    await click("授权记录",pane)
    await pane.locator(".dir-log").getByText(/仅登记版本/).first().waitFor()
    assert.equal(await page.locator(".project-directory").evaluate(el=>el.scrollWidth>el.clientWidth+1),false)
    await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].webContents.send("project-console-disconnected"))
    await pane.getByText(/本机连接已断开/).waitFor()
    assert.equal(await entry.count(),0)
    assert.doesNotMatch(await pane.innerText(),/甲专用/)
  })
  await session(async({api,list,allow})=>{
    let a=await list(one)
    assert.equal(a.items.filter(r=>r.access).length,3)
    const prior=a.log.length
    assert.equal((await list(one)).log.length,prior)
    await rename(first,join(scratch,"a","old"))
    await put(source,skill+"\n甲项目资料")
    a=await list(one)
    assert(a.roots.some(r=>r.lost))
    assert(!a.items.some(r=>r.slug==="only-a"))
    const lost=a.roots.find(r=>r.lost)
    await allow("撤销发现")
    a=(await api(one,"remove",{ref:lost.ref})).page
    assert.equal(a.roots.length,1)
    await allow("关闭发现")
    a=(await api(one,"stop")).page
    assert.equal(a.items.length,0)
    assert(a.lost.length>0)
    await allow("恢复发现")
    a=(await api(one,"start")).page
    assert(!a.items.some(r=>r.access))
    assert.equal((await list(two)).items.find(r=>r.access).version,"2")
  })
  const db=new DatabaseSync(registry,{readOnly:true})
  try{
    assert.equal(db.prepare("SELECT count(*) AS n FROM decisions WHERE action='允许本机阅读'").get().n,2)
    assert.equal(db.prepare("SELECT count(*) AS n FROM snapshots").get().n,2)
    assert(!JSON.stringify(db.prepare("SELECT * FROM decisions").all()).includes("甲项目资料"))
  }finally{db.close()}
  console.log("Extension directory passed: two projects, identity, private files, native consent, scope, audit, conflict, restart and revocation")
}finally{
  if(dirname(resolve(scratch))===resolve(tmpdir())&&scratch.startsWith(join(tmpdir(),"centaurus-dir-")))
    await rm(scratch,{recursive:true,force:true,maxRetries:8,retryDelay:100})
}
