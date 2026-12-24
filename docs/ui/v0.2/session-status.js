// 任务对话与成员对话共用的离线占位。仅演示两个浮层，不读取会话内容。
;(()=>{
  const bar=document.querySelector(".session-status")
  const usage=document.createElement("div")
  usage.className="session-usage"
  const database='<svg aria-hidden="true" viewBox="0 0 24 24"><ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 5v14a9 3 0 0 0 18 0V5M3 12a9 3 0 0 0 18 0"/></svg>'
  function slot(kind,label,button,heading,rows){
    return `<div class="usage-slot">
      <button type="button" aria-label="${label}" aria-expanded="false" aria-describedby="usage-${kind}">${button}</button>
      <div class="usage-pop" role="tooltip" id="usage-${kind}" data-kind="${kind}" hidden>
        <div class="usage-head">${heading}</div>
        ${kind==="context"?'<div class="usage-track" aria-hidden="true"></div>':""}
        <dl>${rows.map(row=>`<div><dt>${row}</dt><dd>—</dd></div>`).join("")}</dl>
      </div></div>`
  }
  usage.innerHTML=slot("tokens","Token 用量",database+'总 Token —<span class="usage-cache">· 缓存命中 —</span>',
    database+"Token 用量<strong>—</strong>",["缓存命中","输入","未缓存输入","缓存读取","缓存写入","输出"])+
    slot("context","上下文用量",'<span class="usage-ring" aria-hidden="true"></span>上下文 —',
      "上下文已用 —<strong>— / —</strong>",["系统提示词","工具定义","对话消息"])
  bar.append(usage)

  let active,pinned
  function show(button,pin=false){
    if(active){
      active.setAttribute("aria-expanded","false")
      active.nextElementSibling.hidden=true
    }
    active=button
    pinned=pin
    if(active){
      active.setAttribute("aria-expanded","true")
      active.nextElementSibling.hidden=false
    }
  }
  const close=()=>show()
  const leave=()=>{if(!pinned)close()}
  for(const button of usage.querySelectorAll("button")){
    button.onpointerenter=e=>{if(!pinned&&e.pointerType!=="touch")show(button)}
    button.onfocus=()=>{if(button.matches(":focus-visible"))show(button)}
    button.onblur=leave
    button.parentElement.onpointerleave=leave
    button.onclick=()=>{if(pinned&&active===button)close();else show(button,true)}
  }
  const outside=e=>{if(active&&!usage.contains(e.target))close()}
  document.addEventListener("pointerdown",outside,true)
  document.addEventListener("focusin",outside,true)
  document.addEventListener("keydown",e=>{
    if(!active||e.key!=="Escape"||e.isComposing)return
    e.stopPropagation()
    close()
  },true)
  window.addEventListener("blur",close)
  window.addEventListener("hashchange",close)
  new MutationObserver(close).observe(bar,{attributes:true,attributeFilter:["hidden"]})
})()
