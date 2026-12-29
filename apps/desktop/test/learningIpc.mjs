// The paired desktop handshake, IPC guards and encrypted slot integration.
// All files and all inputs are synthetic. There is no daemon, GUI or network.
import assert from "node:assert/strict"
import {createHash,randomBytes} from "node:crypto"
import {EventEmitter} from "node:events"
import {mkdir,mkdtemp,rm,stat,writeFile} from "node:fs/promises"
import {tmpdir} from "node:os"
import {join} from "node:path"
import {build} from "esbuild"

const sha=s=>createHash("sha256").update(s).digest("hex")
const owner="0".repeat(32),space="1".repeat(32),session="2".repeat(32),target=sha("target"),digest=sha("request")
const capabilities=["execution_authority_v1","learning_maintenance_v1"]
const actions=["operation.get","learning.status","memory.list","memory.revoke","learning.withdraw"]
const root=await mkdtemp(join(tmpdir(),"centaurus-b3-ipc-"))

async function load(enabled){
  const result=await build({stdin:{resolveDir:process.cwd(),loader:"ts",contents:
    'export {registerProjectTasks} from "./electron/ipc/projectTasks";export {applyLocale} from "./shared/uiLocale";export {dialog} from "electron"'},
    bundle:true,platform:"node",format:"esm",write:false,
    define:{__BOTS__:"false",__TASK_CENTER__:"false",...enabled&&{__LEARNING__:"true"}},
    plugins:[{name:"isolated-learning",setup(builder){
      builder.onResolve({filter:/^electron$/},()=>({path:"electron",namespace:"fixture"}))
      builder.onLoad({filter:/.*/,namespace:"fixture"},()=>
        ({contents:"export const app={getPath:()=>"+JSON.stringify(root)+"},dialog={}"}))
    }}]})
  return import("data:text/javascript;base64,"+Buffer.from(result.outputFiles[0].contents).toString("base64"))
}

const encrypted=new Map()
const storage={isEncryptionAvailable:()=>true,encryptString:raw=>{
  const token=randomBytes(32)
  encrypted.set(token.toString("hex"),raw)
  return token
},decryptString:token=>encrypted.get(token.toString("hex"))}
let disposition="accepted",lookup="unknown",commits=0,reads=0
const hellos=[]
async function service(req){
  if(req.op==="profile.prepare")return {ready:true}
  if(req.op==="task_space_v1"){
    hellos.push(req)
    assert.equal(req.owner,owner)
    const allowed=req.learning===true
    return {capability:req.op,client_id:sha("client"),registration_ref:sha("registration"),pending_root:root,
      capabilities:allowed?[...capabilities,"memory_read_v1","memory_decision_v1","learning_read_v1","learning_decision_v1"]:capabilities,
      learning_workspace:sha("workspace"),learning_actions:allowed?[...actions,"learning.preview","learning.propose","memory.correct"]:actions}
  }
  if(req.op==="session.open")return {...req,draft:{goal:"",kind:"",sources:[],model:"auto"}}
  if(req.op==="bot.read"){
    if(req.request.action==="learning.status"){reads++;return {revision:3,digest:sha("state")}}
    return {items:[{target,kind:"memory",revision:1,content:"sample",usage:"note"}]}
  }
  if(req.op==="bot.prepare")return {request_digest:digest,intent_ref:owner,expires_ms:Date.now()+20_000}
  if(req.op==="bot.commit"){
    commits++
    if(disposition==="lost")throw Error("untrusted failure details")
    return {status:"accepted",request_digest:digest,target,result_digest:sha("result"),accepted_ms:3,revision:2}
  }
  if(req.op==="operation.get")return {status:lookup,request_digest:digest}
  assert.fail(req.op)
}

async function start(enabled){
  const {registerProjectTasks,dialog,applyLocale}=await load(enabled)
  const channels=new Map(),disconnected=Promise.withResolvers(),prompts=[]
  const win=Object.assign(new EventEmitter(),{webContents:Object.assign(new EventEmitter(),{isDestroyed:()=>false,send(){}}),
    isDestroyed:()=>false,contentView:{children:[]}})
  dialog.showMessageBox=async(host,config)=>{
    assert.equal(host,win)
    prompts.push(config)
    return {response:prompts.length>2?1:0}
  }
  const bridge=registerProjectTasks(win,(name,handler)=>channels.set(name,handler),service,undefined,disconnected.promise,
    undefined,{storage,releaseRuns:async()=>{}})
  await bridge.ensureLedger()
  const call=(name,payload)=>channels.get("project-"+name)(payload)
  return {call,applyLocale,prompts,close:async()=>{
    disconnected.resolve()
    await new Promise(r=>setImmediate(r))
  }}
}

try{
  const profile=join(root,"project-tasks"),db=join(profile,"tasks.sqlite3")
  await mkdir(profile)
  await writeFile(db,"")
  const {dev,ino}=await stat(db,{bigint:true})
  await writeFile(join(profile,"owner"),owner)
  await writeFile(join(profile,"binding"),sha(owner+":"+dev+"-"+ino))
  const a=await start(true)
  assert.deepEqual(hellos[0],{op:"task_space_v1",owner,create:false,learning:true})
  assert.deepEqual(await a.call("learning-available"),{enabled:true,maintenance:true,bots:false})
  const read={space,request:{domain:"session",session,action:"memory.list"}}
  await assert.rejects(a.call("learning-read",read),/ERR_LEARNING_CHANGED/)
  const open=id=>a.call("open-session",{ref:{id,space},before:null})
  await open(session)
  const {items:[row]}=await a.call("learning-read",read)
  assert.equal(row.content,"sample")
  assert.notEqual(row.target,target)
  await open(owner)
  await open(session)
  const old={space,request:{...read.request,action:"memory.revoke",expected:1,target:row.target}}
  await assert.rejects(a.call("learning-apply",old),/ERR_LEARNING_CHANGED/)
  const decision={space,request:{...read.request,action:"memory.correct",expected:0,content:"sample"}}
  await assert.rejects(a.call("learning-apply",{...decision,approved:true}),/ERR_LEARNING_CHANGED/)
  assert.equal(commits,0)
  disposition="lost"
  await assert.rejects(a.call("learning-apply",decision),/ERR_LEARNING_UNKNOWN/)
  await a.close()
  assert.equal((await a.call("learning-available")).enabled,false)
  const b=await start(false)
  assert.deepEqual(hellos[1],{op:"task_space_v1",owner,create:false})
  assert.deepEqual(await b.call("learning-available"),{enabled:false,maintenance:true,bots:false})
  await b.call("open-session",{ref:{space,id:session},before:null})
  await assert.rejects(b.call("learning-apply",decision),/ERR_LEARNING_CHANGED/)
  lookup="pending"
  assert.equal(await b.call("learning-recover",space),"pending")
  assert.equal(b.prompts.length,0)
  lookup="unknown"
  for(const lang of ["zh-CN","en","zh-TW"]){
    b.applyLocale(lang)
    assert.equal(await b.call("learning-recover",space),lang==="zh-TW"?"cleared":"pending")
    const prompt=b.prompts.at(-1)
    assert.ok(prompt.detail.includes(digest)&&prompt.detail.includes(sha("state")))
    assert.ok(!prompt.detail.includes("sample"))
    assert.equal(prompt.defaultId,0)
  }
  assert.equal(reads,4)
  assert.equal(commits,1)
  assert.equal(new Set(b.prompts.map(p=>p.title)).size,3)
  assert.equal(await b.call("learning-recover",space),"none")
  const list=await b.call("learning-read",read)
  assert.equal(list.items[0].content,"")
  disposition="accepted"
  assert.deepEqual(await b.call("learning-apply",{space,request:{...old.request,target:list.items[0].target}}),
    {status:"accepted",revision:2})
  assert.equal(commits,2)
  await b.close()
  console.log("B3 isolated desktop: opt-in handshake, session switch, restart lookup, three-language recovery and maintenance passed")
}finally{
  await rm(root,{recursive:true,force:true})
}
