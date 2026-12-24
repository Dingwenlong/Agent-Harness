import { ipcRenderer } from "electron"
import { providerIds } from "../../shared/provider"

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
  ipcRenderer.once("personal-text-details",(_event,d)=>{
    if(!["account","model","text","instructions"].every(k=>typeof d[k]==="string"&&d[k].length)
        || d.seconds!==120 || d.maxBytes!==65536)return cancel()
    if(d.vendor){
      if(!providerIds.includes(d.vendor)||d.vendor!==d.account)return cancel()
      get("heading").textContent="这次要发给 "+d.vendor+" 的内容"
      get("billing").textContent="API Key · 厂商独立计费"
      get("label").textContent="服务地址"
      get("meter").textContent="仅发送一次。使用该厂商的 API Key，可能产生费用。最长等待 120 秒，不会切换至其他服务。"
      get("retention").textContent="本机个人库会保存输入、回答和用量记录。厂商按其政策处理数据。"
      if(d.tools===true){
        if(!["ask","allow","deny"].includes(d.toolPolicy)||typeof d.guidance!=="string")return cancel()
        const selection=d.selection
        if(!Array.isArray(selection?.files)||!Array.isArray(selection?.directory)||typeof selection?.knowledgeLocal!=="boolean")return cancel()
        if(d.guidance){
          get("extra").hidden=false
          get("guidance").textContent=d.guidance
        }
        const mode=d.toolPolicy==="deny"?"不提供工具。":d.toolPolicy==="allow"
          ?"本次允许自动计算、统计、分组和查找工具。":"每次调用工具前会请你确认。"
        const scope=[
          selection.files.length?"所选文件 "+JSON.stringify(selection.files):"",
          selection.directory.length?"所选目录的 "+selection.directory.length+" 个条目":"",
          selection.knowledgeLocal?"知识匹配结果仅本机可见。":"",
        ].filter(Boolean).join(" · ")
        get("scope").textContent=mode+(scope?"本机范围包括 "+scope+"。文件片段和目录条目须逐次确认后才回传。":"")+(d.toolPolicy==="deny"?"":" 首次只附工具说明。同一任务后续请求可能包含已批准的结果。")
        if(d.toolPolicy!=="deny")get("meter").textContent="本次最多 6 轮请求，共 120 秒。每轮使用同一厂商的 API Key，可能分别计费。"
        yes.textContent="确认开始"
      }else if(d.step!==undefined){
        if(!Number.isInteger(d.step)||d.step<1||d.step>5||!["calculate","text_stats","group_items","tool_search","file_excerpt","list_directory","knowledge_search"].includes(d.instructions))return cancel()
        get("heading").textContent="第 "+d.step+" 步 · 核对本机工具调用"
        get("label").textContent="工具"
        get("inputLabel").textContent="完整参数与回传预览"
        get("scope").textContent=d.instructions==="knowledge_search"?"localOnly 中的匹配内容只在本机展示。仅回传 result 的固定提示。":"只处理 arguments 指定的范围。若有 result 字段，将按原样回传。本次任务的后续请求可能再次包含这些结果。"
        get("meter").textContent="确认后仅执行这一步，向同一模型回传结果并继续本次对话。后续请求可能计费，取消将停止任务。"
        yes.textContent="允许一次并回传"
      }
    }
    for(const k of ["account","model","instructions","text"])get(k).textContent=d[k]
    const bottom=()=>scroll.scrollWidth<=scroll.clientWidth+1&&scroll.scrollHeight-scroll.clientHeight-scroll.scrollTop<=2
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
