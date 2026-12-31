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

async function load(enabled,members){
  const result=await build({stdin:{resolveDir:process.cwd(),loader:"ts",contents:
    'export {registerProjectTasks} from "./electron/ipc/projectTasks";export {applyLocale} from "./shared/uiLocale";export {dialog} from "electron"'},
    bundle:true,platform:"node",format:"esm",write:false,
    define:{__BOTS__:String(members),__TASK_CENTER__:String(members),...enabled&&{__LEARNING__:"true"}},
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
let disposition="accepted",lookup="unknown",commits=0,reads=0,corrections=false
const hellos=[]
const mutations=["bot.pause","bot.archive","bot.binding.pause","bot.binding.revoke","bot.binding.enable"]
const botId="c".repeat(32)
async function service(req){
  if(req.op==="profile.prepare")return {ready:true}
  if(req.op==="task_space_v1"){
    hellos.push(req)
    assert.equal(req.owner,owner)
    const allowed=req.learning===true
    const caps=[...capabilities]
    if(corrections)caps.push("history_correction_v1")
    if(allowed)caps.push("memory_read_v1","memory_decision_v1","learning_read_v1","learning_decision_v1")
    if(req.bots)caps.push("bot_read_v1","bot_receipt_v1","assignment_request_v1","bot_maintenance_v1","bot_binding_v1","bot_manage_v1")
    return {capability:req.op,client_id:sha("client"),registration_ref:sha("registration"),pending_root:root,capabilities:caps,
      ...req.bots&&{bot_workspace:sha("bot workspace"),bot_actions:["operation.get","bot.list","bot.binding.list",...mutations]},
      learning_workspace:sha("workspace"),learning_actions:[...actions,
        ...allowed?["learning.preview","learning.propose","memory.correct","learning.authorizations","memory.explain"]:[],
        ...corrections?["history.list","history.withdraw",...allowed?["history.correct"]:[]]:[]]}
  }
  if(req.op==="session.open")return {...req,draft:{goal:"",kind:"",sources:[],model:"auto"}}
  if(req.op==="bot.read"){
    if(req.request.action==="memory.explain")throw Error("required_context_unavailable")
    if(req.request.action==="history.list"){
      const message={target,session,position:1,version:2,role:"goal",text:"private original",residence:"local",
        revision:0,state:"current",scope:"session",audience:sha(""),selectable:true}
      return {items:[message,{...message,target:sha("next"),position:2,text:"private replacement"}]}
    }
    if(req.request.action.startsWith("bot."))return {items:[{bot_id:botId}]}
    if(req.request.action==="learning.preview"){
      assert.equal(req.space,"9".repeat(32))
      assert.deepEqual(req.request,{domain:"project",action:"learning.preview",task:owner})
      return {root:owner,kind:"task",title:"another project",target,count:1,expected:1}
    }
    if(req.request.action==="learning.status"){reads++;return {revision:3,digest:sha("state")}}
    return {items:[{target,kind:"memory",revision:1,content:"sample",usage:"note"}]}
  }
  if(req.op==="bot.prepare")return {request_digest:digest,intent_ref:owner,expires_ms:Date.now()+20_000}
  if(req.op==="bot.commit"){
    if(mutations.includes(req.action))return {status:"accepted",action:req.action,bot_id:botId,request_digest:digest,op_ref:sha(req.action)}
    commits++
    if(disposition==="lost")throw Error("untrusted failure details")
    return {status:"accepted",request_digest:digest,target,result_digest:sha("result"),accepted_ms:3,revision:2}
  }
  if(req.op==="operation.get")return {status:lookup,request_digest:digest,
    ...lookup==="accepted"&&{target,result_digest:sha("accepted"),accepted_ms:3,revision:1}}
  assert.fail(req.op)
}

async function start(enabled,members=false){
  const {registerProjectTasks,dialog,applyLocale}=await load(enabled,members)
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
  return {bridge,call,applyLocale,prompts,close:async()=>{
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
  assert.deepEqual(await a.call("learning-available"),{enabled:true,maintenance:true,bots:false,handoff:true,authorizations:true,layers:true})
  assert(a.bridge.canRetireKnowledge())
  const listProject={space,request:{domain:"project",action:"memory.list"}}
  const first=(await a.call("learning-read",listProject)).items[0]
  const layer={space,request:{action:"memory.explain",domain:"project",target:first.target,expected:first.revision,level:3}}
  await assert.rejects(a.call("learning-read",layer),/required_context_unavailable/)
  await assert.rejects(a.call("learning-read",layer),/ERR_LEARNING_CHANGED/)
  const original=await a.call("learning-read",listProject)
  for(const channel of ["learning-read","learning-apply"]){
    await assert.rejects(a.call(channel,{...listProject,space:"9".repeat(32),extra:true}),/ERR_LEARNING_CHANGED/)
    assert.deepEqual(await a.call("learning-read",listProject),original,"invalid frames cannot change the project")
  }
  const read={space,request:{domain:"session",session,action:"memory.list"}}
  await assert.rejects(a.call("learning-read",read),/ERR_LEARNING_CHANGED/)
  const open=id=>a.call("open-session",{ref:{id,space},before:null})
  await open(session)
  // Bypass the composer. Reject before loading a task, resolving a board,
  // writing a turn or presenting any native confirmation.
  const ticket=await a.call("draft")
  for(const goal of ["/learn","\u0085 /LeArN\uFEFF private"]){
    const invalid=/输入不符合要求/
    await assert.rejects(a.call("control",{space,id:owner,revision:1,action:"amend",goal}),invalid)
    for(const extra of [{},{canvas:1}]){
      const input={space,session,generation:1,goal,action:"checklist",sources:[],...extra}
      await assert.rejects(a.call("run",{ticket,input}),invalid)
    }
    for(const edit of [true,false]){
      const message={goal,edit,response:""}
      await assert.rejects(a.call("save-session",{space,id:session,generation:1,goal:"",model:"auto",kind:"",sources:[],message}),invalid)
    }
  }
  assert.deepEqual(a.prompts,[])
  const {items:[row]}=await a.call("learning-read",read)
  const another={space:"9".repeat(32),task:owner}
  assert.equal(await a.call("learning-eligible",another),true,"foreign task detail receives eligibility only")
  await assert.rejects(a.call("learning-eligible",{...another,step:"count"}),/ERR_LEARNING_CHANGED/)
  await assert.rejects(a.call("learning-read",{space:another.space,request:{action:"learning.preview",domain:"project",task:owner}}))
  assert.equal((await a.call("learning-read",read)).items[0].target,row.target,"no change to active session or selections")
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
  assert(!a.bridge.canRetireKnowledge())
  assert.equal((await a.call("learning-available")).enabled,false)
  const b=await start(false)
  await assert.rejects(b.call("learning-eligible",another),/ERR_LEARNING_CHANGED/)
  assert.deepEqual(hellos[1],{op:"task_space_v1",owner,create:false})
  assert.deepEqual(await b.call("learning-available"),{enabled:false,maintenance:true,bots:false})
  assert(b.bridge.canRetireKnowledge())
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
  assert(!b.bridge.canRetireKnowledge())
  const c=await start(true,true)
  const botRef=async project=>(await c.call("bot-read",{space:project?space:null,
    request:{action:project?"bot.binding.list":"bot.list"}})).items[0].bot_id
  const memory=async bot_id=>(await c.call("learning-read",{space,request:{action:"memory.list",domain:"bot",bot_id}})).items[0]
  for(const action of [...mutations,"recover"]){
    const prior=await botRef(true)
    const item=await memory(prior)
    if(action==="recover")assert.equal(await c.call("bot-recover",space),"none")
    else{
      const project=action.startsWith("bot.binding.")
      await c.call("bot-apply",{space:project?space:null,request:{action,bot_id:project?prior:await botRef(false),expected:1}})
    }
    const fresh=await botRef(true)
    if(action!=="recover")assert.notEqual(fresh,prior)
    await assert.rejects(c.call("learning-apply",{space,request:{action:"memory.revoke",domain:"bot",bot_id:fresh,
      target:item.target,expected:item.revision}}),/ERR_LEARNING_CHANGED/)
    assert.notEqual((await memory(fresh)).target,item.target)
  }
  assert.equal(commits,2)
  await c.close()
  corrections=true
  const d=await start(true)
  const listHistory={space,request:{domain:"project",action:"history.list"}}
  assert.equal((await d.call("learning-available")).corrections,"edit")
  const correct=async()=>{
    const {items:[old,next]}=await d.call("learning-read",listHistory)
    return {space,request:{domain:"project",action:"history.correct",target:old.target,expected:old.revision,
      source:next.target,source_rev:next.revision}}
  }
  const retired=await correct()
  d.bridge.recipient(true)
  await assert.rejects(d.call("learning-read",listHistory),/ERR_LEARNING_CHANGED/)
  d.bridge.recipient(false)
  await assert.rejects(d.call("learning-apply",retired),/ERR_LEARNING_CHANGED/)
  let invalidated=0
  d.bridge.onContextReset(()=>{invalidated++})
  disposition="lost"
  await assert.rejects(d.call("learning-apply",await correct()),/ERR_LEARNING_UNKNOWN/)
  assert.equal(invalidated,1)
  assert.equal(commits,3)
  for(const raw of encrypted.values())assert(!raw.includes("private original")&&!raw.includes("private replacement"))
  await d.close()
  const e=await start(false)
  assert.equal((await e.call("learning-available")).corrections,"withdraw")
  lookup="accepted"
  assert.equal(await e.call("learning-recover",space),"accepted")
  assert.equal(await e.call("learning-recover",space),"none")
  assert.equal(commits,3,"lookup cannot resubmit the correction")
  await e.close()
  console.log("B3 isolated desktop: opt-in handshake, session switch, restart lookup, three-language recovery and maintenance passed")
}finally{
  await rm(root,{recursive:true,force:true})
}
