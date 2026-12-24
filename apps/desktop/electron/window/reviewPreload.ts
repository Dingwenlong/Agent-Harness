import { ipcRenderer } from "electron"
import {renderReview,reviewBytes,type ReviewRequest} from "../../shared/reviewLanguage"

const option=(name:string)=>process.argv.slice().reverse().find(v=>v.startsWith("--centaurus-"+name+"="))?.split("=")[1]
function safeAccentFill(hex?:string){
  if(!hex||!/^#[0-9A-F]{6}$/.test(hex))return undefined
  const [r,g,b]=[1,3,5].map(i=>parseInt(hex.slice(i,i+2),16)/255)
    .map(c=>c<=0.04045?c/12.92:((c+0.055)/1.055)**2.4)
  const lum=0.2126*r+0.7152*g+0.0722*b
  return (1.05/(lum+0.05))>=4.5?hex:undefined
}

window.addEventListener("DOMContentLoaded",()=>{
  const theme=option("theme"),fill=safeAccentFill(option("fill"))
  if(theme==="light"||theme==="dark")document.documentElement.dataset.theme=theme
  if(fill)document.documentElement.style.setProperty("--accent-fill",fill)
  const get=(id:string)=>document.getElementById(id)!
  const yes=get("yes") as HTMLButtonElement
  const scroll=get("disclosure")
  function cancel(){ipcRenderer.send("personal-text-decision",false)}
  get("no").addEventListener("click",cancel)
  window.addEventListener("keydown",e=>{if(e.key==="Escape")cancel()})
  ipcRenderer.once("personal-text-details",(_event,request:ReviewRequest)=>{
    let blocked=false,spent=false
    function block(){
      blocked=true
      yes.disabled=true
      get("hint").hidden=false
      get("hint").textContent="无法完整显示确认内容，请取消并更新应用。"
      get("no").textContent="取消"
    }
    try{
      const presentation=renderReview(request)
      const {fields}=presentation
      document.documentElement.lang=presentation.locale
      document.title=presentation.title
      scroll.setAttribute("aria-label",presentation.overview)
      get("extra").hidden=!fields.guidance
      for(const [id,value] of Object.entries(fields))get(id).textContent=value
      function complete(){
        return !blocked&&Date.now()<request.expiresAt&&document.documentElement.lang===presentation.locale&&
          document.title===presentation.title&&scroll.getAttribute("aria-label")===presentation.overview&&
          scroll.clientHeight>0&&scroll.scrollWidth<=scroll.clientWidth+1&&scroll.scrollHeight-scroll.clientHeight-scroll.scrollTop<=2&&
          Object.entries(fields).every(([id,value])=>{
            const node=get(id)
            if(!fields.guidance&&(id==="guidance"||id==="guidanceLabel")||id==="hint")return true
            return node.textContent===value&&node.getClientRects().length>0&&node.scrollWidth<=node.clientWidth+1
          })
      }
      function update(){
        if(blocked||spent)return
        yes.disabled=!complete()
        get("hint").hidden=!yes.disabled
      }
      scroll.addEventListener("scroll",update)
      window.addEventListener("resize",update)
      yes.addEventListener("click",async e=>{
        if(spent||!e.isTrusted||yes.disabled||!complete())return
        spent=true
        yes.disabled=true
        try{
          const bytes=reviewBytes(request,presentation)
          const digest=await crypto.subtle.digest("SHA-256",bytes)
          const presentation_digest=Array.from(new Uint8Array(digest),b=>b.toString(16).padStart(2,"0")).join("")
          if(!complete())return cancel()
          ipcRenderer.send("personal-text-decision",{id:request.id,presentation_digest})
        }catch{cancel()}
      })
      get("no").focus()
      update()
    }catch{block()}
  })
})
