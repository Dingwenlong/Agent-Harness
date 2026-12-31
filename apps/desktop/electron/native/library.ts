import { app, dialog, type BrowserWindow } from "electron"
import { randomBytes } from "node:crypto"
import { lstat } from "node:fs/promises"
import { join } from "node:path"
import type { Handle, Send } from "../extensions/portable"
import type { KnowledgeMode,ProjectState } from "../../shared/projectTasks"
import {text as tr,uiLocale} from "../../shared/uiLocale"
import type { Snapshot } from "../../shared/desktop"
import type { LibraryAtom, LibraryDraft, Stage, Extraction, Decision } from "../../shared/library"
import { knowledgeSources } from "../../shared/library"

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

export async function chooseKnowledge(win:BrowserWindow,send:Send,project:string,rows:LibraryAtom[],current:()=>boolean){
  const selections:{mode:KnowledgeMode;seal:string}[]=[]
  if(!rows.length)return selections
  // Only metadata can enable pinning. A missing version does not authorize
  // pinning, and the store independently verifies it before submission.
  const assets=(await send<Snapshot>({op:"state"})).assets
  const until=performance.now()+120000
  const check=()=>{if(!current()||performance.now()>=until)throw Error("ERR_APPROVAL_STALE")}
  for(const [index,k] of rows.entries()){
    check()
    const pin=assets.some(a=>a.id===k.source&&a.version===k.sourceVersion&&a.hash===k.sourceHash&&
      ["sample","note","import"].includes(a.origin))
    const modes:KnowledgeMode[]=pin?["current","fixed","optional"]:["current","optional"]
    const prompt=[tr(k.scope==="personal"?"kp.personal":"kp.project")+" · "+k.name+" v"+k.version,
      k.filename+" v"+k.sourceVersion+" · "+k.location,k.body,"SHA-256 · "+k.seal,
      tr("kp.explain"),...(pin?[tr("kp.fixedNote")]:[])]
    const {response}=await dialog.showMessageBox(win,{type:"question",title:tr("kp.title"),
      message:tr("kp.which",{project,index:index+1,count:rows.length}),detail:prompt.join("\n"),
      buttons:[tr("common.cancel"),...modes.map(mode=>tr("kp."+mode))],defaultId:0,cancelId:0,noLink:true})
    check()
    if(!modes[response-1])return null
    selections.push({mode:modes[response-1],seal:k.seal})
  }
  return selections
}

function idsValid(ids:number[],max:number) {
  if(!Array.isArray(ids)||!ids.length||ids.length>max||new Set(ids).size!==ids.length||
    ids.some(id=>!Number.isSafeInteger(id)||id<1)) throw Error("请重新选择。")
}
type Poll = {pending:true;done:number;total:number}|{cancelled:true}|
  {atoms:LibraryDraft[];skipped:number}
const errorText = (e:unknown) => e instanceof Error ? e.message : "操作未完成"

export function registerLibrary(win:BrowserWindow,handle:Handle,send:Send,projects:()=>Promise<ProjectState>,canRetireKnowledge=()=>false) {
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
  async function allowedSources(scope:string,space:string=scope) {
    const {home,spaces}=await projects()
    if(!spaces.some(p=>p.id===space)||(scope!==space&&scope!=="personal"))
      throw Error("请核对文件所属项目和知识适用范围。")
    const state=await send<Snapshot>({op:"state"})
    return knowledgeSources(state,space,home)
  }
  handle("library-extract",async({scope,ids,space}:{scope:string;ids:number[];space?:string})=>{
    if(running) throw Error("已有文件正在提炼。")
    idsValid(ids,16)
    running=true
    cancel=false
    const result:Extraction={added:[],blocked:[],duplicates:[],skipped:0,errors:[],cancelled:false}
    try {
      const allowed=await allowedSources(scope,space)
      if(!ids.every(id=>allowed.some(a=>a.id===id)))throw Error("请重新选择本项目中有效的最新文本版本。")
      for(const [i,source] of ids.entries()) {
        if(cancel) break
        const a=allowed.find(asset=>asset.id===source)!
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
  handle("library-save",async({scope,draft,edit,space})=>{
    if(!(await allowedSources(scope,space)).some(a=>a.id===draft?.source))throw Error("请核对本项目中的原文版本。")
    return send({op:"library_propose",scope,generator:"manual",drafts:[draft],edit})
  })
  handle("library-review",async({scope,ids,decision}:{scope:string;ids:number[];decision:Decision})=>{
    idsValid(ids,256)
    if(reviewing||!["approve","reject","retire"].includes(decision)) throw Error("请先核对当前操作。")
    reviewing=true
    try {
      const label=await scopeName(scope)
      const all=await list(send,scope)
      const items=all.filter(k=>ids.includes(k.id)&&(decision==="retire"?
        k.state==="active"||k.state==="superseded"&&canRetireKnowledge():k.state==="candidate"))
      if(items.length!==ids.length||items.some(k=>decision==="approve"&&!k.fresh)) throw Error("来源或候选已变化，请刷新后重试。")
      const pinned=decision==="retire"&&items.some(k=>k.state==="superseded")
      const locale=uiLocale(),until=performance.now()+120000
      const action=pinned?tr("kp.retire"):{approve:"确认生效",reject:"忽略候选",retire:"停用知识"}[decision]
      // A native confirmation always binds to immutable ids loaded by the main process.
      const rows=items.map(k=>(k.previous && decision==="approve"?"替换 · ":"")+k.name+" v"+k.version+
        "（"+k.filename+" v"+k.sourceVersion+"，"+k.location+"）\n"+k.body)
      const chunks:string[]=[]
      for (const row of rows) {
        if(!chunks.length || chunks.at(-1)!.length+row.length>1250) chunks.push(row)
        else chunks[chunks.length-1]+="\n\n"+row
      }
      for(const [i,detail] of chunks.entries()) {
        const answer=await dialog.showMessageBox(win,{type:"question",title:(pinned?tr("kp.retire"):"核对知识")+" · "+label,
          message:action+" "+items.length+" 条 · "+label+(chunks.length>1?"（"+(i+1)+" / "+chunks.length+"）":""),
          detail:pinned?tr("kp.retireNote")+"\n"+detail:detail,
          buttons:[pinned?tr("common.cancel"):"取消",i+1===chunks.length?action:"继续核对"],cancelId:0,defaultId:0,noLink:true})
        if(answer.response!==1) return null
        if(pinned&&(!canRetireKnowledge()||locale!==uiLocale()||performance.now()>=until))throw Error(tr("kp.changed"))
      }
      return send({op:"library_review",scope,ids,decision})
    } finally {reviewing=false}
  })
}
