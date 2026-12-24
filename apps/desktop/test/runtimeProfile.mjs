// Windows, Node 24 and an agent-daemon built with --features runtime-isolation.
// The real processes use a temporary root only. The packaged trust boundary
// and the human decision are not simulated by this script.
import assert from "node:assert/strict"
import {spawn, spawnSync} from "node:child_process"
import {createHash, randomUUID} from "node:crypto"
import {once} from "node:events"
import {access, lstat, mkdir, mkdtemp, readFile, readdir, rm, unlink, writeFile} from "node:fs/promises"
import {tmpdir} from "node:os"
import {dirname, join, resolve} from "node:path"
import {createInterface} from "node:readline"
import {DatabaseSync} from "node:sqlite"
import {build} from "esbuild"

assert.equal(process.platform,"win32")
const binary=resolve(process.argv[2] ?? "../../target/debug/agent-daemon.exe")
await access(binary)
const {outputFiles}=await build({entryPoints:["electron/runtime/profile.ts"],platform:"node",format:"esm",write:false})
const {desktopProfile}=await import("data:text/javascript;base64,"+Buffer.from(outputFiles[0].contents).toString("base64"))
const sha=value=>createHash("sha256").update(value).digest("hex")
const identity=async path=>{
  const info=await lstat(path,{bigint:true})
  return info.dev+"-"+info.ino
}
const tmp=resolve(tmpdir())
const scratch=await mkdtemp(join(tmp,"centaurus-init-"))
const config=join(scratch,"application")
const root=join(scratch,"空 工作区")
const files=join(root,"project-tasks")
const database=join(files,"tasks.sqlite3")

function run(args,input,status) {
  const p=spawnSync(binary,args,{input,encoding:"utf8",windowsHide:true,shell:false,maxBuffer:8192})
  if(p.error)throw p.error
  assert.equal(p.status,status)
  return p.stdout.trim()
}
function serve(mode,expected,status) {
  const result=JSON.parse(run(["runtime","serve",mode,"--profile-stdin","--test-app-root",config],
    root+"\nshutdown\n",status))
  assert.equal(result.code??result.type,expected)
}
async function readDesktop(owner) {
  const child=spawn(binary,["desktop",root],{stdio:["pipe","pipe","ignore"],windowsHide:true,shell:false})
  const exit=once(child,"close")
  const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]()
  async function send(payload){
    const id=randomUUID()
    child.stdin.write(JSON.stringify({lane:"tasks",id,payload})+"\n")
    const reply=JSON.parse((await lines.next()).value)
    assert.equal(reply.id,id)
    assert.equal(reply.lane,"tasks")
    return reply.payload
  }
  try{
    assert.deepEqual(await send({op:"profile.prepare"}),{ok:{ready:true}})
    const open={op:"task_space_v1",owner,create:false}
    assert.deepEqual(await send({...open,create:true}),{error:"ERR_SCOPE_INVALID"})
    assert.equal((await send(open)).ok.capability,"task_space_v1")
    return (await send({op:"space.list"})).ok
  }finally{
    child.stdin.end()
    assert.equal((await exit)[0],0)
  }
}
function checkSchema() {
  const db=new DatabaseSync(database,{readOnly:true})
  try{
    assert.equal(db.prepare("PRAGMA user_version").get().user_version,8)
    const stmt=db.prepare("SELECT type,name,tbl_name,sql FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%' ORDER BY type,name")
    stmt.setReturnArrays(true)
    const rows=stmt.all()
    assert.equal(rows.length,385)
    assert.equal(sha(JSON.stringify(rows)),"46cac02b0c71d22bc9718ba4121cb64ecb6ee01d96ac3ec473234fd4b7b1ed19")
  }finally{db.close()}
}

try{
  await mkdir(config)
  await mkdir(root)
  assert.throws(()=>desktopProfile(join(scratch,"missing"),true),{code:"ENOENT"})
  const profile=desktopProfile(scratch,true)
  assert.equal(profile.proof,await identity(profile.dir))
  assert.equal(desktopProfile(scratch,true).proof,undefined)
  assert.equal(desktopProfile(scratch,false).proof,undefined)
  // Possession of a valid directory identity alone cannot impersonate a
  // packaged desktop. Even a new directory must stay empty here.
  run(["desktop-resident",profile.dir,"--first-profile"],profile.proof+"\n",1)
  assert.deepEqual(await readdir(profile.dir),[])
  serve("--init","ready",0)
  const owner=await readFile(join(files,"owner"),"utf8")
  const binding=join(files,"binding")
  const tag=sha(owner+":"+await identity(database))
  assert.equal(await readFile(binding,"utf8"),tag)
  checkSchema()
  const first=await readDesktop(owner)
  assert.equal(first.spaces.length,1)
  assert.equal(first.home,first.spaces[0].id)
  assert.deepEqual(first.tasks,[])
  serve("--init","already_initialized",1)
  // Reconstruct the p21 marker from Node's independent bigint computation.
  // This is a fixture operation on the stopped synthetic database only.
  await unlink(binding)
  run(["desktop",root],"",1)
  await assert.rejects(access(binding),{code:"ENOENT"})
  await writeFile(binding,"0".repeat(64),{flag:"wx"})
  serve("--open","binding_mismatch",1)
  assert.equal(await readFile(binding,"utf8"),"0".repeat(64))
  await unlink(binding)
  await writeFile(binding,tag,{flag:"wx"})
  serve("--open","ready",0)
  assert.deepEqual(await readDesktop(owner),first)
  assert.equal(await readFile(join(files,"owner"),"utf8"),owner)
  assert.equal(sha(owner+":"+await identity(database)),tag)
  checkSchema()
  console.log("First-profile identity, untrusted host refusal, p21 bigint binding both ways, desktop reopen and CTSK 8 (385 entries) passed")
}finally{
  assert.equal(dirname(scratch),tmp)
  await rm(scratch,{recursive:true,force:true,maxRetries:5,retryDelay:50})
}
