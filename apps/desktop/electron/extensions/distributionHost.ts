import {app,dialog,type BrowserWindow} from "electron"
import {randomBytes} from "node:crypto"
import {basename,dirname,join,relative,resolve} from "node:path"
import {type Draft,type Editor,type Transfer} from "../../shared/directory"
import {check,hash,sealed} from "./directoryPackages"
import {type Files,type PackageData,assemble,fingerprint,pluginDraft,unpack,validName} from "./distributionPackages"
import type {DirectoryGateway} from "./directoryGateway"
import type {Link} from "./directoryCanvas"

type Source=Link&{revision:number}
type Extras={extra:Files;source?:Source}
type Snapshot=Awaited<ReturnType<DirectoryGateway["inspect"]>>&{
  lostRoots:Set<string>
  paths:Map<string,string>
  methods:Map<string,{name:string;version:number;slug:string;digest:string}>
}
type Context={
  space:string;stamp:string;session:string;refs:Map<string,Link>
  data:Snapshot;fresh:()=>Promise<Snapshot>;current:()=>boolean
  ask:(message:string,lines:string[],action:string)=>Promise<boolean>
  db:DirectoryGateway
}
type Send=<T>(input:unknown)=>Promise<T>
const token=()=>randomBytes(16).toString("hex")
const stale="ERR_APPROVAL_STALE",invalid="ERR_PACKAGE_FORMAT"
const exact=(x:any,keys:string[])=>x&&typeof x==="object"&&!Array.isArray(x)&&Object.keys(x).length===keys.length&&keys.every(k=>Object.hasOwn(x,k))
const opaque=(s:unknown)=>typeof s==="string"&&/^[a-f0-9]{32}$/.test(s)
const kindOK=(kind:unknown)=>kind==="skills"||kind==="tools"
const under=(base:string,path:string)=>{
  const rel=relative(base,path)
  return !rel||!rel.startsWith("..")&&!/^[a-z]:/i.test(rel)
}
export function validateTransfer(r:Transfer){
  check(r&&typeof r==="object")
  if(r.action==="import")check(exact(r,["action","kind"])&&kindOK(r.kind))
  else if(r.action==="copy")check(exact(r,["action","ref"])&&opaque(r.ref))
  else if(r.action==="resume"||r.action==="discard")check(exact(r,["action","id"])&&opaque(r.id))
  else{
    check(r.action==="save"||r.action==="retain")
    const fields=["action","draft"]
    if(r.action==="save"){
      fields.push("to","format","root","pluginVersion")
      check(["user","project","plugin","custom"].includes(r.to)&&["standard","standalone","enhanced"].includes(r.format)&&
        (r.to==="project"?opaque(r.root):r.root==="")&&(r.to==="plugin"?validName(r.pluginVersion):r.pluginVersion===""),invalid)
    }
    const d=r.draft
    check(exact(r,fields)&&d&&exact(d,["kind","slug","version","body",...(d.handle===undefined?[]:["handle"])])&&
      (d.handle===undefined||opaque(d.handle))&&kindOK(d.kind)&&validName(d.slug)&&validName(d.version)&&
      typeof d.body==="string"&&!!d.body.trim()&&Buffer.byteLength(d.body)<=65536,invalid)
  }
}

export function distributionHost(win:BrowserWindow,send:Send){
  const open=new Map<string,Extras&{scope:string;kind:Draft["kind"];live:()=>boolean;expires:number}>()
  return async(r:Transfer,c:Context):Promise<{editor?:Editor;message?:string}>=>{
    const {space,stamp,data,refs}=c
    for(const [id,x] of open)if(!x.live()||x.expires<performance.now()||stamp!==x.scope)open.delete(id)
    const pick=async(title:string)=>{
      const result=await dialog.showOpenDialog(win,{title,properties:["openDirectory"]})
      if(result.canceled)return
      const path=result.filePaths[0]
      check(c.current()&&result.filePaths.length===1&&path===resolve(path)&&!under(app.getPath("userData"),path),"ERR_DIRECTORY_ROOT")
      return path
    }
    const capture=async(path:string)=>{
      const pkg=await send<PackageData>({op:"directory.package",space,path})
      check(c.current()&&sealed(pkg.hash)&&sealed(pkg.identity),stale)
      return pkg
    }
    const cancelled={message:"已取消。草稿和原文件均保留。"}
    const review=(draft:Draft,extras:Extras,report:string)=>{
      if(open.size>=12)open.delete(open.keys().next().value!)
      const handle=token()
      open.set(handle,{...extras,scope:stamp,kind:draft.kind,live:c.current,expires:performance.now()+30*60*1000})
      return {editor:{draft:{...draft,handle},files:Object.keys(extras.extra),report}}
    }
    const authorized=(s:Source|undefined,state:Snapshot)=>{
      if(!s)return
      if(s.revision===0)check(state.methods.get(s.key)?.digest===s.digest,stale)
      else check(state.entries.some(e=>e.value.key===s.key&&e.value.digest===s.digest&&!e.blocked&&
        e.active?.access==="read"&&e.active.revision===s.revision),stale)
    }
    const readDraft=(d:Draft):Extras=>{
      if(!d.handle)return {extra:{}}
      const item=open.get(d.handle)
      check(item&&item.kind===d.kind&&item.live()&&item.scope===stamp,stale)
      authorized(item.source,data)
      return {extra:item.extra,source:item.source}
    }
    if(r.action==="resume"||r.action==="discard"){
      const {draft,extra,source}=JSON.parse(await c.db.draft(data.revision,r.id))
      if(r.action==="discard"){
        if(!await c.ask("移除这份项目草稿？",[draft.slug,"不会删除已导出的文件。"],"移除草稿"))return cancelled
        await c.db.discard(data.revision,r.id)
        return {message:"已移除项目草稿。"}
      }
      authorized(source,data)
      return review(draft,{extra,source},"从本项目恢复。尚未写入外部目录。")
    }
    if(r.action==="import"){
      const path=await pick(r.kind==="tools"?"选择包含 tool.json 的小工具目录":"选择标准或增强技能目录")
      if(!path)return cancelled
      const pkg=await capture(path)
      const parsed=unpack(pkg.files,r.kind,basename(path))
      await c.fresh()
      return review(parsed.draft,{extra:parsed.extra},"来源 · "+basename(path)+" · SHA-256 "+pkg.hash+"。"+parsed.report)
    }
    if(r.action==="copy"){
      const ref=refs.get(r.ref)
      check(ref,stale)
      const method=data.methods.get(ref.key)
      if(method){
        check(method.digest===ref.digest,stale)
        const body=await send<{method:string}>({op:"session.learning",space,session:c.session,
          kind:"learn",input:{op:"method",slug:method.slug,version:method.version,digest:ref.digest}})
        check(typeof body.method==="string",stale)
        return review({kind:"skills",slug:"",version:String(method.version),body:body.method},
          {source:{...ref,revision:0},extra:{}},"只提取已审核的通用步骤。请另取标识并核对可分享范围，原项目归档和审批保持不变。")
      }
      const row=data.entries.find(e=>e.value.key===ref.key&&e.value.digest===ref.digest)
      check(row?.active?.access==="read"&&!row.blocked&&row.value.kind!=="plugins",stale)
      const {value:item}=row
      let files:Files={"SKILL.md":item.body}
      const path=data.paths.get(item.key)
      if(item.origin!=="portable"){
        check(path,stale)
        if(!await c.ask("读取这个版本的静态文件以准备另存？",[item.name+" · "+item.version,path,item.digest,
          "包括说明、引用文件与私有脚本文本。不会执行、写回或启用。"],"读取静态包"))return cancelled
        const pkg=await capture(path)
        check(pkg.hash===item.digest,stale)
        files=pkg.files
        if(item.parent){
          const prefix=(item.kind+"/"+item.slug+"/").toLowerCase()
          files=Object.fromEntries(Object.entries(files).filter(([k])=>k.toLowerCase().startsWith(prefix)).map(([k,v])=>[k.slice(prefix.length),v]))
        }
      }
      check(item.kind==="skills"||item.kind==="tools")
      const parsed=unpack(files,item.kind,item.slug,item.version)
      const source={...ref,revision:row.active.revision}
      authorized(source,await c.fresh())
      return review({...parsed.draft,slug:item.slug,version:item.version},{extra:parsed.extra,source},parsed.report)
    }
    check(r.action==="save"||r.action==="retain")
    const d=r.draft
    const extras=readDraft(d)
    if(r.action==="retain"){
      const {kind,slug,version,body}=d
      await c.db.retain(data.revision,token(),kind,slug,version,JSON.stringify({draft:{kind,slug,version,body},...extras}))
      return {message:"已保留一份本项目草稿。未写入仓库或用户目录。"}
    }
    const {to,format}=r
    const isTool=d.kind==="tools"
    const bundle=assemble(d,extras.extra,format)
    let files=bundle.files,name=d.slug,root="",identity:string|undefined,plugin:PackageData|undefined,sourcePath=""
    let change="仅新建目录和文件，不替换同名项。"
    let mode=isTool?"tool":to==="user"?"userSkill":"projectSkill"
    if(to==="project"){
      const selected=refs.get(r.root)
      const project=data.roots.find(x=>x.source===selected?.key)
      check(project&&selected?.digest===""&&!data.lostRoots.has(project.source),stale)
      root=project.path;identity=project.identity
    }else if(to==="user")root=app.getPath("home")
    else if(to==="custom"){
      const path=await pick("选择一次性导出的父目录")
      if(!path)return cancelled
      check(!/[\\/](?:\.centaurus[\\/](?:plugins|skills|tools)|\.agents[\\/]skills)(?:[\\/]|$)/i.test(path),"ERR_PACKAGE_CUSTOM")
      root=path;mode="custom"
    }else{
      check(!isTool,invalid)
      const path=await pick("选择可编辑的插件源目录，将在旁边生成新版本草案")
      if(!path)return cancelled
      check(!/[\\/]\.centaurus[\\/]plugins(?:[\\/]|$)/i.test(path)&&
        ![...data.paths.values()].some(p=>under(p,path)),"ERR_PACKAGE_PLUGIN")
      plugin=await capture(path)
      check(!plugin.readonly,"ERR_PACKAGE_PLUGIN")
      const result=pluginDraft(plugin.files,d,files,r.pluginVersion)
      name=result.name;change=result.change;files=result.files
      sourcePath=path;root=dirname(path);mode="plugin"
    }
    const dirs=mode==="tool"?[".centaurus","tools"]:mode==="userSkill"?[".centaurus","skills"]:
      mode==="projectSkill"?[".agents","skills"]:[]
    const target={root,mode,name}
    const path=join(root,...dirs,name)
    check(!under(app.getPath("userData"),path),"ERR_DIRECTORY_ROOT")
    const probe=await send<{stamp:string;identity:string;exists:boolean}>({op:"directory.target",space,target})
    check(sealed(probe.stamp)&&(!identity||identity===probe.identity)&&c.current(),stale)
    const scope=to==="project"?"当前项目可发现，可能随仓库分享。":to==="user"?"本机所有项目均可发现，默认未启用。":
      to==="plugin"?"生成插件新版本草案，可能随仓库分享，原插件不变。":"一次性导出，不注册或监听目标目录。"
    const digest=fingerprint(files)
    if(probe.exists){
      const prior=await capture(path).catch(()=>undefined)
      const same=prior&&fingerprint(prior.files)===digest
      await c.ask(same?"相同内容已存在，保留原设置。":"同名目录已存在，请改名或改选目录。",[path,scope,"没有写入文件。"],"返回草稿")
      return {message:same?"相同内容已存在，未重复写入。":"目标已存在，未覆盖。请改名或换目录。"}
    }
    const lines=[path,scope,change,...Object.keys(files).map(k=>"+ "+k),bundle.report,
      "文件清单 SHA-256 · "+digest,"排除项目许可、历史记录和本机配置。请确认所有内容均可分享，含脚本时须有再分发权。",
      "不执行、安装、启用、提交 Git、推送或外发。"]
    if(!await c.ask("确认新建"+(to==="plugin"?"插件草案":isTool?"小工具包":"技能包")+"？",lines,"确认写入"))return cancelled
    if(plugin)check(hash(await capture(sourcePath))===hash(plugin),stale)
    const reviewed=await c.fresh()
    authorized(extras.source,reviewed)
    if(to==="project"){
      const source=refs.get(r.root)?.key
      check(source&&!reviewed.lostRoots.has(source)&&reviewed.roots.some(p=>p.source===source&&p.path===root&&p.identity===identity),stale)
    }
    check(c.current(),stale)
    const result=await send<{published:boolean}>({op:"directory.publish",space,target,stamp:probe.stamp,files})
    check(result.published,stale)
    return {message:"已新建 "+name+" · "+Object.keys(files).length+" 个文件。"+scope+" 未更改项目许可。"}
  }
}
