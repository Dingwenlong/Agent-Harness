import {randomBytes} from "node:crypto"
import {botTools,type BotLaunch} from "../../shared/bots"
import {isLearnCommand} from "../../shared/learning"
import {providerIds,validModel} from "../../shared/provider"
import type {MemberRpc} from "./projectCopy"
import {botScope,projectActions,workspaceActions,type BotAction,type BotJournal,type BotOperation} from "../security/pendingOperation"

const reads=["bot.list","bot.get","bot.revision.get","bot.revision.diff"]
const scoped=["bot.binding.list","bot.binding.get","bot.binding.preview","assignment.list","assignment.get"]
const maintenance=["bot.pause","bot.binding.pause","bot.binding.revoke"]
const capabilities:Record<BotAction,string>={
  "bot.create":"bot_draft_v1","bot.revision.save":"bot_draft_v1","bot.revision.publish":"bot_manage_v1",
  "bot.pause":"bot_maintenance_v1","bot.resume":"bot_manage_v1","bot.archive":"bot_manage_v1","bot.restore":"bot_manage_v1",
  "bot.binding.enable":"bot_binding_v1","bot.binding.pause":"bot_maintenance_v1","bot.binding.resume":"bot_binding_v1",
  "bot.binding.revoke":"bot_maintenance_v1","bot.trial":"bot_trial_v1","assignment.request":"assignment_request_v1",
}
type Rpc=<T>(cmd:unknown)=>Promise<T>
type Fields=Record<string,unknown>
type ModelCall={launch:BotLaunch;run:(perform:(rpc:MemberRpc)=>Promise<unknown>)=>Promise<unknown>}
function shape(v:object,names:string){
  const keys=names.split(",")
  return !!v&&typeof v==="object"&&!Array.isArray(v)&&Object.keys(v).length===keys.length&&keys.every(k=>Object.hasOwn(v,k))
}
const revision=(v:unknown,min=1):v is number=>typeof v==="number"&&Number.isSafeInteger(v)&&v>=min
const pure=(items:unknown):items is string[]=>Array.isArray(items)&&items.length<=botTools.length&&
  new Set(items).size===items.length&&items.every(v=>botTools.includes(v))
const fresh=()=>randomBytes(16).toString("hex")
const hex=(s:unknown,n=32):s is string=>typeof s==="string"&&s.length===n&&/^[a-f0-9]+$/.test(s)
function check(condition:unknown):asserts condition{if(!condition)throw Error("ERR_BOT_CHANGED")}
const refFields=["bot_id","trial_id","draft_id","assignment_id","slug"]
const visible=new Set(("items label status display_rev head_version control_epoch drafts binding role instructions deliverable requirements "+
  "version binding_rev change_rev grant_epoch checked_ms stage phase config_digest available trials digest draft_rev base_version "+
  "expires_ms verdict positive_digest denied_digest gaps task_id state outcome revision before after boundary level object location recipient "+
  "network max_chars calls fee review effects action skills current name checks").split(" "))

export function botHost(send:Rpc,workspace:string,features:string[],actions:string[],journal:BotJournal,enabled:boolean,
  invalidateLearning?:()=>void){
  const has=(cap:string)=>features.includes(cap)
  check(hex(workspace,64)&&has("bot_receipt_v1")&&has("bot_read_v1")&&actions.includes("operation.get"))
  const ready=enabled&&has("assignment_request_v1")
  const canModel=ready&&has("bot_model_v1")&&has("bot_trial_v1")&&has("bot_draft_v1")
  const models=ready&&has("task_center_bot_v1")&&has("assignment_read_v1")
  const readOnly=!ready&&!has("bot_maintenance_v1")
  const refs=new Map<string,{space:string|null,name:string,id:string,until:number}>()
  const methodRefs=new Map<string,{recipient:string;version:string|number;digest:string;binding?:number}>()
  let generation=0
  function clear(){
    generation++
    refs.clear()
    methodRefs.clear()
    invalidateLearning?.()
  }
  function lookup(space:string|null,name:string,id:unknown){
    check(hex(id)||name.startsWith("method:")&&hex(id,64))
    const now=performance.now()
    for(const [token,entry] of refs){
      if(now>=entry.until){refs.delete(token);methodRefs.delete(token)}
      else if(entry.space===space&&entry.id===id&&entry.name===name)return token
    }
  }
  function issue(space:string|null,name:string,id:unknown){
    check(hex(id)||name.startsWith("method:")&&hex(id,64))
    const prior=lookup(space,name,id)
    if(prior)return prior
    check(refs.size<4096)
    const key=fresh()
    refs.set(key,{space,name,id,until:performance.now()+120_000})
    return key
  }
  // An unbound Workspace identity may receive a project-specific offer.
  // It must never substitute for an active binding in a memory read.
  function recipient(space:string,token:unknown){
    check(ready&&hex(space)&&hex(token))
    const entry=refs.get(token)
    check(entry?.name==="bot_id"&&(entry.space===space||entry.space===null)&&performance.now()<entry.until)
    return entry.id
  }
  function method(space:string,recipient:string,id:string,version:string|number,digest:string,binding?:number){
    const key=issue(space,"method:"+recipient+":"+version+":"+digest+":"+(binding??"trial"),id)
    methodRefs.set(key,{recipient,version,digest,binding})
    return key
  }
  function clean(space:string|null,row:unknown,depth=0):unknown{
    check(depth<10)
    if(row===null||typeof row==="boolean"||typeof row==="string"||Number.isSafeInteger(row))return row
    if(Array.isArray(row))return row.map(v=>clean(space,v,depth+1))
    check(row&&typeof row==="object")
    const out:Fields={}
    for(const [k,v] of Object.entries(row)){
      if(refFields.includes(k)){
        out[k]=issue(space,k,v)
        // Link only identities already disclosed by a separate Workspace read.
        // Reading a project must never mint a Workspace reference.
        if(space&&(k==="bot_id"||k==="draft_id")){
          const prior=lookup(null,k,v)
          if(prior)out[k==="bot_id"?"profile_ref":"draft_ref"]=prior
        }
      }else if(k==="method_digests"&&space&&has("learning_read_v1")&&Array.isArray(v)&&v.length<=8&&v.every(d=>hex(d,64))){
        out.method_digests=[...v]
      }else if(k==="model_member"&&space&&v===true&&hex((row as Fields).bot_id)){
        out.model_member=true
      }else if(k==="kind"&&models&&v==="bot_model"&&space&&hex((row as Fields).assignment_id)){
        out.kind=v
      }else if(k==="tools"&&(row as Fields).location==="model"&&pure(v))out.tools=[...v]
      else if(visible.has(k))out[k]=clean(space,v,depth+1)
    }
    return out
  }
  function original(space:string|null,op:BotOperation){
    const scope=botScope(journal,workspace,space)
    check(op.scope_ref===scope.scope_ref&&op.scope_id===scope.scope_id&&op.registration_ref===journal.registration_ref&&
      op.client_id===journal.client_id)
    return {action:op.action,op_key:op.op_key,request_digest:op.request_digest,...(space&&{space})}
  }
  function accepted(space:string|null,op:BotOperation,result:Fields){
    check(result.status==="accepted"&&result.action===op.action&&result.request_digest===op.request_digest&&hex(result.op_ref,64))
    if(maintenance.includes(op.action)||op.action==="bot.archive"||op.action==="bot.binding.enable")clear()
    const field=op.action==="bot.revision.save"?"draft_id":op.action==="bot.trial"?"trial_id":undefined
    const receipt={status:"accepted",bot_id:issue(space,"bot_id",result.bot_id),
      ...(field&&{target_id:issue(space,field,result.target_id)}),...(result.binding&&typeof result.binding==="object"?{binding:clean(space,result.binding)}:{})}
    journal.clear(op)
    return receipt
  }
  async function reconcile(space:string|null,action:BotAction,subject:unknown,current:()=>boolean){
    for(const p of journal.list() as BotOperation[]){
      if(p.scope_id!==botScope(journal,workspace,space).scope_id)continue
      if(maintenance.includes(action)&&(p.action!==action||p.subject&&subject!==p.subject))continue
      const result=await send<Fields>({op:"operation.get",...original(space,p)})
      check(current())
      if(result.status==="accepted"){
        accepted(space,p,result)
        // Seeing a late receipt is a read. Require a fresh read and gesture
        // before another effect, even if the original call finally resolved.
        if(p.action===action)throw Error("ERR_BOT_CHANGED")
      }else if(!maintenance.includes(action)||p.action===action)throw Error("ERR_BOT_UNKNOWN")
    }
  }
  // Local clearance is never a Runtime approval, retry or reservation release.
  async function recover(project:string,live:()=>boolean,
    confirm:(action:string,scope:string,summary:string,digest:string)=>Promise<boolean>){
    const epoch=generation
    const current=()=>epoch===generation&&live()
    check(current()&&hex(project))
    for(const p of journal.list() as BotOperation[]){
      const space=p.scope_ref.startsWith("p:")?project:null
      if(p.scope_id!==botScope(journal,workspace,space).scope_id)continue
      const query=async()=>{
        const result=await send<Fields>({op:"operation.get",...original(space,p)})
        check(current()&&result.request_digest===p.request_digest)
        if(result.status==="accepted"){accepted(space,p,result);return "accepted"}
        return result.status==="unknown"?"unknown":"pending"
      }
      const first=await query()
      if(first!=="unknown")return first
      const snapshot=async()=>{
        const rows=await send<{items:Fields[]}>({op:"bot.read",...(space&&{space}),
          request:{action:space?"bot.binding.list":"bot.list"}})
        check(current()&&Array.isArray(rows.items))
        const row=rows.items.find(r=>r.bot_id===p.subject)
        const state=(row?.binding??row) as Fields|undefined
        const summary=state&&row?[
          String(row.label).replace(/[\u0000-\u001f\u202a-\u202e\u2066-\u2069]/g," ").slice(0,64),
          String(state.status),"v"+(state.version??row.head_version),"#"+state.control_epoch,
        ].join(" · "):"Σ "+rows.items.length
        let work:unknown
        if(space&&p.action==="assignment.request"&&row){
          work=await send({op:"bot.read",space,request:{action:"assignment.list",bot_id:row.bot_id,...models&&{models:true}}})
          check(current())
        }
        return {summary,stamp:JSON.stringify([row??rows.items,work])}
      }
      const before=await snapshot()
      if(!await confirm(p.action,space??"Workspace",before.summary,p.request_digest))return "pending"
      check(current()&&(await snapshot()).stamp===before.stamp)
      const final=await query()
      if(final!=="unknown")return final
      journal.clear(p)
      return "cleared"
    }
    return "none"
  }
  async function invoke(write:boolean,space:string|null,input:Fields,live:()=>boolean,model?:ModelCall){
    const epoch=generation
    let until=Infinity
    const current=()=>epoch===generation&&performance.now()<until&&live()
    check((space===null||hex(space))&&current()&&input&&typeof input==="object"&&!Array.isArray(input))
    const action=input.action as BotAction
    check(typeof action==="string"&&actions.includes(action)&&JSON.stringify(input).length<16384)
    const scope=space?{space}:{}
    const request={...input}
    if(action==="assignment.request")check(!isLearnCommand(request.goal))
    if(model){
      const {launch}=model
      check(write&&canModel&&space&&hex(launch.session)&&revision(request.expected,action==="bot.trial"?0:1))
      if(action==="bot.trial"){
        const route=launch.route
        check(shape(launch,"route,session")&&route&&shape(route,"model,provider")&&
          (route.provider==="ChatGPT"||providerIds.includes(route.provider))&&validModel(route.model)&&
          !/\.\.|\/\/|:\//.test(route.model)&&revision(request.draft_rev)&&shape(request,"action,bot_id,draft_id,draft_rev,expected"))
      }else check(action==="assignment.request"&&shape(launch,"session")&&launch.session===request.session&&
        revision(request.version)&&revision(request.generation,0)&&typeof request.goal==="string"&&
        request.goal.trim()&&!request.goal.includes("\0")&&[...request.goal].length<=500&&
        shape(request,"action,bot_id,expected,generation,goal,session,version"))
    }
    if("model" in request||"tools" in request){
      check(write&&canModel&&action==="bot.revision.save"&&request.model===true&&
        shape(request,"action,bot_id,model,expected,base_version,role,instructions,deliverable,requirements"+
          ("draft_id" in request?",draft_id":"")+("tools" in request?",tools":""))&&
        (!("tools" in request)||pure(request.tools)))
    }
    // A first trial consumes a Workspace profile and draft in one project.
    // Publishing goes in the other direction: the evidence must be from the
    // project named in the publish request even though the operation is global.
    function take(name:string,value:unknown){
      check(hex(value))
      const entry=refs.get(value)
      const trial=action==="bot.trial"&&(name==="bot_id"||name==="draft_id")
      const source=action==="bot.revision.publish"&&name==="trial_id"?request.space:space
      check(entry&&entry.name===name&&(entry.space===source||trial&&entry.space===null))
      until=Math.min(until,entry.until)
      check(current())
      return entry.id
    }
    if(action==="bot.revision.publish")check(space===null&&hex(request.space))
    for(const k of refFields)if(k in request)request[k]=take(k,request[k])
    const methodRef=(key:unknown)=>{
      check(space&&hex(key))
      const source=methodRefs.get(key)
      check(source&&source.recipient===request.bot_id)
      check(action==="assignment.request"?source.binding!==undefined&&source.binding===request.expected:source.binding===undefined)
      const slug=take("method:"+source.recipient+":"+source.version+":"+source.digest+":"+(source.binding??"trial"),key)
      return {slug,version:source.version,digest:source.digest}
    }
    if("adopt" in request){
      check(!model&&action==="assignment.request"&&Array.isArray(request.adopt)&&request.adopt.length<=8)
      request.adopt=request.adopt.map(key=>{
        const item=methodRef(key)
        check(typeof item.version==="string")
        return item.digest
      })
    }
    if("skills" in request){
      check(action==="bot.trial"&&Array.isArray(request.skills)&&request.skills.length<=8)
      request.skills=request.skills.map(skill=>{
        check(skill&&typeof skill==="object"&&Object.keys(skill).sort().join(",")==="digest,slug,version"&&hex(skill.digest,64))
        if(methodRefs.has(skill.slug)){
          const selected=methodRef(skill.slug)
          check(selected.version===skill.version&&selected.digest===skill.digest)
          return selected
        }
        return {slug:take("slug",skill.slug),version:skill.version,digest:skill.digest}
      })
    }
    if(!write){
      check((space===null?reads:scoped).includes(action)&&(!action.startsWith("assignment.")||has("assignment_read_v1")))
      check(!Object.hasOwn(request,"models"))
      if(models&&action.startsWith("assignment."))request.models=true
      const row=await send({op:"bot.read",...scope,request}).catch(error=>{
        if(current())clear()
        throw error
      })
      check(current())
      if(space&&request.action==="bot.binding.get"&&hex(request.bot_id)&&Array.isArray((row as Fields)?.skills)){
        const {skills,...rest}=row as Fields
        check(rest.bot_id===request.bot_id&&(skills as unknown[]).length<=8)
        const member=request.bot_id
        return {...clean(space,rest) as Fields,skills:(skills as Fields[]).map(entry=>{
          if(typeof entry.version!=="string")return clean(space,entry)
          const {name,slug,version,digest,body}=entry
          check(ready&&has("learning_read_v1")&&hex(slug,64)&&hex(digest,64)&&typeof name==="string"&&
            typeof body==="string"&&[...body].length<=8192)
          const binding=(rest.binding as Fields)?.binding_rev
          check(revision(binding)&&rest.available===true)
          return {name,slug:method(space,member,slug,version,digest,binding),version,digest,checks:[],body}
        })}
      }
      return clean(space,row)
    }
    check((space===null?workspaceActions:projectActions).some(v=>v===action)&&
      (ready||maintenance.includes(action))&&has(capabilities[action]))
    await reconcile(space,action,request.bot_id,current)
    check(current())
    const op_key=fresh()
    // Both transports share the same journal, scope and original receipt.
    // The personal transport stays exclusively leased across all three steps.
    const perform=async(rpc?:MemberRpc)=>{
      check(current())
      const preview=rpc&&model?
        await rpc("member.prepare",{...scope,request,op_key,session:model.launch.session,...model.launch.route&&{route:model.launch.route}}):
        await send<Fields>({op:"bot.prepare",...scope,request,op_key})
      const {request_digest,intent_ref}=preview
      check(hex(intent_ref)&&hex(request_digest,64))
      const pending:BotOperation={client_id:journal.client_id,registration_ref:journal.registration_ref,
        ...(hex(request.bot_id)&&{subject:request.bot_id}),
        ...botScope(journal,workspace,space),action,op_key,request_digest,created_at:Date.now()}
      const grant={...original(space,pending),intent_ref}
      try{
        check(current()&&typeof preview.expires_ms==="number"&&Date.now()<preview.expires_ms&&journal.record(pending))
      }catch(e){
        await (rpc?rpc("member.cancel",grant):send({op:"bot.cancel",...grant})).catch(()=>{})
        throw e
      }
      // The original short-lived references have been consumed. A native
      // review plus a model response can exceed the 120s reference lifetime.
      if(rpc)until=Infinity
      const result=await (rpc?rpc("member.commit",grant):send<Fields>({op:"bot.commit",...grant})).catch(()=>{throw Error("ERR_BOT_UNKNOWN")})
      if(!current()||result?.request_digest!==request_digest)throw Error("ERR_BOT_UNKNOWN")
      if(result.status==="rejected"&&typeof result.code==="string"){
        journal.clear(pending)
        throw Error(result.code==="cancelled"?"ERR_BOT_CANCELLED":rpc&&result.code==="ERR_PLAN_CONSENT_REQUIRED"?result.code:"ERR_BOT_CHANGED")
      }
      if(result.status!=="accepted")throw Error("ERR_BOT_UNKNOWN")
      return accepted(space,pending,result)
    }
    return model?model.run(perform):perform()
  }
  function learningBot(space:string,token:unknown){
    check(hex(space)&&hex(token))
    const ref=refs.get(token)
    check(ref?.space===space&&ref.name==="bot_id"&&performance.now()<ref.until)
    return ref.id
  }
  // New reads may arrive during a native review. Invalidate their learning
  // selections too, including when a lost reply has left the result unknown.
  async function mutation<T>(run:()=>Promise<T>){
    invalidateLearning?.()
    try{return await run()}finally{invalidateLearning?.()}
  }
  return {
    invoke:(...args:Parameters<typeof invoke>)=>args[0]?mutation(()=>invoke(...args)):invoke(...args),
    recover:(...args:Parameters<typeof recover>)=>mutation(()=>recover(...args)),
    clear,canModel,learningBot,recipient,method,learningGeneration:()=>generation,
    available:{enabled:ready,maintenance:has("bot_maintenance_v1"),...(readOnly&&{readOnly:true})}
  }
}
