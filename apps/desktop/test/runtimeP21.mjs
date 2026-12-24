// Run from the opt-in Rust same_root test. The Rust host exits and drains
// between these phases. Only synthetic test directories are accepted.
import assert from "node:assert/strict"
import {spawn} from "node:child_process"
import {createHash} from "node:crypto"
import {once} from "node:events"
import {createReadStream} from "node:fs"
import {readFile,writeFile,lstat,readdir,access} from "node:fs/promises"
import {dirname,basename,join,resolve} from "node:path"
import {tmpdir} from "node:os"
import {createInterface} from "node:readline"
import {backup,DatabaseSync} from "node:sqlite"
import {setTimeout as delay} from "node:timers/promises"
import {_electron} from "playwright-core"
import {isolated,pairedDesktop} from "./runtimeFixture.mjs"

assert(isolated)
const phase=process.argv[4]
const {profile,scratch,targets}=JSON.parse(await readFileInput())
async function readFileInput(){
  let s=""
  for await(const chunk of process.stdin)s+=chunk.toString()
  return s
}
for(const dir of [profile,scratch]){
  assert.equal(dirname(dir),resolve(tmpdir()))
  assert.match(basename(dir),/^r11-[a-f0-9]{32}$/)
  assert((await lstat(dir)).isDirectory())
}
assert.notEqual(profile,scratch)
const pkg=resolve("../../target/desktop-v0.2.0-alpha.6-p21")
const old=join(pkg,"Centaurus.exe")
const res=join(pkg,"resources")
const oldDaemon=join(res,"agent-daemon.exe")
const folder=join(profile,"project-tasks")
const database=join(folder,"tasks.sqlite3")
const sha=data=>createHash("sha256").update(data).digest("hex")
const expected="# 待办清单\n\n- [ ] 检查安装包\n- [ ] 核对版本\n- [ ] 准备发布清单\n"
const legacy={id:"1".repeat(32),session:"2".repeat(32),op_key:"3".repeat(32)}
const value=async name=>JSON.parse(await readFile(join(scratch,name),"utf8"))
const save=(name,data)=>writeFile(join(scratch,name),JSON.stringify(data),{flag:"wx"})
async function digest(path){
  const h=createHash("sha256")
  for await(const part of createReadStream(path))h.update(part)
  return h.digest("hex")
}
async function verifyPackage(){
  const file=join(res,"personal-preview.json")
  assert.equal(await digest(file),"c7736ad2c7daec70af493de6f7829fb9719de0a7b88236060259ed85e5da4ce8")
  const m=JSON.parse(await readFile(file,"utf8"))
  assert.equal(await digest(old),m.desktop)
  assert.equal(await digest(oldDaemon),m.daemon)
  const dist=join(res,"app","dist")
  const files={"main.cjs":m.main,"preload.cjs":m.preload,"app.js":m.web,"index.html":m.html,...m.text_files}
  assert.equal(Object.keys(files).length,11)
  for(const [name,hash] of Object.entries(files))assert.equal(await digest(join(dist,name)),hash)
}
async function desktop(executablePath,run){
  const app=await _electron.launch({executablePath,timeout:50000,
    args:["--user-data-dir="+profile,"--disable-gpu","--window-position=-2700,0"]})
  try{
    const page=await app.firstWindow()
    page.setDefaultTimeout(25000)
    const faults=[]
    page.on("pageerror",e=>faults.push(e.message))
    page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))faults.push("unexpected network request")})
    assert.equal(await app.evaluate(({app})=>app.getPath("userData")),profile)
    await page.locator(".ct-composer textarea:enabled").first().waitFor()
    await run(app,page)
    assert.deepEqual(faults,[])
  }finally{await app.close()}
  assert(!(await readdir(profile)).some(n=>n==="content"||n.startsWith("studio.sqlite3")))
}
const owner=()=>readFile(join(folder,"owner"),"utf8")
async function identity(){
  const info=await lstat(database,{bigint:true})
  assert(info.isFile())
  const binding=await readFile(join(folder,"binding"),"utf8")
  assert.equal(binding,sha(await owner()+":"+info.dev+"-"+info.ino))
  return binding
}
function facts(db){
  db.exec("PRAGMA query_only=ON;PRAGMA trusted_schema=OFF;BEGIN")
  try{
    assert.equal(db.prepare("PRAGMA user_version").get().user_version,8)
    assert.equal(db.prepare("PRAGMA integrity_check").get().integrity_check,"ok")
    assert.deepEqual(db.prepare("PRAGMA foreign_key_check").all(),[])
    const q=db.prepare("SELECT type,name,tbl_name,sql FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%' ORDER BY type,name")
    q.setReturnArrays(true)
    const schema=q.all()
    assert.equal(schema.length,385)
    assert.equal(sha(JSON.stringify(schema)),"46cac02b0c71d22bc9718ba4121cb64ecb6ee01d96ac3ec473234fd4b7b1ed19")
    const result={}
    for(const [kind,name] of schema){
      if(kind!=="table")continue
      assert.match(name,/^\w+$/)
      const rows=db.prepare('SELECT * FROM "' + name + '"')
      rows.setReturnArrays(true)
      rows.setReadBigInts(true)
      result[name]=rows.all().map(v=>sha(JSON.stringify(v,(_,n)=>typeof n==="bigint"?[String(n)]:n))).sort()
    }
    assert.equal(db.prepare("SELECT count(*) AS n FROM unsettled_roots").get().n,0)
    return result
  }finally{db.exec("ROLLBACK")}
}
async function checkedBackup(name){
  const db=new DatabaseSync(database,{readOnly:true})
  const copy=join(scratch,name+".sqlite3")
  try{
    const before=facts(db)
    await backup(db,copy)
    const check=new DatabaseSync(copy,{readOnly:true})
    try{assert.deepEqual(facts(check),before)}finally{check.close()}
    // Copy is an offline recovery check only. Never publish its changed File ID.
    return {identity:await identity(),tables:before}
  }finally{db.close()}
}
async function snapshot(){
  const db=new DatabaseSync(database,{readOnly:true})
  try{return {identity:await identity(),tables:facts(db)}}finally{db.close()}
}
async function legacyPipe(seed){
  const child=spawn(oldDaemon,["local-tasks",database],{windowsHide:true,stdio:["pipe","pipe","inherit"]})
  const exit=once(child,"close")
  const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]()
  async function send(op,fields={}){
    child.stdin.write(JSON.stringify({op,...fields})+"\n")
    const reply=JSON.parse((await lines.next()).value)
    assert.equal(reply.error,undefined,op+" "+reply.error)
    return reply.ok
  }
  try{
    assert.equal((await send("task_space_v1",{owner:await owner(),create:false})).capability,"task_space_v1")
    const {home:space}=await send("space.list")
    const {id,session,op_key}=legacy
    const input={space,id,op_key,revision:1,action:"advance"}
    if(seed){
      const goal="核对附件；登记来源"
      const generation=await send("session.save",{input:{space,id:session,generation:0,goal:"",kind:"",sources:[],model:"auto",message:{goal,response:"整理清单",edit:false}}})
      const draft={space,session,id,revision:1,generation,goal,mode:"work",action:"checklist",sources:[]}
      const {digest}=await send("task.mode.preview",{draft})
      const accepted=await send("task.mode.submit",{draft,digest})
      input.revision=accepted.revision
      await send("task.control",{input})
      for(let i=0;i<100;i++){
        if((await send("task.detail",{id,space})).state==="completed")break
        await delay(50)
      }
    }else input.revision=(await value("legacy")).revision
    const prior=await send("task.receipt",{input})
    assert.equal(prior.id,id)
    assert.equal(prior.state,"completed")
    const before={revision:input.revision,receipt:sha(JSON.stringify(prior))}
    if(seed)await save("legacy",before)
    else{
      assert.deepEqual(before,await value("legacy"))
      for(const t of targets){
        assert.equal(t.space,space)
        const session=await send("session.open",{space,id:t.session})
        assert.equal(session.turns.length,1)
        assert.equal(session.turns[0].task,t.id)
        const d=await send("task.detail",{space,id:t.id})
        assert.equal(d.id,t.id)
        assert.equal(d.session,t.session)
        assert.equal(d.attempt,1)
        assert.equal(d.output,expected)
        assert.equal(d.hash,sha(expected))
        assert.equal(d.outcome,t.decision==="accept"?"accepted":"rejected")
        assert.deepEqual(d.sources,[])
        assert.equal(d.units.length,1)
        assert.equal(d.units[0].state,"completed")
        assert.ok(d.units[0].evidence)
      }
    }
  }finally{child.stdin.end();assert.equal((await exit)[0],0)}
}

if(phase==="baseline"){
  assert.deepEqual(await readdir(profile),[])
  await access(isolated)
  assert.equal(await digest(resolve("../../target/Centaurus-v0.2.0-alpha.6-p21-win-x64.zip")),
    "1ee65d03b0f8e9c792ef18b2c2982f614ce7643746b12666760441ef016f0004")
  await verifyPackage()
  await desktop(old,async(_,page)=>assert.equal((await page.evaluate(()=>window.harness.projects.list())).tasks.length,0))
  await legacyPipe(true)
  const original=await checkedBackup("original")
  assert.equal(original.tables.tasks.length,1)
  await save("before",original)
}else if(phase==="decide"){
  const before=await value("before"),current=await snapshot()
  assert.equal(before.identity,current.identity)
  for(const key of ["tasks","task_runs","approvals","task_operations","artifact_outputs","task_units","tool_journal"]){
    for(const row of before.tables[key])assert(current.tables[key].includes(row),key)
  }
  assert.equal(current.tables.tasks.length,3)
  const {exe,seal}=await pairedDesktop(scratch,join(scratch,"unused"))
  await seal()
  const {decide}=await import("./runtimeDecision.mjs")
  await desktop(exe,(app,page)=>decide(app,page,targets))
  const decided=await checkedBackup("decided")
  assert.equal(decided.identity,before.identity)
  await save("approved",decided)
}else if(phase==="return"){
  await verifyPackage()
  const decided=await value("approved")
  assert.deepEqual(await snapshot(),decided)
  for(let i=0;i<2;i++){
    await desktop(old,async(_,page)=>{
      const list=await page.evaluate(()=>window.harness.projects.list())
      assert.equal(list.tasks.length,3)
      for(const t of targets){
        const task=list.tasks.find(r=>r.id===t.id&&r.space===t.space)
        assert(task)
        const detail=await page.evaluate(row=>window.harness.projects.detail(row),{space:t.space,id:t.id})
        assert.equal(detail.hash,t.hash)
        assert.equal(detail.output,expected)
        assert.equal(detail.outcome,t.decision==="accept"?"accepted":"rejected")
      }
    })
    await legacyPipe(false)
    assert.deepEqual(await snapshot(),decided)
  }
}else if(phase==="verify"){
  assert.deepEqual(await snapshot(),await value("approved"))
}else assert.fail("unknown verification phase")
console.log("p21 isolated "+phase+" verified")
