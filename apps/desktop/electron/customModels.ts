// Only the isolated custom-model surface can reach this handler. No account
// tokens, arbitrary destinations, redirects, attachments or silent retries.
import {app,dialog,safeStorage,type BrowserWindow} from "electron"
import {readFile,rename,unlink,writeFile} from "node:fs/promises"
import {join} from "node:path"
import {randomUUID} from "node:crypto"
import {confirmText} from "./textHost"

export const services={
  Claude:"https://api.anthropic.com/v1/messages",
  Gemini:"https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
  DeepSeek:"https://api.deepseek.com/chat/completions",
} as const
type Provider=keyof typeof services
type Profile={provider:Provider;model:string;key:string}
const fail=(error="ERR_CUSTOM_INPUT")=>{throw Error(error)}
function validate({provider,model,key}:Profile){
  if(!Object.hasOwn(services,provider)||typeof model!=="string"||!/^[a-zA-Z0-9][\w.:/-]{0,127}$/.test(model)
    ||typeof key!=="string"||!/^[!-~]{8,4096}$/.test(key))fail()
}
const file=(p:Provider)=>join(app.getPath("userData"),"custom-"+p+".bin")
function decrypt(buffer:Buffer,p:Provider):Profile{
  const value=JSON.parse(safeStorage.decryptString(buffer))
  if(value.provider!==p)fail()
  validate(value)
  return value
}
async function read(p:Provider):Promise<Profile|undefined>{
  try{return decrypt(await readFile(file(p)),p)}
  catch(e){if((e as NodeJS.ErrnoException).code!=="ENOENT")fail("ERR_CUSTOM_STORE")}
}
async function save(profile:Profile){
  validate(profile)
  const path=file(profile.provider),tmp=path+"."+randomUUID()+".tmp"
  const bytes=safeStorage.encryptString(JSON.stringify(profile))
  try{
    await writeFile(tmp,bytes,{flag:"wx",mode:0o600,flush:true})
    const check=decrypt(await readFile(tmp),profile.provider)
    if(check.key!==profile.key||check.model!==profile.model)fail()
    await rename(tmp,path)
  }finally{await unlink(tmp).catch(()=>{})}
}
export function payload(profile:Profile,text:string){
  validate(profile)
  const {provider,model,key}=profile
  const auth:Record<string,string>=provider==="Claude"
    ?{"x-api-key":key,"anthropic-version":"2026-10-21"}:{Authorization:"Bearer "+key}
  return {url:services[provider],headers:{"content-type":"application/json",...auth},
    body:JSON.stringify({model,messages:[{role:"user",content:text}],max_tokens:2048,stream:false})}
}
export function answer(provider:Provider,data:any):string{
  if(provider==="Claude"){
    if(data?.stop_reason!=="end_turn"||!Array.isArray(data.content))return fail("ERR_CUSTOM_RESULT")
    data=data.content.filter((b:any)=>b?.type==="text"&&typeof b.text==="string").map((b:any)=>b.text).join("\n")
  }else{
    const choice=data?.choices?.[0]
    if(choice?.finish_reason!=="stop"||choice.message?.role!=="assistant")return fail("ERR_CUSTOM_RESULT")
    data=choice.message.content
  }
  if(typeof data!=="string"||!data.trim()||Buffer.byteLength(data)>65536)fail("ERR_CUSTOM_RESULT")
  return data
}
async function send(profile:Profile,text:string,live:()=>boolean){
  const {url,body,headers}=payload(profile,text)
  const cancel=new AbortController()
  const timeout=setTimeout(()=>cancel.abort(),120000)
  const watch=setInterval(()=>{if(!live())cancel.abort()},200)
  try{
    const r=await fetch(url,{method:"POST",headers,body,redirect:"error",credentials:"omit",signal:cancel.signal})
    if(!r.ok||!r.body)return {error:"ERR_CUSTOM_HTTP",status:r.status}
    const reader=r.body.getReader(),chunks:Buffer[]=[]
    let bytes=0
    while(true){
      const {done,value}=await reader.read()
      if(done)break
      bytes+=value.byteLength
      if(bytes>512*1024){cancel.abort();return fail("ERR_CUSTOM_RESULT")}
      chunks.push(Buffer.from(value))
    }
    const content=answer(profile.provider,JSON.parse(Buffer.concat(chunks).toString("utf8")))
    if(!live()||content.includes(profile.key))return fail("ERR_CUSTOM_RESULT")
    return {answer:content}
  }catch{return {error:"ERR_CUSTOM_RESULT"}}
  finally{clearInterval(watch);clearTimeout(timeout)}
}
export async function customRequest(owner:BrowserWindow,method:string,p:any,live:()=>boolean,permitted:()=>Promise<boolean>){
  try{
    if(!live()||process.platform!=="win32"||!safeStorage.isEncryptionAvailable())return {error:"ERR_CUSTOM_STORE"}
    if(method==="custom_list"){
      const profiles=[]
      for(const id of Object.keys(services) as Provider[]){
        const profile=await read(id)
        profiles.push({id,model:profile?.model??"",url:services[id]})
      }
      return {profiles}
    }
    if(typeof p.provider!=="string"||!Object.hasOwn(services,p.provider))return fail()
    const provider=p.provider as Provider
    const prior=await read(provider)
    if(method==="custom_save"||method==="custom_remove"){
      const remove=method==="custom_remove"
      if(remove&&!prior)return fail()
      const value:Profile={provider,model:p.model,key:p.key===""?prior?.key:p.key}
      if(!remove)validate(value)
      const {response}=await dialog.showMessageBox(owner,{type:"question",title:"Centaurus · 自定义模型",
        message:remove?"移除 "+provider+" 的本机配置？":"保存 "+provider+" 的模型和 API Key？",
        detail:remove?"本机将不再保留这份配置。厂商平台上的密钥仍有效。":
          value.model+"\n"+services[provider]+"\n密钥由 Windows 加密保存在本机。保存不会发起请求。",
        buttons:["取消",remove?"移除":"保存"],cancelId:0,defaultId:0,noLink:true})
      if(!live()||response!==1)return {cancelled:true}
      if(remove)await unlink(file(provider))
      else await save(value)
      return {saved:true}
    }
    if(method!=="custom_send"||!prior||p.model!==prior.model||typeof p.text!=="string"||!p.text.trim()||
      Buffer.byteLength(p.text)>16384||/[\u0000-\u0008\u000b-\u001f\u007f\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff]/u.test(p.text))return fail()
    const ok=await confirmText(owner,{vendor:provider,account:provider,model:prior.model,text:p.text,
      instructions:services[provider],seconds:120,maxBytes:65536},live)
    if(!ok||!live())return {cancelled:true}
    const current=await read(provider)
    if(current?.model!==prior.model||current?.key!==prior.key)return fail()
    if(!await permitted()||!live())return {error:"ERR_POLICY_CHANGED"}
    return await send(prior,p.text,live)
  }catch(e){
    return {error:e instanceof Error&&e.message==="ERR_CUSTOM_INPUT"?"ERR_CUSTOM_INPUT":"ERR_CUSTOM_STORE"}
  }
}
