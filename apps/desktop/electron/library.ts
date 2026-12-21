import { app, dialog, type BrowserWindow } from "electron"
import { randomBytes } from "node:crypto"
import { lstat } from "node:fs/promises"
import { basename, join } from "node:path"
import type { Handle, Send } from "./portable"
import type { ProjectState } from "../projectTasks"
import type { Snapshot } from "../shared"
import type { LibraryAtom, LibraryDraft, Stage, Extraction, Decision } from "../library"
import { invalidRoundJobs } from "../rounds"
import { documentExtensions, documentLimit, importDocument } from "./documents"
import { bounded } from "./staticFiles"

const list = (send:Send,scope:string) => send<LibraryAtom[]>({op:"library_list",scope})
const clean = (text:string) => text.normalize("NFKC").toLowerCase().trim()
const words = (text:string) => clean(text).match(/[a-z0-9_-]{3,}|[\p{Script=Han}]{2,}/gu) ?? []

// A cutover directory takes precedence even if damaged. The daemon must
// validate it rather than silently resurrect a previous Studio snapshot.
export async function hasContent(){
  for(const name of ["content","content.binding","studio.sqlite3"]){
    try{
      const info=await lstat(join(app.getPath("userData"),name))
      if(name!=="studio.sqlite3"||info.isFile())return true
    }catch(e){if((e as NodeJS.ErrnoException).code!=="ENOENT")throw e}
  }
  return false
}

// A work task can recall published entries by subject or by a matching source.
// Prefer the project's own rules over personal defaults with the same name.
export async function recall(send:Send,space:string,goal:string,files:{name:string;text:string}[]) {
  if(!await hasContent())return []
  const items = (await Promise.all([list(send,space),list(send,"personal")])).flat()
  const target = clean([goal,...files.map(f=>f.name+" "+f.text.slice(0,4000))].join("\n"))
  const names = new Set<string>()
  const scores = []
  for(const a of items) {
    if(a.state!=="active" || !a.fresh || names.has(clean(a.name))) continue
    names.add(clean(a.name))
    const keys = [a.name,...a.aliases].map(clean)
    const direct = keys.some(k=>k.length>=2 && target.includes(k))
    const source = files.some(f=>f.name===a.filename && f.text.replaceAll("\r\n","\n").includes(a.quote))
    // Case-folded exact phrases, then adjacent Han characters for compounds.
    const parts = new Set(keys.flatMap(words).flatMap(w=>/^\p{Script=Han}/u.test(w)
      ? Array.from({length:w.length-1},(_,i)=>w.slice(i,i+2)) : [w]))
    const overlap = [...parts].filter(w=>target.includes(w)).length
    if(direct || source || overlap>=2)
      scores.push({a,score: (direct?20:0)+(source?10:0)+Math.min(overlap,8)+(a.scope===space?2:0)})
  }
  return scores.sort((a,b)=>b.score-a.score).slice(0,3).map(s=>s.a)
}

function idsValid(ids:number[],max:number) {
  if(!Array.isArray(ids)||!ids.length||ids.length>max||new Set(ids).size!==ids.length||
    ids.some(id=>!Number.isSafeInteger(id)||id<1)) throw Error("请重新选择。")
}
type Poll = {pending:true;done:number;total:number}|{cancelled:true}|
  {atoms:LibraryDraft[];skipped:number}
const errorText = (e:unknown) => e instanceof Error ? e.message : "操作未完成"

export function registerLibrary(win:BrowserWindow,handle:Handle,send:Send,projects:()=>Promise<ProjectState>) {
  let running=false, cancel=false, reviewing=false
  async function scopeName(scope:string) {
    if(scope==="personal") return "个人通用（全部个人项目可引用）"
    const project=(await projects()).spaces.find(p=>p.id===scope)
    if(!project) throw Error("请选择有效项目。")
    return project.name
  }
  const stop=()=>{if(running) cancel=true}
  win.webContents.on("render-process-gone",stop)
  win.webContents.on("did-start-navigation",(_,__,___,main)=>{if(main) stop()})
  win.once("closed",stop)
  handle("library-cancel",async()=>stop())
  handle("library-list",async scope=>{
    await scopeName(scope)
    return list(send,scope)
  })
  handle("library-upload",async()=>{
    const choice=await dialog.showOpenDialog(win,{title:"选择要提炼的文件 · 保存到本机资料空间",
      properties:["openFile","multiSelections"],filters:[{name:"文本、Word、Excel、CSV 或 PDF",extensions:documentExtensions}]})
    if(choice.canceled||!choice.filePaths.length) return null
    if(choice.filePaths.length>16) throw Error("每次最多选择 16 份文件。")
    const ids:number[]=[], errors:string[]=[]
    let snapshot:Snapshot|undefined
    for(const file of choice.filePaths){
      const name=basename(file)
      try {
        const data=await bounded(file,documentLimit(name)).catch(()=>{
          throw Error("请选择普通文件。文本和 CSV 最大 1 MiB，Office 和 PDF 最大 7 MiB。")
        })
        snapshot=await importDocument(send,name,data)
        ids.push(snapshot.result!)
      } catch(e) { errors.push(name+" · "+errorText(e)) }
    }
    if(!snapshot) throw Error(errors.join("\n"))
    return {snapshot,ids,errors}
  })
  handle("library-extract",async({scope,ids}:{scope:string;ids:number[]})=>{
    if(running) throw Error("已有文件正在提炼。")
    idsValid(ids,16)
    running=true
    cancel=false
    const result:Extraction={added:[],blocked:[],duplicates:[],skipped:0,errors:[],cancelled:false}
    try {
      await scopeName(scope)
      const state=await send<Snapshot>({op:"state"})
      const invalid=invalidRoundJobs(state)
      for(const [i,source] of ids.entries()) {
        if(cancel) break
        const a=state.assets.find(asset=>asset.id===source)
        if(!a || (!a.mime.startsWith("text/")&&a.mime!=="application/json") ||
          state.assets.some(b=>b.series===a.series&&b.version>a.version) ||
          (a.origin==="output"&&!state.jobs.some(j=>j.output===source&&j.state==="accepted"&&!invalid.has(j.id)))) {
          result.errors.push((a?.name??"资料")+" · 请重新选择有效的最新版本。")
          continue
        }
        try {
          const {data}=await send<{data:string}>({op:"read",id:source})
          const text=Buffer.from(data,"base64").toString("utf8").replaceAll("\r\n","\n")
          const key=randomBytes(16).toString("hex")
          let reply=await send<Poll>({op:"knowledge_extract",key,text})
          let last=-1
          while("pending" in reply) {
            if(last!==reply.done&&!cancel&&!win.isDestroyed()) {
              last=reply.done
              win.webContents.send("library-progress", (i+1)+" / "+ids.length+" · "+a.name+" · 已处理 "+last+" / "+reply.total+" 段")
            }
            await new Promise(resolve=>setTimeout(resolve,300))
            reply=await send<Poll>({op:"knowledge_poll",key,cancel})
          }
          if(cancel || "cancelled" in reply) break
          result.skipped+=reply.skipped
          if(!reply.atoms.length) continue
          const drafts=reply.atoms.map(({name,kind,aliases,quote,body})=>({source,name,kind,aliases,quote,body}))
          const saved=await send<Stage>({op:"library_propose",scope,generator:"local",drafts})
          result.added.push(...saved.added)
          result.blocked.push(...saved.blocked)
          result.duplicates.push(...saved.duplicates)
        } catch(e) { result.errors.push(a.name+" · "+errorText(e)) }
      }
      result.cancelled=cancel
      return result
    } finally {running=false}
  })
  handle("library-save",async({scope,draft,edit})=>{
    await scopeName(scope)
    return send({op:"library_propose",scope,generator:"manual",drafts:[draft],edit})
  })
  handle("library-review",async({scope,ids,decision}:{scope:string;ids:number[];decision:Decision})=>{
    idsValid(ids,256)
    if(reviewing||!["approve","reject","retire"].includes(decision)) throw Error("请先核对当前操作。")
    reviewing=true
    try {
      const label=await scopeName(scope)
      const all=await list(send,scope)
      const items=all.filter(k=>ids.includes(k.id)&&k.state===(decision==="retire"?"active":"candidate"))
      if(items.length!==ids.length||items.some(k=>decision==="approve"&&!k.fresh)) throw Error("来源或候选已变化，请刷新后重试。")
      const action={approve:"确认生效",reject:"忽略候选",retire:"停用知识"}[decision]
      // A native confirmation always binds to immutable ids loaded by the main process.
      const rows=items.map(k=>(k.previous && decision==="approve"?"替换 · ":"")+k.name+" v"+k.version+
        "（"+k.filename+" v"+k.sourceVersion+"，"+k.location+"）\n"+k.body)
      const chunks:string[]=[]
      for (const row of rows) {
        if(!chunks.length || chunks.at(-1)!.length+row.length>1250) chunks.push(row)
        else chunks[chunks.length-1]+="\n\n"+row
      }
      for(const [i,detail] of chunks.entries()) {
        const answer=await dialog.showMessageBox(win,{type:"question",title:"核对知识 · "+label,
          message:action+" "+items.length+" 条 · "+label+(chunks.length>1?"（"+(i+1)+" / "+chunks.length+"）":""),
          detail,buttons:["取消",i+1===chunks.length?action:"继续核对"],cancelId:0,defaultId:0,noLink:true})
        if(answer.response!==1) return null
      }
      return send({op:"library_review",scope,ids,decision})
    } finally {reviewing=false}
  })
}
