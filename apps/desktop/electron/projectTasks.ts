import { app, BrowserWindow, dialog } from "electron"
import { createHash, randomBytes } from "node:crypto"
import { lstat, mkdir, open, readFile, writeFile } from "node:fs/promises"
import { basename, extname, join } from "node:path"
import { localLabels, type LocalInput, type ProjectState, type ReviewIntent,
  type PlanRow, type ProjectSource, type TaskDetail, type TaskRef, type TaskControl, type SessionWrite, type SessionKey, type Conversation } from "../projectTasks"
import {parseProjectPlan} from "../projectPlan"
import type {ProjectBridge} from "./projectCopy"
import {ProjectLoop, type LoopChannel} from "./projectLoop"

type Send = <T>(cmd:unknown)=>Promise<T>
type Register = (channel:string,fn:(value:any)=>Promise<unknown>)=>void
const key = ()=>randomBytes(16).toString("hex")
const sha = (s:string)=>createHash("sha256").update(s).digest("hex")
const valid = (s:unknown)=>typeof s==="string" && /^[0-9a-f]{32}$/.test(s)
const exact = (o:any,names:string[])=>o && typeof o==="object" && !Array.isArray(o) &&
  Object.keys(o).length===names.length && names.every(n=>Object.hasOwn(o,n))
const errors:Record<string,string> = {
  ERR_INPUT_INVALID:"请检查目标、文件名及正文。文件须为非空 UTF-8 文本。",
  ERR_PATCH_INVALID:"请选择两份内容不同的版本。过大的差异请分段处理。",
  ERR_RESULT_LIMIT:"结果过大，请缩小本次输入。",
  ERR_EXPORT_EXISTS:"未能写入副本。请使用其他新文件名，并检查目录写入权限。",
  ERR_SOURCE_STALE:"文件快照不可用，请移除附件后在当前项目重新选择。",
  ERR_SCOPE_INVALID:"无法核对本机项目或会话，已停止操作。请检查原资料库。",
  ERR_INVALID_REQUEST:"输入不符合要求，请检查后重试。",
  ERR_IDEMPOTENCY_CONFLICT:"这次提交已有记录，请先到任务中心核对。",
  ERR_ATTEMPT_LIMIT:"本次任务的执行预算已用完，请查看各次验收证据。",
  ERR_PLAN_BLOCKED:"这份计划已有执行记录，请到任务中心核对。不会重复执行。",
  ERR_LOOP_ACCOUNT:"无法开启多步执行。请在个人版中核对原计划的账号、授权和模型选择。",
  ERR_PLAN_LIMIT:"ChatGPT 套餐已达用量上限。已停止请求，不会改用其他计费方式。",
  ERR_LOOP_MODEL:"本轮未取得可用的 ChatGPT 决策，已停止。已发出的请求可能消耗套餐额度。",
  ERR_LOOP_INVALID:"本轮决策或工具结果未通过核对，已停止执行。",
  ERR_LOOP_TIMEOUT:"已达到本次授权的时间或轮数上限，执行停止。",
  ERR_APPROVAL_STALE:"确认已失效，请重新打开任务核对。",
  ERR_STORAGE_UNAVAILABLE:"本机任务库不可用，请检查磁盘空间和原资料库。",
}
function requireValid(condition:unknown,code="ERR_INVALID_REQUEST"):asserts condition {
  if(!condition)throw Error(code)
}
async function existing(path:string){
  try {return await lstat(path,{bigint:true})}
  catch(e:any){if(e.code!=="ENOENT")throw e}
}
async function identity(path:string){
  const st=await existing(path)
  if(!st)return undefined
  requireValid(st.isFile()&&!st.isSymbolicLink()&&st.nlink===1n,"ERR_SCOPE_INVALID")
  return String(st.dev)+"-"+String(st.ino)
}

// A new app-local owner is bound once, separately from the personal model vault.
// Neither an unbound database nor a lost active file may be adopted on a retry.
async function initialize(connect:(args:string[])=>Send):Promise<Send> {
  const dir=join(app.getPath("userData"),"project-tasks")
  await mkdir(dir,{recursive:true})
  requireValid((await lstat(dir)).isDirectory(),"ERR_SCOPE_INVALID")
  const db=join(dir,"tasks.sqlite3"), intent=join(dir,"owner"), active=join(dir,"binding")
  const file=await identity(db)
  const ready=await identity(active)
  for (const ext of ["-wal","-shm","-journal"]){
    if(await identity(db+ext))requireValid(file,"ERR_SCOPE_INVALID")
  }
  if(!await identity(intent)){
    requireValid(!file&&!ready,"ERR_SCOPE_INVALID")
    await writeFile(intent,key(),{flag:"wx",mode:0o600,flush:true})
  }
  const owner=await readFile(intent,"utf8")
  requireValid(valid(owner),"ERR_SCOPE_INVALID")
  if(ready)requireValid(file && (await readFile(active,"utf8"))===sha(owner+":"+file),"ERR_SCOPE_INVALID")
  const send=connect(["local-tasks",db])
  const hello=await send<{capability:string}>({op:"task_space_v1",owner,create:!ready})
  requireValid(hello.capability==="task_space_v1","ERR_SCOPE_INVALID")
  const bound=await identity(db)
  requireValid(bound && (!file||file===bound),"ERR_SCOPE_INVALID")
  const tag=sha(owner+":"+bound)
  if(!ready)await writeFile(active,tag,{flag:"wx",mode:0o600,flush:true})
  requireValid((await readFile(active,"utf8"))===tag,"ERR_SCOPE_INVALID")
  return async <T>(cmd:unknown)=>{
    requireValid(await identity(db)===bound && (await readFile(active,"utf8"))===tag &&
      (await readFile(intent,"utf8"))===owner,"ERR_SCOPE_INVALID")
    return send<T>(cmd)
  }
}

export function registerProjectTasks(win:BrowserWindow,handle:Register,connect:(args:string[])=>Send):ProjectBridge{
  let init:Promise<Send>|undefined
  const send=async<T>(cmd:unknown)=> (await (init??=initialize(connect)))<T>(cmd)
  const list=()=>send<ProjectState>({op:"space.list"})
  let epoch=0,busy=false
  let loop:ProjectLoop|undefined,loopChannel:LoopChannel|undefined
  const drafts=new Map<string,string>()
  const holds=new Map<string,string>()
  // The renderer can reorder or remove selected versions, never supply file bytes.
  const selected=new Map<string,{space:string;action:string;plan?:string;name:string;text:string}>()
  const confirmedPlans=new Set<string>()
  let active:SessionKey|undefined
  function release(){
    active=undefined
    drafts.clear()
    for(const [id,file] of selected)if(!file.plan||file.plan.startsWith("session:"))selected.delete(id)
  }
  const reset=()=>{epoch++;loop?.stop();release();selected.clear();holds.clear()}
  win.webContents.on("did-start-navigation",(_e,_url,_same,main)=>{if(main)reset()})
  win.webContents.on("render-process-gone",reset)
  win.once("closed",reset)
  app.once("before-quit",()=>loop?.stop())
  const live=(version:number)=>version===epoch&&!win.isDestroyed()&&!win.contentView.children.length
  const bind=(channel:string,exclusive:boolean,fn:(value:any,v:number)=>Promise<unknown>)=>{
    handle("project-"+channel,async input=>{
      const v=epoch
      if(!live(v)||(exclusive&&busy))throw Error("请先完成当前操作。")
      if(exclusive)busy=true
      try{
        const value=await fn(input,v)
        requireValid(live(v),"ERR_APPROVAL_STALE")
        return value
      }catch(e){
        const code=e instanceof Error?e.message:""
        throw Error(Object.hasOwn(errors,code)?errors[code]:"未能核实操作结果，请重开应用查看任务中心。")
      }finally{if(exclusive)busy=false}
    })
  }
  async function confirm(version:number,title:string,message:string,detail:string,action:string){
    const until=performance.now()+120000
    requireValid(live(version),"ERR_APPROVAL_STALE")
    const answer=await dialog.showMessageBox(win,{title,message,detail,type:"question",
      buttons:["取消",action],defaultId:0,cancelId:0,noLink:true})
    requireValid(live(version)&&performance.now()<until,"ERR_APPROVAL_STALE")
    return answer.response===1
  }
  function verifyTask(task:TaskDetail,ref:TaskRef){
    requireValid(task.space===ref.space&&task.id===ref.id&&valid(task.session)&&
      (task.state!=="completed"||!task.filename&&!task.hash||sha(task.output)===task.hash),"ERR_SCOPE_INVALID")
  }
  async function detail(ref:TaskRef) {
    requireValid(valid(ref?.id)&&valid(ref.space))
    const task=await send<TaskDetail>({op:"task.detail",space:ref.space,id:ref.id})
    verifyTask(task,ref)
    return task
  }
  bind("list",false,async input=>{requireValid(input===undefined);return list()})
  bind("files",false,async input=>{requireValid(input===undefined);return send({op:"task.files"})})
  bind("create",true,async(name,v)=>{
    requireValid(typeof name==="string"&&name.trim()&&[...name].length<=64&&!/[\p{Cc}\p{Cf}]/u.test(name))
    if(!await confirm(v,"新建项目",name.trim(),"在本机创建独立的项目和首个会话。不会授权目录或联网。","创建项目"))return null
    return send({op:"space.create",id:key(),name:name.trim()})
  })
  async function pick(space:string,action:string,v:number,plan?:string){
    requireValid(live(v)&&["report","patch","review"].includes(action))
    const title=plan?.startsWith("loop:")?"为多步执行选择文本 · 授权后仅反馈统计值":"选择本次任务的文本快照"
    const selection=await dialog.showOpenDialog(win,{title,properties:["openFile","multiSelections"]})
    if(selection.canceled)return []
    requireValid(live(v)&&selection.filePaths.length<=8,"ERR_INPUT_INVALID")
    const files=await Promise.all(selection.filePaths.map(async path=>{
      const stat=await lstat(path)
      requireValid(stat.isFile()&&stat.size<=131072,"ERR_INPUT_INVALID")
      const f=await open(path,"r")
      try{
        const actual=await f.stat()
        requireValid(actual.isFile()&&stat.dev===actual.dev&&stat.ino===actual.ino&&stat.size===actual.size,"ERR_INPUT_INVALID")
        const data=Buffer.alloc(actual.size+1)
        const bytes=(await f.read(data,0,data.length,0)).bytesRead
        requireValid(bytes===actual.size,"ERR_INPUT_INVALID")
        let text=""
        try{text=new TextDecoder("utf-8",{fatal:true}).decode(data.subarray(0,bytes))}
        catch{throw Error("ERR_INPUT_INVALID")}
        requireValid(text.trim()&&!text.includes("\0"),"ERR_INPUT_INVALID")
        return {name:basename(path),text}
      }finally{await f.close()}
    }))
    requireValid(live(v),"ERR_APPROVAL_STALE")
    return issue(files,space,action,plan)
  }
  function issue(files:{name:string;text:string}[],space:string,action:string,plan?:string){
    return files.map(file=>{
      if(selected.size>=128)selected.delete(selected.keys().next().value!)
      const snapshot=key()
      selected.set(snapshot,{...file,space,action,plan})
      return {name:file.name,snapshot}
    })
  }
  function resolveSources(sources:ProjectSource[],space:string,action:string,plan?:string){
    requireValid(Array.isArray(sources)&&sources.length<=8)
    return sources.map(s=>{
      requireValid(exact(s,["name","snapshot"])&&valid(s.snapshot))
      const picked=selected.get(s.snapshot)
      requireValid(picked&&picked.space===space&&picked.action===action&&picked.name===s.name&&
        picked.plan===plan,"ERR_SOURCE_STALE")
      return {name:picked.name,text:picked.text}
    })
  }
  const same=(space:string,id:string)=>active?.space===space&&active.id===id
  const sessionScope=(id:string)=>"session:"+id
  const refOK=(ref:SessionKey)=>exact(ref,["space","id"])&&valid(ref.space)&&valid(ref.id)
  const pageOK=(n:number|null)=>n===null||Number.isSafeInteger(n)&&n>0
  bind("sessions",false,async input=>{
    requireValid(exact(input,["space","archived","before"])&&(input.space===null||valid(input.space))&&
      typeof input.archived==="boolean"&&pageOK(input.before))
    return send({op:"session.list",...input})
  })
  bind("release-session",true,async input=>{requireValid(input===undefined);release()})
  bind("open-session",true,async(input,v)=>{
    requireValid(exact(input,["ref","before"])&&refOK(input.ref)&&pageOK(input.before))
    const {space,id}=input.ref
    requireValid(input.before===null||same(space,id),"ERR_SCOPE_INVALID")
    type Stored=Omit<Conversation,"draft">&{draft:Omit<Conversation["draft"],"sources">&{sources:{name:string;text:string}[]}}
    const data=await send<Stored>({op:"session.open",space,id,before:input.before})
    requireValid(live(v)&&data.space===space&&data.id===id,"ERR_SCOPE_INVALID")
    // Only the active session can mint new, purpose-bound handles. Never send snapshot bodies.
    if(input.before===null){release();active={space,id}}
    const {goal,model,kind,sources}=data.draft
    return {...data,draft:{goal,model,kind,sources:input.before===null?issue(sources,space,kind,sessionScope(id)):[]}}
  })
  bind("save-session",true,async(input:SessionWrite,v)=>{
    requireValid(exact(input,["space","id","generation","goal","model","kind","sources","message"])&&
      valid(input.space)&&valid(input.id)&&Number.isSafeInteger(input.generation)&&input.generation>=0&&
      typeof input.goal==="string"&&input.goal.length<=32768&&typeof input.kind==="string"&&
      (input.message===null||(exact(input.message,["goal","response","edit"])||
        exact(input.message,["goal","response","edit","separate"])&&input.message.edit===true&&input.message.separate===true)&&
        typeof input.message.goal==="string"&&input.message.goal.length<=32768&&
        typeof input.message.response==="string"&&input.message.response.length<=2048&&typeof input.message.edit==="boolean"))
    requireValid(same(input.space,input.id)||!active&&input.generation===0,"ERR_SCOPE_INVALID")
    const sources=resolveSources(input.sources,input.space,input.kind,sessionScope(input.id))
    const version=await send<number>({op:"session.save",input:{...input,sources}})
    requireValid(live(v)&&version===input.generation+1,"ERR_APPROVAL_STALE")
    active={space:input.space,id:input.id}
    return version
  })
  bind("archive-session",true,async input=>{
    requireValid(exact(input,["ref","generation","archived"])&&refOK(input.ref)&&
      Number.isSafeInteger(input.generation)&&typeof input.archived==="boolean")
    const {ref,generation,archived}=input
    const result=await send({op:"session.archive",...ref,generation,archived})
    if(same(ref.space,ref.id))release()
    return result
  })
  bind("sources",true,async(input,v)=>{
    requireValid(exact(input,["space","action","session"])&&valid(input.space))
    const {space,action,session}=input
    if(session!==undefined)requireValid(valid(session)&&(!active||same(space,session)),"ERR_SCOPE_INVALID")
    requireValid((await list()).spaces.some(s=>s.id===space),"ERR_SCOPE_INVALID")
    return pick(space,action,v,session?sessionScope(session):undefined)
  })
  async function savedPlan(ref:TaskRef){
    requireValid(exact(ref,["id","space"])&&valid(ref.id)&&valid(ref.space))
    const state=await list()
    const plan=state.plans.find(p=>p.id===ref.id&&p.space===ref.space)
    requireValid(ref.space===state.home&&plan&&sha(plan.answer)===plan.hash,"ERR_SCOPE_INVALID")
    const parsed=parseProjectPlan(plan.answer)
    requireValid(parsed&&parsed.action===plan.action&&parsed.title===plan.title,"ERR_SCOPE_INVALID")
    return {plan,items:parsed.items}
  }
  bind("plan-sources",true,async(ref,v)=>{
    const {plan}=await savedPlan(ref)
    requireValid(!plan.delivered&&!plan.blocked&&!confirmedPlans.has(plan.id),"ERR_PLAN_BLOCKED")
    return pick(plan.space,plan.action,v,plan.id)
  })
  bind("loop-sources",true,async(ref,v)=>{
    const {plan}=await savedPlan(ref)
    requireValid(!plan.delivered&&!plan.blocked&&!confirmedPlans.has(plan.id),"ERR_PLAN_BLOCKED")
    return pick(plan.space,plan.action,v,"loop:"+plan.id)
  })
  function activeLoop(ref:TaskRef){
    requireValid(exact(ref,["id","space"])&&valid(ref.id)&&valid(ref.space))
    return loop?.id===ref.id&&loop.space===ref.space?loop:undefined
  }
  bind("loop-status",false,async ref=>activeLoop(ref)?.status()??null)
  bind("loop-hold",false,async input=>{
    requireValid(exact(input,["ref","paused"])&&typeof input.paused==="boolean")
    const current=activeLoop(input.ref)
    if(!current||!input.paused&&current.status().stage!=="paused")return false
    if(input.paused&&!current.hold(true))return false
    try{
      await send({op:"loop.mark",...input.ref,stage:input.paused?"pause":"resume"})
      return input.paused||current.hold(false)
    }catch(error){
      current.stop()
      throw error
    }
  })
  bind("loop-stop",false,async ref=>activeLoop(ref)?.stop()??false)
  bind("loop-run",true,async(value,v)=>{
    requireValid(exact(value,["ref","sources"])&&Array.isArray(value.sources))
    requireValid(exact(value.ref,["id","space"])&&valid(value.ref.id)&&valid(value.ref.space))
    const foreground=()=>live(v)&&win.isVisible()&&win.isFocused()&&win.isEnabled()
    loop=new ProjectLoop(value.ref.id,value.ref.space)
    try{
      const {plan}=await savedPlan(value.ref)
      if(plan.delivered)return detail(value.ref)
      if(loop.status().stage==="stopping")return null
      requireValid(!plan.blocked&&!confirmedPlans.has(plan.id),"ERR_PLAN_BLOCKED")
      const sources=resolveSources(value.sources,plan.space,plan.action,"loop:"+plan.id)
      requireValid(new Set(value.sources.map((s:ProjectSource)=>s.snapshot)).size===sources.length)
      requireValid(loopChannel,"ERR_LOOP_ACCOUNT")
      const {criterion}=await send<{criterion:string}>({op:"plan.preview",...value.ref,sources})
      if(loop.status().stage==="stopping")return null
      requireValid(foreground(),"ERR_APPROVAL_STALE")
      return await loop.run(plan,sources,loopChannel,send,
        summary=>confirm(v,"Centaurus · 多步自主执行","允许 ChatGPT 根据每一步结果继续？",
          summary+"\n\n"+criterion+" 核验前可修订候选，合并相同正文时保留全部来源对应关系。","允许本次执行"),
        foreground,()=>{
          confirmedPlans.add(plan.id)
          for(const s of value.sources)selected.delete(s.snapshot)
        })
    }catch(error){
      if(loop.status().stage==="saving"&&live(v)){
        const current=await savedPlan(value.ref)
        if(current.plan.delivered)return detail(value.ref)
      }
      throw error
    }finally{loop=undefined}
  })
  bind("plan-run",true,async(value,v)=>{
    requireValid(exact(value,["ref","sources"])&&Array.isArray(value.sources))
    const {plan,items}=await savedPlan(value.ref)
    if(plan.delivered)return detail(value.ref)
    requireValid(!plan.blocked&&!confirmedPlans.has(plan.id),"ERR_PLAN_BLOCKED")
    const sources=resolveSources(value.sources,plan.space,plan.action,plan.id)
    const input={id:plan.id,space:plan.space,sources}
    const {digest,criterion}=await send<{digest:string;criterion:string}>({op:"plan.preview",...input})
    const names=sources.map((s,i)=>(i+1)+". "+s.name+"  ·  "+sha(s.text).slice(0,12)).join("\n")
    const summary=[plan.goal,criterion,items?.join("\n"),names,
      "本机执行一次，保存输入快照和成果。不写回原文件，不再请求 ChatGPT。",
      "计划 SHA-256  "+plan.hash].filter(Boolean).join("\n\n")
    if(!await confirm(v,"Centaurus · 授权本机工具","个人项目 · "+localLabels[plan.action],summary,"仅执行这一次"))return null
    confirmedPlans.add(plan.id)
    try{
      const task=await send<TaskDetail>({op:"plan.submit",...input,digest})
      requireValid(task.id===plan.id&&task.space===plan.space&&task.plan?.hash===plan.hash&&
        sha(task.output)===task.hash,"ERR_SCOPE_INVALID")
      return task
    }catch(error){
      // A missing reply is never grounds for issuing a second dispatch.
      const current=await savedPlan(value.ref)
      if(current.plan.delivered)return detail(value.ref)
      if(current.plan.blocked)throw Error("ERR_PLAN_BLOCKED")
      throw error
    }
  })
  bind("draft",true,async input=>{
    requireValid(input===undefined)
    if(drafts.size>=128)drafts.delete(drafts.keys().next().value!)
    const ticket=key()
    drafts.set(ticket,"")
    return ticket
  })
  // Only the main process issues operation keys and approves local work. A
  // missing reply is reconciled by reading the original key, never re-running.
  async function control(input:Omit<TaskControl,"action">&{action:TaskControl["action"]|"recover"},v:number){
    const {space,id,revision,action,goal}=input
    const ref={space,id}
    const token=key(),binding=space+"/"+id
    const hold=holds.get(binding)
    requireValid(live(v),"ERR_APPROVAL_STALE")
    const request={...ref,revision,action,op_key:token,goal,hold:action==="link"?undefined:hold}
    let task:TaskDetail
    try{task=await send<TaskDetail>({op:"task.control",input:request})}
    catch(error){
      // The daemon matches the full request fingerprint, including the edit lease.
      const receipt=await send<TaskDetail|null>({op:"task.receipt",input:request}).catch(()=>null)
      if(!receipt)throw error
      task=receipt
    }
    verifyTask(task,ref)
    if(action==="pause")holds.set(binding,token)
    if(action==="resume"||action==="recover"||action==="amend")holds.delete(binding)
    return task
  }
  async function dispatch(task:TaskDetail,v:number){
    verifyTask(task,task)
    if(task.state!=="queued"||task.paused)return task
    return control({space:task.space,id:task.id,revision:task.revision,action:"advance"},v)
  }
  bind("control",true,async(input:TaskControl,v)=>{
    const hasGoal=input?.action==="amend"||input?.action==="link"
    requireValid(exact(input,["space","id","revision","action",...(hasGoal?["goal"]:[])])&&
      ["pause","resume","stop","advance","amend","link"].includes(input.action)&&Number.isSafeInteger(input.revision))
    const {space,id,action,goal}=input
    const task=await detail({space,id})
    requireValid(task.revision===input.revision&&task.state!=="needs_review","ERR_APPROVAL_STALE")
    if(action==="link"){
      requireValid(valid(goal),"ERR_SCOPE_INVALID")
      if(!await confirm(v,"引用任务",task.goal,"仅在所选同项目会话中添加引用，保留原任务和原验收。","添加引用"))return null
    }else if(action==="amend"||action==="advance"){
      if(action==="amend")requireValid(typeof goal==="string"&&!!goal.trim()&&[...goal].length<=500)
      requireValid(task.managed===1&&task.outcome==="pending","ERR_APPROVAL_STALE")
      const files=task.sources.map(s=>s.name+" · "+s.hash.slice(0,12))
      const summary=[goal??task.goal,...files,"仅在本机执行，保留旧证据，共用原任务预算。不会向模型发送内容。"].join("\n")
      if(!await confirm(v,"任务预览",localLabels[task.action],summary,"确认执行"))return null
    }else if(action==="stop"){
      if(!await confirm(v,"停止任务",task.goal,"保留已有记录，停止尚未执行的工作。","停止任务"))return null
    }else if(action==="resume"&&!holds.has(space+"/"+id)){
      if(!await confirm(v,"解除暂停",task.goal,"仅解除上次编辑留下的暂停，不会自动重发。","解除暂停"))return null
      return control({...input,action:"recover"},v)
    }
    const result=await control(input,v)
    return action==="amend"?dispatch(result,v):result
  })
  bind("run",true,async(value,v)=>{
    requireValid(exact(value,["ticket","input"])&&drafts.has(value.ticket),"ERR_APPROVAL_STALE")
    const d:LocalInput=value.input
    requireValid(exact(d,["space","action","goal","sources","session","generation"])&&valid(d.space)&&typeof d.action==="string"&&
      Object.hasOwn(localLabels,d.action)&&typeof d.goal==="string"&&d.goal.length<=1000)
    requireValid(valid(d.session)&&same(d.space,d.session)&&Number.isSafeInteger(d.generation)&&d.generation>0,"ERR_SCOPE_INVALID")
    const sources=resolveSources(d.sources,d.space,d.action,sessionScope(d.session))
    const state=await list()
    const space=state.spaces.find(s=>s.id===d.space)
    requireValid(space,"ERR_SCOPE_INVALID")
    const mode=d.action==="review"||d.action==="patch"?"coding":"work"
    const draft={...d,sources,id:value.ticket,mode,revision:space.revision}
    // A completed turn advances the generation. Reconcile a lost reply without re-previewing it.
    if(drafts.get(value.ticket)){
      const saved=await detail({id:value.ticket,space:space.id})
      requireValid(saved.session===d.session&&saved.action===d.action&&saved.goal===d.goal&&
        saved.sources.length===sources.length&&saved.sources.every((s,i)=>s.name===sources[i].name&&s.hash===sha(sources[i].text)),
        "ERR_IDEMPOTENCY_CONFLICT")
      return saved
    }
    const {digest,criterion}=await send<{digest:string;criterion:string}>({op:"task.mode.preview",draft})
    requireValid(drafts.get(value.ticket)==="","ERR_APPROVAL_STALE")
    const names=sources.map((s,i)=>(i+1)+". "+s.name+"  ·  "+sha(s.text).slice(0,12)).join("\n")
    const summary=[d.goal,criterion,names,"仅在本机处理，保存输入快照和成果。不会向模型发送内容。"].filter(Boolean).join("\n\n")
    if(!await confirm(v,"任务预览",space.name+" · "+localLabels[d.action],summary,"确认执行"))return null
    drafts.set(value.ticket,digest)
    const ref={space:d.space,id:value.ticket}
    let task:TaskDetail
    try{task=await send<TaskDetail>({op:"task.mode.submit",draft,digest})}
    catch(error){
      const saved=await detail(ref).catch(()=>null)
      if(!saved||saved.session!==d.session||saved.action!==d.action||saved.goal!==d.goal)throw error
      return saved
    }
    verifyTask(task,ref)
    requireValid(task.session===d.session,"ERR_SCOPE_INVALID")
    return dispatch(task,v)
  })
  bind("detail",false,async ref=>{requireValid(exact(ref,["space","id"]));return detail(ref)})
  bind("review",true,async(ref:ReviewIntent,v)=>{
    requireValid(exact(ref,["space","id","hash","revision","decision"])&&["accept","reject"].includes(ref.decision))
    const current=await detail(ref)
    requireValid(current.state==="completed"&&!current.paused&&current.revision===ref.revision&&current.hash===ref.hash&&current.outcome==="pending","ERR_APPROVAL_STALE")
    const project=(await list()).spaces.find(s=>s.id===ref.space)
    requireValid(project,"ERR_SCOPE_INVALID")
    const accept=ref.decision==="accept",action=accept?"验收通过":"不采用"
    if(!await confirm(v,"任务验收",action+" · "+project.name,
      [current.goal,current.criterion,current.evidence,current.filename+"\nSHA-256  "+current.hash].join("\n\n"),action))return null
    return send({op:"task.review",space:ref.space,id:ref.id,revision:ref.revision,hash:ref.hash,accept})
  })
  bind("export",true,async(ref,v)=>{
    requireValid(exact(ref,["space","id"]))
    const task=await detail(ref)
    requireValid(task.state==="completed"&&task.filename&&task.hash,"ERR_SCOPE_INVALID")
    const ext=extname(task.filename)
    requireValid([".md",".patch"].includes(ext)&&basename(task.filename)===task.filename)
    const path=await dialog.showSaveDialog(win,{title:"导出成果副本",defaultPath:task.filename,filters:[{name:"纯文本成果",extensions:[ext.slice(1)]}]})
    if(!path.filePath||path.canceled)return false
    requireValid(live(v)&&extname(path.filePath).toLowerCase()===ext)
    await writeFile(path.filePath,task.output,{flag:"wx"}).catch(()=>{throw Error("ERR_EXPORT_EXISTS")})
    return true
  })
  // This object stays in the main process. Only the authenticated personal
  // window can initiate a copy. It cannot supply a project or task key.
  return {
    bindLoop:channel=>{requireValid(!loopChannel);loopChannel=channel},
    home:async()=>{
      requireValid(!busy,"ERR_APPROVAL_STALE")
      return (await list()).home
    },
    save:async(home,plan,active)=>{
      requireValid(!busy&&active(),"ERR_APPROVAL_STALE")
      busy=true
      try{
        const state=await list()
        requireValid(valid(home)&&state.home===home&&active(),"ERR_SCOPE_INVALID")
        return await send<PlanRow>({op:"plan.save",plan})
      }finally{busy=false}
    },
  }
}
