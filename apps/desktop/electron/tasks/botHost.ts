import {randomBytes} from "node:crypto"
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
const fresh=()=>randomBytes(16).toString("hex")
const hex=(s:unknown,n=32):s is string=>typeof s==="string"&&s.length===n&&/^[a-f0-9]+$/.test(s)
function check(condition:unknown):asserts condition{if(!condition)throw Error("ERR_BOT_CHANGED")}
const refFields=["bot_id","trial_id","draft_id","assignment_id","slug"]
const visible=new Set(("items label status display_rev head_version control_epoch drafts binding role instructions deliverable requirements "+
  "version binding_rev change_rev grant_epoch checked_ms stage phase config_digest available trials digest draft_rev base_version "+
  "expires_ms verdict positive_digest denied_digest gaps task_id state outcome revision before after boundary level object location recipient "+
  "network max_chars calls fee review effects action skills current name checks").split(" "))

export function botHost(send:Rpc,workspace:string,features:string[],actions:string[],journal:BotJournal,enabled:boolean){
  const has=(cap:string)=>features.includes(cap)
  check(hex(workspace,64)&&has("bot_receipt_v1")&&has("bot_read_v1")&&actions.includes("operation.get"))
  const ready=enabled&&has("assignment_request_v1")
  const refs=new Map<string,{name:string,id:string,until:number}>()
  function issue(name:string,id:unknown){
    check(hex(id))
    const now=performance.now()
    for(const [token,entry] of refs){
      if(now>=entry.until)refs.delete(token)
      else if(entry.id===id&&entry.name===name)return token
    }
    check(refs.size<4096)
    const key=fresh()
    refs.set(key,{name,id,until:now+120_000})
    return key
  }
  function take(name:string,value:unknown){
    check(hex(value))
    const entry=refs.get(value)
    check(entry&&entry.name===name&&entry.until>performance.now())
    return entry.id
  }
  function clean(row:unknown,depth=0):unknown{
    check(depth<10)
    if(row===null||typeof row==="boolean"||typeof row==="string"||Number.isSafeInteger(row))return row
    if(Array.isArray(row))return row.map(v=>clean(v,depth+1))
    check(row&&typeof row==="object")
    const out:Fields={}
    for(const [k,v] of Object.entries(row)){
      if(refFields.includes(k))out[k]=issue(k,v)
      else if(visible.has(k))out[k]=clean(v,depth+1)
    }
    return out
  }
  function original(space:string|null,op:BotOperation){
    const scope=botScope(journal,workspace,space)
    check(op.scope_ref===scope.scope_ref&&op.scope_id===scope.scope_id&&op.registration_ref===journal.registration_ref&&
      op.client_id===journal.client_id)
    return {action:op.action,op_key:op.op_key,request_digest:op.request_digest,...(space&&{space})}
  }
  function accepted(op:BotOperation,result:Fields){
    check(result.status==="accepted"&&result.action===op.action&&result.request_digest===op.request_digest&&hex(result.op_ref,64))
    const field=op.action==="bot.revision.save"?"draft_id":op.action==="bot.trial"?"trial_id":undefined
    const receipt={status:"accepted",bot_id:issue("bot_id",result.bot_id),
      ...(field&&{target_id:issue(field,result.target_id)}),...(result.binding&&typeof result.binding==="object"?{binding:clean(result.binding)}:{})}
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
        accepted(p,result)
        // Seeing a late receipt is a read. Require a fresh read and gesture
        // before another effect, even if the original call finally resolved.
        if(p.action===action)throw Error("ERR_BOT_CHANGED")
      }else if(!maintenance.includes(action)||p.action===action)throw Error("ERR_BOT_UNKNOWN")
    }
  }
  // Local clearance is never a Runtime approval, retry or reservation release.
  async function recover(project:string,current:()=>boolean,
    confirm:(action:string,scope:string,summary:string,digest:string)=>Promise<boolean>){
    check(current()&&hex(project))
    for(const p of journal.list() as BotOperation[]){
      const space=p.scope_ref.startsWith("p:")?project:null
      if(p.scope_id!==botScope(journal,workspace,space).scope_id)continue
      const query=async()=>{
        const result=await send<Fields>({op:"operation.get",...original(space,p)})
        check(current()&&result.request_digest===p.request_digest)
        if(result.status==="accepted"){accepted(p,result);return "accepted"}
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
          work=await send({op:"bot.read",space,request:{action:"assignment.list",bot_id:row.bot_id}})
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
  async function invoke(write:boolean,space:string|null,input:Fields,current:()=>boolean){
    check((space===null||hex(space))&&current()&&input&&typeof input==="object"&&!Array.isArray(input))
    const action=input.action as BotAction
    check(typeof action==="string"&&actions.includes(action)&&JSON.stringify(input).length<16384)
    const scope=space?{space}:{}
    const request={...input}
    for(const k of refFields)if(k in request)request[k]=take(k,request[k])
    if("skills" in request){
      check(action==="bot.trial"&&Array.isArray(request.skills)&&request.skills.length<=8)
      request.skills=request.skills.map(skill=>{
        check(skill&&typeof skill==="object"&&Object.keys(skill).sort().join(",")==="digest,slug,version"&&hex(skill.digest,64))
        return {slug:take("slug",skill.slug),version:skill.version,digest:skill.digest}
      })
    }
    if(!write){
      check((space===null?reads:scoped).includes(action)&&(!action.startsWith("assignment.")||has("assignment_read_v1")))
      const row=await send({op:"bot.read",...scope,request})
      check(current())
      return clean(row)
    }
    check((space===null?workspaceActions:projectActions).some(v=>v===action)&&
      (ready||maintenance.includes(action))&&has(capabilities[action]))
    await reconcile(space,action,request.bot_id,current)
    check(current())
    const op_key=fresh()
    const preview=await send<Fields>({op:"bot.prepare",...scope,request,op_key})
    const {request_digest,intent_ref}=preview
    check(hex(intent_ref)&&hex(request_digest,64))
    const pending:BotOperation={client_id:journal.client_id,registration_ref:journal.registration_ref,
      ...(hex(request.bot_id)&&{subject:request.bot_id}),
      ...botScope(journal,workspace,space),action,op_key,request_digest,created_at:Date.now()}
    const grant={...original(space,pending),intent_ref}
    try{
      check(current()&&typeof preview.expires_ms==="number"&&Date.now()<preview.expires_ms&&journal.record(pending))
    }catch(e){
      await send({op:"bot.cancel",...grant}).catch(()=>{})
      throw e
    }
    const result=await send<Fields>({op:"bot.commit",...grant}).catch(()=>{throw Error("ERR_BOT_UNKNOWN")})
    if(!current()||result?.request_digest!==request_digest)throw Error("ERR_BOT_UNKNOWN")
    if(result.status==="rejected"&&typeof result.code==="string"){
      journal.clear(pending)
      throw Error(result.code==="cancelled"?"ERR_BOT_CANCELLED":"ERR_BOT_CHANGED")
    }
    if(result.status!=="accepted")throw Error("ERR_BOT_UNKNOWN")
    return accepted(pending,result)
  }
  return {invoke,recover,clear:()=>refs.clear(),available:{enabled:ready,maintenance:has("bot_maintenance_v1")}}
}
