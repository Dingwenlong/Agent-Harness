// Only the project host can resolve a source, consume an import receipt or
// create an idempotency key. The renderer receives a projection, never a pipe.
import {randomBytes,createHash} from "node:crypto"
import {isDeepStrictEqual} from "node:util"
import {knowledgeNotes} from "../../shared/knowledgePolicy"
import {validKnowledgeBytes,type BoardSelection,type Profile,type ProfileRequest,type Routing} from "../../shared/projectTasks"
import type {TransitionItem,TransitionRequest,TransitionCatalog} from "../../shared/transition"
import type {ProjectionInput,ProjectionState} from "../../shared/projections"
import type {OutcomeCommand,OutcomeDetail,OutcomeEntry} from "../../shared/outcomes"

type Send=<T>(cmd:unknown)=>Promise<T>
type Confirm=(v:number,title:string,message:string,detail:string,action:string)=>Promise<boolean>
const key=()=>randomBytes(16).toString("hex")
const sha=(text:string)=>createHash("sha256").update(text).digest("hex")
function check(value:unknown,code="ERR_INVALID_REQUEST"):asserts value {
  if(!value)throw Error(code)
}
const hex=(v:unknown,n=32)=>typeof v==="string"&&v.length===n&&/^[0-9a-f]+$/.test(v)
const int=(v:number)=>Number.isSafeInteger(v)&&v>0
const fields=(o:unknown,...names:string[])=>o!==null&&typeof o==="object"&&!Array.isArray(o)&&
  Object.keys(o).length===names.length&&names.every(k=>Object.hasOwn(o,k))

export function routeNotes(route:Routing){
  return [route.mode==="work"?"Work · 本机处理":"Coding · 本机快照",
    route.turn?.preferences?.length?"当前偏好 · "+route.turn.preferences.join("，"):"",
    route.turn?.skill?"本机流程参考 · "+route.turn.skill.name+" v"+route.turn.skill.version+" · 不执行脚本":"",
    route.packageHash?"插件指纹 · "+route.packageHash:"",
    ...knowledgeNotes(route),
    ...route.units.map((u,i)=>[i+1,u.mode,u.criterion].join(" · ")),
    route.maxModelCalls?"最多调用模型 "+route.maxModelCalls+" 次，不联网，不使用云端额度。":"本机工具，不调用模型，不联网。",
    route.required?"成果必含文字 · "+route.required:"",
    route.cases?.length?"在隔离的 QuickJS 中执行所选版本和候选版本，核对以下用例\n"+JSON.stringify(route.cases):"",
    route.delivery==="message"?"交付为任务消息":"交付为本机成果文件"].filter(Boolean).join("\n")
}

type Item=TransitionItem&{text?:string;library?:string}
function safeItem({text:_,library:__,...item}:Item){return item}
export function projectExtensions(send:Send,confirm:Confirm,foreground:(v:number)=>boolean,knowledgeEnabled=()=>false){
  const profile=(input:ProfileRequest)=>send<Profile>({op:"context.command",input})
  const legacy=<T=Item>(input:unknown)=>send<T>({op:"transition.command",input})
  const project=<T=ProjectionState>(input:unknown)=>send<T>({op:"projection.command",input})
  async function target(space:string){
    const list=await send<{spaces:{id:string;name:string}[]}>({op:"space.list"})
    const name=list.spaces.find(x=>x.id===space)?.name
    check(name,"ERR_SCOPE_INVALID")
    return name+" · "+space.slice(0,8)
  }
  let opened:{space:string;revision:number;epoch:number;capacity?:number}|undefined
  async function settings(input:ProfileRequest,v:number){
    check(hex(input?.space))
    if(input.action==="get"){
      check(fields(input,"action","space"))
      const result=await profile(input)
      if(!knowledgeEnabled())delete result.knowledgeCapacity
      opened={space:result.space,revision:result.revision,epoch:v,capacity:result.knowledgeCapacity?.revision}
      return result
    }
    if(input.action==="capacity"){
      check(fields(input,"action","space","revision","bytes")&&int(input.revision)&&validKnowledgeBytes(input.bytes))
      const editor=opened
      const current=()=>knowledgeEnabled()&&foreground(v)&&opened===editor&&editor?.epoch===v&&editor.space===input.space&&editor.capacity===input.revision
      check(editor&&current(),"ERR_APPROVAL_STALE")
      const prior=await profile({action:"get",space:input.space})
      check(current()&&prior.space===input.space&&prior.knowledgeCapacity?.revision===input.revision,"ERR_APPROVAL_STALE")
      const next=prior.knowledgeCapacity.bytes===input.bytes?prior:await profile(input)
      check(current()&&next.space===input.space&&next.knowledgeCapacity?.bytes===input.bytes,"ERR_APPROVAL_STALE")
      editor.capacity=next.knowledgeCapacity.revision
      return next
    }
    check(input.action==="set"&&fields(input,"action","space","revision","settings")&&int(input.revision))
    const s=input.settings
    check(fields(s,"model","required","no_model","skill","inspector","poster","cases")&&s.model==="off"&&
      [s.no_model,s.skill,s.inspector,s.poster].every(x=>typeof x==="boolean")&&typeof s.required==="string"&&s.required.length<=240&&
      !/[\p{Cc}\p{Cf}]/u.test(s.required)&&Array.isArray(s.cases)&&s.cases.length<=4&&JSON.stringify(s.cases).length<3500)
    check(foreground(v)&&opened?.epoch===v&&opened.space===input.space&&opened.revision===input.revision,"ERR_APPROVAL_STALE")
    const current=await profile({action:"get",space:input.space})
    check(foreground(v)&&current.space===input.space&&current.revision===input.revision,"ERR_APPROVAL_STALE")
    // No-op saves must not rotate the model permission or invalidate previews.
    if(isDeepStrictEqual(s,current.settings))return current
    // The storage transaction rechecks the revision before appending the audit event.
    return profile(input)
  }
  async function transition(input:TransitionRequest,v:number){
    check(hex(input?.space))
    const {space,action}=input
    if(action==="status"){
      check(fields(input,"space","action"))
      return legacy({action,space})
    }
    if(action==="gate"){
      check(fields(input,"space","action","enabled","generation")&&typeof input.enabled==="boolean"&&int(input.generation))
      if(!await confirm(v,"项目核对",input.enabled?"恢复接受新任务？":"暂停接受新任务？",
        "范围 · "+await target(space)+"\n已产生的记录、证据和待核对事项会保留。不会改由旧画布派发。","确认变更"))return null
      return legacy(input)
    }
    check(action==="catalog"||action==="import")
    const {source,kind}=input
    check(["project","studio"].includes(source)&&typeof kind==="string")
    if(action==="catalog"){
      check(fields(input,"space","action","source","kind","offset")&&Number.isSafeInteger(input.offset)&&input.offset>=0)
      const page=await legacy<TransitionCatalog>(input)
      return {entries:page.entries.map(safeItem),more:page.more}
    }
    check(fields(input,"space","action","source","kind","id","version","receipt")&&hex(input.receipt,64)&&int(input.version)&&typeof input.id==="string")
    const {id,version,receipt}=input
    const item=await legacy({action:"preview",space,source,kind,id,version})
    check(item.receipt===receipt&&item.eligible,"ERR_APPROVAL_STALE")
    if(!item.mapped&&!await confirm(v,"核对来源","将这个版本关联到项目？",
      [await target(space),item.name,"v"+item.version,item.hash,"仅关联已核实的本地版本。不复制旧审批、目录许可、技能或模型登录。"].join("\n"),"确认关联"))return null
    return safeItem(await legacy(input))
  }
  async function sync(space:string,board:number,revision:number){
    check(hex(space)&&int(board)&&int(revision))
    const base={space,board,revision}
    const view=await project({...base,action:"sync",exists:true,writable:true})
    if(!view.pending.some(p=>!p.conflict))return view
    return project({...base,action:"deliver",layout:view.layout})
  }
  async function projection(input:ProjectionInput){
    const {space,board,revision,action}=input
    check(hex(space)&&int(board)&&int(revision))
    const base=["space","board","revision","action"]
    if(action==="sync"){
      check(fields(input,...base))
      return sync(space,board,revision)
    }
    check(Number.isSafeInteger(input.layout)&&input.layout>=0)
    if(action==="deliver"){
      check(fields(input,...base,"layout"))
      return project(input)
    }
    check(["attach","move","remove"].includes(action))
    const args=action==="remove"?["node"]:[action==="attach"?"ref":"node","x","y"]
    check(fields(input,...base,"layout",...args))
    return project({...input,key:key()})
  }
  async function selected(space:string,session:string,task:string,canvas:BoardSelection,v:number){
    check(fields(canvas,"board","revision","items","backfill")&&typeof canvas.backfill==="boolean")
    const {board,revision,items,backfill}=canvas
    check(Array.isArray(items)&&items.length<=8&&items.every(i=>fields(i,"id","version")&&int(i.id)&&int(i.version))&&
      new Set(items.map(i=>i.id)).size===items.length)
    const {layout}=await sync(space,board,revision)
    const base={space,board,revision,layout}
    const targets=items.map(i=>({space,source:"studio",kind:"asset",id:String(i.id),version:i.version}))
    const previews=await Promise.all(targets.map(target=>legacy({...target,action:"preview"})))
    check(previews.every(p=>p.eligible),"ERR_SCOPE_INVALID")
    const pending=previews.filter(p=>!p.mapped)
    if(pending.length){
      if(!await confirm(v,"核对画布来源","将所选版本关联到当前项目？",
        pending.map(p=>p.name+" · v"+p.version+" · "+p.hash.slice(0,12)).join("\n")+
        "\n\n仅关联这些本机快照。不带入整板、邻接内容、旧审批或账号。执行将单独确认。","确认关联"))return null
      for(const [i,p] of previews.entries())if(!p.mapped)
        await legacy({...targets[i],receipt:p.receipt,action:"import"})
    }
    const frozen=await project<{sources:{name:string;text:string}[];items:{id:number;version:number;name:string;hash:string;identity:string}[]}>(
      {...base,action:"sources",items:items.map(i=>i.id)})
    check(frozen.items.length===items.length&&frozen.sources.length===items.length&&frozen.items.every((it,i)=>
      it.version===items[i].version&&it.id===items[i].id&&it.name===frozen.sources[i].name&&
      it.identity===previews[i].receipt&&it.hash===sha(frozen.sources[i].text)&&it.hash===previews[i].hash),"ERR_APPROVAL_STALE")
    const request={...base,action:"select",session,task,items:frozen.items,backfill}
    const binding=await project<{proof:string}>(request)
    return {sources:frozen.sources,check:async()=>{
      const current=await project<{proof:string}>(request)
      check(current.proof===binding.proof,"ERR_APPROVAL_STALE")
    }}
  }
  async function outcome(input:OutcomeCommand,v:number){
    check(hex(input?.space))
    if(input.action==="list"){
      check(fields(input,"action","space"))
      type Cursor=[number,number,string]
      const entries:OutcomeEntry[]=[],seen=new Set<string>()
      let after:Cursor|null=null
      do{
        const page:{entries:OutcomeEntry[];next:Cursor|null}=await send({op:"outcome.command",
          input:{action:"page",space:input.space,after}})
        entries.push(...page.entries)
        after=page.next
        const key=JSON.stringify(after)
        check(!seen.has(key))
        seen.add(key)
      }while(after)
      return {entries}
    }
    check((input.action==="read"||input.action==="withdraw")&&fields(input,"space","action","artifact","version","hash","decision")&&
      hex(input.artifact,64)&&int(input.version)&&hex(input.hash,64)&&Number.isSafeInteger(input.decision))
    const item=await send<OutcomeDetail>({op:"outcome.command",input:{...input,action:"read"}})
    check(sha(item.output)===input.hash&&item.decision===input.decision,"ERR_APPROVAL_STALE")
    if(input.action==="read")return item
    if(!await confirm(v,"撤回验收","撤回同次交付的全部成果？",
      [await target(input.space),item.filename||item.goal,"v"+item.version,item.hash,"后续引用将受阻，相关学习贡献一并撤回。历史和执行记录保留。"].join("\n"),"撤回验收"))return null
    return send({op:"outcome.command",input})
  }
  return {settings,profile,projection,transition,outcome,selected,sync}
}
