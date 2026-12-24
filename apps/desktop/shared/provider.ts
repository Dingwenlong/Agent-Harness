// Metadata only. A provider key can be entered only in the daemon's native
// prompt. Validate before crossing the renderer IPC boundary and again in main.
export const providerIds=["OpenAI","Claude","Gemini","DeepSeek"] as const
type Provider=typeof providerIds[number]
export type ProviderProfile={id:Provider;model:string;models:string[];url:string;revision:number}
export type ToolOptions={policy:"ask"|"allow"|"deny";files:boolean;directory:boolean;knowledge:boolean}
export const defaultTools:Readonly<ToolOptions>=Object.freeze({policy:"ask",files:false,directory:false,knowledge:false})
function validTools(t:unknown):t is ToolOptions{
  if(!t||typeof t!=="object"||Array.isArray(t)||Object.keys(t).sort().join(",")!=="directory,files,knowledge,policy")return false
  const {policy,files,directory,knowledge}=t as ToolOptions
  return ["ask","allow","deny"].includes(policy)&&[files,directory,knowledge].every(v=>typeof v==="boolean")&&
    (policy!=="deny"||!files&&!directory&&!knowledge)
}
export type ProviderTask={
  id:string;account:Provider;model:string;text:string;answer:string|null;created_at_ms:number
  status:"running"|"completed"|"failed"|"interrupted"|"stopped"
  outcome:"pending"|"accepted"|"rejected"|"cancelled"
  input:number|null;output:number|null;total:number|null
}
export const validTaskId=(value:unknown):value is string=>typeof value==="string"&&/^[a-f0-9]{32}$/.test(value)
export const validModel=(value:unknown):value is string=>
  typeof value==="string"&&/^[a-zA-Z0-9][\w.:/-]{0,127}$/.test(value)
export const validModels=(value:unknown):value is string[]=>
  Array.isArray(value)&&value.length>=1&&value.length<=32&&value.every(validModel)&&new Set(value).size===value.length

export function providerRequest(method:string,p:any){
  if(!p||typeof p!=="object"||Array.isArray(p))return false
  const keys=Object.keys(p)
  if(method==="custom_list"||method==="custom_history")return keys.length===0
  if(method==="custom_review")return keys.sort().join(",")==="accept,id"&&validTaskId(p.id)&&typeof p.accept==="boolean"
  if(method==="custom_models"){
    return keys.sort().join(",")==="expected_config_revision,models,provider"&&
      providerIds.includes(p.provider)&&validModels(p.models)&&
      Number.isSafeInteger(p.expected_config_revision)&&p.expected_config_revision>0
  }
  if(!providerIds.includes(p.provider)||!validModel(p.model)||
     !Number.isSafeInteger(p.expected_config_revision)||p.expected_config_revision<0)return false
  const send=method==="custom_send"
  if(!send&&method!=="custom_save"&&method!=="custom_remove")return false
  if(method!=="custom_save"&&!p.expected_config_revision)return false
  const required=["provider","model","expected_config_revision"]
  if(method==="custom_save"&&"models" in p){
    if(!validModels(p.models)||!p.models.includes(p.model))return false
    required.push("models")
  }
  if(send){
    required.push("text")
    if("tools" in p){
      if(!validTools(p.tools))return false
      required.push("tools")
    }
  }
  if(keys.length!==required.length||!required.every(k=>keys.includes(k)))return false
  return !send||(typeof p.text==="string"&&p.text.length<=16384&&p.text.trim().length>0&&
    new TextEncoder().encode(p.text).length<=16384&&!/[\u0000-\u0008\u000b-\u001f\u007f\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff\p{Cs}]/u.test(p.text))
}
