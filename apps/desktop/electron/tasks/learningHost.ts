import {createHash,createHmac,randomBytes} from "node:crypto"
import type {MethodCheck,WorkflowItem,WorkflowPage} from "../../shared/learning"
import {canReplace,memoryBody,type CorrectionAnchor,type CorrectionMode,type CorrectionPage} from "../../shared/learning"
import {learningPending,type LearningJournal} from "../security/learningPending"
import {draftKinds,type LearningItem,type LearningPreview,type MethodAuthorizations,type MethodList,type TeachingStep} from "../../shared/learning"
import {validateDraft,prepareExample,runExample} from "./roleTemplate"
import type {botHost} from "./botHost"
import {explainLocal} from "./memoryLayers"

type Fields=Record<string,unknown>
type Rpc=<T>(cmd:unknown)=>Promise<T>
type Space=string|null
type Selection={scope:string;kind:LearningItem["kind"]|"preview"|"use"|"method"|"authorization"|"teaching"|"correction"|"workflow";target:string;revision:number;until:number;proof?:string
  anchor?:CorrectionAnchor;replacement?:string
  page?:number;step?:TeachingStep["kind"]
  method?:{kind:"skill"|"directory";id:string;version:string|number;digest:string};use?:string}
type Current=()=>boolean
const hex=(s:unknown,n=32):s is string=>typeof s==="string"&&s.length===n&&/^[a-f0-9]+$/.test(s)
const revision=(v:unknown,min=1):v is number=>typeof v==="number"&&Number.isSafeInteger(v)&&v>=min
const isDraft=(v:unknown):v is typeof draftKinds[number]=>draftKinds.some(k=>k===v)
const proof=(v:Fields)=>createHash("sha256").update(JSON.stringify(v)).digest("hex")
const text=(s:unknown,max:number):s is string=>typeof s==="string"&&s.length<=max*2&&[...s].length<=max&&
  !/[\x00-\x08\x0b-\x1f\x7f-\x9f]/.test(s)
// Match the storage/Lite disclosure policy without changing the bytes bound by the anchor.
const historyText=(s:unknown,max:number):s is string=>text(s,max)&&!/[\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069]/u.test(s)
function check(condition:unknown):asserts condition{if(!condition)throw Error("ERR_LEARNING_CHANGED")}
const workflowGate=(v:unknown):v is WorkflowItem["gate"]=>v==="eligible"||v==="examples"||v==="counterexample"||v==="regression"||v==="blocked"
const failureReason=(v:unknown):v is MethodCheck=>v==="order"||v==="coverage"||v==="duplicates"

export function learningHost(send:Rpc,features:string[],actions:string[],journal:LearningJournal,
  requested:boolean,bots?:ReturnType<typeof botHost>){
  const has=(...keys:string[])=>keys.every(k=>actions.includes(k))
  const receipts=features.includes("learning_maintenance_v1")&&has("learning.status","operation.get")
  const maintenance=receipts&&has("memory.list","memory.revoke","learning.withdraw")
  const enabled=requested&&maintenance&&has("learning.preview","memory.correct","learning.propose")&&
    ["memory_read_v1","memory_decision_v1","learning_read_v1","learning_decision_v1"].every(k=>features.includes(k))
  const authorizations=maintenance&&has("learning.authorizations","learning.propose")
  const handoff=enabled&&(has("learning.list")||authorizations)
  const corrections:CorrectionMode|undefined=maintenance&&features.includes("history_correction_v1")&&has("history.list","history.withdraw")?
    enabled&&has("history.correct")?"edit":"withdraw":undefined
  const pending=learningPending(journal,send)
  const refs=new Map<string,Selection>()
  let generation=0,view=0
  let teaching=0
  let groups=randomBytes(32)
  function discardTeaching(){
    teaching++
    for(const [key,r] of refs)if(r.kind==="teaching")refs.delete(key)
  }
  function clearView(){
    view++
    refs.clear()
    groups=randomBytes(32)
  }
  function clear(){
    generation++
    clearView()
  }
  function issue(selection:Omit<Selection,"until">){
    const now=performance.now()
    for(const [key,r] of refs){
      if(now>=r.until)refs.delete(key)
      else if(selection.scope===r.scope&&selection.kind===r.kind&&selection.target===r.target&&selection.page===r.page&&selection.step===r.step&&
        selection.revision===r.revision&&selection.proof===r.proof&&selection.use===r.use)return key
    }
    check(refs.size<4096)
    const key=randomBytes(16).toString("hex")
    refs.set(key,{...selection,until:now+(selection.step?90_000:120_000)})
    return key
  }
  async function eligible(space:string,task:string,live:Current){
    check(handoff&&hex(space)&&hex(task)&&live())
    const row=await send<Fields>({op:"bot.read",space,request:{domain:"project",action:"learning.preview",task}})
    check(live()&&row?.root===task&&row.kind==="task"&&hex(row.target,64)&&revision(row.count)&&
      revision(row.expected,0)&&text(row.title,80))
    return true
  }
  async function invoke(write:boolean,space:Space,input:Fields,live:Current){
    check(maintenance&&live()&&(space===null||hex(space))&&input&&typeof input==="object"&&!Array.isArray(input))
    const {action,domain,session,bot_id}=input
    check(typeof action==="string"&&has(action)&&(domain==="personal"||domain==="project"||domain==="session"||domain==="bot"))
    check((domain==="personal")===(space===null)&&(space!==null||action.startsWith("memory.")))
    const route:Fields={domain}
    if(domain==="session"){
      check(hex(session))
      route.session=session
    }else if(domain==="bot"){
      check(space&&bots?.available.enabled)
      route.bot_id=bots.learningBot(space,bot_id)
    }
    // A newly issued Bot token, even for the same persistent identity,
    // must not revive a target from an earlier binding or presentation.
    const botEpoch=domain==="bot"||input.recipient!==undefined?bots?.learningGeneration():undefined
    const scope=JSON.stringify([space,route,botEpoch,bot_id,input.recipient]),epoch=generation,display=view
    const bound=()=>epoch===generation&&live()&&(botEpoch===undefined||botEpoch===bots?.learningGeneration())
    let until=Infinity
    const current=()=>{
      if(!bound()||view!==display||performance.now()>=until)return false
      try{
        if(input.recipient!==undefined&&(!space||!bots?.recipient(space,input.recipient)))return false
        return domain!=="bot"||!!space&&bots?.learningBot(space,bot_id)===route.bot_id
      }catch{return false}
    }
    const request:Fields={...route,action}
    const exact=(...extra:string[])=>{
      const allowed=["action",...Object.keys(route),...extra]
      check(Object.keys(input).every(k=>allowed.includes(k)))
    }
    function take(key:unknown,kind:Selection["kind"],expected:unknown){
      check(hex(key))
      const r=refs.get(key)
      check(r&&r.scope===scope&&r.kind===kind&&r.revision===expected&&performance.now()<r.until)
      until=Math.min(until,r.until)
      return r
    }
    async function read(query:Fields){
      const row=await send<Fields>({op:"bot.read",...(space!==null&&{space}),request:query}).catch(error=>{
        if(current())clear()
        throw error
      })
      check(current()&&row&&typeof row==="object")
      return row
    }
    const methodList=async(page:unknown=0)=>{
      check(handoff&&domain==="project"&&space&&bots?.available.enabled)
      check(revision(page,0)&&page<=2147483647)
      const recipient=bots.recipient(space,input.recipient)
      const {methods,history,next}=await read({...route,action:"learning.list",recipient,...page>0&&{page}})
      check(bots.recipient(space,input.recipient)===recipient&&Array.isArray(methods)&&methods.length<=64&&
        Array.isArray(history)&&history.length<=64&&(next===undefined||next===null||revision(next,page+1)&&next<=2147483647))
      return {recipient,methods,history,next:next??undefined,page}
    }
    const methodFields=(v:Fields)=>text(v.name,256)&&hex(v.digest,64)&&(revision(v.version)||text(v.version,128))
    const workflowList=async(page:unknown=0)=>{
      check(handoff&&domain==="project"&&space&&bots?.available.enabled&&has("learning.list"))
      check(revision(page,0)&&page<=2147483647)
      const {items,next}=await read({...route,action:"learning.list",kind:"workflow",...page>0&&{page}})
      check(Array.isArray(items)&&items.length<=64&&(next==null||revision(next,page+1)&&next<=2147483647))
      return {items:items as Fields[],next:next??undefined,page}
    }
    const accessList=async(page:unknown=0)=>{
      check(authorizations&&domain==="project"&&space&&revision(page,0)&&page<=2147483647)
      const {items,next}=await read({...route,action:"learning.authorizations",...page>0&&{page}})
      check(Array.isArray(items)&&items.length<=64&&(next==null||revision(next,page+1)&&next<=2147483647))
      return {items:items as Fields[],next:next??undefined,page}
    }
    if(!write){
      if(action==="history.list"){
        exact("query","page")
        const {query="",page=0}=input
        check(corrections&&domain==="project"&&historyText(query,128)&&revision(page,0)&&page<=1_000_000)
        const {items,next}=await read({...request,query,page})
        check(Array.isArray(items)&&items.length<=12&&(next==null||next===page+1&&next<=1_000_000))
        // Let the picker compare scopes across pages without disclosing or accepting durable IDs.
        const alias=(field:string,value:string)=>createHmac("sha256",groups).update(JSON.stringify([scope,field,value])).digest("hex").slice(0,32)
        return {next:next??undefined,items:items.map((row:Fields)=>{
          const {target,position,version,role,text:body,residence,revision:rev,state,replacement,selectable,audience,session:id,scope:range}=row
          check(hex(target,64)&&revision(position,0)&&revision(version)&&historyText(body,4096)&&body.trim().length>0&&body.length<=4096&&
            (role==="goal"||role==="response")&&(range==="project"||range==="session")&&
            (residence==="cloud"||residence==="local"&&role==="goal"&&range==="session")&&
            (hex(id)||hex(id,64))&&hex(audience,64)&&revision(rev,0)&&typeof selectable==="boolean"&&
            (state==="current"||state==="withdrawn"||state==="replaced")&&
            (state==="replaced"?hex(replacement,64)&&rev>0:(state==="current"||state==="withdrawn")&&replacement==null&&corrections==="edit"))
          const anchor:CorrectionAnchor={target,position,version,role,residence,revision:rev,state,selectable,
            audience:alias("audience",audience),session:alias("session",id),scope:range}
          const key=issue({scope,kind:"correction",target,revision:rev,proof:proof(row),anchor,replacement:replacement as string|undefined})
          return {...anchor,target:key,text:body,identity:alias("identity",target),
            ...typeof replacement==="string"&&{replacement:alias("identity",replacement)}}
        })} satisfies CorrectionPage
      }
      if(action==="learning.authorizations"){
        exact("page")
        const {items,next,page}=await accessList(input.page)
        return {
          ...next!==undefined&&{next},
          items:items.map(row=>{
            const {method,name,recipient,label,usage}=row
            check(method&&typeof method==="object"&&text(name,256)&&name&&(usage==="private"||usage==="shared"))
            const {kind,id,version,digest}=method as Fields
            check(hex(digest,64)&&name==="#"+digest.slice(0,12)&&
              (kind==="skill"&&hex(id)&&revision(version)||kind==="directory"&&hex(id,64)&&text(version,128)))
            // No member or method handles from this route can be used for a
            // grant. The missing recipient denotes the single shared version.
            check(recipient===undefined?usage==="shared"&&label===undefined:hex(recipient)&&text(label,256)&&!!label)
            const token=issue({scope,kind:"authorization",target:typeof recipient==="string"?recipient:"",revision:0,page,proof:proof(row),
              method:{kind,id,version,digest}})
            return {token,name,version,usage,...recipient!==undefined&&{label:String(label)}}
          })
        } satisfies MethodAuthorizations
      }
      if(action==="learning.list"&&input.kind==="workflow"){
        exact("kind","page")
        const {items,next,page}=await workflowList(input.page)
        return {next,items:items.map((row):WorkflowItem=>{
          const {task,revision:rev,name,version,title,state,failures,scenarios,candidate,gate,changed,verdict,reason,checks}=row
          check(hex(task)&&revision(rev,0)&&historyText(name,48)&&!!name&&revision(version)&&historyText(title,80)&&
            (state==="active"||state==="downranked"||state==="quarantined")&&revision(failures,0)&&revision(scenarios,0)&&
            typeof candidate==="boolean"&&typeof changed==="boolean"&&workflowGate(gate)&&Array.isArray(checks)&&
            checks.length<=3&&checks.every(failureReason)&&
            (verdict==null?reason==null:(verdict==="failure"||verdict==="veto")&&failureReason(reason)))
          const token=issue({scope,kind:"workflow",target:task,revision:rev,page,proof:proof(row)})
          return {token,revision:rev,name,version,title,state,failures,scenarios,candidate,gate,changed,checks,
            ...failureReason(reason)&&(verdict==="failure"||verdict==="veto")&&{verdict,reason}}
        })} satisfies WorkflowPage
      }
      if(action==="learning.list"){
        exact("recipient","origin","page")
        if(input.origin!==undefined){
          check(handoff&&domain==="project"&&hex(input.origin))
          const verified=await read({...route,action:"learning.preview",task:input.origin})
          check(verified.root===input.origin&&verified.kind==="task"&&hex(verified.target,64))
        }
        const {recipient,methods,history,next,page}=await methodList(input.page)
        check(space&&bots)
        // Group the authorized records in this response without publishing
        // a durable task identifier or any task content to the panel.
        const groups=new Map<string,number>()
        return {
          ...next!==undefined&&{next},
          methods:methods.map((m:Fields)=>{
            const {kind,id,version,digest,name,body,scope:permission,granted,disabled,checks}=m
            check(methodFields(m)&&hex(digest,64)&&(kind==="skill"&&hex(id)&&revision(version)||
              kind==="directory"&&hex(id,64)&&text(version,128))&&text(body,8192)&&
              (permission==="private"&&m.recipient===recipient||(permission==="shared"||permission==="none")&&m.recipient===null)&&
              typeof granted==="boolean"&&typeof disabled==="boolean"&&(m.retired===undefined||typeof m.retired==="boolean")&&Array.isArray(checks)&&
              !(granted&&(disabled||permission==="none"))&&checks.every(s=>["order","coverage","duplicates"].includes(s)))
            const token=issue({scope,kind:"method",target:recipient,revision:0,page,proof:proof(m),method:{kind,id,version,digest}})
            const retired=m.retired===true
            const restricted=retired||disabled
            const slug=granted&&!restricted?bots.method(space,recipient,id,version,digest):token
            return {token,slug,name:String(name),version,digest,checks:restricted?[]:checks,body:restricted?"":body,scope:permission,granted,disabled,retired,
              ...kind==="skill"&&workflowGate(m.gate)&&{gate:m.gate},
              ...!restricted&&input.origin!==undefined&&kind==="skill"&&m.source_task===input.origin&&{fromTask:true}}
          }),
          history:history.map((h:Fields)=>{
            const {task,use_id,name,version,ordinal,action}=h
            check(methodFields(h)&&hex(task)&&hex(use_id)&&h.bot_id===recipient&&revision(ordinal)&&ordinal<=8&&
              (h.retired===undefined||typeof h.retired==="boolean")&&(action==="check"||action==="view"||action==="adopt"))
            const boundBot=JSON.stringify([space,{domain:"bot",bot_id:recipient},botEpoch,input.recipient,undefined])
            const retired=h.retired===true
            const use=retired||action==="view"?randomBytes(16).toString("hex"):
              issue({scope:boundBot,kind:"use",target:task,revision:0,use:use_id,proof:recipient})
            const group=groups.get(task)??groups.size+1
            groups.set(task,group)
            return {name:String(name),version:version as number|string,group,ordinal,action,use,retired}
          })
        } satisfies MethodList
      }
      if(action==="memory.explain"){
        exact("target","expected","level")
        const {target,expected,level}=input
        check(enabled&&hex(target)&&revision(expected)&&revision(level,0)&&level<=3)
        const kind=refs.get(target)?.kind
        check(kind==="memory"||kind==="attribution")
        const selection=take(target,kind,expected)
        return explainLocal(read,request,selection,level)
      }
      if(action==="memory.list"){
        exact()
        const {items}=await read(request)
        check(Array.isArray(items)&&items.length<=64)
        return {items:items.map((r:Fields):LearningItem=>{
          const {target,revision:rev,kind,content,usage}=r
          const draft=isDraft(kind)
          check(hex(target,64)&&revision(rev)&&(kind==="memory"||kind==="attribution"||draft&&domain==="project")&&
            (usage==="detail"||usage==="note")&&text(content,512))
          if(enabled&&draft&&kind!=="role"){
            check(hex(r.source,64)&&revision(r.source_rev))
            return {target:issue({scope,kind,target,revision:rev}),revision:rev,kind,usage,content:enabled?content:"",
              source:issue({scope,kind:"attribution",target:r.source,revision:r.source_rev}),source_rev:r.source_rev}
          }
          return {target:issue({scope,kind,target,revision:rev}),revision:rev,kind,usage,content:enabled?content:""}
        })}
      }
      exact("task","use","step")
      const item=input.use===undefined?undefined:take(input.use,"use",0)
      const task=item?.target??input.task
      check(enabled&&action==="learning.preview"&&hex(task)&&(!item||handoff&&input.task===undefined))
      const capture=teaching
      const row=await read({...request,task,...item&&{use_id:item.use}})
      const {title,count,kind,expected}=row
      check(row.root===task&&(!item||row.use_id===item.use)&&hex(row.target,64)&&text(title,80)&&revision(count)&&
        (kind==="task"||kind==="method")&&revision(expected,0))
      const step=input.step
      check(step===undefined||handoff&&capture===teaching&&domain==="project"&&kind==="task"&&(step==="inspect"||step==="count"))
      const preview=issue({scope,kind:step?"teaching":"preview",step,target:task,revision:expected,proof:proof(row),use:item?.use})
      const source=handoff&&domain==="project"&&kind==="task"&&expected?
        issue({scope,kind:"attribution",target:row.target,revision:expected}):undefined
      return {preview,title,count,kind,expected,...source&&{source}} satisfies LearningPreview
    }
    const {expected,content,usage,source,source_rev}=input
    check(revision(expected,0))
    request.expected=expected
    if(input.kind==="workflow"){
      const closing=action==="learning.withdraw"
      exact("kind","token","expected",...closing?[]:["usage","content"])
      const selected=take(input.token,"workflow",expected)
      const {items}=await workflowList(selected.page)
      const row=items.find(r=>proof(r)===selected.proof)
      check(row&&row.task===selected.target)
      if(closing)check(row.verdict==="failure"||row.verdict==="veto")
      else{
        check(action==="learning.propose"&&!row.verdict&&!row.changed&&(usage==="failure"||usage==="veto")&&
          failureReason(content)&&Array.isArray(row.checks)&&row.checks.includes(content))
        Object.assign(request,{usage,content})
      }
      Object.assign(request,{kind:"workflow",task:selected.target})
    }else if(action==="history.correct"||action==="history.withdraw"){
      const replace=action==="history.correct"
      exact("target","expected",...(replace?["source","source_rev"]:[]))
      const old=take(input.target,"correction",expected)
      check(corrections&&domain==="project"&&old.anchor)
      request.target=old.target
      if(replace){
        const next=take(source,"correction",source_rev)
        check(corrections==="edit"&&next.anchor&&canReplace(old.anchor,next.anchor)&&old.replacement!==next.target)
        Object.assign(request,{source:next.target,source_rev})
      }else check(old.anchor.state==="replaced")
    }else if(action==="learning.propose"&&input.kind==="method"&&Object.hasOwn(input,"authorization")){
      exact("expected","kind","authorization","usage")
      const selected=take(input.authorization,"authorization",0)
      check(expected===0&&usage===(selected.target?"remove":"disable"))
      const {items}=await accessList(selected.page)
      check(items.some(row=>proof(row)===selected.proof))
      Object.assign(request,{kind:"method",method:selected.method,usage,...selected.target&&{recipient:selected.target}})
    }else if(action==="learning.propose"&&input.kind==="method"){
      exact("expected","kind","method","usage","recipient")
      check(expected===0&&(usage==="private"||usage==="shared"||usage==="remove"||usage==="disable"))
      const selected=take(input.method,"method",0)
      const {recipient,methods}=await methodList(selected.page)
      const snapshot=methods.find(m=>proof(m)===selected.proof)
      check(selected.target===recipient&&snapshot&&!snapshot.disabled)
      check(!snapshot.retired||usage==="remove"||usage==="disable")
      if(usage==="private")check(snapshot.scope==="none")
      if(usage==="shared")check(!snapshot.granted&&snapshot.scope!=="private"&&(snapshot.gate==null||snapshot.gate==="eligible"))
      if(usage==="remove")check(snapshot.granted)
      if(usage==="disable")check(snapshot.scope==="shared")
      Object.assign(request,{kind:"method",method:selected.method,usage,...usage!=="disable"&&{recipient}})
    }else if(action==="learning.propose"&&draftKinds.some(k=>k===input.kind)){
      exact("kind","target","expected","content","source","source_rev")
      const kind=input.kind as LearningItem["kind"]
      check(handoff&&domain==="project"&&text(content,512)&&content.trim())
      validateDraft(content)
      Object.assign(request,{kind,content})
      if(expected>0)request.target=take(input.target,kind,expected).target
      else check(!Object.hasOwn(input,"target"))
      if(kind!=="role"){
        check(revision(source_rev))
        request.source=take(source,"attribution",source_rev).target
        request.source_rev=source_rev
      }else check(!Object.hasOwn(input,"source")&&!Object.hasOwn(input,"source_rev"))
    }else if(action==="learning.propose"){
      exact("preview","expected")
      check(enabled)
      const old=take(input.preview,"preview",expected)
      // A replacement proof, even for the same task and revision, needs a new review.
      if(old.use)request.use_id=old.use
      const row=await read({...route,action:"learning.preview",task:old.target,...old.use&&{use_id:old.use}})
      check(take(input.preview,"preview",expected).proof===proof(row))
      request.task=old.target
    }else if(action==="memory.correct"){
      exact("expected","content","usage","target","source","source_rev")
      check(enabled&&memoryBody(content)&&
        (usage===undefined||usage==="note"||usage==="detail"))
      request.content=content
      if(expected>0)request.target=take(input.target,"memory",expected).target
      else check(!Object.hasOwn(input,"target"))
      if(Object.hasOwn(input,"source")||Object.hasOwn(input,"source_rev")){
        check(revision(source_rev))
        request.source=take(source,"attribution",source_rev).target
        request.source_rev=source_rev
      }
      if(usage==="detail")check(request.source&&(domain==="project"||domain==="session"))
      if(usage)request.usage=usage
    }else{
      exact("target","expected","kind")
      check(action==="memory.revoke"||action==="learning.withdraw")
      if(Object.hasOwn(input,"kind")){
        check(action==="learning.withdraw"&&domain==="project"&&draftKinds.some(k=>k===input.kind))
        request.target=take(input.target,input.kind as LearningItem["kind"],expected).target
      }else request.target=take(input.target,action==="memory.revoke"?"memory":"attribution",expected).target
    }
    const {status,revision:rev,target}=await pending.submit(space,request,current,bound)
    const visible=display===view
    clear()
    if(visible&&action==="learning.propose"&&isDraft(input.kind))
      return {status,revision:rev,target:issue({scope,kind:input.kind,target,revision:rev})}
    return {status,revision:rev}
  }
  async function recover(space:Space,live:Current,confirm:Parameters<typeof pending.recover>[2]){
    check(receipts&&live()&&(space===null||hex(space)))
    const epoch=generation,display=view
    const status=await pending.recover(space,()=>epoch===generation&&view===display&&live(),confirm)
    if(status==="accepted"||status==="cleared")clear()
    return status
  }
  async function teach(space:string,task:string,input:unknown,live:Current,confirm:(body:string)=>Promise<boolean>){
    check(handoff&&hex(space)&&hex(task)&&live())
    const {steps,content,verify}=prepareExample(input)
    const display=view
    const current=()=>display===view&&live()
    // All events belong to the same root. Re-read its complete evidence
    // once per checkpoint and compare the proof of every selected step.
    async function recheck(){
      check(current())
      const row=await send<Fields>({op:"bot.read",space,request:{action:"learning.preview",domain:"project",task}})
      check(current()&&row.root===task&&row.kind==="task"&&hex(row.target,64))
      const fingerprint=proof(row)
      for(const {kind,receipt} of steps){
        const r=refs.get(receipt)
        check(r&&r.kind==="teaching"&&r.step===kind&&r.target===task&&r.until>performance.now()&&
          r.scope===JSON.stringify([space,{domain:"project"},undefined,undefined,undefined])&&r.proof===fingerprint)
      }
    }
    await recheck()
    if(!verify)return content
    if(!await confirm(content))return
    await recheck()
    return runExample(steps)
  }
  return {invoke,recover,eligible,teach,discardTeaching,clear,clearView,available:{enabled,maintenance,bots:!!bots?.available.enabled,
    ...enabled&&has("memory.explain")&&{layers:true},
    ...corrections&&{corrections},
    ...authorizations&&{authorizations:true},
    ...handoff&&{handoff:true},...receipts&&!maintenance&&{lookupOnly:true}}}
}
