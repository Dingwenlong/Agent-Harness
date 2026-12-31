// Run from apps/desktop with --isolated <runtime-isolation debug agent-daemon.exe>.
// Exercise production main/preload/daemon. Only the native dialogs are scripted.
import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {copyFile,cp,mkdir,mkdtemp,readFile,readdir,rename,rm,symlink,unlink,writeFile} from "node:fs/promises"
import {tmpdir} from "node:os"
import {dirname,join,resolve} from "node:path"
import {DatabaseSync} from "node:sqlite"
import {build} from "esbuild"
import {_electron} from "playwright-core"
import {isolated,pairedDesktop} from "./runtimeFixture.mjs"
import {verifyKnowledge,verifyKnowledgeMaintenance} from "./knowledgePolicy.mjs"

assert(process.platform==="win32"&&isolated)
const root=await mkdtemp(join(tmpdir(),"centaurus-b3-boards-"))
const profile=join(root,"profile"),home=join(root,"home"),out=join(root,"out")
const failures=[]
let app,page

async function prepare(){
  const cwd=join(root,"build"),target=join(cwd,"target"),modules=join(cwd,"node_modules")
  for(const name of ["electron","web","shared","package.json","tsconfig.json"])
    await cp(name,join(cwd,name),{recursive:true})
  await mkdir(join(target,"release"),{recursive:true})
  await copyFile(isolated,join(target,"release","agent-daemon.exe"))
  await symlink(join(process.cwd(),"node_modules"),modules,"junction")
  try{
    const result=spawnSync(process.execPath,[join(process.cwd(),"build.mjs"),"--task-center","--bots","--learning"],
      {cwd,windowsHide:true,encoding:"utf8",timeout:90000,env:{...process.env,CARGO_TARGET_DIR:target}})
    if(result.error)throw result.error
    assert.equal(result.status,0,result.stderr)
  }finally{await unlink(modules)}
  const previous=process.cwd()
  let pair
  try{
    process.chdir(cwd)
    pair=await pairedDesktop(root,profile)
  }finally{process.chdir(previous)}
  await pair.seal()
  for(const flag of ["--to-9","--to-10","--to-11","--init-dir3"]){
    const result=spawnSync(isolated,["runtime","migrate",flag,"--profile-stdin","--test-app-root",pair.config],
      {input:profile+"\n",windowsHide:true,encoding:"utf8",timeout:300000})
    if(result.error)throw result.error
    assert.equal(result.status,0,flag+" "+result.stdout)
    assert.deepEqual(JSON.parse(result.stdout),flag==="--init-dir3"?{type:"verified",directory_schema:3}:
      {type:"verified",schema:Number(flag.slice(5))})
  }
  return pair
}

async function open(pair,enabled=true){
  app=await _electron.launch({executablePath:pair.exe,args:["--user-data-dir="+profile,"--disable-gpu",
    "--disable-background-networking","--host-resolver-rules=MAP * ~NOTFOUND","--window-position=-2600,0"],timeout:90000})
  assert.equal(await app.evaluate(({app})=>app.getPath("userData")),profile)
  page=await app.firstWindow()
  page.setDefaultTimeout(45000)
  page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))failures.push("unexpected outbound request")})
  page.on("pageerror",e=>failures.push(e.message))
  await app.evaluate(({app,dialog,BrowserWindow},home)=>{
    app.setPath("home",home)
    const win=BrowserWindow.getAllWindows()[0]
    app.unexpected=[]
    dialog.showOpenDialog=async owner=>{
      const path=app.pick
      app.pick=null
      if(owner!==win||!path)throw Error("unexpected picker")
      return {canceled:false,filePaths:[path]}
    }
    dialog.showMessageBox=async(owner,o)=>{
      if(owner!==win||o.defaultId!==0||o.cancelId!==0||o.buttons[0]!=="取消")throw Error("unsafe prompt")
      const yes=app.allow===o.buttons[1]
      if(app.allow===undefined||(!yes&&app.allow!==null))app.unexpected.push(o.buttons[1])
      app.allow=undefined
      if(app.hold){
        app.hold=false
        await new Promise(resolve=>{app.resume=()=>{app.resume=null;resolve()}})
      }
      return {response:yes?1:0}
    }
  },home)
  await page.locator("#left-navigation .session-line").first().waitFor()
  const goal=page.getByLabel("任务目标",{exact:true})
  if(!await goal.isVisible())await page.locator(".menu").getByRole("button",{name:"新对话",exact:true}).click()
  await goal.waitFor()
  await page.evaluate(()=>window.harness.projects.list())
  const access=await page.evaluate(()=>window.harness.learning.available())
  assert.equal(access.enabled,enabled)
  if(!enabled)assert(access.maintenance&&!access.lookupOnly&&!access.bots)
}
async function close(){
  assert.deepEqual(await app.evaluate(({app})=>app.unexpected),[])
  await app.close()
  app=undefined
  assert.deepEqual(failures,[])
}
const allow=(button,path=null,hold=false)=>app.evaluate(({app},args)=>{
  [app.allow,app.pick,app.hold]=args
},[button,path,hold])
async function stale(invoke,change){
  const result=invoke().then(()=>"accepted",error=>error.message)
  try{
    for(let i=0;i<200&&!(await app.evaluate(({app})=>!!app.resume));i++)await page.waitForTimeout(40)
    assert(await app.evaluate(({app})=>!!app.resume),"expected a pending confirmation")
    await change()
  }finally{await app.evaluate(({app})=>app.resume?.())}
  assert.match(await result,/确认已失效|无法核对本机项目或会话/)
}

async function put(path,value){
  await mkdir(dirname(path),{recursive:true})
  await writeFile(path,typeof value==="string"?value:JSON.stringify(value))
}
const manifest=version=>join(home,".centaurus","tools","check-"+version,"tool.json")
const tool=(version,description)=>put(manifest(version),
  {id:"check",name:"逐项核对",version,description,permissions:["read"],effects:["none"]})
async function plugin(repo,label){
  const base=join(repo,".centaurus","plugins","checks")
  await put(join(base,"plugin.json"),{id:"checks",name:"质量检查",version:"1.0",contributes:{
    skills:["skills/review"],tools:[{id:"sum",path:"tools/sum/tool.json"}]}})
  await put(join(base,"skills","review","SKILL.md"),"---\nname: Review\nversion: 1.0.0\n---\n# Review\n"+label)
  await put(join(base,"tools","sum","tool.json"),{name:"计数",version:"1.1"})
}
const api=(space,op="list",extra={})=>page.evaluate(input=>window.harness.projects.directory(input),{space,op,...extra})
// The renderer can refresh the catalog on focus. Retry that specific lock
// only for a read. A changed scope or any rejected write must surface as-is.
async function readPage(request){
  for(let attempt=0;;attempt++)try{
    return (await request()).page
  }catch(error){
    if(attempt>=7||!String(error).includes("目录正在刷新"))throw error
    await page.waitForTimeout(Math.min(1000,100*2**attempt))
  }
}
const list=space=>readPage(()=>api(space))
const transfer=(space,request)=>api(space,"transfer",{request})
const save=(space,draft)=>transfer(space,{action:"save",draft,to:"custom",format:"standard",root:"",pluginVersion:""})
const cmd=input=>page.evaluate(input=>window.harness.command(input),input)
async function canvas(space,board,change={action:"list"}){
  const request=()=>api(space,"canvas",{board:board.id,revision:board.revision,change})
  return change.action==="list"?readPage(request):(await request()).page
}
const item=(view,slug,version)=>view.items.find(r=>r.slug===slug&&(!version||r.version===version))
const cards=view=>view.canvas.cards.map(ref=>view.items.find(r=>r.ref===ref).slug)
const active=view=>view.items.filter(r=>r.access).map(r=>r.slug==="check"?r.slug+r.version:r.slug).sort()
async function bind(space,path){
  await list(space)
  await allow("授权发现",path)
  return (await api(space,"bind")).page
}
async function enable(space,slug,version){
  const row=item(await list(space),slug,version)
  assert(row&&!row.blocked&&!row.access,slug)
  await allow("确认授权")
  return (await api(space,"enable",{ref:row.ref,access:"read"})).page
}
async function read(space,slug,version){
  return (await api(space,"read",{ref:item(await list(space),slug,version).ref})).note
}
async function noBoard(space){
  await allow("确认执行")
  return page.evaluate(async space=>{
    const api=window.harness.projects
    await api.releaseSession()
    const session=crypto.randomUUID().replaceAll("-",""),goal="整理清单；复核库存"
    const generation=await api.saveSession({space,id:session,generation:0,model:"auto",goal:"",kind:"",
      sources:[],message:{goal,response:"整理清单",edit:false}})
    await api.run(await api.draft(),{space,session,generation,goal,sources:[],action:"checklist"})
    return {space,id:session}
  },space)
}
async function boards(space,label){
  const result=[]
  for(const number of [1,2]){
    const name=label+number
    await cmd({op:"board",space,name})
    const board=(await cmd({op:"state"})).boards.find(b=>b.name===name)
    result.push(board)
    let view=await canvas(space,board)
    assert.deepEqual(cards(view),[])
    for(const slug of ["check","sum","review"])
      view=await canvas(space,board,{action:"add",ref:item(view,slug).ref})
    assert.deepEqual(cards(view),["check","sum","review"])
  }
  return result
}

async function exercise(pair){
  const ra=join(root,"a","work"),rb=join(root,"b","work"),staleOut=join(root,"stale")
  await plugin(ra,"甲方内部流程")
  await plugin(rb,"乙方内部流程")
  await tool("1","第一版静态说明")
  await tool("2","第二版静态说明")
  await mkdir(out)
  await mkdir(staleOut)
  await open(pair)
  const spaces=await page.evaluate(()=>window.harness.projects.create("项目乙"))
  const a=spaces.home,b=spaces.spaces.find(s=>s.id!==a).id
  for(const [space,path,v] of [[a,ra,"1"],[b,rb,"2"]]){
    const start=await bind(space,path)
    assert.deepEqual(active(start),[])
    assert(item(start,"review").blocked)
    await enable(space,"checks")
    await enable(space,"review")
    await enable(space,"sum")
    assert.deepEqual(active(await enable(space,"check",v)),["check"+v,"checks","review","sum"])
  }
  assert.match(await read(a,"review"),/甲方内部流程/)
  assert.match(await read(b,"review"),/乙方内部流程/)
  assert.match(await read(a,"check","1"),/第一版静态说明/)
  assert.match(await read(b,"check","2"),/第二版静态说明/)
  await assert.rejects(read(a,"check","2"))
  await assert.rejects(read(b,"check","1"))
  const old=item(await list(a),"check","1").ref
  for(const invalid of [old.slice(1),old+"\r\n",old+"\u0001",old+"\u007f",old+"\u0085",old+"\u061c",
    old+"\u200e",old+"\u200f",old+"\u2028",old+"\u2029",old+"\u202e",old+"\u2066",old+"\u2069",
    " ","\ufeff","a".repeat(4096),"a".repeat(4097)])
    await assert.rejects(api(a,"read",{ref:invalid}))
  await assert.rejects(api(a,"enable",{ref:old,access:"execute"}))
  await assert.rejects(api(b,"read",{ref:old}))
  const first=await noBoard(a)
  await noBoard(b)
  await page.waitForFunction(async()=>{
    const {tasks}=await window.harness.projects.list()
    return tasks.length===2&&tasks.every(t=>t.state==="completed")
  })
  await page.locator(".menu").getByRole("button",{name:"驾驶舱",exact:true}).click()
  await page.locator(".tc-scope").waitFor()
  const [a1,a2]=await boards(a,"甲画布"),[b1,b2]=await boards(b,"乙画布")
  await assert.rejects(canvas(b,a1))
  await canvas(a,a1)
  const one=await canvas(a,a1,{action:"fold",kind:"tools"})
  assert.deepEqual(one.canvas.folded,["tools"])
  await assert.rejects(canvas(a,a2,{action:"remove",ref:item(one,"sum").ref}))
  const two=await canvas(a,a2)
  assert.deepEqual(two.canvas.folded,[])
  assert.deepEqual(cards(await canvas(a,a2,{action:"remove",ref:item(two,"sum").ref})),["check","review"])
  assert.deepEqual(cards(await canvas(a,a1)),["check","sum","review"])
  assert.deepEqual(active(await list(a)),["check1","checks","review","sum"])
  console.log("DIR3: two independent versions and plugin roots, two local tasks without boards, four separate layouts")

  // No rebind across sessions while the old native dialog is still visible.
  const next=item(await list(b),"check","1").ref
  await allow("确认授权",null,true)
  await stale(()=>api(b,"enable",{ref:next,access:"read"}),async()=>{
    await assert.rejects(api(a),/目录正在刷新/)
    await page.evaluate(ref=>window.harness.projects.openSession(ref),first)
  })
  assert.deepEqual(active(await list(b)),["check2","checks","review","sum"])
  await assert.rejects(api(b,"enable",{ref:next,access:"read"}))
  const original=await readFile(manifest("1"),"utf8")
  const source=item(await list(a),"check","1")
  await allow("读取静态包")
  const draft=(await transfer(a,{action:"copy",ref:source.ref})).editor.draft
  await transfer(a,{action:"retain",draft})
  const id=(await list(a)).drafts[0].id
  assert.equal((await list(b)).drafts.length,0)
  await assert.rejects(transfer(b,{action:"resume",id}))
  async function resume(){
    await list(a)
    return (await transfer(a,{action:"resume",id})).editor.draft
  }
  const retained=await resume()
  await allow(null,out)
  await save(a,retained)
  assert.deepEqual(await readdir(out),[])
  await allow("确认写入",out)
  await save(a,retained)
  const exported=join(out,"check")
  const contents=await readFile(join(exported,"tool.json"),"utf8")
  assert.deepEqual(JSON.parse(contents),JSON.parse(original))
  assert.deepEqual(await readdir(exported),["tool.json"])
  assert.equal(await readFile(manifest("1"),"utf8"),original)
  await list(b)
  await allow(null,exported)
  const imported=(await transfer(b,{action:"import",kind:"tools"})).editor.draft
  assert.deepEqual(JSON.parse(imported.body),JSON.parse(original))
  assert.deepEqual(active(await list(b)),["check2","checks","review","sum"])

  // Replace bytes without changing the declared version, then restore them.
  const saved=await resume()
  await allow("确认写入",staleOut,true)
  await stale(()=>save(a,saved),()=>tool("1","同版本替换"))
  assert.deepEqual(await readdir(staleOut),[])
  assert.equal((await list(a)).lost.length,1)
  await writeFile(manifest("1"),original)
  await assert.rejects(read(a,"check","1"))
  await assert.rejects(resume())
  await enable(a,"check","1")
  await assert.rejects(resume())
  assert.deepEqual(cards(await canvas(a,a1)),["sum","review"])
  assert.deepEqual(cards(await canvas(a,a2)),["review"])
  console.log("DIR3: held confirmation and stale source blocked, portable static export and draft isolation verified")

  const parent=item(await list(a),"checks")
  await allow("确认停用")
  assert.deepEqual(active((await api(a,"disable",{ref:parent.ref})).page),["check1"])
  for(const board of [a1,a2])assert.deepEqual(cards(await canvas(a,board)),[])
  const registered=(await list(a)).roots[0]
  await allow("撤销发现")
  await api(a,"remove",{ref:registered.ref})
  await rename(ra,join(root,"previous"))
  await plugin(ra,"甲方内部流程")
  assert.deepEqual(active(await bind(a,ra)),["check1"])
  await assert.rejects(read(a,"review"))
  await close()
  await open(pair)
  assert.deepEqual(active(await list(a)),["check1"])
  assert.deepEqual(active(await list(b)),["check2","checks","review","sum"])
  for(const board of [a1,a2])assert.deepEqual(cards(await canvas(a,board)),[])
  assert.deepEqual((await canvas(a,a1)).canvas.folded,[])
  for(const board of [b1,b2])assert.deepEqual(cards(await canvas(b,board)),["check","sum","review"])
  assert.match(await read(b,"review"),/乙方内部流程/)
  await close()
  verify([a,b],[a1,a2,b1,b2])
}

function verify(spaces,boards){
  const db=name=>new DatabaseSync(join(profile,"project-tasks",name+".sqlite3"),{readOnly:true})
  const tasks=db("tasks"),index=db("extension-directory")
  try{
    assert.equal(tasks.prepare("PRAGMA user_version").get().user_version,11)
    assert.equal(index.prepare("PRAGMA user_version").get().user_version,3)
    assert.equal(tasks.prepare("SELECT count(*) n FROM directory_pending").get().n,0)
    const orders=tasks.prepare("SELECT * FROM directory_order JOIN directory_ack "+
      "USING(owner_id,space_id,epoch,operation,request_digest,result)").all()
    const scopes=new Map(orders.map(r=>[r.space_id,r.scope]))
    assert.deepEqual(new Set(scopes.keys()),new Set(spaces))
    assert.equal(new Set(scopes.values()).size,2)
    for(const row of orders){
      assert.equal(row.state,"applied")
      assert(index.prepare("SELECT 1 FROM dir3_receipt WHERE scope=? AND seq=? AND operation=? AND request_digest=? AND result=?")
        .get(row.scope,row.seq,row.operation,row.request_digest,row.result))
    }
    for(const [i,b] of boards.entries()){
      const {scope,layout}=index.prepare("SELECT scope,layout FROM board_links WHERE board=?").get(b.id)
      assert.equal(scope,scopes.get(spaces[Math.floor(i/2)]))
      assert.doesNotMatch(layout,/甲方内部流程|乙方内部流程|静态说明|tool\.json|SKILL\.md|centaurus-b3-boards/)
      const stored=JSON.parse(layout)
      assert.equal(stored.cards.length,i===1?2:3)
      assert.deepEqual(stored.folded,i===0?["tools"]:[])
      for(const card of stored.cards)assert.deepEqual(Object.keys(card).sort(),["digest","grant","key"])
    }
    console.log("DIR3: revocation, same-name reconstruction, restart and scoped receipts verified",orders.length)
  }finally{tasks.close();index.close()}
}

try{
  const pair=await prepare()
  if(process.argv.includes("--knowledge")){
    await mkdir(home)
    await open(pair)
    const retained=await verifyKnowledge(app,page)
    await close()
    // Same client, registry, and tasks. Re-seal only the isolated package
    // after rebuilding the host without the two opt-in features.
    await build({entryPoints:["electron/main.ts"],bundle:true,platform:"node",target:"node22",external:["electron"],
      outfile:join(pair.app,"dist","main.cjs"),
      define:{__TASK_CENTER__:"true",__BOTS__:"false",__LEARNING__:"false",__LAUNCH__:"false"}})
    await unlink(join(dirname(pair.app),"personal-preview.json"))
    await pair.seal()
    await open(pair,false)
    await verifyKnowledgeMaintenance(app,page,retained)
    await close()
  }else await exercise(pair)
}finally{
  try{await app?.close()}finally{
    assert.equal(dirname(root),resolve(tmpdir()))
    await rm(root,{recursive:true,force:true,maxRetries:5,retryDelay:200})
  }
}
