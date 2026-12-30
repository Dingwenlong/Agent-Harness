import {app,dialog,type BrowserWindow} from "electron"
import {randomBytes} from "node:crypto"
import {basename,join} from "node:path"
import {categories,rights,type DirectoryInput,type DirectoryPage,type DirectoryResult} from "../../shared/directory"
import {check,decode,hash,portable,sealed,type Candidate,type Legacy,type Scan} from "./directoryPackages"
import {directoryGateway,type DirectoryMode} from "./directoryGateway"
import {text} from "../../shared/uiLocale"
import {boardStamp,canvasRows,type BoardStamp} from "./directoryCanvas"
import {distributionHost,validateTransfer} from "./distributionHost"

type Send=<T>(input:unknown)=>Promise<T>
type Confirm=(v:number,title:string,message:string,body:string,action:string,cancel?:string)=>Promise<boolean>
type Scope={space:string;session:string;name:string;enabled:boolean;generation:number;revision:number}
type Ref={key:string;digest:string}
type View={space:string;revision:number;current:()=>boolean;stamp:string;expires:number;refs:Map<string,Ref>;canvas?:BoardStamp;pending?:string}
const token=()=>randomBytes(16).toString("hex")
const valid=(v:unknown)=>typeof v==="string"&&/^[a-f0-9]{32}$/.test(v)
const stale="ERR_APPROVAL_STALE"
const blocked="拒绝了无法核验的路径、清单或内容"
const safeTitle=(s:string)=>s.replace(/[\p{Cc}\p{Cf}]/gu,"").slice(0,60)

function validate(input:DirectoryInput){
  check(input&&typeof input==="object"&&valid(input.space))
  const {op}=input
  check(["list","bind","remove","enable","disable","read","start","stop","canvas","transfer","reconcile"].includes(op))
  const fields=["op","space"]
  if(op==="canvas")fields.push("board","revision","change")
  if(op==="transfer"){fields.push("request");validateTransfer(input.request)}
  if(["remove","enable","disable","read"].includes(op)){
    check("ref" in input&&valid(input.ref))
    fields.push("ref")
  }
  if(op==="enable"){
    check(input.access==="index"||input.access==="read")
    fields.push("access")
  }
  check(Object.keys(input).length===fields.length&&fields.every(k=>Object.hasOwn(input,k)))
}

// Only main sees the discovery roots, private identities and unapproved
// manifest text. The renderer can select an existing, expiring row only.
export function directoryHost(win:BrowserWindow,send:Send,confirm:Confirm){
  let last:View|undefined,locked=false
  const transfer=distributionHost(win,send)
  return async(input:DirectoryInput,v:number,tag:string,current:()=>boolean,distribution:boolean,mode:DirectoryMode):Promise<DirectoryResult>=>{
    validate(input)
    check(sealed(tag)&&current(),"ERR_SCOPE_INVALID")
    check(!locked,"ERR_DIRECTORY_BUSY")
    locked=true
    try{
      const {space,op}=input
      const maintenance=mode==="maintenance"
      check(mode!=="absent"&&(!maintenance||["list","reconcile","remove","stop","disable"].includes(op)),stale)
      if(op==="canvas"||op==="transfer")check(distribution)
      const dir=join(app.getPath("userData"),"project-tasks")
      const db=directoryGateway(mode,send,dir,tag,space,current)
      async function scope(){
        const value=await send<Scope>({op:"directory.scope",space})
        check(current()&&value.space===space&&valid(value.session)&&typeof value.name==="string","ERR_SCOPE_INVALID")
        return value
      }
      const target=await scope(),stamp=hash([tag,target])
      const project=safeTitle(target.name)+" · "+space.slice(0,8)
      const verify=async()=>check(hash([tag,await scope()])===stamp,stale)
      const request=(path:string,mode:"probe"|"project"|"user",identity?:string)=>
        send<Scan>({op:"directory.scan",space,path,mode,...identity?{identity}:{}})
      const history=last
      const initial=await db.state()
      if(op!=="list"&&!(op==="canvas"&&input.change?.action==="list")){
        check(history&&history.current()&&history.space===space&&history.stamp===stamp&&
          !!history.canvas===(op==="canvas")&&
          history.expires>performance.now()&&history.revision===initial.revision&&history.pending===initial.pending,stale)
      }
      last=undefined
      const ref="ref" in input?history?.refs.get(input.ref):undefined
      if("ref" in input)check(ref,stale)
      const ask=async(message:string,lines:string[],accept:string)=>{
        const copy=(key:string)=>text(key,{},maintenance||["remove","stop","disable","reconcile"].includes(op)?undefined:"zh-CN")
        const yes=await confirm(v,op==="transfer"?"扩展中心 · 保存与导出":copy("dir.confirmTitle"),
          message,[project,...lines,...op==="transfer"?[]:[copy("dir.confirmLocal")]].join("\n"),accept,copy("common.cancel"))
        await verify()
        check(history&&history.expires>performance.now(),stale)
        return yes
      }
      if(initial.pending){
        check(op==="list"||op==="reconcile",stale)
        if(op==="list"||!await ask(text("dir.auditTitle"),[text("dir.auditDetail")],text("dir.audit"))){
          last={space,stamp,current,revision:initial.revision,expires:performance.now()+120000,refs:new Map(),pending:initial.pending}
          return {page:{pending:true,maintenance,name:target.name,enabled:false,discover:false,roots:[],items:[],lost:[],issues:[],log:[],learned:[]}}
        }
        await db.reconcile(initial.pending)
      }else check(op!=="reconcile",stale)

      async function collect(initialState?:typeof initial){
        const initial=initialState??await db.state()
        check(!initial.pending,stale)
        const items:Candidate[]=[],issues=new Set<string>(),lostRoots=new Set<string>()
        const learned:DirectoryPage["learned"]=[]
        const paths=new Map<string,string>()
        const methods=new Map<string,{name:string;slug:string;version:number;digest:string}>()
        async function scan(path:string,root?:typeof initial.roots[number]){
          const label=root?.label??"用户目录"
          try{
            const data=await request(path,root?"project":"user",root?.identity)
            check(current()&&sealed(data.identity)&&(!root||root.identity===data.identity),stale)
            const source=root?.source??hash(["personal",data.identity])
            for(const code of data.issues)issues.add(label+" · "+(code==="ERR_DIRECTORY_LIMIT"?"有文件超过大小或数量限制":blocked))
            for(const pack of data.packages){
              try{
                const entries=decode(pack,{source,origin:root?"project":"personal",label})
                for(const item of entries)paths.set(item.key,join(path,root&&pack.kind==="skills"?".agents":".centaurus",pack.kind,pack.folder))
                items.push(...entries)
              }catch{issues.add(label+" · 清单无效、标识受保护或内容受限")}
            }
          }catch{
            if(root)lostRoots.add(root.source)
            issues.add(label+" · 来源无法核验")
          }
        }
        if(initial.discover&&!maintenance){
          await scan(app.getPath("home"))
          for(const root of initial.roots){
            // DIR2 stored short source IDs. Do not alias their grants into a
            // new DIR3 domain. The owner must remove and re-add the root.
            if(mode==="managed"&&!sealed(root.source)){
              issues.add(root.label+" · "+text("dir.rebind"));lostRoots.add(root.source)
            }else await scan(root.path,root)
          }
          try{
            const {library,rows,rejected}=await send<{library?:string;rows:Legacy[];rejected:boolean}>({op:"directory.portable",space})
            check(rows.length<=64&&(!rows.length||sealed(library)))
            if(rejected)issues.add("有旧包无法核验，请从原画布查看。")
            for(const row of rows)try{
              items.push(...portable(row,{source:hash(["portable",library,row.origin]),origin:"portable",label:"个人导入库"}))
            }catch{issues.add("有旧包无法核验，请从原画布查看。")}
          }catch{issues.add("旧导入库暂不可用。")}
          if(target.enabled&&op!=="canvas")try{
            const result=await send<{items:{name:string;slug:string;version:number;digest:string}[]}>({op:"session.learning",space,session:target.session,
              kind:"learn",input:{op:"search",query:""}})
            for(const item of result.items)if(sealed(item.digest)){
              learned.push({name:item.name,version:item.version,digest:item.digest})
              methods.set(item.digest,item)
            }
          }catch{issues.add("项目提炼技能暂不可用。")}
        }
        await verify()
        const state=await db.inspect(initial,items)
        return {...state,lostRoots,issues:[...issues],learned,methods,paths}
      }

      function present(data:Awaited<ReturnType<typeof collect>>,message?:string,note?:string):DirectoryResult{
        const refs=new Map<string,Ref>()
        const issue=(key:string,digest="")=>{
          const id=token()
          refs.set(id,{key,digest})
          return id
        }
        const page:DirectoryPage={
          maintenance,name:target.name,enabled:target.enabled&&!maintenance,discover:data.discover,issues:data.issues,log:data.log,
          distribution:distribution&&!maintenance,drafts:distribution&&!maintenance&&op!=="canvas"&&target.enabled?data.drafts:undefined,
          learned:data.learned.map(m=>({...m,ref:distribution?issue(m.digest,m.digest):undefined})),
          roots:data.roots.map(r=>({ref:issue(r.source),label:r.label,lost:data.lostRoots.has(r.source)})),
          lost:data.lost.map(g=>({ref:issue(g.key,g.digest),kind:g.kind,digest:g.digest,...maintenance&&{access:g.access,revision:g.revision}})),
          items:data.entries.map(({value,blocked,active,replace})=>{
            const {kind,slug,name,origin,label,version,digest,provider,requirements,effects}=value
            return {ref:issue(value.key,digest),kind,slug,name,origin,label,version,digest,provider,requirements,effects,
              blocked,replace,access:active?.access,revision:active?.revision}
          })
        }
        last={space,stamp,current,revision:data.revision,expires:performance.now()+120000,refs}
        return {page,message,note}
      }
      if(op==="list")return present(await collect(initial))
      if(op==="reconcile")return present(await collect(),text("dir.checked"))
      if(op==="canvas"){
        check(target.enabled,stale)
        const board=await boardStamp(send,input)
        const data=await collect(initial)
        check(hash(board)===hash(await boardStamp(send,input)),stale)
        const {library}=board
        const layout=await db.layout(data.revision,library,input.board)
        if(input.change.action!=="list")check(history?.canvas&&history.revision===data.revision&&
          hash(history.canvas)===hash({...board,layout:layout.revision}),stale)
        const result=canvasRows(input,data.entries,layout,history?.refs)
        if(input.change.action!=="list"){
          check(data.discover,stale)
          await db.saveLayout(data.revision,library,input.board,result.layout)
          result.layout.revision++
        }
        const {page}=present({...data,entries:result.entries,roots:[],log:[],lost:[],issues:[]})
        const ids=new Map(result.entries.map((row,i)=>[row.value.key,page.items[i].ref]))
        page.canvas={cards:result.layout.cards.map(c=>ids.get(c.key)!),folded:result.layout.folded}
        last!.canvas={...board,layout:result.layout.revision}
        return {page}
      }
      if(op==="transfer"){
        check(target.enabled&&history,stale)
        const fresh=async()=>{
          const data=await collect()
          check(data.discover&&history.current()&&history.expires>performance.now()&&history.revision===data.revision,stale)
          return data
        }
        const data=await fresh()
        const result=await transfer(input.request,{space,stamp,session:target.session,refs:history.refs,data,fresh,current,ask,db})
        return {...present(await collect()),...result}
      }
      if(op==="bind"){
        check(target.enabled&&initial.discover)
        const pick=await dialog.showOpenDialog(win,{title:"选择本项目的扩展目录根",properties:["openDirectory"]})
        if(pick.canceled)return present(await collect())
        check(current()&&pick.filePaths.length===1,stale)
        const path=pick.filePaths[0]
        const {identity}=await request(path,"probe")
        const before=await db.state()
        check(sealed(identity)&&before.roots.length<8&&!before.roots.some(r=>r.identity===identity),"ERR_DIRECTORY_ROOT")
        if(!await ask("允许本项目发现这个目录中的扩展？",[path,
          "只检查 .agents/skills、.centaurus/plugins 和 .centaurus/tools。不会自动启用。"],"授权发现"))
          return present(await collect())
        check((await request(path,"probe")).identity===identity,stale)
        await verify()
        const source=mode==="managed"?randomBytes(32).toString("hex"):token()
        await db.change(initial.revision,{action:"bind",path,identity,source,label:safeTitle(basename(path))+" · "+source.slice(0,6)})
      }else if(op==="remove"){
        const root=initial.roots.find(r=>r.source===ref!.key)
        check(root,stale)
        if(!await ask(text("dir.confirmRemove"),[root.path,text("dir.removeEffect")],text("dir.remove")))
          return present(await collect())
        await db.change(initial.revision,{action:"remove",source:root.source})
      }else if(op==="stop"||op==="start"){
        const on=op==="start"
        check(!on||target.enabled)
        if(!await ask(on?"恢复发现？":text("dir.confirmStop"),[on?"已暂停的许可仍需逐项确认。":text("dir.stopEffect")],on?"恢复发现":text("dir.stop")))
          return present(await collect())
        await db.change(initial.revision,{action:"switch",on})
      }else{
        const data=await collect(initial)
        const row=data.entries.find(e=>e.value.key===ref!.key&&e.value.digest===ref!.digest)
        const lost=data.lost.find(g=>g.key===ref!.key&&g.digest===ref!.digest)
        const title=row?categories[row.value.kind]+" · "+row.value.name+" ("+row.value.slug+") · "+row.value.version:
          maintenance&&lost?[text("dir."+lost.kind),text("dir."+lost.access),"#"+lost.revision].join(" · "):"失效许可"
        if(op==="disable"){
          check(row?.active||lost,stale)
          if(!await ask(text("dir.confirmDisable"),[title,maintenance?text("dir.noScan"):row?.value.label??"来源待复核",ref!.digest,
            text("dir.disableEffect")],text("dir.disable")))return present(await collect())
          // Discovery can suspend a lost source before the prompt. Only
          // accept the revision we presented, never a later concurrent edit.
          await db.change(data.revision,{action:"disable",key:ref!.key})
        }else{
          check(target.enabled&&data.discover&&row&&!row.blocked&&data.revision===history?.revision,stale)
          const item=row.value
          if(op==="read"){
            check(row.active?.access==="read",stale)
            const note=await db.snapshot(data.revision,item)
            return present(data,undefined,note)
          }
          check(op==="enable"&&row.active?.access!==input.access)
          const level=input.access
          const lines=[title,item.label+(item.provider?" · "+item.provider:""),"SHA-256 · "+item.digest,
            "声明依赖与权限 · "+(item.requirements.join("、")||"无额外声明")+"（均不授权）",
            "许可上限 · "+(row.active?rights[row.active.access]+" → ":"")+rights[level],
            ...(row.replace?["将替换原绑定，关联的附带项须重新启用。"]:[])]
          if(!await ask(row.active?"更改此项目的只读范围？":"将此版本启用到项目？",lines,"确认授权"))return present(await collect())
          const fresh=await collect()
          const exact=fresh.entries.find(e=>e.value.key===item.key&&e.value.digest===item.digest)
          check(exact&&!exact.blocked&&fresh.revision===data.revision&&hash(exact.value)===hash(item),stale)
          await db.enable(data.revision,exact,level)
        }
      }
      return present(await collect(),text("dir.updated"))
    }finally{locked=false}
  }
}
