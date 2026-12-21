import { contextBridge, ipcRenderer } from "electron"
import { providerRequest } from "../provider"

const option=(name:string)=>process.argv.slice().reverse().find(v=>v.startsWith("--centaurus-"+name+"="))?.split("=")[1]
const safeHex=(v?:unknown)=>typeof v==="string"&&/^#[0-9A-F]{6}$/.test(v)?v:undefined
const mode=option("surface")
if(mode!=="work"&&mode!=="history"&&mode!=="project"&&mode!=="custom"&&mode!=="reflect")throw Error("Invalid task surface")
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
  const accent=safeHex(option("accent")),fill=safeHex(option("fill")),paper=safeHex(option("paper")),ink=safeHex(option("ink"))
  applyLook(option("theme"),option("reading"),accent&&fill&&paper&&ink?{accent,fill,paper,ink}:undefined)
  ipcRenderer.on("personal-text-appearance",(_event,look)=>{
    if(look&&typeof look==="object")applyLook(look.theme,look.size,look.colors)
  })
},{once:true})
contextBridge.exposeInMainWorld("personalText",{
  surface:mode,
  request:(method:string,p:object={})=>{
    if(typeof method!=="string"||(mode==="custom"?
      !(method==="back"&&p&&typeof p==="object"&&!Array.isArray(p)&&Object.keys(p).length===0)&&!providerRequest(method,p):
      method.startsWith("custom_")))return Promise.resolve({error:"ERR_INVALID_REQUEST"})
    return ipcRenderer.invoke("personal-text-rpc",method,p)
  }
})
