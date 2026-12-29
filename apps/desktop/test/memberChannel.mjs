// Both production IPC registrations, with an isolated profile and an in-memory
// personal lease. No packaged executable, real model, user data or network.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {EventEmitter} from "node:events"
import {mkdir,mkdtemp,rm,stat,writeFile} from "node:fs/promises"
import {createRequire} from "node:module"
import {tmpdir} from "node:os"
import {join} from "node:path"
import {runInNewContext} from "node:vm"
import {build} from "esbuild"

const sha=value=>createHash("sha256").update(value).digest("hex")
const load=createRequire(import.meta.url)
async function isolatedHosts(scratch,app,review){
  const output=await build({stdin:{contents:`
    export {registerPersonal} from "./electron/ipc/personal"
    export {registerProjectTasks} from "./electron/ipc/projectTasks"
    export {profileDirectory} from "./electron/runtime/profile"`,resolveDir:process.cwd(),loader:"ts"},
    platform:"node",format:"cjs",bundle:true,write:false,external:["electron","../window/textHost"],
    define:{__BOTS__:"true",__TASK_CENTER__:"true"}})
  const module={exports:{}}
  function require(name){
    if(name==="electron")return {app}
    if(name==="../window/textHost")return {textHost:()=>({owner:()=>undefined,close(){}}),confirmText:review}
    if(name==="node:fs/promises"){
      const fs=load(name)
      return {...fs,readFile:async(path,...args)=>{
        if(path===join(scratch,"personal-preview.json"))return JSON.stringify({channel:"personal-local-preview",
          text_capability:"personal_text_v1",capability:"plan_connect_v1",daemon:sha("fixture")})
        if(path===join(scratch,"agent-daemon.exe"))return Buffer.from("fixture")
        return fs.readFile(path,...args)
      }}
    }
    return load(name)
  }
  runInNewContext(output.outputFiles[0].text,{module,require,Buffer,performance,AbortController,setTimeout,clearTimeout,
    TextEncoder,TextDecoder,URL,process:{platform:process.platform,env:{LOCALAPPDATA:scratch},resourcesPath:scratch}})
  return module.exports
}

export async function checkMemberChannel(){
  const scratch=await mkdtemp(join(tmpdir(),"centaurus-member-"))
  const yes=()=>true
  const win=Object.assign(new EventEmitter(),{webContents:Object.assign(new EventEmitter(),{isDestroyed:()=>false,send(){}}),
    isVisible:yes,isFocused:yes,isEnabled:yes,isDestroyed:()=>false,contentView:{children:[]}})
  try{
    let isolated=true,root,permit=sha("before"),outcome="denied",leases=0,releases=0
    const app=Object.assign(new EventEmitter(),{isPackaged:true,getPath:()=>root,commandLine:{hasSwitch:()=>isolated}})
    const reviewed=[],choices=[],log=[],committing=Promise.withResolvers()
    const {registerPersonal,registerProjectTasks,profileDirectory}=await isolatedHosts(scratch,app,async(owner,detail,current)=>{
      assert.equal(owner,win)
      assert(current())
      reviewed.push(detail.instructions)
      if(outcome==="revoked")permit=sha("after")
      return 1
    })
    root=profileDirectory(scratch,true)
    const data=join(root,"project-tasks"),db=join(data,"tasks.sqlite3")
    const owner="1".repeat(32),space="2".repeat(32),session="3".repeat(32),member="4".repeat(32),draft="5".repeat(32)
    await mkdir(data,{recursive:true})
    await writeFile(db,"")
    const {dev,ino}=await stat(db,{bigint:true})
    await writeFile(join(data,"owner"),owner)
    await writeFile(join(data,"binding"),sha(owner+":"+dev+"-"+ino))
    const digest=sha("trial")
    const service=async req=>{
      if(req.op==="profile.prepare")return {ready:true}
      if(req.op==="task_space_v1")return {capability:req.op,client_id:sha("client"),registration_ref:sha("registration"),
        pending_root:scratch,bot_workspace:sha("workspace"),bot_actions:["bot.list","bot.trial","operation.get"],
        capabilities:["execution_authority_v1","bot_read_v1","bot_receipt_v1","bot_model_v1","bot_trial_v1",
          "bot_draft_v1","assignment_request_v1"]}
      if(req.op==="session.open")return {...req,draft:{goal:"",kind:"",sources:[],model:"auto"}}
      if(req.op==="bot.read")return {bot_id:member,draft_id:draft}
      if(req.op==="plan.permission")return permit
      if(req.op==="operation.get")return {status:"unknown",request_digest:digest}
      assert.fail(req.op)
    }
    const handlers=new Map(),handle=(key,fn)=>handlers.set(key,fn),call=(key,input)=>handlers.get(key)(input)
    const storage={isEncryptionAvailable:yes,encryptString:v=>Buffer.from(v),decryptString:b=>b.toString()}
    const projects=registerProjectTasks(win,handle,service,undefined,undefined,undefined,{storage,releaseRuns:async()=>{}})
    registerPersonal(win,handle,()=>{},()=>({}),projects,{lease(file,receive){
      leases++
      let commit
      setImmediate(()=>receive({text:"personal_text_v1",capability:"plan_connect_v1",catalog:"plan_catalog_v1"}))
      return {release(){releases++},write(message){
        const {method,request_id,params}=message
        if(message.challenge){
          choices.push(message.choice)
          return setImmediate(()=>receive({request_id:commit,result:message.choice?
            {status:"accepted",action:"bot.trial",request_digest:digest,bot_id:member,op_ref:sha("receipt"),target_id:session}:
            {status:"rejected",code:"cancelled",request_digest:digest}}))
        }
        log.push({method,params})
        if(method==="profile.personal.open")return setImmediate(()=>receive({request_id,result:{}}))
        if(method==="member.prepare")return setImmediate(()=>receive(outcome==="denied"?
          {request_id,error:{code:"ERR_PLAN_CONSENT_REQUIRED"}}:
          {request_id,result:{intent_ref:"8".repeat(32),request_digest:digest,expires_ms:Date.now()+5000}}))
        assert.equal(method,"member.commit")
        commit=request_id
        if(outcome==="stop")return committing.resolve()
        setImmediate(()=>receive({kind:"api_tool",challenge:"6".repeat(32),
          details:{instructions:outcome==="unsafe"?"file_read":"calculate"}}))
      }}
    }})
    assert.equal((await call("project-bot-available")).model,undefined)
    isolated=false
    const original=root
    root=scratch
    assert.equal((await call("project-bot-available")).model,undefined)
    root=original
    assert.equal((await call("project-bot-available")).model,true)
    await call("project-open-session",{ref:{space,id:session},before:null})
    const refs=await call("project-bot-read",{space:null,request:{action:"bot.list"}})
    const request={action:"bot.trial",...refs,draft_rev:1,expected:0},stop="7".repeat(32)
    const trial=(id=session)=>call("project-bot-apply",{space,request,stop,launch:{session:id,route:{provider:"Claude",model:"offline"}}})
    await assert.rejects(trial(),/ERR_BOT_CHANGED/)
    await call("personal-recipient",true)
    await assert.rejects(trial(member),/ERR_BOT_CHANGED/)
    assert.equal(leases,0)
    await assert.rejects(trial(),/ERR_PLAN_CONSENT_REQUIRED/)
    assert.equal(log[0].params.session,session)
    assert.equal(log[1].params.session,session)
    assert.equal(log[1].params.request.bot_id,member)
    outcome="unsafe"
    await assert.rejects(trial(),/ERR_BOT_CANCELLED/)
    outcome="revoked"
    await assert.rejects(trial(),/ERR_BOT_CANCELLED/)
    outcome="allowed"
    assert.equal((await trial()).status,"accepted")
    assert.deepEqual(choices,[0,0,1])
    assert.deepEqual(reviewed,["calculate","calculate"])
    assert.equal(leases,1)
    outcome="stop"
    const running=trial()
    await Promise.race([committing.promise,running])
    assert.equal(await call("project-bot-stop",member),false)
    assert.equal(await call("project-bot-stop",stop),true)
    await assert.rejects(running,/ERR_BOT_UNKNOWN/)
    assert.equal(releases,1)
    await assert.rejects(trial(),/ERR_BOT_UNKNOWN/)
    assert.equal(leases,1)
  }finally{
    win.emit("closed")
    await rm(scratch,{recursive:true,force:true})
  }
}
