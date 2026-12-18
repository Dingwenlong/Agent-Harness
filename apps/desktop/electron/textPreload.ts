import { contextBridge, ipcRenderer } from "electron"

const option=(name:string)=>process.argv.slice().reverse().find(v=>v.startsWith("--centaurus-"+name+"="))?.split("=")[1]
const mode=option("surface")
const embedded=mode==="work"||mode==="history"||mode==="project"
if(embedded){
  window.addEventListener("DOMContentLoaded",()=>{
    const theme=option("theme"),size=option("reading")
    if(theme==="light"||theme==="dark")document.documentElement.dataset.theme=theme
    if(size==="compact"||size==="large")document.documentElement.dataset.reading=size
  },{once:true})
}
contextBridge.exposeInMainWorld("personalText",{
  surface:embedded?mode:"window",
  request:(method:string,p:object={})=>ipcRenderer.invoke("personal-text-rpc",method,p)
})
