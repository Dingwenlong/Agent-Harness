import { app, BrowserWindow, dialog } from "electron"
import { createHash, randomBytes } from "node:crypto"
import { lstat, mkdir, open, readFile, writeFile } from "node:fs/promises"
import { basename, extname, join } from "node:path"
import { localLabels, type LocalInput, type ProjectState, type ReviewIntent,
  type TaskDetail, type TaskRef } from "../projectTasks"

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

export function registerProjectTasks(win:BrowserWindow,handle:Register,connect:(args:string[])=>Send){
  let init:Promise<Send>|undefined
  const send=async<T>(cmd:unknown)=> (await (init??=initialize(connect)))<T>(cmd)
  const list=()=>send<ProjectState>({op:"space.list"})
  let epoch=0,busy=false
  const drafts=new Map<string,string>()
  // The renderer can reorder or remove selected versions, never supply file bytes.
  const selected=new Map<string,{space:string;action:string;name:string;text:string}>()
  const reset=()=>{epoch++;drafts.clear();selected.clear()}
  win.webContents.on("did-start-navigation",(_e,_url,_same,main)=>{if(main)reset()})
  win.webContents.on("render-process-gone",reset)
  win.once("closed",reset)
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
  async function detail(ref:TaskRef) {
    requireValid(valid(ref?.id)&&valid(ref.space))
    const task=await send<TaskDetail>({op:"task.detail",space:ref.space,id:ref.id})
    requireValid(task.space===ref.space&&task.id===ref.id&&sha(task.output)===task.hash,"ERR_SCOPE_INVALID")
    return task
  }
  bind("list",false,async input=>{requireValid(input===undefined);return list()})
  bind("create",true,async(name,v)=>{
    requireValid(typeof name==="string"&&name.trim()&&[...name].length<=64&&!/[\p{Cc}\p{Cf}]/u.test(name))
    if(!await confirm(v,"新建项目",name.trim(),"在本机创建独立的项目和首个会话。不会授权目录或联网。","创建项目"))return null
    return send({op:"space.create",id:key(),name:name.trim()})
  })
  bind("sources",true,async(input,v)=>{
    requireValid(exact(input,["space","action"])&&valid(input.space)&&
      ["report","patch","review"].includes(input.action))
    requireValid((await list()).spaces.some(s=>s.id===input.space),"ERR_SCOPE_INVALID")
    const selection=await dialog.showOpenDialog(win,{title:"选择本次任务的文本快照",properties:["openFile","multiSelections"]})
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
    return files.map(file=>{
      if(selected.size>=128)selected.delete(selected.keys().next().value!)
      const snapshot=key()
      selected.set(snapshot,{...file,space:input.space,action:input.action})
      return {name:file.name,snapshot}
    })
  })
  bind("draft",true,async input=>{
    requireValid(input===undefined)
    if(drafts.size>=128)drafts.delete(drafts.keys().next().value!)
    const ticket=key()
    drafts.set(ticket,"")
    return ticket
  })
  bind("run",true,async(value,v)=>{
    requireValid(exact(value,["ticket","input"])&&drafts.has(value.ticket),"ERR_APPROVAL_STALE")
    const d:LocalInput=value.input
    requireValid(exact(d,["space","action","goal","sources"])&&valid(d.space)&&typeof d.action==="string"&&
      Object.hasOwn(localLabels,d.action)&&typeof d.goal==="string"&&d.goal.length<=1000&&Array.isArray(d.sources)&&
      d.sources.length<=8&&d.sources.every(s=>exact(s,["name","snapshot"])&&valid(s.snapshot)))
    const sources=d.sources.map(s=>{
      const picked=selected.get(s.snapshot)
      requireValid(picked&&picked.space===d.space&&picked.action===d.action&&picked.name===s.name,"ERR_SOURCE_STALE")
      return {name:picked.name,text:picked.text}
    })
    const state=await list()
    const space=state.spaces.find(s=>s.id===d.space)
    requireValid(space,"ERR_SCOPE_INVALID")
    const mode=d.action==="review"||d.action==="patch"?"coding":"work"
    const draft={...d,sources,id:value.ticket,mode,session:space.session,revision:space.revision}
    const {digest,criterion}=await send<{digest:string;criterion:string}>({op:"task.mode.preview",draft})
    const prior=drafts.get(value.ticket)
    requireValid(prior===""||prior===digest,"ERR_IDEMPOTENCY_CONFLICT")
    if(!prior){
      const names=sources.map((s,i)=>(i+1)+". "+s.name+"  ·  "+sha(s.text).slice(0,12)).join("\n")
      const summary=[d.goal,criterion,names,"仅在本机处理，保存输入快照和成果。不会向模型发送内容。"].filter(Boolean).join("\n\n")
      if(!await confirm(v,"任务预览",space.name+" · "+localLabels[d.action],summary,"确认执行"))return null
      drafts.set(value.ticket,digest)
      const task=await send<TaskDetail>({op:"task.mode.submit",draft,digest})
      requireValid(task.space===space.id&&task.id===value.ticket&&sha(task.output)===task.hash,"ERR_SCOPE_INVALID")
      return task
    }
    // A lost submit reply can only be reconciled by reading, never dispatched again.
    return detail({id:value.ticket,space:space.id})
  })
  bind("detail",false,async ref=>{requireValid(exact(ref,["space","id"]));return detail(ref)})
  bind("review",true,async(ref:ReviewIntent,v)=>{
    requireValid(exact(ref,["space","id","hash","revision","decision"])&&["accept","reject"].includes(ref.decision))
    const current=await detail(ref)
    requireValid(current.revision===ref.revision&&current.hash===ref.hash&&current.outcome==="pending","ERR_APPROVAL_STALE")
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
    const ext=extname(task.filename)
    requireValid([".md",".patch"].includes(ext)&&basename(task.filename)===task.filename)
    const path=await dialog.showSaveDialog(win,{title:"导出成果副本",defaultPath:task.filename,filters:[{name:"纯文本成果",extensions:[ext.slice(1)]}]})
    if(!path.filePath||path.canceled)return false
    requireValid(live(v)&&extname(path.filePath).toLowerCase()===ext)
    await writeFile(path.filePath,task.output,{flag:"wx"}).catch(()=>{throw Error("ERR_EXPORT_EXISTS")})
    return true
  })
}
