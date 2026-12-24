import {providerIds,providerRequest,validModel,validModels,validTaskId,type ProviderProfile,type ProviderTask,type ToolOptions} from "../../shared/provider"

type Rpc=(method:string,params:object,permit?:()=>Promise<boolean>)=>Promise<any>
type Select=(options:ToolOptions)=>Promise<{projection:Record<string,unknown>;recheck:()=>Promise<boolean>}|null>

// Private round trip for the paired daemon. Rechecking the original material
// can only revoke a send. It never answers a tool or disclosure confirmation.
export function projectionRecheck(method:string,id:string,params:object,permit?:()=>Promise<boolean>){
  const p=(params as {projection?:Record<string,unknown>}).projection
  if(method!=="provider.send"||!permit||!p||
    !["files","directory","knowledge"].some(k=>Array.isArray(p[k])&&p[k].length))return
  let next=1
  return async(d:any,current:()=>boolean)=>{
    const round=next
    next=0
    if(!current()||round<1||round>6||d?.request_id!==id||d.round!==round||Object.keys(d).length!==2)return 0
    try{
      if(!await permit()||!current())return 0
      next=round+1
      return 1
    }catch{return 0}
  }
}

// Project only the public result. Never forward an opaque daemon reply (or
// error detail) to the renderer. The native credential dialog belongs to Rust.
function profiles(data:any):ProviderProfile[] {
  if(!Array.isArray(data)||data.length!==providerIds.length)throw "ERR_CUSTOM_STORE"
  return providerIds.map(id=>{
    const p=data.find((v:any)=>v?.id===id)
    if(!p||!Number.isSafeInteger(p.revision)||p.revision<0||
       (p.model!==""&&(!validModel(p.model)||p.revision===0))||
       typeof p.url!=="string"||!/^https:\/\/[a-z0-9.-]+\/[a-zA-Z0-9./_-]+$/.test(p.url))
      throw "ERR_CUSTOM_STORE"
    let models:string[]=[]
    if(Array.isArray(p.models)){
      if(p.models.length>0&&(!validModels(p.models)||p.revision===0||p.models[0]!==p.model))throw "ERR_CUSTOM_STORE"
      models=p.models
    }else if(p.model!==""){
      models=[p.model]
    }
    return {id,model:p.model,models,url:p.url,revision:p.revision}
  })
}

const validAnswer=(s:any)=>typeof s==="string"&&s.trim().length>0&&Buffer.byteLength(s)<=65536

function history(data:any):ProviderTask[] {
  if(!Array.isArray(data)||data.length>8||new Set(data.map(row=>row?.id)).size!==data.length)throw "ERR_CUSTOM_HISTORY"
  return data.map(row=>{
    const {id,account,model,text,answer,status,outcome,created_at_ms,input,output,total}=row??{}
    if(!validTaskId(id)||!providerIds.includes(account)||!validModel(model)||
       typeof text!=="string"||Buffer.byteLength(text)>16384||!Number.isSafeInteger(created_at_ms)||created_at_ms<=0||
       ![input,output,total].every(n=>n===null||Number.isSafeInteger(n)&&n>=0)||
       !["running","completed","failed","interrupted","stopped"].includes(status)||
       (status==="completed"?(!validAnswer(answer)||!["pending","accepted","rejected"].includes(outcome)):
         answer!==null||outcome!==(status==="stopped"?"cancelled":"pending")))throw "ERR_CUSTOM_HISTORY"
    return {id,account,model,text,answer,status,outcome,created_at_ms,input,output,total}
  })
}

export async function customRequest(method:string,p:any,rpc:Rpc,live:()=>boolean,planningPermit:()=>Promise<string>,select?:Select){
  if(!providerRequest(method,p))throw "ERR_INVALID_REQUEST"
  if(!live())throw "ERR_POLICY_CHANGED"
  if(method==="custom_list")return {profiles:profiles((await rpc("provider.list",{}))?.profiles)}
  if(method==="custom_history"){
    const result=await rpc("provider.history",{})
    if(!live())throw "ERR_POLICY_CHANGED"
    return {items:history(result?.items)}
  }
  if(method==="custom_review"){
    await rpc("provider.review",{id:p.id,accept:p.accept})
    return {}
  }
  if(method==="custom_models"){
    const result=await rpc("provider.models",{
      endpoint_id:p.provider,models:p.models,expected_config_revision:p.expected_config_revision,
    })
    if(result?.saved!==true)throw "ERR_CUSTOM_STORE"
    return {saved:true}
  }
  const {provider,model,expected_config_revision}=p
  if(method==="custom_save"||method==="custom_remove"){
    const result=await rpc("credential.prompt",{
      operation:method==="custom_save"?"save":"remove",
      endpoint_id:provider,model,expected_config_revision,
      ...(method==="custom_save"&&Array.isArray(p.models)?{models:p.models}:{}),
    })
    if(result?.cancelled===true)return {cancelled:true}
    if(result?.saved!==true)throw "ERR_CUSTOM_STORE"
    return {saved:true}
  }

  // The project permission is main-process only. The daemon challenges for
  // consent and independently verifies the binding before dispatch.
  const permit=await planningPermit()
  if(!permit||!live())throw "ERR_POLICY_CHANGED"
  // The renderer can request a native picker, never pass a path, snapshot,
  // projection, selected item identifier, or decision of its own.
  if(p.tools&&!select)throw "ERR_POLICY_CHANGED"
  const picked=p.tools&&select?await select({...p.tools}):undefined
  if(picked===null)return {cancelled:true}
  if(p.tools){
    if(!picked||picked.projection?.policy!==p.tools.policy)throw "ERR_POLICY_CHANGED"
    for(const key of ["files","directory","knowledge"] as const){
      const items=picked.projection[key]
      if(!Array.isArray(items)||(!p.tools[key]&&items.length>0))throw "ERR_POLICY_CHANGED"
    }
    if((picked.projection.knowledgeLocal===true)!==p.tools.knowledge)throw "ERR_POLICY_CHANGED"
  }
  let changed=false
  const recheck=async()=>{
    if(changed)return false
    try{
      if(!live()||picked&&!await picked.recheck()||!live()||await planningPermit()!==permit||!live())changed=true
    }catch{changed=true}
    return !changed
  }
  if(picked&&!await recheck())throw "ERR_POLICY_CHANGED"
  try{
    const result=await rpc("provider.send",{provider,model,text:p.text,expected_config_revision,permit,
      ...(picked?{projection:picked.projection}:{})},recheck)
    if(changed||!live())throw "ERR_POLICY_CHANGED"
    if(!validTaskId(result?.id)||!validAnswer(result.answer))throw "ERR_CUSTOM_RESULT"
    return {id:result.id,answer:result.answer}
  }catch(e){
    if(changed)throw "ERR_POLICY_CHANGED"
    if(e==="ERR_PLAN_CANCELLED")return {cancelled:true}
    throw e
  }
}
