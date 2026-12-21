import { contextBridge, ipcRenderer } from "electron"
import { providerRequest } from "../provider"

const option=(name:string)=>process.argv.slice().reverse().find(v=>v.startsWith("--centaurus-"+name+"="))?.split("=")[1]
const mode=option("surface")
if(mode!=="work"&&mode!=="history"&&mode!=="project"&&mode!=="custom")throw Error("Invalid task surface")
window.addEventListener("DOMContentLoaded",()=>{
  const theme=option("theme"),size=option("reading")
  if(theme==="light"||theme==="dark")document.documentElement.dataset.theme=theme
  if(size==="compact"||size==="large")document.documentElement.dataset.reading=size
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
