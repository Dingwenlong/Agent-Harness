import {createHash,randomUUID} from "node:crypto"
import {exact,hex,type RuntimeChannel} from "./desktopChannel"
import type {RuntimeEvidence,RuntimePage,RuntimeResult} from "../../shared/runtime"
import type {RuntimeReview} from "../../shared/projectTasks"
import {historyPage,historyQuery} from "../tasks/history"

type Row={id:string;ref:string}
const states:Record<string,string>={
  candidate:"待本人验收",decided:"已验收或拒收",in_flight:"执行中",awaiting_takeover:"等待接管",
  approval_required:"需要确认",needs_review:"待核对",paused:"已暂停",
}
function check(ok:unknown):asserts ok{if(!ok)throw Error("invalid_runtime_read")}
function label(r:any):string{
  check(typeof r.recovery_state==="string"&&Object.hasOwn(states,r.recovery_state))
  return states[r.recovery_state]
}

// The page can only reference the current page of rows, never a task ID,
// runtime reference, caller-selected operation, scope or executable.
export function desktopBrowser(channel:RuntimeChannel,active:()=>boolean,
  transfer:(review?:RuntimeReview)=>Promise<RuntimeResult>){
  let busy=false,retired=false,generation=0,expires=0
  let space="",scope="",cursor:string|undefined
  let projects=new Map<string,string>(),rows=new Map<string,Row>()
  let shown:{token:string;review:RuntimeReview}|undefined
  const clear=()=>{
    generation++
    rows.clear()
    projects.clear()
    shown=undefined
    cursor=undefined
    expires=0
  }
  function valid(epoch:number){return !retired&&generation===epoch}
  async function task(space:string,row:Row){
    const data=await channel.request("task.get",{space,task_ref:row.ref})
    check(data.task_id===row.id&&typeof data.title==="string"&&typeof data.goal==="string"&&typeof data.criterion==="string")
    return data
  }
  async function list(epoch:number,target?:string,after?:string):Promise<RuntimeResult>{
    const until=Date.now()+115_000
    const data=await channel.request("project.open",{...(target?{space:target}:{}),...(after?{after_task:after}:{})})
    check(hex(data.space)&&hex(data.scope_id,64)&&(!target||target===data.space)&&(!after||data.scope_id===scope)&&
      Array.isArray(data.projects)&&Array.isArray(data.tasks)&&data.tasks.length<=8&&
      (data.after_task===null||hex(data.after_task)))
    const options=new Map<string,string>(),refs=new Map<string,Row>()
    const page:RuntimePage={project:"",projects:[],rows:[],more:!!data.after_task}
    if(channel.history)page.history=true
    for(const item of data.projects){
      check(hex(item.space)&&typeof item.name==="string"&&item.name.length)
      const token=randomUUID()
      options.set(token,item.space)
      page.projects.push({token,name:item.name})
      if(item.space===data.space)page.project=token
    }
    check(page.project)
    for(const item of data.tasks){
      if(!valid(epoch))return {error:"stale"}
      check(hex(item.id)&&hex(item.task_ref))
      const token=randomUUID(),row={id:item.id,ref:item.task_ref}
      const info=await task(data.space,row)
      refs.set(token,row)
      page.rows.push({row:token,title:info.title,state:label(info)})
    }
    if(!valid(epoch))return {error:"stale"}
    shown=undefined
    rows=refs
    projects=options
    space=data.space
    scope=data.scope_id
    cursor=data.after_task??undefined
    expires=until
    return {page}
  }
  async function read(row:Row){
    const data=await task(space,row)
    const detail:RuntimeEvidence={title:data.title,state:label(data),goal:data.goal,criterion:data.criterion}
    let review:RuntimeReview|undefined
    if(data.recovery_state==="candidate"||data.recovery_state==="decided"){
      check(data.state==="completed"&&data.version===1&&data.attempt===1&&hex(data.hash,64)&&
        hex(data.session_id)&&hex(data.run_ref,64)&&Number.isSafeInteger(data.task_revision)&&data.task_revision>0)
      const result=await channel.request("artifact.get",{space,task_ref:row.ref,version:data.version,hash:data.hash})
      check(result.hash===data.hash&&result.version===1&&result.outcome===data.outcome&&
        typeof result.output==="string"&&typeof result.evidence==="string"&&
        createHash("sha256").update(result.output).digest("hex")===data.hash)
      Object.assign(detail,{version:1,hash:data.hash,evidence:result.evidence,output:result.output})
      if(data.recovery_state==="candidate"&&data.outcome==="pending"){
        review={space,id:row.id,session:data.session_id,run_ref:data.run_ref,attempt:1,revision:data.task_revision,
          hash:data.hash,version:1,evidence:result.evidence,state:"completed",outcome:"pending"}
        detail.reviewable=true
      }
    }
    return {detail,review}
  }
  async function invoke(input:any):Promise<RuntimeResult>{
    if(retired)return {error:"unavailable"}
    if(busy)return {error:"busy"}
    busy=true
    const epoch=generation
    try{
      // The attach helper negotiated v1. Only describe the read capabilities
      // verified during desktop.pair, never the native handoff or registration.
      if(input?.action==="describe"&&exact(input,["action"])){
        const capabilities=["project.open","task.get","artifact.get"]
        if(channel.history)capabilities.push("conversation.find")
        return {session:{protocol:"centaurus.runtime",version:1,valid_until:channel.validUntil,capabilities}}
      }
      if(input?.action==="list"&&exact(input,["action"]))return await list(epoch)
      if(input?.action==="handoff"&&exact(input,["action"]))return await switchHost()
      if(Date.now()>=expires)return {error:"stale"}
      if(input?.action==="history"&&exact(input,["action","project","query"])&&channel.history&&projects.get(input.project)===space){
        try{
          const query=historyQuery(space,input.query)
          const history=historyPage(await channel.request("conversation.find",{query}))
          if(valid(epoch)&&Date.now()<expires)return {history}
        }catch{/* Expiry or source loss must not close the read-only desktop. */}
        return {error:"stale"}
      }
      if(input?.action==="list"&&exact(input,["action","project"])&&projects.has(input.project))
        return await list(epoch,projects.get(input.project))
      if(input?.action==="next"&&exact(input,["action"])&&cursor)return await list(epoch,space,cursor)
      if(!exact(input,["action","row"]))return {error:"stale"}
      const row=rows.get(input.row)
      if(!row)return {error:"stale"}
      if(input.action==="read"){
        shown=undefined
        const {detail,review}=await read(row)
        if(!valid(epoch))return {error:"stale"}
        if(review)shown={token:input.row,review}
        return {detail}
      }
      if(input.action==="handoff"&&shown&&shown.token===input.row&&active()){
        const original=shown.review
        const {review}=await read(row)
        if(!valid(epoch)||!review||JSON.stringify(review)!==JSON.stringify(original))return {error:"stale"}
        return await switchHost(original)
      }
      return {error:"stale"}
    }catch{
      retired=true
      channel.close()
      clear()
      return {error:"unavailable"}
    }finally{busy=false}
    async function switchHost(review?:RuntimeReview):Promise<RuntimeResult>{
      if(!valid(epoch)||!active())return {error:"cancelled"}
      const reply=await channel.request("desktop.handoff")
      if(reply.type==="error"&&reply.code==="instance_busy")return {error:"busy"}
      check(reply.type==="handoff.ready"&&valid(epoch))
      retired=true
      clear()
      return transfer(review)
    }
  }
  return {invoke,clear}
}
