import { contextBridge, ipcRenderer } from "electron"
import { providerRequest } from "../../shared/provider"

const option=(name:string)=>process.argv.slice().reverse().find(v=>v.startsWith("--centaurus-"+name+"="))?.split("=")[1]
const safeHex=(v?:unknown)=>typeof v==="string"&&/^#[0-9A-F]{6}$/.test(v)?v:undefined
const mode=option("surface")
if(mode!=="work"&&mode!=="history"&&mode!=="project"&&mode!=="custom"&&mode!=="reflect")throw Error("Invalid task surface")
// A programmatic click or arbitrary page RPC cannot spend a foreground
// gesture. Bind the actual input and disclosure to this event turn only.
let gesture:{text:string;ticket:string}|undefined
function capture(e:MouseEvent|KeyboardEvent){
  if(!e.isTrusted||!document.hasFocus())return
  const button=document.querySelector<HTMLButtonElement>("button[data-plain-ticket]")
  const input=document.querySelector<HTMLTextAreaElement>("textarea[data-plain-input]")
  if(!button||button.disabled||!input||input.disabled||!button.dataset.plainTicket)return
  if(e instanceof KeyboardEvent){
    if(e.target!==input||e.key!=="Enter"||!(e.ctrlKey||e.metaKey)||e.isComposing||e.repeat)return
  }else if(e.target!==button)return
  const intent=gesture={text:input.value,ticket:button.dataset.plainTicket}
  setTimeout(()=>{if(gesture===intent)gesture=undefined},0)
}
if(mode==="work"||mode==="history"){
  window.addEventListener("click",capture,true)
  window.addEventListener("keydown",capture,true)
}
function applyLook(theme:unknown,size:unknown,colors?:{accent?:unknown;fill?:unknown;paper?:unknown;ink?:unknown}){
  const el=document.documentElement
  if(theme==="light"||theme==="dark")el.dataset.theme=theme
  if(size==="compact"||size==="large")el.dataset.reading=size
  else if(size==="standard")delete el.dataset.reading
  const accent=safeHex(colors?.accent),fill=safeHex(colors?.fill),paper=safeHex(colors?.paper),ink=safeHex(colors?.ink)
  if(accent&&fill&&paper&&ink){
    el.dataset.synced="1"
    el.style.setProperty("--accent",accent)
    el.style.setProperty("--accent-fill",fill)
    el.style.setProperty("--paper",paper)
    el.style.setProperty("--ink",ink)
  }else if(colors===undefined&&theme){
    delete el.dataset.synced
    for(const key of ["--accent","--accent-fill","--paper","--ink"])el.style.removeProperty(key)
  }
}
window.addEventListener("DOMContentLoaded",()=>{
  function setLanguage(language:unknown){
    if(language==="zh-CN"||language==="en"||language==="zh-TW")document.documentElement.lang=language
  }
  setLanguage(option("locale"))
  ipcRenderer.on("personal-text-locale",(_event,language)=>setLanguage(language))
  const accent=safeHex(option("accent")),fill=safeHex(option("fill")),paper=safeHex(option("paper")),ink=safeHex(option("ink"))
  applyLook(option("theme"),option("reading"),accent&&fill&&paper&&ink?{accent,fill,paper,ink}:undefined)
  ipcRenderer.on("personal-text-appearance",(_event,look)=>{
    if(look&&typeof look==="object")applyLook(look.theme,look.size,look.colors)
  })
},{once:true})
contextBridge.exposeInMainWorld("personalText",{
  surface:mode,
  request:(method:string,p:object={})=>{
    if(method==="send_plain"){
      const intent=gesture
      gesture=undefined
      if(!intent||!p||typeof p!=="object"||!("text" in p)||p.text!==intent.text||!("ticket" in p)||p.ticket!==intent.ticket)
        return Promise.resolve({error:"ERR_INVALID_REQUEST"})
    }
    if(typeof method!=="string"||(mode==="custom"?
      !(method==="back"&&p&&typeof p==="object"&&!Array.isArray(p)&&Object.keys(p).length===0)&&!providerRequest(method,p):
      method.startsWith("custom_")))return Promise.resolve({error:"ERR_INVALID_REQUEST"})
    return ipcRenderer.invoke("personal-text-rpc",method,p)
  }
})
