import { app, BrowserWindow, dialog } from "electron"
import { createHash, randomBytes } from "node:crypto"
import { lstat, mkdir, readFile, writeFile } from "node:fs/promises"
import { basename, extname, isAbsolute, join } from "node:path"
import { localLabels, type LocalInput, type ProjectState, type ReviewIntent,
  type PlanRow, type ProjectSource, type TaskDetail, type TaskRef, type TaskControl, type SessionWrite, type SessionKey, type Conversation } from "../../shared/projectTasks"
import {parseProjectPlan} from "../../shared/projectPlan"
import {isLearnCommand} from "../../shared/learning"
import type {MemberChannel,ProjectBridge} from "../tasks/projectCopy"
import { chooseKnowledge,recall } from "../native/library"
import {canRetireSuperseded,matchesPlan} from "../../shared/knowledgePolicy"
import {ProjectLoop, prepareLoopExit, type LoopChannel} from "../tasks/projectLoop"
import {documentLimit,FileImportError,isDocument,parseDocument,saveParsedDocument} from "../native/documents"
import {bounded,identity as fileIdentity,safeName} from "../security/staticFiles"
import {projectExtensions,routeNotes} from "../extensions/projectExtensions"
import type {OutcomeBinding,OutcomeDetail,ReuseInput} from "../../shared/outcomes"
import type {PersonalMemory,Routing} from "../../shared/projectTasks"
import {dispatchController,DispatchNotSent,type NativeGate} from "../tasks/dispatch"
import {consoleReader,supportsConsole} from "../tasks/agentConsole"
import {centerReader} from "../tasks/taskCenter"
import {botHost} from "../tasks/botHost"
import {learningHost} from "../tasks/learningHost"
import {exchangeTemplate} from "../tasks/roleTemplate"
import {methodDiff} from "../tasks/methodDiff"
import {learningJournal} from "../security/learningPending"
import {text as botText,uiLocale as botLanguage} from "../../shared/uiLocale"
import {botJournal} from "../security/pendingOperation"
declare const __BOTS__:boolean
declare const __LEARNING__:boolean
const builtLearning=typeof __LEARNING__!=="undefined"&&__LEARNING__
const builtBots=typeof __BOTS__!=="undefined"&&__BOTS__&&typeof __TASK_CENTER__!=="undefined"&&__TASK_CENTER__
declare const __TASK_CENTER__:boolean
declare const __LAUNCH__:boolean
import {runtimeReviewSeal} from "../tasks/runtimeReview"
import {historyPage,historyQuery} from "../tasks/history"
import {quoteBlock,type AttachmentRequest,type Execution,type ExecutionTarget,type ImportedFiles,type Excerpt} from "../../shared/conversation"
import {contextJournal,pendingJournal,type ContextJournal,type PendingJournal,type DPAPI,type Client} from "../security/pendingOperation"
import {privateMarks} from "../security/privateMarks"
import {directoryHost} from "../extensions/directoryHost"
import {directoryGateway,directoryMode,type DirectoryMode} from "../extensions/directoryGateway"

import {watchPage,type Watermark} from "../tasks/consoleWatch"
import type {Subscription} from "../runtime/daemonFrames"

type Send = <T>(cmd:unknown,subscription?:Subscription)=>Promise<T>
type Register = (channel:string,fn:(value:any)=>Promise<unknown>)=>void
type Picked = {name:string;text:string;original?:{bytes:Buffer;mime:string;imported?:number}}
const key = ()=>randomBytes(16).toString("hex")
const sha = (s:string)=>createHash("sha256").update(s).digest("hex")
const valid = (s:unknown)=>typeof s==="string" && /^[0-9a-f]{32}$/.test(s)
const exact = (o:any,names:string[])=>o && typeof o==="object" && !Array.isArray(o) &&
  Object.keys(o).length===names.length && names.every(n=>Object.hasOwn(o,n))
const errors:Record<string,string> = {
  ERR_DIRECTORY_ROOT:"无法确认该本机目录，或已绑定此位置。最多可添加 8 个项目目录。",
  ERR_DIRECTORY_LIMIT:"目录内容超过只读检查上限。",
  ERR_DIRECTORY_BUSY:"目录正在刷新，请稍后再试。",
  ERR_PACKAGE_PRIVATE:"文件含路径、凭据或私有信息，请另做可分享版本。",
  ERR_PACKAGE_FORMAT:"请核对包标识、版本、声明字段及文件类型。标识使用小写英文字母或数字开头。",
  ERR_PACKAGE_PLUGIN:"请选择独立的可编辑插件源包，不能修改已安装目录。",
  ERR_PACKAGE_CUSTOM:"这里是扩展发现目录。请改选独立导出位置，或明确选择用户级或项目级保存。",
  ERR_PACKAGE_MISSING:"缺少引用文件，或无法验证可分发的完整依赖。自包含仅支持明确写明「依赖：无」的纯说明技能。",
  ERR_PACKAGE_EXISTS:"同名条目已存在，请改名或更换位置。原件未覆盖。",
  ERR_PACKAGE_LIMIT:"包文件数量、大小或草稿数量超过上限。",
  ERR_PACKAGE_WRITE:"无法新建完整包，请核对目录写入权限和空间。",
  ERR_DISPATCH_HELD:"任务已暂停，请先核对派发状态。",
  ERR_RUN_RELEASED:"原执行端已断开，请核对任务后重新接管。",
  ERR_DISPATCH_UNKNOWN:"上次操作结果不明。请刷新任务进度，点击「重新核对」查看原操作。",
  ERR_POSTER_TITLE:"请用「海报」加 1 至 12 字的标题。",
  ERR_POSTER_SOURCES:"海报仅支持文本快照，副标题含分隔符最多 35 字。",
  ERR_EXECUTOR_UNAVAILABLE:"当前项目缺少相应的技能或插件。模型任务请使用 ChatGPT 独立入口，资料不会自动发送。",
  ERR_WORKERS_BUSY:"本机任务执行槽已满，任务仍在排队。请稍后继续执行。",
  ERR_PROJECT_RULE:"项目强制规则未满足。请核对必含文字或模型限制。",
  ERR_VERIFICATION_REQUIRED:"请在项目规则设置 JS 或 TS 行为用例。兼容性任务需要保留旧行为和验证新行为的用例。",
  ERR_VERIFIER_UNAVAILABLE:"隔离验证器不可用，尚未验证任务结果。",
  ERR_CASE_FAILED:"编译或行为用例未通过。不会交付未经验证的变更说明。",
  ERR_REVIEW_INVALID:"本机模型未按要求列明验收条件或逐项复核，已停止交付。",
  ERR_REVIEW_EXHAUSTED:"返工次数已用完。请查看最后一轮复核意见。",
  ERR_REVIEW_FAILED:"本机模型复核未通过。请核对输入和任务要求。",
  ERR_SUBMISSIONS_DISABLED:"当前项目已暂停新派发，仍可查看记录和核对结果。",
  ERR_INPUT_INVALID:"请检查目标、文件名及正文。文件须为非空 UTF-8 文本。",
  ERR_ATTACH_FILE:"请选择本机可读的普通文件。无法添加文件夹、链接、空文件或超限文件。",
  ERR_ATTACH_LIMIT:"附件数量超限。版本比对最多 2 份，其他任务最多 8 份，已选附件计入上限。",
  ERR_ATTACH_BOARD:"画布或资料已变化，请核对资料库和当前画布后重试。",
  ERR_EXCERPT_STALE:"引用内容或访问权限已变化，请移除后重新选择。",
  ERR_QUOTE_CANCEL:"已取消发送，草稿和引用已保留。",
  ERR_PATCH_INVALID:"请选择两份内容不同的版本。过大的差异请分段处理。",
  ERR_RESULT_LIMIT:"结果过大，请缩小本次输入。",
  ERR_EXPORT_EXISTS:"未能写入副本。请使用其他新文件名，并检查目录写入权限。",
  ERR_SOURCE_STALE:"文件快照不可用，请移除附件后在当前项目重新选择。",
  ERR_DOCUMENT_FORMAT:"请选用未加密、可读取文字的 Word、Excel、PDF、CSV 或文本文件。也可在资料库直接导入并查看解析结果。",
  ERR_DOCUMENT_SIZE:"任务附件提取后最多 128 KiB。请到资料库直接导入较大的文档。",
  ERR_DOCUMENT_NAME:"请缩短文件名，只用中英文、数字、空格和 ._()-+，或到资料库直接导入文档。",
  ERR_DOCUMENT_ORIGINAL:"需要本次选择的文档原件。请移除旧附件，重新添加文本、Word、Excel、CSV 或 PDF。",
  ERR_DOCUMENT_IMPORT:"未能保存全部原件，已成功导入的文件可在资料库查看。请核对后重试。",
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
  ERR_REVISION_CONFLICT:"内容已更新，请重新打开页面，核对最新内容后再保存。",
  ERR_STORAGE_UNAVAILABLE:"本机任务库不可用，请检查磁盘空间和原资料库。",
}
function requireValid(condition:unknown,code="ERR_INVALID_REQUEST"):asserts condition {
  if(!condition)throw Error(code)
}
const personalFields=["revision","verbosity","format","items"]
function checkPersonalMemory({revision,verbosity,format,items}:PersonalMemory){
  requireValid(Number.isSafeInteger(revision)&&revision>=0&&
    [null,"concise","detailed"].includes(verbosity)&&[null,"list","report","code"].includes(format)&&
    Array.isArray(items)&&items.length<=32&&Object.keys(items).length===items.length)
  const ids=new Set<string>()
  for(const item of items){
    requireValid(exact(item,["id","text"])&&valid(item.id)&&!ids.has(item.id)&&
      typeof item.text==="string"&&item.text.length<=480&&!/[\p{Cc}\p{Cs}]/u.test(item.text)&&
      item.text.trim().length>0&&[...item.text.trim()].length<=240)
    ids.add(item.id)
  }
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
type Attached = {space:string;session:string;id:string}
type Hello={capability:string;capabilities?:string[];active?:Attached|null;pending_root?:string;bot_workspace?:string;bot_actions?:string[];
  learning_workspace?:string;learning_actions?:string[]}&Partial<Client>
type BoundSend=<T>(cmd:unknown,subscription?:Subscription,current?:()=>boolean)=>Promise<T>
async function initialize(send:Send,resume:(run:Attached)=>void,negotiated:(hello:Hello,tag:string)=>void):Promise<BoundSend> {
  const dir=join(app.getPath("userData"),"project-tasks")
  if(process.platform==="win32"){
    const prepared=await send<{ready:boolean}>({op:"profile.prepare"})
    requireValid(prepared.ready===true,"ERR_SCOPE_INVALID")
  }else await mkdir(dir,{recursive:true})
  requireValid((await lstat(dir)).isDirectory(),"ERR_SCOPE_INVALID")
  const db=join(dir,"tasks.sqlite3"), intent=join(dir,"owner"), active=join(dir,"binding")
  const file=await identity(db)
  const ready=await identity(active)
  for (const ext of ["-wal","-shm","-journal"]){
    if(await identity(db+ext))requireValid(file,"ERR_SCOPE_INVALID")
  }
  if(process.platform==="win32") requireValid(file&&ready&&await identity(intent),"ERR_SCOPE_INVALID")
  else if(!await identity(intent)){
    requireValid(!file&&!ready,"ERR_SCOPE_INVALID")
    await writeFile(intent,key(),{flag:"wx",mode:0o600,flush:true})
  }
  const owner=await readFile(intent,"utf8")
  requireValid(valid(owner),"ERR_SCOPE_INVALID")
  if(ready)requireValid(file && (await readFile(active,"utf8"))===sha(owner+":"+file),"ERR_SCOPE_INVALID")
  const hello=await send<Hello>({op:"task_space_v1",owner,create:!ready,...(builtBots&&{bots:true}),...(builtLearning&&{learning:true})})
  requireValid(hello.capability==="task_space_v1","ERR_SCOPE_INVALID")
  const bound=await identity(db)
  requireValid(bound && (!file||file===bound),"ERR_SCOPE_INVALID")
  const tag=sha(owner+":"+bound)
  if(process.platform!=="win32"&&!ready)await writeFile(active,tag,{flag:"wx",mode:0o600,flush:true})
  requireValid((await readFile(active,"utf8"))===tag,"ERR_SCOPE_INVALID")
  if(hello.active){
    const run=hello.active
    requireValid(ready&&exact(run,["space","session","id"])&&valid(run.space)&&valid(run.session)&&valid(run.id),"ERR_SCOPE_INVALID")
    resume(run)
  }
  negotiated(hello,tag)
  // Only a subscription acknowledged on this exact transport may be
  // retired after a binding change. Never forward renderer-supplied frames.
  const subscriptions=new Set<string>()
  const verifyBinding=async()=>requireValid(await identity(db)===bound && (await readFile(active,"utf8"))===tag &&
      (await readFile(intent,"utf8"))===owner,"ERR_SCOPE_INVALID")
  return async <T>(cmd:unknown,subscription?:Subscription,current?:()=>boolean)=>{
    const operation=cmd as {op:string;subscription?:string}
    if(operation.op==="console.unsubscribe"){
      const id=operation.subscription
      requireValid(typeof id==="string"&&subscriptions.delete(id),"ERR_SCOPE_INVALID")
      return send<T>({op:"console.unsubscribe",subscription:id})
    }
    try{
      await verifyBinding()
      if(current)requireValid(current(),"ERR_APPROVAL_STALE")
    }catch(error){
      if(["dispatch.hold","dispatch.release"].includes((cmd as {op:string}).op))throw new DispatchNotSent()
      throw error
    }
    const response=await send<T>(cmd,subscription)
    if(/^(console\.|session\.|dispatch\.|directory\.|bot\.|operation\.get$|plan\.permission$)/.test(operation.op)||
      operation.op==="space.page"||operation.op==="space.create"||operation.op==="context.command"){
      try{await verifyBinding()}catch(error){
        if(subscription)void send({op:"console.unsubscribe",subscription:(response as {subscription:string}).subscription}).catch(()=>{})
        throw error
      }
    }
    if(subscription&&operation.op==="console.subscribe"){
      const id=(response as {subscription:string}).subscription
      requireValid(typeof id==="string","ERR_SCOPE_INVALID")
      subscriptions.add(id)
    }
    return response
  }
}

export function registerProjectTasks(win:BrowserWindow,handle:Register,tasks:Send,studio?:Send,closed?:Promise<void>,
  importSelection?:(paths:string[],space?:string)=>Promise<ImportedFiles>,
  execution?:{releaseRuns:()=>Promise<void>;storage:DPAPI},history?: Send){
  let init:Promise<BoundSend>|undefined
  let journal:PendingJournal|undefined
  let contexts:ContextJournal|undefined
  let authority=false
  let bots:ReturnType<typeof botHost>|undefined
  let learning:ReturnType<typeof learningHost>|undefined
  let memberChannel:MemberChannel|undefined
  let runningMember:{stop:string;cancel:AbortController}|undefined
  let botProject:string|undefined
  let canCenterBots=false,recipient=false,recipientEpoch=0
  let canObserve=false,canWatch=false,canDispatch=false,canCenter=false,disconnected=false
  let conversationTag="",directoryTag=""
  let directoryAccess:DirectoryMode|undefined
  let canFind=false
  let canDistribute=false,deletingBoard=false
  let attached:{job:ProjectLoop;session:string}|undefined
  const ready=()=>init??=initialize(tasks,run=>{
    attached={session:run.session,job:ProjectLoop.attached(run.id,run.space,send)}
  },({capabilities,client_id,registration_ref,pending_root,bot_workspace,bot_actions,learning_workspace,learning_actions},tag)=>{
    const has=(feature:string)=>capabilities?.includes(feature)===true
    canObserve=supportsConsole(capabilities)
    canCenter=typeof __TASK_CENTER__!=="undefined"&&__TASK_CENTER__&&has("task_center_read_v1")
    canWatch=canObserve&&has("agent_console_events_v1")
    conversationTag=has("conversation_read_v1")?tag:""
    canFind=has("conversation.find")
    directoryAccess=directoryMode(capabilities)
    directoryTag=directoryAccess?tag:""
    canDistribute=!!directoryTag&&(directoryAccess==="legacy"||directoryAccess==="managed")&&has("extension_distribution_v1")
    authority=!!execution&&has("execution_authority_v1")
    if(execution&&authority&&client_id&&registration_ref&&typeof pending_root==="string"&&isAbsolute(pending_root)){
      if(has("agent_dispatch_gate_v1")&&has("dispatch_challenge_v1")){
        journal=pendingJournal(pending_root,{client_id,registration_ref},execution.storage)
        contexts=contextJournal(pending_root,{client_id,registration_ref},execution.storage)
        canDispatch=true
      }
      // Receipt lookup and authorized reads survive loss of the confirmation host.
      if(bot_workspace&&capabilities&&Array.isArray(bot_actions)&&has("bot_read_v1")&&has("bot_receipt_v1")){
        const slots=botJournal(pending_root,{client_id,registration_ref},execution.storage,bot_workspace)
        bots=botHost(send,bot_workspace,capabilities,bot_actions,slots,builtBots,()=>learning?.clear())
        canCenterBots=builtBots&&canCenter&&has("task_center_bot_v1")&&has("assignment_read_v1")
      }
      if(learning_workspace&&capabilities&&Array.isArray(learning_actions)&&has("learning_maintenance_v1")){
        const slots=learningJournal(pending_root,{client_id,registration_ref},execution.storage,learning_workspace)
        learning=learningHost(send,capabilities,learning_actions,slots,builtLearning,bots)
      }
    }
  }).catch(error=>{init=undefined;throw error})
  const send:Send=async<T>(cmd:unknown,subscription?:Subscription)=>{
    const document=epoch,session=sessionEpoch
    const op=(cmd as {op:string}).op
    const resizing=op==="context.command"&&(cmd as {input?:{action?:string}}).input?.action==="capacity"
    const guarded=resizing||["task.control","task.mode.submit","plan.submit","dispatch.hold","dispatch.release","bot.prepare","bot.commit"].includes(op)
    const receiver=recipientEpoch
    const removing=deletingBoard
    return (await ready())<T>(cmd,subscription,guarded?
      ()=>authority&&document===epoch&&session===sessionEpoch&&!disconnected&&!releasing&&
        (!op.startsWith("bot.")||receiver===recipientEpoch)&&(!resizing||knowledgeEnabled()&&live(document)):
        op==="directory.gateway"?
          ()=>live(document)&&session===sessionEpoch&&!disconnected&&removing===deletingBoard:undefined)
  }
  const notify=(snapshot:string,reset:boolean)=>{
    if(!win.isDestroyed()&&!win.webContents.isDestroyed())win.webContents.send("project-console-update",snapshot,reset)
  }
  const gates=dispatchController(send,()=>canDispatch&&!disconnected,
    (title,message,body,action,cancel)=>confirm(epoch,title,message,body,action,cancel),()=>journal)
  const observer=consoleReader(send,detail,()=>canWatch&&!disconnected,notify,gates.issue)
  const center=centerReader(send,()=>canWatch&&!disconnected,notify,()=>canCenterBots&&!disconnected,gates.issue)
  // Inline runs and the console share the native reader. A session event only
  // invalidates its own projection. Re-read the exact message and task binding.
  const executions=new Map<string,{watch:ReturnType<typeof watchPage>;timer:ReturnType<typeof setTimeout>}>()
  function releaseObservation(ref:string){
    const entry=executions.get(ref)
    if(!entry)return
    executions.delete(ref);clearTimeout(entry.timer);entry.watch.close()
  }
  function stopObservations(){
    for(const ref of executions.keys())releaseObservation(ref)
  }
  function observe(mark:Watermark){
    const ref=key()
    const watch=watchPage(send,mark,reset=>{
      if(!executions.has(ref))return
      releaseObservation(ref)
      notify(ref,reset)
    })
    executions.set(ref,{watch,timer:setTimeout(()=>releaseObservation(ref),8000)})
    return ref
  }
  void closed?.then(()=>{
    disconnected=true
    opening=undefined
    center.reset()
    invalidate()
    observer.close()
    if(!win.isDestroyed()&&!win.webContents.isDestroyed())win.webContents.send("project-console-disconnected")
  })
  // Only main follows backend cursors. Keep the combined search index and
  // status counts complete without putting an unbounded page on the pipe.
  let recovery:Promise<void>|undefined
  async function recoverConnection(){
    const prior=attached
    await (recovery??=gates.recover().catch(()=>{}))
    if(prior&&await prior.job.progress()===null&&prior===attached)attached=undefined
  }
  type Page=ProjectState & {next:[number,string,string]|null}
  // A cold launch requests the rail and the full listing together. Share
  // only that in-flight first read. Never cache a page for a later visit.
  let opening:Promise<Page>|undefined
  async function firstPage(){
    const page=await send<Page>({op:"space.page",after:null})
    // A restart can settle a pending receipt but can never replay a decision.
    await recoverConnection()
    return page
  }
  function projects(spaces:ProjectState["spaces"]){
    return spaces.map(({id,session,revision,name})=>({
      id,session,revision,name,...(canCenter?{centerRef:center.project(id)}:{})
    }))
  }
  function projectState({home,spaces,plans,tasks}:ProjectState):ProjectState{
    const prior=attached
    if(prior){
      const {id,space}=prior.job
      const plan=plans.find(p=>p.id===id&&p.space===space&&p.session===prior.session)
      if(plan?.delivered)attached=undefined
      else if(plan)plan.background=true
    }
    return {home,spaces:projects(spaces),plans,tasks}
  }
  async function list():Promise<ProjectState>{
    const first=opening??firstPage()
    opening=undefined
    const {home,spaces,plans,tasks,next}=await first
    let after=next
    const seen=new Set<string>()
    while(after){
      const key=JSON.stringify(after)
      requireValid(!seen.has(key),"ERR_SCOPE_INVALID")
      seen.add(key)
      const page:Page=await send<Page>({op:"space.page",after})
      requireValid(page.home===home,"ERR_SCOPE_INVALID")
      tasks.push(...page.tasks)
      after=page.next
    }
    return projectState({home,spaces,plans,tasks})
  }
  let epoch=0,busy=false
  let loop:ProjectLoop|undefined,loopChannel:LoopChannel|undefined
  const drafts=new Map<string,string>()
  const holds=new Map<string,string>()
  const controlling=new Set<string>()
  // The renderer can reorder or remove selected versions, never supply file bytes.
  const selected=new Map<string,Picked & {space:string;action:string;plan?:string;binding?:OutcomeBinding}>()
  const confirmedPlans=new Set<string>()
  let active:SessionKey|undefined
  let sessionEpoch=0
  let resetContext:(()=>void)|undefined
  const currentScope=()=>active?{space:active.space,session:active.id}:undefined
  // A blank draft may have a project before the first session.save.
  function enterBotProject(space:string){
    requireValid(valid(space)&&(!active||active.space===space))
    if(botProject&&botProject!==space){bots?.clear();learning?.clear();resetContext?.()}
    botProject=space
  }
  function invalidate(){
    runningMember?.cancel.abort()
    sessionEpoch++
    resetContext?.()
    // Shared by disconnect, session release/open, archive and navigation.
    botProject=undefined
    bots?.clear()
    learning?.clear()
    gates.clear()
    stopObservations()
    active=undefined
    drafts.clear()
    for(const [id,file] of selected)if(!file.plan||file.plan.startsWith("session:"))selected.delete(id)
  }
  let releasing:Promise<void>|undefined
  function release(){
    invalidate()
    // Invalidate synchronous callers before waiting for the old connection's
    // acknowledgement. A failed release closes the connection in the adapter.
    return releasing??=(execution?.releaseRuns()??Promise.resolve()).finally(()=>{releasing=undefined})
  }
  let leaving=false
  const currentLoop=()=>loop??attached?.job
  const stopPending=()=>{if(!leaving&&!currentLoop()?.authorized())void currentLoop()?.stop().catch(()=>{})}
  const reset=()=>{epoch++;recipient=false;recipientEpoch++;opening=undefined;observer.close();center.reset();stopPending();void release().catch(()=>{});selected.clear();holds.clear()}
  win.webContents.on("did-start-navigation",(_e,_url,_same,main)=>{if(main)reset()})
  win.webContents.on("render-process-gone",reset)
  win.once("closed",reset)
  const live=(version:number)=>version===epoch&&!win.isDestroyed()&&!win.contentView.children.length
  const bind=(channel:string,exclusive:boolean,fn:(value:any,v:number)=>Promise<unknown>)=>{
    handle("project-"+channel,async input=>{
      const v=epoch
      const controlKey=channel==="control"?v+"/"+input?.space+"/"+input?.id:undefined
      const switching=["open-session","release-session","archive-session"].includes(channel)
      if(!live(v)||(exclusive&&busy)||(switching&&controlling.size)||(controlKey&&(releasing||controlling.has(controlKey))))throw Error("请先完成当前操作。")
      if(controlKey)controlling.add(controlKey)
      if(exclusive)busy=true
      try{
        const value=await fn(input,v)
        requireValid(live(v),"ERR_APPROVAL_STALE")
        return value
      }catch(e){
        if(channel==="attach"&&e instanceof FileImportError)throw Error(e.message)
        const code=e instanceof Error?e.message:""
        if(code==="ERR_REQUIRED_CONTEXT_UNAVAILABLE")throw Error(botText("kp.blocked"))
        if(channel.startsWith("bot-"))throw Error(["ERR_BOT_CANCELLED","ERR_BOT_UNKNOWN","ERR_PLAN_CONSENT_REQUIRED","ERR_BOT_MODEL"].includes(code)?code:"ERR_BOT_CHANGED")
        if(channel==="learning-read"&&code==="required_context_unavailable")throw Error(code)
        if(channel.startsWith("learning-"))throw Error(["ERR_LEARNING_UNKNOWN","ERR_LEARNING_CANCELLED"].includes(code)?code:"ERR_LEARNING_CHANGED")
        throw Error(Object.hasOwn(errors,code)?errors[code]:"未能核实操作结果，请重开应用查看任务中心。")
      }finally{if(exclusive)busy=false;if(controlKey)controlling.delete(controlKey)}
    })
  }
  async function confirm(version:number,title:string,message:string,detail:string,action:string,cancel="取消"){
    const until=performance.now()+120000
    requireValid(live(version),"ERR_APPROVAL_STALE")
    const answer=await dialog.showMessageBox(win,{title,message,detail,type:"question",
      buttons:[cancel,action],defaultId:0,cancelId:0,noLink:true})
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
    if(task.runtimeRun&&task.outcome==="pending"&&!task.invalidated&&!task.withdrawn)
      task.reviewSeal=runtimeReviewSeal(task)
    return task
  }
  bind("list",false,async input=>{
    if(input===undefined)return list()
    requireValid(canCenter&&!disconnected&&input?.view==="center")
    if(!Object.hasOwn(input,"ref"))return center.list(input)
    const result=await center.resolve(input)
    if("ok" in result&&attached){
      const {kind,space,id,session}=result.ok
      // Only the host knows which execution returned on this connection.
      // A hint selects the route, never authorizes a control or a session.
      if(kind==="task"&&space===attached.job.space&&id===attached.job.id&&session===attached.session)
        return {ok:{...result.ok,background:true}}
    }
    return result
  })
  bind("learning-available",false,async input=>{
    requireValid(input===undefined)
    await ready()
    return !disconnected&&learning?learning.available:{enabled:false,maintenance:false,bots:false}
  })
  // A task detail may belong to a different project than the open composer.
  // Return eligibility only. Opening the editor still binds the task session.
  bind("learning-eligible",false,async(input,v)=>{
    const session=sessionEpoch,receiver=recipientEpoch,language=botLanguage()
    const current=()=>live(v)&&session===sessionEpoch&&receiver===recipientEpoch&&!releasing&&!disconnected&&
      authority&&language===botLanguage()
    await ready()
    requireValid(exact(input,["space","task"])&&learning&&current())
    return learning.eligible(input.space,input.task,current)
  })
  bind("learning-clear",false,async input=>{
    requireValid(input===undefined)
    learning?.clearView()
  })
  bind("learning-discard-teaching",false,async input=>{
    requireValid(input===undefined)
    learning?.discardTeaching()
  })
  bind("learning-teach",true,async(input,v)=>{
    const session=sessionEpoch,receiver=recipientEpoch,language=botLanguage()
    const current=()=>live(v)&&session===sessionEpoch&&receiver===recipientEpoch&&!releasing&&!disconnected&&
      authority&&language===botLanguage()&&botProject===input.space
    await ready()
    requireValid(exact(input,["space","task","example"])&&valid(input.space)&&valid(input.task))
    enterBotProject(input.space)
    requireValid(learning&&current())
    return learning.teach(input.space,input.task,input.example,current,body=>confirm(v,botText("lh.teach"),
      botText("lh.sampleNote"),botText("lm.project",{id:input.space})+"\n\n"+body,botText("lh.verify"),botText("ll.cancel")))
  })
  bind("learning-template",true,async(input,v)=>{
    const session=sessionEpoch,receiver=recipientEpoch,language=botLanguage()
    const current=()=>live(v)&&session===sessionEpoch&&receiver===recipientEpoch&&!releasing&&!disconnected&&
      authority&&language===botLanguage()&&botProject===input.space&&!!learning?.available.handoff
    await ready()
    requireValid(exact(input,["space","action","template"])&&valid(input.space)&&
      (input.action==="export"||input.action==="import"&&input.template===undefined))
    enterBotProject(input.space)
    requireValid(current())
    const exporting=input.action==="export"
    const title=botText(exporting?"lh.export":"lh.import")
    const filters=[{name:"JSON",extensions:["json"]}]
    const path=exporting?(await dialog.showSaveDialog(win,{title,defaultPath:"role.json",filters})).filePath:
      (await dialog.showOpenDialog(win,{title,properties:["openFile"],filters})).filePaths[0]
    if(!path)return
    return exchangeTemplate(path,exporting,input.template,(file,body)=>confirm(v,title,
      botText(exporting?"lh.exportNote":"lh.importNote"),file+"\n\n"+body,title,botText("ll.cancel")),current)
  })
  for(const mode of ["read","apply","recover"] as const){
    bind("learning-"+mode,mode!=="read",async(input,v)=>{
      const session=sessionEpoch,receiver=recipientEpoch,language=botLanguage()
      const current=()=>live(v)&&session===sessionEpoch&&receiver===recipientEpoch&&!releasing&&!disconnected&&
        authority&&language===botLanguage()
      await ready()
      requireValid(learning&&current())
      if(mode!=="recover")requireValid(exact(input,["space","request"]))
      const space=mode==="recover"?input:input?.space
      if(space!==null)enterBotProject(space)
      if(mode==="recover"){
        const status=await learning.recover(space,current,(action,scope,state,hash)=>confirm(v,botText("lm.recovery"),
          botText("bm.clearQuestion"),[botText("lm."+action),scope==="Workspace"?botText("lm.personal"):botText("lm.project",{id:scope}),
            botText("lm.snapshot"),state,"SHA-256 "+hash,"",botText("bm.clearWarning")].join("\n"),
          botText("bm.clearLocal"),botText("bm.keepSlot")))
        if(status==="accepted"||status==="cleared")resetContext?.()
        return status
      }
      const {request}=input
      if(request?.domain==="session")requireValid(same(space,request.session))
      if(typeof request?.action==="string"&&request.action.startsWith("history.")){
        requireValid(!recipient&&space!==null&&request.domain==="project")
        // The personal execution channel can only read the correction head.
        // Retire any offered preview even if a commit reply was lost.
        let cancelled=false
        try{return await learning.invoke(mode==="apply",space,request,current)}
        catch(error){
          cancelled=error instanceof Error&&error.message==="ERR_LEARNING_CANCELLED"
          throw error
        }finally{if(!cancelled&&mode==="apply"&&current())resetContext?.()}
      }
      return learning.invoke(mode==="apply",space,request,current)
    })
  }
  const modelHost=()=>bots?.canModel&&memberChannel?.available()&&authority&&!disconnected
  bind("bot-available",false,async input=>{
    requireValid(input===undefined)
    await ready()
    return !disconnected&&bots?{...bots.available,...modelHost()&&{model:true}}:{enabled:false,maintenance:false}
  })
  bind("bot-stop",false,async stop=>{
    if(!runningMember||runningMember.stop!==stop||!win.isVisible()||!win.isFocused()||!win.isEnabled())return false
    runningMember.cancel.abort()
    return true
  })
  bind("bot-recover",true,async(space,v)=>{
    const session=sessionEpoch,language=botLanguage()
    const current=()=>live(v)&&!disconnected&&session===sessionEpoch&&language===botLanguage()
    await ready()
    requireValid(bots&&current())
    enterBotProject(space)
    return bots.recover(space,current,(action,scope,state,hash)=>confirm(v,botText("bm.title"),botText("bm.clearQuestion"),
      [action,scope,state,"SHA-256 "+hash,"",botText("bm.clearWarning")].join("\n"),botText("bm.clearLocal"),botText("bm.keepSlot")))
  })
  for(const mode of ["read","apply"] as const){
    bind("bot-"+mode,mode==="apply",async(input,v)=>{
      const session=sessionEpoch,receiver=recipientEpoch
      const current=()=>live(v)&&session===sessionEpoch&&receiver===recipientEpoch&&!releasing&&!disconnected
      await ready()
      const model=mode==="apply"&&exact(input,["space","request","launch","stop"])
      requireValid((model||exact(input,["space","request"]))&&bots&&current())
      const {space,request,launch,stop}=input
      const target=space??(request?.action==="bot.revision.publish"?request.space:null)
      if(target!==null)enterBotProject(target)
      if(request?.action==="assignment.request")requireValid(recipient&&same(space,request.session))
      if(request?.model===true)requireValid(modelHost()&&recipient)
      if(model){
        const scope=currentScope(),channel=memberChannel
        requireValid(modelHost()&&channel&&scope&&scope.space===space&&launch?.session===scope.session&&
          recipient&&valid(stop)&&!runningMember)
        const cancel=new AbortController()
        const active=()=>current()&&recipient&&!cancel.signal.aborted&&same(scope.space,scope.session)
        runningMember={stop,cancel}
        try{
          return await bots.invoke(true,space,request,active,{launch,run:async perform=>{
            const read=()=>send<string>({op:"plan.permission",...scope})
            const baseline=await read()
            requireValid(active()&&typeof baseline==="string"&&/^[0-9a-f]{64}$/.test(baseline))
            const permit=async()=>active()&&await read().catch(()=>undefined)===baseline&&active()
            return channel.run(scope,cancel.signal,active,permit,perform)
          }})
        }finally{runningMember=undefined}
      }
      return bots.invoke(mode==="apply",space,request,current)
    })
  }
  bind("dispatch",false,token=>gates.act(token))
  bind("console-available",false,async input=>{
    if(exact(input,["view","initial"])&&input.view==="center"&&input.initial===true){
      if(!(typeof __TASK_CENTER__!=="undefined"&&__TASK_CENTER__||typeof __LAUNCH__!=="undefined"&&__LAUNCH__))return null
      requireValid(!disconnected,"ERR_SCOPE_INVALID")
      const first=opening=firstPage()
      try{
        const {home,spaces}=await first
        requireValid(!disconnected,"ERR_SCOPE_INVALID")
        return {home,enabled:canCenter,spaces:projects(spaces)}
      }finally{if(opening===first)opening=undefined}
    }
    if(exact(input,["view"])&&input.view==="center"){
      await ready()
      return canCenter&&!disconnected
    }
    requireValid(input===undefined)
    await ready()
    return canObserve&&!disconnected
  })
  bind("console-watch",false,async input=>{
    if(canCenter&&canWatch&&!disconnected&&input?.view==="center")return center.observation("watch",input)
    requireValid(canWatch&&!disconnected&&valid(input),"ERR_SCOPE_INVALID")
    const execution=executions.get(input)
    if(!execution)return observer.watch(input)
    clearTimeout(execution.timer)
    try{return await execution.watch.start()}catch{releaseObservation(input);return false}
  })
  bind("console-release",false,async input=>{
    if(canCenter&&input?.view==="center")return center.observation("release",input)
    requireValid(valid(input));releaseObservation(input)
  })
  bind("console-close",false,async input=>{
    if(canCenter&&input?.view==="center")return center.observation("close",input)
    requireValid(input===undefined);observer.close()
  })
  for(const [name,read] of [
    ["snapshot",observer.snapshot],["detail",observer.detail],["open",observer.openTask],
  ] as const){
    bind("console-"+name,false,async input=>{
      requireValid(canObserve&&!disconnected,"ERR_SCOPE_INVALID")
      return read(input)
    })
  }
  bind("files",false,async input=>{requireValid(input===undefined);return send({op:"task.files"})})
  bind("create",true,async(name,v)=>{
    requireValid(live(v)&&typeof name==="string"&&name.trim()&&[...name].length<=64&&!/[\p{Cc}\p{Cf}]/u.test(name))
    return projectState(await send<ProjectState>({op:"space.create",id:key(),name:name.trim()}))
  })
  async function pick(space:string,action:string,v:number,plan?:string,paths?:string[]){
    requireValid(live(v)&&["report","patch","review"].includes(action))
    const documents=action==="report"&&plan?.startsWith("session:")
    const title=documents?"添加本机资料 · 文本、Word、Excel、CSV 或 PDF":
      plan?.startsWith("loop:")?"为多步执行选择文本 · 授权后仅反馈统计值":"选择本次任务的文本快照"
    const selection=paths?{canceled:false,filePaths:paths}:await dialog.showOpenDialog(win,{title,properties:["openFile","multiSelections"]})
    if(selection.canceled)return []
    requireValid(live(v)&&selection.filePaths.length<=(action==="patch"?2:8),"ERR_ATTACH_LIMIT")
    // Process one document at a time to bound memory for multi-file picks.
    const files:Picked[]=[]
    for(const path of selection.filePaths){
      requireValid(live(v),"ERR_APPROVAL_STALE")
      const name=basename(path)
      requireValid(safeName(name),"ERR_ATTACH_FILE")
      if(documents&&isDocument(name)){
        requireValid(name===name.trim()&&/^[\p{L}\p{N} ._()+-]+$/u.test(name),"ERR_DOCUMENT_NAME")
        const bytes=await bounded(path,documentLimit(name)).catch(()=>{throw Error("ERR_DOCUMENT_FORMAT")})
        const {text,mime}=await parseDocument(name,bytes).catch(()=>{throw Error("ERR_DOCUMENT_FORMAT")})
        requireValid(Buffer.byteLength(text)<=131072,"ERR_DOCUMENT_SIZE")
        files.push({name,text,original:{bytes,mime}})
        continue
      }
      const data=await bounded(path,131072).catch(()=>{throw Error("ERR_ATTACH_FILE")})
      let text=""
      try{text=new TextDecoder("utf-8",{fatal:true}).decode(data)}
      catch{throw Error("ERR_INPUT_INVALID")}
      requireValid(text.trim()&&!text.includes("\0"),"ERR_INPUT_INVALID")
      files.push({name,text})
    }
    requireValid(live(v),"ERR_APPROVAL_STALE")
    return issue(files,space,action,plan)
  }
  function issue(files:Picked[],space:string,action:string,plan?:string,bindings:OutcomeBinding[]=[]){
    let bytes=[...selected.values()].reduce((sum,f)=>sum+(f.original?.bytes.length??0),0)
    return files.map((file,index)=>{
      bytes+=file.original?.bytes.length??0
      while(selected.size>=128||bytes>64*1024*1024){
        const first=selected.keys().next().value!
        bytes-=selected.get(first)?.original?.bytes.length??0
        selected.delete(first)
      }
      const snapshot=key()
      selected.set(snapshot,{...file,space,action,plan,binding:bindings.find(x=>x.index===index)})
      return {name:file.name,snapshot}
    })
  }
  function selectedSources(sources:ProjectSource[],space:string,action:string,plan?:string){
    requireValid(Array.isArray(sources)&&sources.length<=8)
    return sources.map(s=>{
      requireValid(exact(s,["name","snapshot"])&&valid(s.snapshot))
      const picked=selected.get(s.snapshot)
      requireValid(picked&&picked.space===space&&picked.action===action&&picked.name===s.name&&
        picked.plan===plan,"ERR_SOURCE_STALE")
      return picked
    })
  }
  function resolveSources(sources:ProjectSource[],space:string,action:string,plan?:string){
    return selectedSources(sources,space,action,plan).map(({name,text})=>({name,text}))
  }
  const same=(space:string,id:string)=>active?.space===space&&active.id===id
  bind("history",false,async(input,v)=>{
    const receiver=recipientEpoch
    await ready()
    const scope=active,bound=sessionEpoch
    const current=()=>live(v)&&!disconnected&&scope===active&&bound===sessionEpoch&&!recipient&&receiver===recipientEpoch
    requireValid(history&&canFind&&current()&&exact(input,["space","query"])&&
      (!scope||input.space===scope.space),"ERR_SCOPE_INVALID")
    const query=historyQuery(input.space,input.query,scope?.id)
    const page=historyPage(await history!({op:"conversation.find",query}))
    requireValid(current(),"ERR_SCOPE_INVALID")
    return page
  })
  const privateIndex=privateMarks(join(app.getPath("userData"),"project-tasks"),send)
  function selectionScope({space,id}:SessionKey,v:number){
    const bound=active,tag=conversationTag
    const current=()=>!!tag&&tag===conversationTag&&active===bound&&same(space,id)&&live(v)&&!disconnected
    requireValid(current(),"ERR_SCOPE_INVALID")
    return {space,id,tag,current}
  }
  bind("excerpts",false,async(input,v)=>{
    requireValid(exact(input,["space","id","action","ranges"])&&input.action==="resolve")
    return privateIndex.resolve(selectionScope(input,v),input.ranges)
  })
  bind("marks",false,async(input,v)=>privateIndex.marks(selectionScope(input,v),input))
  bind("execution",false,async(input:ExecutionTarget,v)=>{
    await ready()
    requireValid(conversationTag&&!disconnected&&exact(input,["space","session","id","turn","records"])&&
      valid(input.space)&&valid(input.id)&&valid(input.session)&&typeof input.records==="boolean")
    const {space,id,session,turn,records}=input
    // A progress notification retires the observation, not the session.
    // Task details can also be opened without an active conversation.
    const scope=active,bound=sessionEpoch
    const current=()=>live(v)&&!disconnected&&scope===active&&bound===sessionEpoch
    requireValid(turn===null||same(space,session)&&Array.isArray(turn)&&turn.length===2&&
      turn.every(n=>Number.isSafeInteger(n)&&n>0),"ERR_SCOPE_INVALID")
    const watch=canWatch&&executions.size<4
    const data=await send<Omit<Execution,"dispatch"> & {watch?:Watermark;dispatch?:NativeGate}>({op:"session.execution",space,id,session,turn,records,...watch?{watch:true}:{}})
    requireValid(current(),"ERR_SCOPE_INVALID")
    const {stage,revision,attempt,outcome,withdrawn,invalidated,failure,dynamic}=data
    const observation=data.watch&&watch&&executions.size<4?observe(data.watch):undefined
    const dispatch=gates.issue(data.dispatch,space,id,current)
    return {stage,revision,attempt,outcome,withdrawn,invalidated,failure,dynamic,observation,dispatch,
      steps:data.steps.map(({ordinal,name,state,dependency,model,version,verifiedOutput})=>
        ({ordinal,name,state,dependency,model,version,verifiedOutput})),
      attempts:records?data.attempts.map(({attempt,version,state,approval,result})=>
        ({attempt,version,state,approval,result})):[]}
  })
  // Only the bound local owner scopes this snapshot. No renderer-supplied project or session.
  bind("personal-memory",false,async input=>{
    if(input?.action==="read")requireValid(exact(input,["action"]))
    else{
      requireValid(input?.action==="save"&&exact(input,["action",...personalFields]))
      checkPersonalMemory(input)
    }
    const snapshot=await send<PersonalMemory>({op:"personal.memory",input})
    requireValid(exact(snapshot,personalFields),"ERR_SCOPE_INVALID")
    checkPersonalMemory(snapshot)
    return snapshot
  })
  bind("learning",false,async(value,v)=>{
    requireValid(exact(value,["space","session","kind","input"]))
    const {space,session,kind,input}=value
    requireValid(valid(space)&&valid(session)&&input&&typeof input==="object"&&!Array.isArray(input)&&
      Buffer.byteLength(JSON.stringify(input))<4096&&["learn","turn","memory"].includes(kind))
    const current=()=>live(v)&&same(space,session)
    requireValid(current(),"ERR_SCOPE_INVALID")
    const sendLocal=(input:object)=>send<any>({op:"session.learning",space,session,kind,input})
    const read=kind==="turn"||kind==="memory"&&["context","search"].includes(input.action)||
      kind==="learn"&&["search","sources"].includes(input.op)
    if(read){
      const result=await sendLocal(input)
      requireValid(current(),"ERR_SCOPE_INVALID")
      return result
    }
    requireValid(!busy,"ERR_APPROVAL_STALE")
    busy=true
    try{
      if(kind==="learn"){
        // The renderer can request a preview, never an approval or a hash to publish.
        requireValid(["draft","load","unload"].includes(input.op))
        if(input.op==="unload")return await sendLocal(input)
        if(input.op==="draft"){
          const draft=await sendLocal(input)
          requireValid(current()&&valid(draft.slug)&&Number.isSafeInteger(draft.version)&&draft.version>0&&
            /^[a-f0-9]{64}$/.test(draft.digest)&&draft.scripts===false&&typeof draft.body==="string"&&
            draft.body.length>0&&draft.body.length<=8000,"ERR_APPROVAL_STALE")
          const {slug,version,digest}=draft
          const comparison=!learning?.available.handoff?"":draft.previous_unavailable===true?
            botText("lh.unavailable")+"\n\n":draft.previous!==undefined?methodDiff(draft.body,version,draft.previous)+"\n\n":""
          const approved=await confirm(v,"Centaurus · "+botText("lh.extract"),botText("lh.publishQuestion"),
            comparison+draft.body+"\n\n"+botText("lh.readOnly",{version})+"\nSHA-256  "+digest,botText("lh.publish"),botText("ll.cancel"))
          requireValid(current(),"ERR_APPROVAL_STALE")
          const result=await sendLocal({op:approved?"approve":"cancel",slug,version,digest})
          return approved?result:{cancelled:true}
        }
        if(!await confirm(v,"Centaurus · 本机技能","在当前会话加载这版技能？",
          "仅作为本机任务的操作参考，不会加载脚本或发送给云端模型。","加载"))return {cancelled:true}
      }else{
        requireValid(kind==="memory"&&["set","mode","undo","restore","feedback","withdraw_feedback","skill_feedback",
          "suggestions","adopt_reference","note","correct","draft_prompt","review_prompt","revoke_prompt"].includes(input.action))
        if(input.action==="adopt_reference"||input.action==="restore"){
          requireValid(exact(input,["action","id","revision"])&&typeof input.id==="string"&&
            /^[a-f0-9]{64}$/.test(input.id)&&Number.isSafeInteger(input.revision)&&input.revision>0)
          const restore=input.action==="restore"
          const snapshot=await sendLocal({action:"context"})
          requireValid(current()&&snapshot.revision===input.revision&&Array.isArray(snapshot.items),"ERR_APPROVAL_STALE")
          const item=snapshot.items.find((entry:any)=>entry.id===input.id)
          requireValid(typeof item?.label==="string"&&item.label.trim().length>0&&Buffer.byteLength(item.label)<=720&&
            !/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u.test(item.label),"ERR_APPROVAL_STALE")
          const inferred=item.origin==="inferred_ref"
          if(restore){
            const inactive=item.state==="suppressed"||item.state==="revoked"||
              item.state==="current"&&["downranked","quarantined"].includes(item.quality)
            requireValid(inactive&&item.confirmed===true&&item.restorable===true&&item.pending===false&&
              (inferred||item.origin==="explicit_default"),"ERR_APPROVAL_STALE")
          }else{
            requireValid(inferred&&snapshot.suggestions?.enabled===true&&item.pending===true&&
              item.quality==="active"&&item.state==="current","ERR_APPROVAL_STALE")
          }
          if(inferred)requireValid(Number.isSafeInteger(item.count)&&item.count>=2&&Array.isArray(item.sources)&&
            item.sources.length===item.count&&item.sources.every(valid)&&new Set(item.sources).size===item.count,"ERR_APPROVAL_STALE")
          const proof=inferred?"来自 "+item.count+" 个已验收任务。来源失效后停止使用。\n":""
          const detail=proof+"仅在本会话本机参考。"+(restore?"不会恢复外发权限。":"")+"\n\n"+item.label
          if(!await confirm(v,"Centaurus · 会话记忆",restore?"恢复这条会话偏好？":"采纳这条偏好建议？",detail,"确认"))return {cancelled:true}
        }
        if(input.action==="skill_feedback"){
          requireValid(exact(input,["action","task","digest","flagged","revision"])&&valid(input.task)&&
            /^[a-f0-9]{64}$/.test(input.digest)&&typeof input.flagged==="boolean")
          const snapshot=await sendLocal({action:"context"})
          const row=snapshot.suggestions?.decisions.find((item:any)=>item.task===input.task)
          requireValid(current()&&snapshot.revision===input.revision&&row?.skill?.digest===input.digest&&
            row.flagged!==input.flagged,"ERR_APPROVAL_STALE")
          const proof=row.skill.name+" · v"+row.skill.version+"\n任务 "+input.task.slice(0,8)+
            " · 仅记录本机反馈，不修改技能或项目授权。\nSHA-256  "+row.skill.digest
          if(!await confirm(v,"Centaurus · 技能反馈",input.flagged?"标记此版本需要复核？":"撤回此任务的技能反馈？",proof,"确认"))return {cancelled:true}
        }
        if(input.action==="suggestions")requireValid(exact(input,["action","enabled","revision"])&&typeof input.enabled==="boolean")
        if(input.action==="withdraw_feedback")requireValid(exact(input,["action","task","revision"])&&valid(input.task))
        if(input.action==="review_prompt"){
          // Only the reviewed, daemon-held draft may be approved. Renderer data
          // names a draft, never supplies the approved text or the decision.
          requireValid(exact(input,["action","target","draft","revision"])&&
            ["preference","skill"].includes(input.target)&&/^[a-f0-9]{64}$/.test(input.draft))
          const snapshot=await sendLocal({action:"context"})
          const card=snapshot.prompts?.[input.target]
          const prefix=input.target==="skill"?"技能提示：":"偏好："
          requireValid(current()&&snapshot.revision===input.revision&&snapshot.remoteAllowed===true&&
            card?.id===input.draft&&card.state==="draft"&&card.prefix===prefix&&
            typeof card.text==="string"&&card.text.length>0&&Buffer.byteLength(card.text)<=720&&
            Number.isSafeInteger(card.version)&&card.version>0,"ERR_APPROVAL_STALE")
          const summary="仅当前会话 "+session.slice(0,8)+" · "+(input.target==="skill"?"本机技能":"本机偏好")+" v"+card.version+
            "\n以下内容将在你确认发送的模型请求中使用。请核对没有私密信息。\n\n"+prefix+card.text+
            "\n\n修改草稿或版本后须重新授权。可在「记忆与技能」撤销。"
          if(!await confirm(v,"Centaurus · 云端提示","允许当前会话使用这段提示？",summary,"授权这段提示"))return {cancelled:true}
          requireValid(current(),"ERR_APPROVAL_STALE")
          return await sendLocal({action:"approve_prompt",target:input.target,draft:card.id,revision:snapshot.revision})
        }
        if(input.action==="note"||input.action==="correct"){
          requireValid(typeof input.text==="string"&&Buffer.byteLength(input.text)<=720&&!/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u.test(input.text))
          const question=input.action==="note"?"保存本机偏好并撤销旧版云端提示？":input.text?"记录这次交付的纠正？":"撤回这次纠正？"
          if(!await confirm(v,"Centaurus · 会话记忆",question,"仅当前会话在本机使用。\n\n"+input.text,"确认"))return {cancelled:true}
        }
        const label=new Map([["concise","简明"],["detailed","详细"],["list","清单"],["report","报告"],["code","代码"]]).get(input.value)
        if(input.action==="set")requireValid(!!label&&typeof input.remote==="boolean")
        const detail=input.action==="set"?"偏好 · "+label+(input.remote?"\n允许在已授权的云端请求中加入此偏好。发送前可逐字核对。":"\n仅用于当前会话的本机任务。"):
          input.action==="mode"?"切换为 "+(input.mode==="hybrid"?"混合学习":"深度辩证")+"。所有分析均在本机进行。":""
        if(detail&&!await confirm(v,"Centaurus · 会话记忆","确认更新会话偏好？",detail,"确认"))return {cancelled:true}
      }
      requireValid(current(),"ERR_APPROVAL_STALE")
      return await sendLocal(input)
    }finally{busy=false}
  })
  const sessionScope=(id:string)=>"session:"+id
  const knowledgeEnabled=()=>builtLearning&&authority&&!disconnected&&learning?.available.enabled===true
  const canRetireKnowledge=()=>authority&&!disconnected&&canRetireSuperseded(learning?.available)
  const ext=projectExtensions(send,confirm,v=>live(v)&&win.isVisible()&&win.isEnabled()&&win.isFocused()&&win.webContents.isFocused(),knowledgeEnabled)
  const directory=directoryHost(win,send,confirm)
  bind("directory",false,async(input,v)=>{
    await ready()
    if(!directoryTag||!directoryAccess||directoryAccess==="absent")return null
    const session=sessionEpoch
    if(input?.op==="canvas"&&!canDistribute)return null
    return directory(input,v,directoryTag,()=>live(v)&&!disconnected&&sessionEpoch===session&&!deletingBoard,canDistribute,directoryAccess)
  })
  bind("profile",true,ext.settings)
  bind("projection",false,ext.projection)
  bind("transition",true,ext.transition)
  bind("outcome",true,ext.outcome)
  function authorizedBindings(sources:ProjectSource[],offset=0){
    return sources.flatMap((s,i)=>{
      const binding=selected.get(s.snapshot)?.binding
      return binding?[{...binding,index:i+offset}]:[]
    })
  }
  bind("reuse",true,async(input:ReuseInput,v)=>{
    requireValid(exact(input,["space","session","artifact","version","hash","decision","action","purpose"]))
    const {space,session,artifact,version,hash,decision,action,purpose}=input
    requireValid(valid(session)&&(!active||same(space,session))&&["report","review","patch"].includes(action)&&
      (purpose==="input"||purpose==="revise"&&action==="report"))
    const item=await ext.outcome({action:"read",space,artifact,version,hash,decision},v) as OutcomeDetail
    requireValid(item.usable&&item.status==="accepted"&&item.privacy==="local_only","ERR_SCOPE_INVALID")
    const name=item.kind==="message"?"message.md":item.filename
    if(!await confirm(v,"引用已验收成果",name+" · v"+version,
      [purpose==="revise"?"在这份成果上追加版本":"作为新任务的固定输入",hash,"仅限本项目使用，原审批和执行权限不会转移。"].join("\n"),"确认引用"))return null
    return issue([{name,text:item.output}],space,action,sessionScope(session),[{index:0,artifact,version,hash,decision,purpose}])[0]
  })
  const refOK=(ref:SessionKey)=>exact(ref,["space","id"])&&valid(ref.space)&&valid(ref.id)
  const pageOK=(n:number|null)=>n===null||Number.isSafeInteger(n)&&n>0
  bind("sessions",false,async input=>{
    requireValid(exact(input,["space","archived","before","turnsOnly"])&&typeof input.turnsOnly==="boolean"&&
      (input.space===null?!input.turnsOnly:valid(input.space))&&typeof input.archived==="boolean"&&pageOK(input.before))
    const {space,archived,before,turnsOnly}=input
    return send({op:turnsOnly?"session.conversations":"session.list",space,archived,before})
  })
  bind("release-session",true,async input=>{requireValid(input===undefined);await release()})
  bind("open-session",true,async(input,v)=>{
    requireValid(exact(input,["ref","before"])&&refOK(input.ref)&&pageOK(input.before))
    const {space,id}=input.ref
    requireValid(input.before===null||same(space,id),"ERR_SCOPE_INVALID")
    type Stored=Omit<Conversation,"draft">&{draft:Omit<Conversation["draft"],"sources">&{sources:{name:string;text:string}[];bindings?:OutcomeBinding[];invalidated?:boolean}}
    if(input.before===null&&!same(space,id))await release()
    requireValid(live(v),"ERR_APPROVAL_STALE")
    const data=await send<Stored>({op:"session.open",space,id,before:input.before})
    requireValid(live(v)&&data.space===space&&data.id===id,"ERR_SCOPE_INVALID")
    // Only the active session can mint new, purpose-bound handles. Never send snapshot bodies.
    if(input.before===null){invalidate();active={space,id}}
    const {goal,model,kind,sources,bindings,invalidated}=data.draft
    return {...data,draft:{goal,model,kind,invalidated,sources:input.before===null?issue(sources,space,kind,sessionScope(id),bindings):[]}}
  })
  bind("save-session",true,async(value:SessionWrite,v)=>{
    const {quotes,...input}=value
    requireValid(exact(input,["space","id","generation","goal","model","kind","sources","message"])&&
      valid(input.space)&&valid(input.id)&&Number.isSafeInteger(input.generation)&&input.generation>=0&&
      typeof input.goal==="string"&&input.goal.length<=32768&&typeof input.kind==="string"&&
      (input.message===null||(exact(input.message,["goal","response","edit"])||
        exact(input.message,["goal","response","edit","separate"])&&input.message.edit===true&&input.message.separate===true)&&
        typeof input.message.goal==="string"&&input.message.goal.length<=32768&&!isLearnCommand(input.message.goal)&&
        typeof input.message.response==="string"&&Buffer.byteLength(input.message.response)<=(input.model==="chatgpt"?65536:2048)&&typeof input.message.edit==="boolean"))
    requireValid(same(input.space,input.id)||!active&&input.generation===0,"ERR_SCOPE_INVALID")
    if(quotes!==undefined){
      const message=input.message
      requireValid(Array.isArray(quotes)&&quotes.length&&quotes.every(q=>valid(q?.session)&&typeof q.digest==="string")&&
        message&&!message.edit&&input.model!=="chatgpt","ERR_EXCERPT_STALE")
      const scope=selectionScope(input,v)
      const verify=async()=>{
        const items=await privateIndex.resolve(scope,quotes)
        requireValid(items.every(Boolean)&&message.goal.endsWith("\n\n"+quoteBlock(items as Excerpt[])),"ERR_EXCERPT_STALE")
      }
      await verify()
      if(!await confirm(v,"核对引用","将以下文字发送到当前本机会话",message.goal,"确认发送"))throw Error("ERR_QUOTE_CANCEL")
      await verify()
    }
    const sources=resolveSources(input.sources,input.space,input.kind,sessionScope(input.id))
    const version=await send<number>({op:"session.save",input:{...input,sources,bindings:authorizedBindings(input.sources)}})
    requireValid(live(v)&&version===input.generation+1,"ERR_APPROVAL_STALE")
    if(!same(input.space,input.id)){
      enterBotProject(input.space)
      active={space:input.space,id:input.id}
    }
    if(conversationTag&&input.message){
      // Record the local commit time only when the acknowledged revision is
      // still current. A missing optional timestamp must never replay a turn.
      const at=Date.now()
      try{
        const saved=await send<Conversation>({op:"session.open",space:input.space,id:input.id,before:null})
        const turn=saved.turns.at(-1)
        if(live(v)&&saved.generation===version&&turn&&turn.goal===input.message.goal)
          privateIndex.stamp(conversationTag,input.space,input.id,turn,at)
      }catch{}
    }
    return version
  })
  bind("archive-session",true,async input=>{
    requireValid(exact(input,["ref","generation","archived"])&&refOK(input.ref)&&
      Number.isSafeInteger(input.generation)&&typeof input.archived==="boolean")
    const {ref,generation,archived}=input
    if(same(ref.space,ref.id))await release()
    return send({op:"session.archive",...ref,generation,archived})
  })
  bind("sources",true,async(input,v)=>{
    requireValid(exact(input,["space","action","session"])&&valid(input.space))
    const {space,action,session}=input
    if(session!==undefined)requireValid(valid(session)&&(!active||same(space,session)),"ERR_SCOPE_INVALID")
    requireValid((await list()).spaces.some(s=>s.id===space),"ERR_SCOPE_INVALID")
    return pick(space,action,v,session?sessionScope(session):undefined)
  })
  bind("attach",true,async(input:{paths:string[];scope:AttachmentRequest},v)=>{
    requireValid(exact(input,["paths","scope"])&&exact(input.scope,["space","id","generation","action","existing","canvas"]))
    const {paths,scope:{space,id,generation,action,existing,canvas}}=input
    requireValid(valid(space)&&valid(id)&&Number.isSafeInteger(generation)&&generation>=0&&
      ["report","review","patch"].includes(action)&&Number.isSafeInteger(existing)&&existing>=0&&
      Array.isArray(paths)&&paths.length>0&&paths.every(p=>typeof p==="string"&&p&&safeName(basename(p))),"ERR_ATTACH_FILE")
    requireValid(existing+paths.length<=(action==="patch"?2:8),"ERR_ATTACH_LIMIT")
    const scope=active
    async function verifyDraft(){
      requireValid(live(v)&&active===scope&&(generation?same(space,id):!active),"ERR_SCOPE_INVALID")
      if(generation){
        const current=await send<Conversation>({op:"session.open",space,id,before:null})
        requireValid(current.generation===generation&&!current.draft.invalidated&&
          (canvas?current.draft.sources.length===0:current.draft.sources.length===existing&&
            (!existing||current.draft.kind===action)),"ERR_REVISION_CONFLICT")
      }
    }
    await verifyDraft()
    const project=await list()
    requireValid(project.spaces.some(s=>s.id===space),"ERR_SCOPE_INVALID")
    if(!canvas){
      requireValid(canvas===null)
      const picked=await pick(space,action,v,sessionScope(id),paths)
      await verifyDraft()
      return picked
    }
    requireValid(studio&&importSelection&&exact(canvas,["id","revision"])&&
      Number.isSafeInteger(canvas.id)&&Number.isSafeInteger(canvas.revision))
    const readBoard=async()=>{
      const snapshot=await studio!<import("../../shared/desktop").Snapshot>({op:"state"})
      const board=snapshot.boards.find(b=>b.id===canvas.id)
      requireValid(board&&(board.space??project.home)===space&&board.revision===canvas.revision&&
        board.scene.nodes.length+paths.length<=250,"ERR_ATTACH_BOARD")
      return board
    }
    const board=await readBoard()
    const checkFiles=async()=>Promise.all(paths.map(path=>fileIdentity(path,false).catch(()=>{throw Error("ERR_ATTACH_FILE")})))
    const versions=await checkFiles()
    if(versions.some(f=>f.size===0||f.size>8*1024*1024))
      throw new FileImportError("画布附件须为非空文件。文本和源码最多 1 MiB，Office 和 PDF 最多 7 MiB，图片最多 8 MiB。")
    if(!await confirm(v,"导入资料","添加到画布 · "+board.name,
      paths.map(p=>basename(p)).join("\n")+"\n\n将副本保存在当前项目的本机资料库，加入画布并选入草稿。原件保持不变。","确认导入"))return null
    await verifyDraft()
    await readBoard()
    requireValid((await checkFiles()).every((f,i)=>f.stamp===versions[i].stamp)&&live(v),"ERR_ATTACH_FILE")
    const result=await importSelection(paths,space===project.home?undefined:space)
    await verifyDraft()
    return result
  })
  bind("knowledge-sources",true,async(input,v)=>{
    requireValid(studio&&exact(input,["space","session","sources"])&&valid(input.space)&&valid(input.session))
    const {space,session,sources}=input
    requireValid(same(space,session),"ERR_SCOPE_INVALID")
    const files=selectedSources(sources,space,"report",sessionScope(session))
    requireValid(files.length>0&&new Set(files).size===files.length)
    const {home,spaces}=await list()
    const project=spaces.find(p=>p.id===space)
    requireValid(project,"ERR_SCOPE_INVALID")
    const documents=files.map(({name,text,original,binding})=>{
      requireValid(original&&!binding,"ERR_DOCUMENT_ORIGINAL")
      return {name,text,original}
    })
    const summary=documents.map(({name,original})=>
      name+" · "+createHash("sha256").update(original.bytes).digest("hex").slice(0,12))
    if(!await confirm(v,"提炼知识",project.name+" · 保存文档到本机资料库",
      [...summary,"保留所选原件及解析文本。到资料库后再开始本机提炼，确认前不会生效。不会发送给 ChatGPT。"].join("\n"),
      "保存并前往资料库"))return null
    const ids:number[]=[]
    for(const {name,text,original} of documents){
      requireValid(live(v)&&same(space,session),"ERR_APPROVAL_STALE")
      if(!original.imported){
        const saved=await saveParsedDocument(studio,name,original.bytes,{text,mime:original.mime},undefined,undefined,space===home?undefined:space)
          .catch(()=>{throw Error("ERR_DOCUMENT_IMPORT")})
        requireValid(saved.result,"ERR_DOCUMENT_IMPORT")
        original.imported=saved.result
      }
      ids.push(original.imported)
    }
    return ids
  })
  async function savedPlan(ref:TaskRef){
    requireValid(exact(ref,["id","space"])&&valid(ref.id)&&valid(ref.space))
    const state=await list()
    const plan=state.plans.find(p=>p.id===ref.id&&p.space===ref.space)
    requireValid(plan&&valid(plan.session)&&sha(plan.answer)===plan.hash,"ERR_SCOPE_INVALID")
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
    if(attached&&active?.space===ref.space&&active.id===attached.session&&
      attached.job.id===ref.id&&attached.job.space===ref.space)return attached.job
    return loop?.id===ref.id&&loop.space===ref.space?loop:undefined
  }
  type PlanGate={stage:string;controlled:boolean;dispatch?:NativeGate}
  const planGate=(ref:TaskRef)=>send<PlanGate>({op:"dispatch.inspect",space:ref.space,id:ref.id})
  bind("loop-status",false,async ref=>{
    const job=activeLoop(ref)
    const status=await job?.progress()
    if(job&&status===null&&attached?.job===job)attached=undefined
    if(!job||!status||!canDispatch||["authorizing","stopping"].includes(status.stage))return status??null
    const view=await planGate(ref)
    if(!view.controlled)return status
    const dispatch=gates.issue(view.dispatch,ref.space,ref.id,()=>activeLoop(ref)===job&&!job.stopped())
    const stage=view.stage==="paused"||view.stage==="pausing"?view.stage:status.stage
    return {...status,stage,dispatch,controlled:true}
  })
  bind("loop-hold",false,async input=>{
    requireValid(exact(input,["ref","paused"])&&typeof input.paused==="boolean")
    const job=activeLoop(input.ref)
    if(!job||!canDispatch||(await planGate(input.ref)).controlled)return false
    return job.hold(input.paused)
  })
  bind("loop-stop",false,async ref=>activeLoop(ref)?.stop()??false)
  bind("loop-run",true,async(value,v)=>{
    requireValid(authority&&!leaving&&!attached,"ERR_PLAN_BLOCKED")
    requireValid(exact(value,["ref","sources"])&&Array.isArray(value.sources))
    requireValid(exact(value.ref,["id","space"])&&valid(value.ref.id)&&valid(value.ref.space))
    const foreground=()=>live(v)&&win.isVisible()&&win.isFocused()&&win.isEnabled()
    loop=new ProjectLoop(value.ref.id,value.ref.space,send)
    try{
      const {plan}=await savedPlan(value.ref)
      if(plan.delivered)return detail(value.ref)
      if(loop.stopped())return null
      requireValid(!plan.blocked&&!confirmedPlans.has(plan.id),"ERR_PLAN_BLOCKED")
      const sources=resolveSources(value.sources,plan.space,plan.action,"loop:"+plan.id)
      requireValid(new Set(value.sources.map((s:ProjectSource)=>s.snapshot)).size===sources.length)
      requireValid(loopChannel,"ERR_LOOP_ACCOUNT")
      const {criterion}=await send<{criterion:string}>({op:"plan.preview",...value.ref,sources})
      if(loop.stopped())return null
      requireValid(foreground(),"ERR_APPROVAL_STALE")
      return await loop.run(plan,sources,loopChannel,
        summary=>confirm(v,"Centaurus · 多步自主执行","允许 ChatGPT 根据每一步结果继续？",
          summary+"\n\n"+criterion+" 核验前可修订候选，合并相同正文时保留全部来源对应关系。","允许本次执行"),
        foreground,()=>{
          confirmedPlans.add(plan.id)
          for(const s of value.sources)selected.delete(s.snapshot)
        })
    }catch(error){
      if(loop.authorized()&&live(v)){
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
  async function control(input:Omit<TaskControl,"action">&{action:TaskControl["action"]|"recover"},v:number,candidate?:{name:string;text:string},gate_guard?:string){
    const {space,id,revision,action,goal}=input
    const ref={space,id}
    const token=key(),binding=space+"/"+id
    const hold=holds.get(binding)
    requireValid(live(v),"ERR_APPROVAL_STALE")
    const request={...ref,revision,action,op_key:token,goal,gate_guard,hold:action==="link"?undefined:hold,candidate}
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
    const ref={space:task.space,id:task.id}
    let started:TaskDetail
    try{started=await control({...ref,revision:task.revision,action:"advance"},v)}
    catch(e){
      // Admission failed before debit. Keep the committed task visible.
      if(e instanceof Error&&["ERR_WORKERS_BUSY","ERR_DISPATCH_HELD"].includes(e.message))return detail(ref)
      throw e
    }
    if(started.state!=="running")return started
    // Fast local tools normally finish before the first paint. Never wait
    // for inference or loop on this IPC handler.
    await new Promise(resolve=>setTimeout(resolve,50))
    return detail(ref)
  }
  bind("control",false,async(input:TaskControl,v)=>{
    const hasGoal=input?.action==="amend"||input?.action==="link"
    requireValid(exact(input,["space","id","revision","action",...(hasGoal?["goal"]:[])])&&
      ["pause","resume","stop","advance","renew","amend","link","correct"].includes(input.action)&&Number.isSafeInteger(input.revision))
    const {space,id,action,goal}=input
    if(action==="amend")requireValid(typeof goal==="string"&&!!goal.trim()&&[...goal].length<=500&&!isLearnCommand(goal))
    let guard:string|undefined
    const task=await detail({space,id})
    requireValid(task.revision===input.revision&&task.state!=="needs_review","ERR_APPROVAL_STALE")
    const editingRun=(action==="pause"||action==="amend")&&(task.state==="queued"||task.state==="running")
    if(canDispatch&&(editingRun||action==="advance")){
      const view=await planGate({space,id})
      requireValid(view.stage!=="paused"&&view.stage!=="pausing","ERR_DISPATCH_HELD")
      // Once an edit lease exists, the store checks it and the dispatch
      // gate separately. The lease itself hides new dispatch actions.
      if(action!=="amend"){
        requireValid(view.dispatch?.action==="hold"&&view.dispatch.expected_revision===task.revision,"ERR_APPROVAL_STALE")
        guard=view.dispatch.guard
      }
    }
    if(action==="correct"){
      requireValid(task.state==="failed"&&task.routing?.executor==="checked_patch"&&task.sources.length===2&&!task.paused)
      const selected=await pick(space,"patch",v)
      if(!selected.length)return null
      requireValid(selected.length===1,"ERR_INPUT_INVALID")
      const [candidate]=resolveSources(selected,space,"patch")
      const summary=[task.goal,"原版 · "+task.sources[0].name+" · "+task.sources[0].hash.slice(0,12),
        "新候选 · "+candidate.name+" · "+sha(candidate.text).slice(0,12),routeNotes(task.routing),
        "保留原版和上次失败记录，共用本任务预算。"].join("\n")
      if(!await confirm(v,"任务预览","替换候选并复验",summary,"确认执行"))return null
      return dispatch(await control(input,v,candidate),v)
    }else if(action==="link"){
      requireValid(valid(goal),"ERR_SCOPE_INVALID")
      if(!await confirm(v,"引用任务",task.goal,"仅在所选同项目会话中添加引用，保留原任务和原验收。","添加引用"))return null
    }else if(action==="amend"||action==="advance"||action==="renew"){
      if(action==="renew")requireValid(task.state==="waiting_approval"&&!task.paused,"ERR_APPROVAL_STALE")
      requireValid(task.managed===1&&task.outcome==="pending","ERR_APPROVAL_STALE")
      const files=task.sources.map(s=>s.name+" · "+s.hash.slice(0,12))
      const summary=[goal??task.goal,...files,task.routing?routeNotes(task.routing):task.criterion,"仅在本机执行，保留旧证据，共用原任务预算。"].join("\n")
      if(!await confirm(v,"任务预览",task.routing?.executor==="poster"?"排版海报":localLabels[task.action],summary,"确认执行"))return null
    }else if(action==="stop"){
      if(!await confirm(v,"停止任务",task.goal,"保留已有记录，停止尚未执行的工作。","停止任务"))return null
    }else if(action==="resume"&&!holds.has(space+"/"+id)){
      if(!await confirm(v,"解除暂停",task.goal,"仅解除上次编辑留下的暂停，不会自动重发。","解除暂停"))return null
      return control({...input,action:"recover"},v)
    }
    const result=await control(input,v,undefined,guard)
    return action==="amend"||action==="renew"?dispatch(result,v):result
  })
  bind("run",true,async(value,v)=>{
    requireValid(exact(value,["ticket","input"])&&drafts.has(value.ticket),"ERR_APPROVAL_STALE")
    const d:LocalInput=value.input
    const optional=["canvas","executor","delivery"].filter(name=>d&&Object.hasOwn(d,name))
    requireValid(exact(d,["space","action","goal","sources","session","generation",...optional])&&valid(d.space)&&typeof d.action==="string"&&
      Object.hasOwn(localLabels,d.action)&&typeof d.goal==="string"&&d.goal.length<=1000&&!isLearnCommand(d.goal))
    requireValid((d.executor===undefined||["tool","write","repair","inspect","poster","skill","checked_patch"].includes(d.executor))&&
      (d.delivery===undefined||d.delivery==="message"))
    requireValid(valid(d.session)&&same(d.space,d.session)&&Number.isSafeInteger(d.generation)&&d.generation>0,"ERR_SCOPE_INVALID")
    const files=resolveSources(d.sources,d.space,d.action,sessionScope(d.session))
    const state=await list()
    const space=state.spaces.find(s=>s.id===d.space)
    requireValid(space,"ERR_SCOPE_INVALID")
    const mode=d.action==="review"||d.action==="patch"?"coding":"work"
    // A completed turn advances the generation. Reconcile a lost reply without re-previewing it.
    if(drafts.get(value.ticket)){
      const saved=await detail({id:value.ticket,space:space.id})
      requireValid(saved.session===d.session&&saved.action===d.action&&saved.goal===d.goal&&
        drafts.get(value.ticket)===sha(JSON.stringify(d)),
        "ERR_IDEMPOTENCY_CONFLICT")
      return saved
    }
    requireValid(!d.canvas||state.home===d.space,"ERR_SCOPE_INVALID")
    const selectedView=d.canvas?await ext.selected(d.space,d.session,value.ticket,d.canvas,v):undefined
    if(selectedView===null)return null
    const sources=[...selectedView?.sources??[],...files]
    const profile=await ext.profile({space:d.space,action:"get"})
    const matches=studio && mode==="work" && ["tool","write","skill"].includes(d.executor??"tool")
      ? await recall(studio,d.space,d.goal,sources) : []
    const epoch=sessionEpoch,language=botLanguage()
    const current=()=>live(v)&&!disconnected&&epoch===sessionEpoch&&same(d.space,d.session)&&
      language===botLanguage()&&drafts.get(value.ticket)===""
    const gated=knowledgeEnabled()&&!!matches.length&&d.executor!=="write"
    let picks
    if(gated){
      requireValid(profile.knowledgeCapacity&&studio&&current(),"ERR_APPROVAL_STALE")
      picks=await chooseKnowledge(win,studio,space.name+" · "+space.id.slice(0,8),matches,()=>current()&&knowledgeEnabled())
      if(!picks)return null
    }
    // Keep the legacy writer's byte limit. When picks are present only
    // the store can decide which optional items fit the project budget.
    const room=8000-sources.reduce((n,s)=>n+Buffer.byteLength(s.text),0)
    const knowledge:typeof matches=[]
    for(const entry of picks?[]:matches){
      if(d.executor!=="write"||Buffer.byteLength(JSON.stringify(
        [...knowledge,entry].map(k=>[k.name,k.body])))<=room)knowledge.push(entry)
    }
    const draft={space:d.space,session:d.session,generation:d.generation,action:d.action,goal:d.goal,
      knowledge:picks?picks.map(item=>item.mode+":"+item.seal):knowledge.length?knowledge.map(item=>item.seal):undefined,
      executor:d.executor,delivery:d.delivery,policy:profile.revision,sources,id:value.ticket,mode,revision:space.revision,
      bindings:authorizedBindings(d.sources,selectedView?.sources.length)}
    const {digest,criterion,routing,checklist}=await send<{digest:string;criterion:string;routing:Routing;checklist?:string[]}>({op:"task.mode.preview",draft})
    requireValid(current()&&(!picks||knowledgeEnabled()&&matchesPlan(routing,picks)),"ERR_APPROVAL_STALE")
    const announce=(submitted:boolean)=>{
      if(conversationTag&&live(v)&&checklist?.length&&same(d.space,d.session))
        win.webContents.send("project-execution-plan",{space:d.space,session:d.session,generation:d.generation,
          id:value.ticket,steps:checklist,submitted})
    }
    announce(false)
    const names=sources.map((s,i)=>(i+1)+". "+s.name+"  ·  "+sha(s.text).slice(0,12)).join("\n")
    const cited=knowledge.map(k=>"引用"+(k.scope==="personal"?"个人通用":"项目")+"知识 · "+k.name+" v"+k.version+"（"+k.filename+" v"+k.sourceVersion+"）").join("\n")
    const skipped=picks?0:matches.length-knowledge.length
    const summary=[d.goal,criterion,names,cited,skipped?"输入空间不足，跳过 "+skipped+" 条知识。":"",
      routeNotes(routing),d.canvas?.backfill?"交付后向所选画布添加版本卡。":"", "保存输入快照和成果，不写回原件。"].filter(Boolean).join("\n\n")
    if(!await confirm(v,"任务预览",space.name+" · "+(routing.executor==="poster"?"排版海报":localLabels[d.action]),summary,"确认执行"))return null
    await selectedView?.check()
    requireValid(current()&&(!picks||knowledgeEnabled()),"ERR_APPROVAL_STALE")
    drafts.set(value.ticket,sha(JSON.stringify(d)))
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
    announce(true)
    const result=await dispatch(task,v)
    if(d.canvas?.backfill&&result.state==="completed"){
      // A projection can be retried on the next view open. Never resubmit the task.
      await ext.sync(d.space,d.canvas.board,d.canvas.revision).catch(()=>undefined)
    }
    return result
  })
  bind("detail",false,async ref=>{requireValid(exact(ref,["space","id"]));return detail(ref)})
  bind("review",true,async(ref:ReviewIntent,v)=>{
    const fields=["space","id","hash","revision","decision"]
    requireValid((exact(ref,fields)||exact(ref,[...fields,"reviewSeal"])&&typeof ref.reviewSeal==="string")&&
      ["accept","reject"].includes(ref.decision))
    const current=await detail(ref)
    requireValid(current.reviewSeal===ref.reviewSeal&&(!current.runtimeRun||!!current.reviewSeal),"ERR_APPROVAL_STALE")
    requireValid(current.state==="completed"&&!current.paused&&current.revision===ref.revision&&current.hash===ref.hash&&current.outcome==="pending","ERR_APPROVAL_STALE")
    // Every page contains the complete authorized project directory. A
    // decision on one task must not queue reads of every page of history.
    const {spaces}=await send<Pick<ProjectState,"spaces">>({op:"space.page",after:null})
    const project=spaces.find(s=>s.id===ref.space)
    requireValid(project,"ERR_SCOPE_INVALID")
    const accept=ref.decision==="accept",action=accept?"验收通过":"不采用"
    requireValid(!accept||!current.invalidated,"ERR_APPROVAL_STALE")
    const count=current.artifacts?.length||1
    const effect=accept?"确认后，这次交付的全部成果将一并通过验收。":"确认后，这次交付的全部成果都将标记为未采用，历史记录保留。"
    if(!await confirm(v,"任务验收",action+" · "+project.name,
      [effect+"共 "+count+" 项。",...(current.runtimeRun?["原会话　"+current.session.slice(0,8)+" · 执行 #"+current.attempt+
        "\n执行标识　"+current.runtimeRun+"\n证据摘要　"+current.artifacts![0].proof]:[]),
        "任务目标　"+current.goal,"验收条件　"+current.criterion,"执行证据　"+current.evidence,...(current.artifacts?.length?
        current.artifacts.map(a=>(a.filename||"消息")+" · v"+a.version+"\nSHA-256  "+a.hash):
        [current.filename+"\nSHA-256  "+current.hash])].join("\n\n"),action))return null
    if(current.runtimeRun){
      const latest=await detail(ref)
      requireValid(live(v)&&latest.reviewSeal===current.reviewSeal,"ERR_APPROVAL_STALE")
    }
    return send({op:"task.review",space:ref.space,id:ref.id,revision:ref.revision,hash:ref.hash,accept})
  })
  bind("export",true,async(ref,v)=>{
    requireValid(exact(ref,["space","id"]))
    const task=await detail(ref)
    requireValid(task.state==="completed"&&task.filename&&task.hash,"ERR_SCOPE_INVALID")
    const ext=extname(task.filename)
    requireValid(([".md",".patch"].includes(ext)||ext===".svg"&&task.routing?.executor==="poster")&&basename(task.filename)===task.filename)
    const path=await dialog.showSaveDialog(win,{title:"导出成果副本",defaultPath:task.filename,filters:[{name:"纯文本成果",extensions:[ext.slice(1)]}]})
    if(!path.filePath||path.canceled)return false
    requireValid(live(v)&&extname(path.filePath).toLowerCase()===ext)
    await writeFile(path.filePath,task.output,{flag:"wx"}).catch(()=>{throw Error("ERR_EXPORT_EXISTS")})
    return true
  })
  // This object stays in the main process. Only the authenticated personal
  // window can initiate a copy. It cannot supply a project or task key.
  return {
    list,
    canRetireKnowledge,
    onContextReset:(reset:()=>void)=>{resetContext=reset},
    recipient:(enabled:boolean)=>{runningMember?.cancel.abort();recipient=enabled;recipientEpoch++;learning?.clear()},
    bindMember:channel=>{requireValid(!memberChannel);memberChannel=channel},
    deleteBoard:async(board:number,revision:number)=>{
      requireValid(studio&&!deletingBoard)
      deletingBoard=true
      try{
        const remove=()=>studio({op:"delete_board",board,revision})
        const dir=join(app.getPath("userData"),"project-tasks")
        await ready()
        requireValid(directoryAccess&&(canDistribute||directoryAccess==="maintenance"||directoryAccess==="absent")&&!disconnected,"ERR_SCOPE_INVALID")
        const index=join(dir,"extension-directory.sqlite3")
        if(directoryAccess==="absent"){
          // Recheck at deletion, not just at the daemon handshake. An index
          // that appeared since startup must be reopened with a coordinator.
          for(const ext of ["-journal","-shm","-wal",""])requireValid(!await existing(index+ext),"ERR_SCOPE_INVALID")
          requireValid(!disconnected,"ERR_SCOPE_INVALID")
          return await remove()
        }
        if(directoryAccess==="legacy"&&!await identity(index))return await remove()
        const document=epoch
        const state=await studio<import("../../shared/desktop").Snapshot>({op:"state"})
        const selected=state.boards.find(b=>b.id===board)
        requireValid(selected&&selected.revision===revision,"ERR_APPROVAL_STALE")
        const space=selected.space??(await list()).home
        const stamp=await send<{library:string}>({op:"directory.board",space,board})
        requireValid(/^[0-9a-f]{64}$/.test(stamp.library),"ERR_APPROVAL_STALE")
        // DIR3 quarantines links before Studio can recycle this board ID.
        return await directoryGateway(directoryAccess,send,dir,directoryTag,space,()=>!disconnected&&live(document))
          .deleteBoard(stamp.library,board,remove)
      }finally{deletingBoard=false}
    },
    scope:async()=>{
      await ready()
      requireValid(!busy,"ERR_SCOPE_INVALID")
      return currentScope()
    },
    background:()=>loop?.authorized()?loop:attached?.job,
    invalidateDispatch:()=>{runningMember?.cancel.abort();gates.clear()},
    ensureLedger:async()=>{await ready()},
    async leave(run:ProjectLoop,stop:boolean){
      if(!await prepareLoopExit(run,currentLoop,stop))return false
      leaving=true
      return true
    },
    bindLoop:channel=>{requireValid(!loopChannel);loopChannel=channel},
    contextJournal:()=>disconnected?undefined:contexts,
    planningPermit:async()=>{
      try{
        requireValid(!busy,"ERR_APPROVAL_STALE")
        const permit=await send<string>({op:"plan.permission",...currentScope()})
        requireValid(!busy&&typeof permit==="string"&&/^[a-f0-9]{64}$/.test(permit))
        return permit
      }catch(error){
        throw error instanceof Error&&error.message==="ERR_PROJECT_RULE"?"ERR_PROJECT_RULE":"ERR_POLICY_CHANGED"
      }
    },
    target:async()=>{
      requireValid(!busy,"ERR_APPROVAL_STALE")
      const state=await list()
      const space=active?.space??state.home
      const selected=state.spaces.find(p=>p.id===space)
      requireValid(selected,"ERR_SCOPE_INVALID")
      return {space,home:state.home,name:selected.name,session:active?.id}
    },
    save:async(home,plan,active)=>{
      requireValid(!busy&&active(),"ERR_APPROVAL_STALE")
      busy=true
      try{
        const state=await list()
        const scope=currentScope()
        requireValid(valid(home)&&(scope?.space??state.home)===home&&active(),"ERR_SCOPE_INVALID")
        return await send<PlanRow>({op:"plan.save",plan,...scope})
      }finally{busy=false}
    },
  } satisfies ProjectBridge & {invalidateDispatch:()=>void;list:()=>Promise<ProjectState>;canRetireKnowledge:()=>boolean;deleteBoard:(board:number,revision:number)=>Promise<unknown>;background:()=>ProjectLoop|undefined;leave:(run:ProjectLoop,stop:boolean)=>Promise<boolean>;ensureLedger:()=>Promise<void>}
}
