import { ipcRenderer } from "electron"

window.addEventListener("DOMContentLoaded",()=>{
  const get=(id:string)=>document.getElementById(id)!
  const yes=get("yes") as HTMLButtonElement
  const scroll=get("disclosure")
  function cancel(){ipcRenderer.send("personal-text-decision",false)}
  get("no").addEventListener("click",cancel)
  window.addEventListener("keydown",e=>{if(e.key==="Escape")cancel()})
  ipcRenderer.once("personal-text-details",(_event,d)=>{
    if(!["account","model","text","instructions"].every(k=>typeof d[k]==="string"&&d[k].length)
        || d.seconds!==120 || d.maxBytes!==65536)return cancel()
    for(const k of ["account","model","instructions","text"])get(k).textContent=d[k]
    const bottom=()=>scroll.scrollHeight-scroll.clientHeight-scroll.scrollTop<=2
    function update(){
      yes.disabled=!bottom()
      get("hint").hidden=!yes.disabled
    }
    scroll.addEventListener("scroll",update)
    window.addEventListener("resize",update)
    yes.addEventListener("click",e=>{
      if(!e.isTrusted||!bottom()||yes.disabled)return
      yes.disabled=true
      ipcRenderer.send("personal-text-decision",true)
    })
    get("no").focus()
    update()
  })
})
