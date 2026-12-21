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
    if(d.vendor){
      if(!["Gemini","Claude","DeepSeek"].includes(d.vendor)||d.vendor!==d.account)return cancel()
      get("heading").textContent="这次要发给 "+d.vendor+" 的内容"
      get("billing").textContent="API Key · 厂商独立计费"
      get("label").textContent="服务地址"
      get("meter").textContent="仅发送一次。使用该厂商的 API Key，可能产生费用。最长等待 120 秒，不会切换至其他服务。"
      get("retention").textContent="本应用不保存本次输入和回答。厂商按其政策处理数据。"
    }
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
