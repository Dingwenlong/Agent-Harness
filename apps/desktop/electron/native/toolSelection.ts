// Trusted main-process selection. The host, not the renderer or model, supplies
// the native picker, project binding and both private daemon transports.
import {createHash} from "node:crypto"
import {basename,extname,isAbsolute,join,parse,relative,resolve,sep} from "node:path"
import type {ToolOptions} from "../../shared/provider"
import type {LibraryAtom} from "../../shared/library"
import type {ProjectScope} from "../tasks/projectCopy"
import type {WorkspaceSend} from "../tasks/workCopy"
import {bounded,entries,identity,safeName,utf8} from "../security/staticFiles"

type Host={
  live:()=>boolean
  scope:()=>Promise<ProjectScope|undefined>
  target:()=>Promise<{space:string;name:string;session?:string}>
  permit:()=>Promise<string>
  tasks:WorkspaceSend
  studio:WorkspaceSend
  privateRoots:string[]
  pick:(mode:"directory"|"files")=>Promise<string[]|null>
  choose:(message:string,detail:string,buttons:string[])=>Promise<number>
}
export const textExtensions=["txt","md","markdown","csv","tsv"]
const changed="ERR_POLICY_CHANGED"
const blocked="请选择本机固定盘上的普通文本文件或文件夹。不能使用应用数据、凭据目录、链接、映射盘或云端占位文件。"
const limits="每次最多选择 8 个文件和 8 条知识，单项正文限 4 KiB，名称限 128 字节。请选择更少或更小的内容。"
const directoryLimit="目录只读取第一层，最多 32 项。请选择范围更小的文件夹。"
const hash=(v:unknown)=>createHash("sha256").update(JSON.stringify(v)).digest("hex")
const pin=(s:string)=>typeof s==="string"&&/^[a-f0-9]{64}$/.test(s)
const id=(s:string)=>typeof s==="string"&&/^[a-f0-9]{32}$/.test(s)
const eligible=(name:string)=>name.trim()===name&&safeName(name)&&
  !/[\p{Cc}\p{Cf}\p{Cs}]/u.test(name)&&!/^(con|prn|aux|nul|com[0-9¹²³]|lpt[0-9¹²³]) *(?:\.|$)/i.test(name)
const sensitive=/(?:^|[._ -])(?:appdata|credentials?|secrets?|passwords?|tokens?|private[-_ ]?keys?|api[-_ ]?keys?|id_rsa|id_ed25519|env|vault)(?:[._ -]|$)/i

export class SelectionError extends Error {}
function requireChoice(ok:unknown,msg=blocked):asserts ok{
  if(!ok)throw new SelectionError(msg)
}
function allowed(path:string,roots:string[]){
  requireChoice(typeof path==="string"&&isAbsolute(path)&&!/^[/\\]{2}/.test(path)&&resolve(path)===path)
  const {root}=parse(path)
  requireChoice(path!==root&&path.slice(root.length).split(sep).every(s=>
    eligible(s)&&!s.startsWith(".")&&!sensitive.test(s)&&!s.endsWith(".asar")&&!s.includes("~")))
  for(const base of roots){
    const rest=relative(base,path)
    requireChoice(rest===".."||rest.startsWith(".."+sep)||isAbsolute(rest))
  }
}
function entry(name:string,text:string){
  requireChoice(typeof name==="string"&&typeof text==="string"&&Buffer.byteLength(name)<=128&&Buffer.byteLength(text)<=4096,limits)
  requireChoice(eligible(name)&&text.trim()&&!/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069\p{Cs}]/u.test(text),
    "请选择非空的 UTF-8 文本，移除控制字符或不支持的名称。")
  return {name,text}
}
function unique(names:string[]){
  const keys=names.map(s=>s.normalize("NFC").toLowerCase())
  requireChoice(new Set(keys).size===names.length,"选择中有同名项目，请分别处理。")
}
async function readSelection(host:Host,scope:ProjectScope|undefined,permit:string,files:string[],directory?:string){
  if(!files.length&&!directory)return {files:[],directory:[],stamp:""}
  // Node cannot identify all reparse tags or remote drive letters. Check in
  // Rust before opening, then compare the complete identity after reading.
  const guard=async()=>{
    const token=await host.tasks<string>({op:"selection.guard",...scope,permit,files,directory})
    requireChoice(pin(token))
    return token
  }
  try{
    const before=await guard()
    const stamps=[before],docs=[]
    for(const path of files){
      const info=await identity(path,false)
      requireChoice(info.size<=4096,limits)
      const bytes=await bounded(path,4096,info.stamp)
      let text:string
      try{text=utf8(bytes)}catch{throw new SelectionError("文件不是有效的 UTF-8 文本，请另存为 UTF-8 后再选择。")}
      docs.push(entry(basename(path),text))
      stamps.push(info.stamp)
    }
    const names=directory?await entries(directory,32):[]
    if(directory){
      requireChoice(names.length,"文件夹为空，请重新选择。")
      unique(names)
      for(const name of names){
        requireChoice(Buffer.byteLength(name)<=128,limits)
        allowed(join(directory,name),host.privateRoots)
      }
    }
    if(await guard()!==before)throw changed
    return {files:docs,directory:names,stamp:hash(stamps)}
  }catch(e){
    if(e instanceof SelectionError||e===changed)throw e
    throw new SelectionError(e instanceof Error&&e.message==="ERR_TOOL_DIRECTORY_LIMIT"?directoryLimit:blocked)
  }
}
async function knowledge(host:Host,space:string){
  const rows=await host.studio<LibraryAtom[]>({op:"library_list",scope:space})
  if(!Array.isArray(rows)||rows.some(a=>a?.scope!==space))throw changed
  const fresh=rows.filter(a=>a.state==="active"&&a.fresh===1)
  if(new Set(fresh.map(a=>a.id)).size!==fresh.length||fresh.some(a=>
    !Number.isSafeInteger(a.id)||a.id<1||!Number.isSafeInteger(a.version)||a.version<1||
    !Number.isSafeInteger(a.sourceVersion)||a.sourceVersion<1||!pin(a.seal)||!pin(a.sourceHash)||
    typeof a.name!=="string"||typeof a.body!=="string"))throw changed
  return fresh
}
async function chooseKnowledge(host:Host,name:string,items:LibraryAtom[],current:()=>Promise<boolean>){
  requireChoice(items.length,"当前项目没有已生效且来源有效的知识。请先在资料库的「知识笔记」中确认，或取消勾选本机知识检索。")
  const selected=new Set<LibraryAtom>()
  for(let offset=0;;){
    const page=items.slice(offset,offset+4)
    const buttons=page.map((_,i)=>String(offset+i+1))
    if(offset)buttons.push("上一页")
    if(offset+page.length<items.length)buttons.push("下一页")
    if(selected.size)buttons.push("确认选择")
    if(!await current())throw changed
    const choice=await host.choose("选择本次本机知识 · "+selected.size+" / 8",
      name+" · 点编号选择或取消。仅在本机匹配，不会向模型发送知识、命中项或数量。\n\n"+
      page.map((a,i)=>(selected.has(a)?"✓ ":"")+String(offset+i+1)+"  "+a.name.replace(/[\p{Cc}\p{Cf}]/gu," ")+"  v"+a.version).join("\n\n"),
      buttons)
    if(choice===0)return null
    const button=buttons[choice-1]
    if(button==="确认选择")return [...selected]
    if(button==="上一页")offset-=4
    else if(button==="下一页")offset+=4
    else{
      const item=page[choice-1]
      if(!item)throw changed
      if(!selected.delete(item)){
        requireChoice(selected.size<8,limits)
        selected.add(item)
      }
    }
  }
}

export async function selectTools(options:ToolOptions,host:Host){
  const scope=await host.scope()
  const permit=await host.permit()
  if(!host.live()||!pin(permit))throw changed
  const current=async()=>{
    if(!host.live())return false
    const active=await host.scope()
    return active?.space===scope?.space&&active?.session===scope?.session&&
      await host.permit()===permit&&host.live()
  }
  const files=options.files?await host.pick("files"):[]
  if(!files)return null
  if(!await current())throw changed
  requireChoice(files.length<=8&&(!options.files||files.length),limits)
  for(const path of files){
    allowed(path,host.privateRoots)
    requireChoice(textExtensions.includes(extname(path).slice(1).toLowerCase()),"仅支持 UTF-8 的 TXT、MD、Markdown、CSV 和 TSV 文件。")
  }
  unique(files.map(path=>basename(path)))
  const folders=options.directory?await host.pick("directory"):[]
  if(!folders)return null
  if(!await current())throw changed
  requireChoice(folders.length===(options.directory?1:0))
  const directory=folders[0]
  if(directory)allowed(directory,host.privateRoots)
  const read=()=>readSelection(host,scope,permit,files,directory)
  const raw=await read()
  let selected:LibraryAtom[]=[],space:string|undefined
  if(options.knowledge){
    const target=await host.target()
    if(!id(target.space)||scope&&target.space!==scope.space||target.session!==scope?.session||!await current())throw changed
    space=target.space
    const choices=await chooseKnowledge(host,target.name,await knowledge(host,space),current)
    if(!choices)return null
    selected=choices
  }
  const projection={policy:options.policy,files:raw.files,directory:raw.directory,knowledgeLocal:options.knowledge,
    knowledge:selected.map((a,i)=>entry(eligible(a.name)?a.name:"知识 "+(i+1),a.body))}
  requireChoice(Buffer.byteLength(JSON.stringify(projection))<=16384,
    "本次文件、目录和知识合计超过 16 KiB（含名称和格式）。请减少选择后再试。")
  const fingerprint=hash([raw,selected,projection])
  let revoked=false
  return {projection,recheck:async()=>{
    if(revoked)return false
    try{
      if(!await current())throw changed
      const reread=await read()
      let pinned:unknown[]=[]
      if(space){
        const target=await host.target()
        if(target.space!==space||target.session!==scope?.session)throw changed
        const fresh=await knowledge(host,space)
        pinned=selected.map(a=>fresh.find(item=>item.id===a.id))
      }
      if(hash([reread,pinned,projection])!==fingerprint||!await current())throw changed
      return true
    }catch{revoked=true;return false}
  }}
}
