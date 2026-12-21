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
      get("retention").textContent="本机个人库会保存输入、回答和用量记录。厂商按其政策处理数据。"
      if(d.tools===true){
        get("scope").textContent="将提供整数计算、文本统计、列表分组的工具说明。每次执行与回传结果前需另行确认。不附加历史、文件、技能或会话摘要。"
        get("meter").textContent="本次最多 6 轮请求，共 120 秒。每轮使用同一厂商的 API Key，可能分别计费。"
        yes.textContent="确认开始"
      }else if(d.step!==undefined){
        if(!Number.isInteger(d.step)||d.step<1||d.step>5||!["calculate","text_stats","group_items"].includes(d.instructions))return cancel()
        get("heading").textContent="第 "+d.step+" 步 · 允许在本机计算并回传结果？"
        get("label").textContent="工具"
        get("inputLabel").textContent="模型提出的完整参数"
        get("scope").textContent="只计算这些参数。不会读取文件、执行脚本或连接其他服务。"
        get("meter").textContent="确认后仅执行这一步，向同一模型回传结果并继续本次对话。后续请求可能计费，取消将停止任务。"
        yes.textContent="允许一次并回传"
      }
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
