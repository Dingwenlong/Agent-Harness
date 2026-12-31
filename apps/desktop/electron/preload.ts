import { contextBridge, ipcRenderer, webUtils } from "electron"
import type { Desktop } from "../shared/desktop"
import type {FileOffer} from "../shared/conversation"
import {validKnowledgeLimit,type ProfileRequest} from "../shared/projectTasks"
import type {TeamFields} from "../shared/homeChat"
import {isLearnCommand} from "../shared/learning"

// The workspace can read a profile, but cannot supply a new permission
// payload. Capture the displayed controls before the page handles the click.
let rulesClick:Exclude<ProfileRequest,{action:"get"}>|undefined
window.addEventListener("click",event=>{
  rulesClick=undefined
  const button=event.target
  if(!event.isTrusted||!document.hasFocus()||!(button instanceof HTMLButtonElement)||
    !button.matches(".pr-footer button[data-save-rules]:enabled,.pr-capacity button[data-save-capacity]:enabled")||
    !button.getClientRects().length)return
  const form=button.closest<HTMLElement>(".project-rules")
  if(!form||form.closest("[inert]"))return
  const {space,revision}=form.dataset
  if(button.hasAttribute("data-save-capacity")){
    const input=form.querySelector<HTMLInputElement>('input[name="knowledgeCapacity"]:enabled')
    if(!input||!input.getClientRects().length||!space||!input.dataset.revision||
      !validKnowledgeLimit(input.value))return
    const intent=rulesClick={action:"capacity" as const,space,revision:Number(input.dataset.revision),bytes:Number(input.value)}
    setTimeout(()=>{if(rulesClick===intent)rulesClick=undefined},0)
    return
  }
  const toggle=(name:string)=>form.querySelector<HTMLInputElement>('input[type="checkbox"][name="'+name+'"]:enabled')?.checked
  const no_model=toggle("no_model"),skill=toggle("skill"),inspector=toggle("inspector"),poster=toggle("poster")
  const required=form.querySelector<HTMLInputElement>('input[name="required"]:enabled')?.value
  const raw=form.querySelector<HTMLTextAreaElement>('textarea[name="cases"]:enabled')?.value
  if(!space||!revision||no_model===undefined||skill===undefined||inspector===undefined||
    poster===undefined||required===undefined||raw===undefined)return
  let cases
  try{cases=raw.trim()?JSON.parse(raw):[]}catch{return}
  const intent=rulesClick={action:"set" as const,space,revision:Number(revision),
    settings:{model:"off" as const,no_model,skill,inspector,poster,required,cases}}
  setTimeout(()=>{if(rulesClick===intent)rulesClick=undefined},0)
},true)

// Files and paths stay in the isolated world. Only a native gesture can
// create an offer, and it can be redeemed once by the mounted composer.
let receive:((offer:FileOffer)=>void)|undefined
let pending:{token:string;paths:string[]}|undefined
function capture(event:ClipboardEvent|DragEvent){
  if(!event.isTrusted||!(event.target instanceof Element))return
  const data=event instanceof ClipboardEvent?event.clipboardData:event.dataTransfer
  if(!data?.files.length)return
  const area=event.target.closest(".ct-composer.unified")?.querySelector("textarea")
  if(event.type==="drop")event.preventDefault()
  if(!receive||!area||area.disabled||area.readOnly||area.closest("[inert]")||
     event.type==="paste"&&(document.activeElement!==area||event.target!==area))return
  const paths=Array.from(data.files,file=>webUtils.getPathForFile(file)).filter(Boolean)
  if(!paths.length)return
  event.preventDefault()
  event.stopPropagation()
  const token=crypto.randomUUID()
  pending={token,paths}
  setTimeout(()=>{if(pending?.token===token)pending=undefined},15000)
  receive({token,count:paths.length})
}
window.addEventListener("paste",capture,true)
window.addEventListener("drop",capture,true)
window.addEventListener("dragover",event=>{
  if(event.dataTransfer?.types.includes("Files"))event.preventDefault()
},true)
// The embedded text view shares the window backdrop, never the underlying
// workspace contents. Keep the workspace mounted so its scroll and draft survive.
ipcRenderer.on("work-surface-visible",(_event,visible)=>{
  document.documentElement.toggleAttribute("data-work-surface",visible===true)
})
// A send must start on the visible composer, before awaiting a pending draft
// save. The returned closure can only consume that exact gesture once.
let chatGesture:{ticket:string;body:string;original?:string;fields?:TeamFields}|undefined
let recipient=false,receiver=0
function captureChat(event:MouseEvent|KeyboardEvent){
  chatGesture=undefined
  if(recipient)return
  if(!event.isTrusted||!document.hasFocus()||!(event.target instanceof Element))return
  const box=event.target.closest(".ct-composer")
  const button=box?.querySelector<HTMLButtonElement>("button.ct-send[data-chat-ticket]:enabled")
  const field=box?.querySelector<HTMLTextAreaElement>("textarea:enabled")
  if(!button?.dataset.chatTicket||!field||!button.getClientRects().length||!field.getClientRects().length||box?.closest("[inert]"))return
  if(event instanceof KeyboardEvent){
    if(event.target!==field||event.key!=="Enter"||event.shiftKey||event.repeat||event.isComposing||event.keyCode===229)return
  }else if(!button.contains(event.target))return
  const inputs=box?.closest(".composer-stage")?.nextElementSibling?.querySelectorAll<HTMLInputElement|HTMLTextAreaElement>(".home-team-fields :is(input,textarea)")
  let fields:TeamFields|undefined
  if(inputs?.length&&Array.from(inputs).some(el=>el.value)){
    if(inputs.length!==3||!Array.from(inputs).every(el=>el.getClientRects().length&&!el.disabled))return
    fields={required:inputs[0].value,source:inputs[1].value,examples:inputs[2].value}
  }
  const body=field.value.trim()
  if(isLearnCommand(body))return
  const bound=chatGesture={ticket:button.dataset.chatTicket,body,...body!==field.value?{original:field.value}:{},...(fields&&{fields})}
  setTimeout(()=>{if(chatGesture===bound)chatGesture=undefined},0)
}
window.addEventListener("click",captureChat,true)
window.addEventListener("keydown",captureChat,true)
// The pending stop token stays in this isolated world. A synthetic click
// or a gesture delayed from a previous request cannot release another lease.
let memberStop:string|undefined
window.addEventListener("click",function captureMemberStop(event){
  if(!memberStop||!recipient||!event.isTrusted||!document.hasFocus()||!(event.target instanceof Element))return
  const button=event.target.closest<HTMLButtonElement>("button[data-member-stop]:enabled")
  if(!button||!button.getClientRects().length||button.closest("[inert]"))return
  void ipcRenderer.invoke("project-bot-stop",memberStop).catch(()=>{})
},true)
// Drain the independent host only from the visible, focused handoff button.
// No renderer can pass a free-form desktop action or a profile through here.
let transfer:string|undefined
window.addEventListener("click",event=>{
  transfer=undefined
  if(!event.isTrusted||!document.hasFocus()||!(event.target instanceof Element))return
  const button=event.target.closest<HTMLButtonElement>("button[data-runtime-handoff]:enabled")
  if(!button||!button.getClientRects().length||button.closest("[inert]"))return
  const key=transfer=button.dataset.runtimeHandoff
  setTimeout(()=>{if(transfer===key)transfer=undefined},0)
},true)
// One trusted click allows just its named learning action in this turn.
// The host separately verifies the document and the native review.
let learningClick:{action:string}|undefined
window.addEventListener("click",function captureLearning(event){
  learningClick=undefined
  if(!event.isTrusted||!document.hasFocus()||!(event.target instanceof Element))return
  const button=event.target.closest<HTMLButtonElement>("button[data-learning-action]:enabled")
  if(!button?.dataset.learningAction||!button.getClientRects().length||button.closest("[inert]"))return
  const key=learningClick={action:button.dataset.learningAction}
  setTimeout(()=>{if(learningClick===key)learningClick=undefined},0)
},true)
function learningGesture(action:unknown){
  const click=learningClick
  learningClick=undefined
  if(!click||click.action!==action||!document.hasFocus())throw Error("ERR_LEARNING_CHANGED")
}
const api: Desktop = {
  learning:{
    discardTeaching:()=>ipcRenderer.invoke("project-learning-discard-teaching"),
    teach:async(space,task,example)=>{
      learningGesture(example?.verify?"teaching.verify":"teaching.draft")
      return ipcRenderer.invoke("project-learning-teach",{space,task,example})
    },
    template:async(space,action,template)=>{
      learningGesture("template."+action)
      return ipcRenderer.invoke("project-learning-template",{space,action,template})
    },
    available:()=>ipcRenderer.invoke("project-learning-available"),
    eligible:(space,task)=>ipcRenderer.invoke("project-learning-eligible",{space,task}),
    clear:()=>ipcRenderer.invoke("project-learning-clear"),
    read:(space,request)=>recipient&&request?.action==="history.list"?Promise.reject(Error("ERR_LEARNING_CHANGED")):
      ipcRenderer.invoke("project-learning-read",{space,request}),
    recover:async space=>{
      learningGesture("recover")
      return ipcRenderer.invoke("project-learning-recover",space)
    },
    apply:async(space,request)=>{
      learningGesture(request?.action)
      if(recipient&&typeof request.action==="string"&&request.action.startsWith("history."))throw Error("ERR_LEARNING_CHANGED")
      return ipcRenderer.invoke("project-learning-apply",{space,request})
    },
  },
  bots:{
    available:()=>ipcRenderer.invoke("project-bot-available"),
    recover:space=>ipcRenderer.invoke("project-bot-recover",space),
    read:(space,request)=>ipcRenderer.invoke("project-bot-read",{space,request}),
    apply:async(space,request,launch)=>{
      if((request?.action==="assignment.request"||launch)&&!recipient)throw Error("ERR_BOT_CHANGED")
      if(!launch)return ipcRenderer.invoke("project-bot-apply",{space,request})
      if(memberStop)throw Error("ERR_BOT_CHANGED")
      const stop=memberStop=crypto.randomUUID().replaceAll("-","")
      try{return await ipcRenderer.invoke("project-bot-apply",{space,request,launch,stop})}
      finally{if(memberStop===stop)memberStop=undefined}
    },
  },
  recipient:async enabled=>{
    if(typeof enabled!=="boolean")return false
    const generation=++receiver
    recipient=true
    chatGesture=undefined
    document.querySelectorAll("button[data-chat-ticket]").forEach(el=>el.removeAttribute("data-chat-ticket"))
    const ok=await ipcRenderer.invoke("personal-recipient",enabled)
    if(ok!==true||generation!==receiver)return false
    recipient=enabled
    return true
  },
  locale:command=>ipcRenderer.invoke("locale",command),
  onLocale:listener=>{
    const receive=(_:unknown,snapshot:import("../shared/uiLocale").LocaleState)=>listener(snapshot)
    ipcRenderer.on("locale-changed",receive)
    return ()=>ipcRenderer.removeListener("locale-changed",receive)
  },
  runtime:request=>{
    if(request?.action==="handoff"){
      const key=transfer
      transfer=undefined
      if(!key||key!==(request.row??"desktop"))return Promise.resolve({error:"cancelled"})
    }
    return ipcRenderer.invoke("runtime",request)
  },
  onRuntimeClosed:receive=>{
    const clear=()=>receive()
    ipcRenderer.on("runtime-closed",clear)
    return ()=>ipcRenderer.removeListener("runtime-closed",clear)
  },
  homeChat: request=>!request||!["prepare","poll","stop","review","save","context"].includes(request.action)
    ?Promise.resolve({error:"ERR_INVALID_REQUEST"}):recipient&&(request.action==="context"||request.action==="prepare")?
      Promise.resolve({error:"ERR_POLICY_CHANGED"}):ipcRenderer.invoke("personal-chat",request),
  claimChat:(ticket,body,fields)=>{
    if(recipient)return
    const generation=receiver
    const gesture=chatGesture
    chatGesture=undefined
    if(!gesture||gesture.ticket!==ticket||gesture.body!==body||gesture.fields?.required!==fields?.required||
      gesture.fields?.source!==fields?.source||gesture.fields?.examples!==fields?.examples)return
    const expires=performance.now()+10_000
    let consumed=false
    return ()=>{
      if(consumed||recipient||generation!==receiver||!document.hasFocus()||performance.now()>=expires)return Promise.resolve({error:"ERR_POLICY_CHANGED"})
      consumed=true
      return ipcRenderer.invoke("personal-chat",{action:"send",...gesture})
    }
  },
  library: {
    list: scope => ipcRenderer.invoke("library-list", scope),
    extract: (scope,ids,space) => ipcRenderer.invoke("library-extract",{scope,ids,space}),
    cancel: () => ipcRenderer.invoke("library-cancel"),
    progress: notify => {
      const listener = (_: unknown, message:string) => notify(message)
      ipcRenderer.on("library-progress", listener)
      return () => { ipcRenderer.off("library-progress",listener) }
    },
    save: (scope,draft,edit,space) => ipcRenderer.invoke("library-save",{scope,draft,edit,space}),
    review: (scope,ids,decision) => ipcRenderer.invoke("library-review",{scope,ids,decision}),
  },
  hasStudio: () => ipcRenderer.invoke("has-studio"),
  projects: {
    onFiles:notify=>{
      receive=notify
      return ()=>{if(receive===notify){receive=undefined;pending=undefined}}
    },
    attachFiles:(token,scope)=>{
      if(!pending||pending.token!==token)return Promise.reject(Error("请重新粘贴或拖入文件。"))
      const {paths}=pending
      pending=undefined
      return ipcRenderer.invoke("project-attach",{paths,scope})
    },
    dispatch:token=>ipcRenderer.invoke("project-dispatch",token),
    execution:target=>ipcRenderer.invoke("project-execution",target),
    onPlan:notify=>{
      const listener=(_:unknown,preview:import("../shared/conversation").ExecutionPreview)=>notify(preview)
      ipcRenderer.on("project-execution-plan",listener)
      return ()=>{ipcRenderer.off("project-execution-plan",listener)}
    },
    excerpts:input=>ipcRenderer.invoke("project-excerpts",input),
    history:input=>ipcRenderer.invoke("project-history",input),
    marks:input=>ipcRenderer.invoke("project-marks",input),
    center:{
      initial:()=>ipcRenderer.invoke("project-console-available",{view:"center",initial:true}),
      available:()=>ipcRenderer.invoke("project-console-available",{view:"center"}),
      page:input=>ipcRenderer.invoke("project-list",{...input,view:"center"}),
      resolve:(snapshot,ref)=>ipcRenderer.invoke("project-list",{view:"center",snapshot,ref}),
      watch:snapshot=>ipcRenderer.invoke("project-console-watch",{view:"center",snapshot}),
      release:snapshot=>ipcRenderer.invoke("project-console-release",{view:"center",snapshot}),
      close:snapshot=>ipcRenderer.invoke("project-console-close",{view:"center",snapshot}),
    },
    console:{
      available:()=>ipcRenderer.invoke("project-console-available"),
      snapshot:input=>ipcRenderer.invoke("project-console-snapshot",input),
      detail:target=>ipcRenderer.invoke("project-console-detail",target),
      openTask:target=>ipcRenderer.invoke("project-console-open",target),
      watch:snapshot=>ipcRenderer.invoke("project-console-watch",snapshot),
      release:snapshot=>ipcRenderer.invoke("project-console-release",snapshot),
      onUpdate:notify=>{
        const listener=(_:unknown,snapshot:string,reset:boolean)=>notify(snapshot,reset)
        ipcRenderer.on("project-console-update",listener)
        return ()=>{ipcRenderer.off("project-console-update",listener)}
      },
      close:()=>ipcRenderer.invoke("project-console-close"),
      onDisconnect:notify=>{
        const listener=()=>notify()
        ipcRenderer.on("project-console-disconnected",listener)
        return ()=>{ipcRenderer.off("project-console-disconnected",listener)}
      },
    },
    personalMemory:input=>ipcRenderer.invoke("project-personal-memory",input),
    learning:input=>ipcRenderer.invoke("project-learning",input),
    profile: input=>{
      if(input?.action==="get")return ipcRenderer.invoke("project-profile",input)
      const change=rulesClick
      rulesClick=undefined
      if(!change||input?.action!==(change.action==="set"?"save":"saveCapacity")||Object.keys(input).length!==3||
         change.space!==input.space||change.revision!==input.revision)
        return Promise.reject(Error("请在项目设置中点击保存规则。"))
      return ipcRenderer.invoke("project-profile",change)
    },
    directory: input=>ipcRenderer.invoke("project-directory",input),
    outcome: input=>ipcRenderer.invoke("project-outcome",input),
    reuse: input=>ipcRenderer.invoke("project-reuse",input),
    projection: input=>ipcRenderer.invoke("project-projection",input),
    transition: input=>ipcRenderer.invoke("project-transition",input),
    list: () => ipcRenderer.invoke("project-list"),
    files: () => ipcRenderer.invoke("project-files"),
    create: name => ipcRenderer.invoke("project-create",name),
    sessions: (space,archived,before=null,turnsOnly=false) => ipcRenderer.invoke("project-sessions",{space,archived,before,turnsOnly}),
    openSession: (ref,before=null) => ipcRenderer.invoke("project-open-session",{ref,before}),
    saveSession: input => ipcRenderer.invoke("project-save-session",input),
    archiveSession: (ref,generation,archived) => ipcRenderer.invoke("project-archive-session",{ref,generation,archived}),
    releaseSession: () => ipcRenderer.invoke("project-release-session"),
    select: (space,action,session) => ipcRenderer.invoke("project-sources",{space,action,session}),
    knowledgeSources: (space,session,sources) => ipcRenderer.invoke("project-knowledge-sources",{space,session,sources}),
    selectPlan: ref => ipcRenderer.invoke("project-plan-sources",ref),
    runPlan: (ref,sources) => ipcRenderer.invoke("project-plan-run",{ref,sources}),
    selectLoop: ref => ipcRenderer.invoke("project-loop-sources",ref),
    runLoop: (ref,sources) => ipcRenderer.invoke("project-loop-run",{ref,sources}),
    loopStatus: ref => ipcRenderer.invoke("project-loop-status",ref),
    holdLoop: (ref,paused) => ipcRenderer.invoke("project-loop-hold",{ref,paused}),
    stopLoop: ref => ipcRenderer.invoke("project-loop-stop",ref),
    draft: () => ipcRenderer.invoke("project-draft"),
    run: (ticket,input) => ipcRenderer.invoke("project-run",{ticket,input}),
    control: input => ipcRenderer.invoke("project-control",input),
    detail: ref => ipcRenderer.invoke("project-detail",ref),
    review: intent => ipcRenderer.invoke("project-review",intent),
    export: ref => ipcRenderer.invoke("project-export",ref),
  },
  setCaptionTheme: async (theme,size,colors,followSystem) => {
    if (process.platform === "win32") await ipcRenderer.invoke("shell-caption-theme", {theme,size,colors,followSystem})
  },
  openWork: surface => ipcRenderer.invoke("personal-work-open",surface),
  configuredModels: () => ipcRenderer.invoke("personal-models"),
  loopStart: request => ipcRenderer.invoke("tool-loop-start",request),
  loopStatus: ref => ipcRenderer.invoke("tool-loop-status",ref),
  loopStop: ref => ipcRenderer.invoke("tool-loop-stop",ref),
  startRounds: request => ipcRenderer.invoke("work-rounds-start",request),
  runWorkPlan: selection => ipcRenderer.invoke("work-plan-run",selection),
  personal: (action, revision, flow, ticket, extra) => ipcRenderer.invoke("personal-plan", { action, revision, flow, ticket, ...(extra ?? {}) }),
  previewBundle:(board,kind)=>ipcRenderer.invoke("portable-preview",{board,kind}),
  saveBundle:(token)=>ipcRenderer.invoke("portable-save",token),
  discardBundle:(token)=>ipcRenderer.invoke("portable-discard",token),
  listBundles:(board)=>ipcRenderer.invoke("portable-list",board),
  readBundle:(board,id,revision)=>ipcRenderer.invoke("portable-read",{board,id,revision}),
  switchBundle:(board,id,revision,enabled)=>ipcRenderer.invoke("portable-switch",{board,id,revision,enabled}),
  useSkill:(board,id,revision,item)=>ipcRenderer.invoke("portable-use",{board,id,revision,item}),
  inboxOpen:(board,card)=>ipcRenderer.invoke("inbox-open",{board,card}),
  inboxStatus:()=>ipcRenderer.invoke("inbox-status"),
  inboxList:()=>ipcRenderer.invoke("inbox-list"),
  inboxDisconnect:(board)=>ipcRenderer.invoke("inbox-disconnect",board),
  inboxAction:(session,action)=>ipcRenderer.invoke("inbox-action",{session,action}),
  inboxImport:(session,revision,id)=>ipcRenderer.invoke("inbox-import",{session,revision,id}),
  onInbox:(notify)=>{
    const update=(_:Electron.IpcRendererEvent,value:Parameters<typeof notify>[0])=>notify(value)
    ipcRenderer.on("inbox-update",update)
    return ()=>{ipcRenderer.removeListener("inbox-update",update)}
  },
  toolSearch: (board, mode, query) => ipcRenderer.invoke("tool-search", { board, mode, query }),
  toolDescribe: (binding) => ipcRenderer.invoke("tool-describe", binding),
  progress: (key, known) => ipcRenderer.invoke("chief-progress", { key, known }),
  indexOpen: (board) => ipcRenderer.invoke("index-open", board),
  indexRefresh: (session) => ipcRenderer.invoke("index-refresh", session),
  indexClose: (session) => ipcRenderer.invoke("index-close", session),
  onIndexClosed: (listener) => {
    const closed = (_: Electron.IpcRendererEvent, session: string) => listener(session)
    ipcRenderer.on("index-closed", closed)
    return () => { ipcRenderer.removeListener("index-closed", closed) }
  },
  indexNames: (session, board) => ipcRenderer.invoke("index-names", { session, board }),
  indexSearch: (session, query) => ipcRenderer.invoke("index-search", { session, query }),
  indexDetail: (session, id) => ipcRenderer.invoke("index-detail", { session, id }),
  indexImport: (session, revision, ids) => ipcRenderer.invoke("index-import", { session, revision, ids }),
  command: (cmd) => ipcRenderer.invoke("workspace", cmd),
  read: (id) => ipcRenderer.invoke("content", id),
  find: (query) => ipcRenderer.invoke("find", query),
  importFiles: (previous, space) => ipcRenderer.invoke("import", space ? { previous, space } : previous),
  exportFile: (id) => ipcRenderer.invoke("export", id),
}
contextBridge.exposeInMainWorld("harness", api)
