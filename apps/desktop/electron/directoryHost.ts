import {app,dialog,type BrowserWindow} from "electron"
import {randomBytes} from "node:crypto"
import {basename,join} from "node:path"
import {categories,rights,type DirectoryInput,type DirectoryPage,type DirectoryResult} from "../directory"
import {check,decode,hash,portable,sealed,type Candidate,type Legacy,type Scan} from "./directoryPackages"
import {transaction,type Registry} from "./directoryStore"

type Send=<T>(input:unknown)=>Promise<T>
type Confirm=(v:number,title:string,message:string,body:string,action:string)=>Promise<boolean>
type Scope={space:string;session:string;name:string;enabled:boolean;generation:number;revision:number}
type Ref={key:string;digest:string}
type View={space:string;revision:number;current:()=>boolean;stamp:string;expires:number;refs:Map<string,Ref>}
const token=()=>randomBytes(16).toString("hex")
const valid=(v:unknown)=>typeof v==="string"&&/^[a-f0-9]{32}$/.test(v)
const stale="ERR_APPROVAL_STALE"
const blocked="拒绝了无法核验的路径、清单或内容"
const local="仅限本机。本次不会安装、运行代码、联网或向模型发送内容。"
const safeTitle=(s:string)=>s.replace(/[\p{Cc}\p{Cf}]/gu,"").slice(0,60)

function validate(input:DirectoryInput){
  check(input&&typeof input==="object"&&valid(input.space))
  const {op}=input
  check(["list","bind","remove","enable","disable","read","start","stop"].includes(op))
  const fields=["op","space"]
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
  return async(input:DirectoryInput,v:number,tag:string,current:()=>boolean):Promise<DirectoryResult>=>{
    validate(input)
    check(sealed(tag)&&current(),"ERR_SCOPE_INVALID")
    check(!locked,"ERR_DIRECTORY_BUSY")
    locked=true
    try{
      const {space,op}=input
      const dir=join(app.getPath("userData"),"project-tasks")
      const localDB=<T>(fn:(db:Registry)=>T)=>{
        check(current(),stale)
        return transaction(dir,tag,space,fn)
      }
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
      if(op!=="list"){
        check(history&&history.current()&&history.space===space&&history.stamp===stamp&&
          history.expires>performance.now()&&history.revision===localDB(db=>db.state().revision),stale)
      }
      last=undefined
      const ref="ref" in input?history?.refs.get(input.ref):undefined
      if("ref" in input)check(ref,stale)
      const ask=async(message:string,lines:string[],accept:string)=>{
        const yes=await confirm(v,"扩展中心 · 项目授权",message,[project,...lines,local].join("\n"),accept)
        await verify()
        check(history&&history.expires>performance.now(),stale)
        return yes
      }
      const write=(fn:(db:Registry)=>void,expected=history?.revision)=>localDB(db=>{
        check(history&&db.state().revision===expected,stale)
        fn(db)
      })

      async function collect(){
        const initial=localDB(db=>db.state())
        const items:Candidate[]=[],issues=new Set<string>(),lostRoots=new Set<string>()
        const learned:DirectoryPage["learned"]=[]
        async function scan(path:string,root?:typeof initial.roots[number]){
          const label=root?.label??"用户目录"
          try{
            const data=await request(path,root?"project":"user",root?.identity)
            check(current()&&sealed(data.identity)&&(!root||root.identity===data.identity),stale)
            const source=root?.source??hash(["personal",data.identity])
            for(const code of data.issues)issues.add(label+" · "+(code==="ERR_DIRECTORY_LIMIT"?"有文件超过大小或数量限制":blocked))
            for(const pack of data.packages){
              try{
                items.push(...decode(pack,{source,origin:root?"project":"personal",label}))
              }catch{issues.add(label+" · 清单无效、标识受保护或内容受限")}
            }
          }catch{
            if(root)lostRoots.add(root.source)
            issues.add(label+" · 来源无法核验")
          }
        }
        if(initial.discover){
          await scan(app.getPath("home"))
          for(const root of initial.roots)await scan(root.path,root)
          try{
            const {library,rows,rejected}=await send<{library?:string;rows:Legacy[];rejected:boolean}>({op:"directory.portable",space})
            check(rows.length<=64&&(!rows.length||sealed(library)))
            if(rejected)issues.add("有旧包无法核验，请从原画布查看。")
            for(const row of rows)try{
              items.push(...portable(row,{source:hash(["portable",library,row.origin]),origin:"portable",label:"个人导入库"}))
            }catch{issues.add("有旧包无法核验，请从原画布查看。")}
          }catch{issues.add("旧导入库暂不可用。")}
          if(target.enabled)try{
            const result=await send<{items:DirectoryPage["learned"]}>({op:"session.learning",space,session:target.session,
              kind:"learn",input:{op:"search",query:""}})
            for(const item of result.items)if(sealed(item.digest))learned.push({name:item.name,version:item.version,digest:item.digest})
          }catch{issues.add("项目提炼技能暂不可用。")}
        }
        await verify()
        const state=localDB(db=>{
          check(db.state().revision===initial.revision,stale)
          return db.inspect(items)
        })
        return {...state,lostRoots,issues:[...issues],learned}
      }

      function present(data:Awaited<ReturnType<typeof collect>>,message?:string,note?:string):DirectoryResult{
        const refs=new Map<string,Ref>()
        const issue=(key:string,digest="")=>{
          const id=token()
          refs.set(id,{key,digest})
          return id
        }
        const page:DirectoryPage={
          name:target.name,enabled:target.enabled,discover:data.discover,issues:data.issues,learned:data.learned,log:data.log,
          roots:data.roots.map(r=>({ref:issue(r.source),label:r.label,lost:data.lostRoots.has(r.source)})),
          lost:data.lost.map(g=>({ref:issue(g.key,g.digest),kind:g.kind,digest:g.digest})),
          items:data.entries.map(({value,blocked,active,replace})=>{
            const {kind,slug,name,origin,label,version,digest,provider,requirements}=value
            return {ref:issue(value.key,digest),kind,slug,name,origin,label,version,digest,provider,requirements,
              blocked,replace,access:active?.access,revision:active?.revision}
          })
        }
        last={space,stamp,current,revision:data.revision,expires:performance.now()+120000,refs}
        return {page,message,note}
      }
      if(op==="list")return present(await collect())
      if(op==="bind"){
        check(target.enabled&&localDB(db=>db.state().discover))
        const pick=await dialog.showOpenDialog(win,{title:"选择本项目的扩展目录根",properties:["openDirectory"]})
        if(pick.canceled)return present(await collect())
        check(current()&&pick.filePaths.length===1,stale)
        const path=pick.filePaths[0]
        const {identity}=await request(path,"probe")
        const before=localDB(db=>db.state())
        check(sealed(identity)&&before.roots.length<8&&!before.roots.some(r=>r.identity===identity),"ERR_DIRECTORY_ROOT")
        if(!await ask("允许本项目发现这个目录中的扩展？",[path,
          "只检查 .agents/skills、.centaurus/plugins 和 .centaurus/tools。不会自动启用。"],"授权发现"))
          return present(await collect())
        check((await request(path,"probe")).identity===identity,stale)
        await verify()
        const source=token()
        write(db=>db.bind({path,identity,source,label:safeTitle(basename(path))+" · "+source.slice(0,6)}))
      }else if(op==="remove"){
        const root=localDB(db=>db.state().roots.find(r=>r.source===ref!.key))
        check(root,stale)
        if(!await ask("撤销此目录的发现授权？",[root.path,"同时撤销此来源及其附带项的项目许可，保留审计和原文件。"],"撤销发现"))
          return present(await collect())
        write(db=>db.remove(root.source))
      }else if(op==="stop"||op==="start"){
        const on=op==="start"
        check(!on||target.enabled)
        const action=on?"恢复发现":"关闭发现"
        if(!await ask(action+"？",[on?"已暂停的许可仍需逐项确认。":"暂停本项目的目录许可。旧画布和内置能力不受影响。"],action))
          return present(await collect())
        write(db=>db.switch(on))
      }else{
        const data=await collect()
        const row=data.entries.find(e=>e.value.key===ref!.key&&e.value.digest===ref!.digest)
        const lost=data.lost.find(g=>g.key===ref!.key&&g.digest===ref!.digest)
        const title=row?categories[row.value.kind]+" · "+row.value.name+" ("+row.value.slug+") · "+row.value.version:"失效许可"
        if(op==="disable"){
          check(row?.active||lost,stale)
          if(!await ask("停用本项目中的扩展？",[title,row?.value.label??"来源待复核",ref!.digest,
            "附带项一并停用，保留原文件与历史。"],"确认停用"))return present(await collect())
          // Discovery can suspend a lost source before the prompt. Only
          // accept the revision we presented, never a later concurrent edit.
          write(db=>db.disable(ref!.key),data.revision)
        }else{
          check(target.enabled&&data.discover&&row&&!row.blocked&&data.revision===history?.revision,stale)
          const item=row.value
          if(op==="read"){
            check(row.active?.access==="read",stale)
            const note=localDB(db=>{
              check(db.state().revision===data.revision,stale)
              return db.snapshot(item)
            })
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
          write(db=>db.enable(exact,level))
        }
      }
      return present(await collect(),"项目授权已更新。")
    }finally{locked=false}
  }
}
