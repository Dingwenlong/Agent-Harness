// 对齐桌面 DesktopFrame。离线演示只记住本页的宽度，不读写应用偏好。
const previewFrame = (() => {
  const directory = svg => `<a class="bot-directory" href="#bots" title="我的 Bot" aria-label="我的 Bot">${svg("members")}</a>`
  const header = svg => `<header class="shell-bar">
    <div class="shell-location">
      <a class="shell-logo" href="#tasks" aria-label="Centaurus" title="Centaurus">
        <img src="../centaurus.svg" alt="">
        <svg viewBox="0 0 80 80" aria-hidden="true">
          <defs><linearGradient id="shell-spark" x1=".6" y1=".25" x2=".35" y2=".88">
            <stop stop-color="#06e5ff"/><stop offset=".43" stop-color="#0095fe"/><stop offset="1" stop-color="#0022e3"/>
          </linearGradient></defs>
          <path fill="currentColor" d="M8 53C6.1 40 17 30 34 23.9C19 32 16 54 37 62C26 61 14 58 8 53Z M8 53C3 39 8 26 19 15C33 1 53 1 65 14C67 16 70 19.5 69.7 20.8Q69.3 22.2 64.6 24.8Q63.5 25.5 62.5 24.7C55 18.8 44 17.5 33.5 24.4C17 33 7 44 8 53Z M8.4 48.8C19 62 53 72 74.8 46.5C70.2 64.6 54.7 77.8 36 74.7C20 72 5.9 59.8 8.4 48.8Z"/>
          <path fill="url(#shell-spark)" d="M52.7 27.2L55.6 36.7L65.4 39.7L55.6 42.7L52.7 52.2L49.7 42.7L40 39.7L49.7 36.7Z"/>
        </svg>
      </a>
      <button id="fold" aria-controls="left-navigation">${svg("sidebar")}</button>
      <a id="find" href="../v0.2/pages/search.html" target="_blank" rel="noopener" aria-label="全局搜索" title="全局搜索 (Ctrl+K)" aria-keyshortcuts="Control+K Meta+K">${svg("search")}</a>
      <span class="shell-beta">设计稿 <span class="shell-version">v0.2.2</span></span>
    </div>
    <h1 class="shell-page-title"></h1>
    <div class="shell-tools">
      ${directory(svg)}
      <details id="options">
        <summary aria-label="原型选项" title="原型选项">${svg("more")}</summary>
        <div class="preview-options">
          <small>合成样例 · 刷新重置</small>
          <button id="replay">${svg("orbit")}重播启航</button>
          <button data-action="theme">${svg("moon")}切换明暗</button>
          <a id="spec" href="pages/tasks.md" target="_blank" rel="noopener noreferrer">${svg("help")}页面说明</a>
        </div>
      </details>
      <a href="../v0.2/pages/notifications.html" target="_blank" rel="noopener" title="收件提醒" aria-label="收件提醒">${svg("bell")}</a>
    </div>
  </header>`

  function mount(){
    const root=document.body, rail=$(".rail"), grip=$("#rail-grip"), toggle=$("#fold")
    const options=$("#options")
    const narrow=matchMedia("(max-width:820px)")
    const limit=()=>Math.max(192,Math.min(360,innerWidth-720))
    const bound=value=>Math.min(limit(),Math.max(192,Math.round(value)))
    let saved, collapsed=false, peek=false, drag, enter, leave
    const width=()=>bound(saved ?? (innerWidth<=1200?211:244))
    const blocked=()=>!!$("dialog[open]")
    function paint(){
      const mode=peek?"peek":collapsed||narrow.matches?"closed":"open"
      const size=drag?bound(drag.value):width()
      root.dataset.sidebar=mode
      root.style.setProperty("--rail",size+"px")
      root.toggleAttribute("data-hide-rail",!!drag && drag.value<=144)
      toggle.title=mode==="open" || (peek && narrow.matches)?"收起侧栏":"展开侧栏"
      toggle.setAttribute("aria-label",toggle.title)
      toggle.setAttribute("aria-expanded",String(mode!=="closed"))
      grip.hidden=mode!=="open"
      grip.setAttribute("aria-valuemax",limit())
      grip.setAttribute("aria-valuenow",size)
      grip.setAttribute("aria-valuetext",size+" 像素")
    }
    function dismiss(){
      clearTimeout(enter)
      clearTimeout(leave)
      enter=leave=0
      if(!peek)return
      if(rail.contains(document.activeElement))toggle.focus()
      peek=false
      paint()
    }
    toggle.onclick=()=>{
      if(blocked()||drag)return
      if(narrow.matches)peek=!peek
      else {collapsed=root.dataset.sidebar==="open";peek=false}
      paint()
      if(peek)rail.querySelector("a").focus()
    }
    function finish(commit){
      if(!drag)return
      const {id,value}=drag
      drag=null
      if(grip.hasPointerCapture(id))grip.releasePointerCapture(id)
      if(commit){
        collapsed=value<=144
        if(!collapsed)saved=bound(value)
      }
      paint()
      if(collapsed)toggle.focus()
    }
    grip.onpointerdown=e=>{
      if(!e.isPrimary||e.button!==0||blocked())return
      grip.setPointerCapture(e.pointerId)
      drag={id:e.pointerId,x:e.clientX,value:width()}
    }
    grip.onpointermove=e=>{
      if(drag?.id!==e.pointerId)return
      drag.value=width()+e.clientX-drag.x
      paint()
    }
    grip.onpointerup=e=>{if(drag?.id===e.pointerId)finish(true)}
    grip.onlostpointercapture=grip.onpointercancel=()=>finish(false)
    grip.ondblclick=()=>{saved=undefined;paint()}
    grip.onkeydown=e=>{
      if(e.isComposing||drag||blocked())return
      const step=e.shiftKey?40:10
      if(e.key==="Home"){collapsed=true;toggle.focus()}
      else if(e.key==="End")saved=limit()
      else if(e.key==="Enter")saved=undefined
      else if(["ArrowLeft","ArrowRight"].includes(e.key))saved=bound(width()+(e.key==="ArrowLeft"?-step:step))
      else return
      e.preventDefault()
      paint()
    }
    rail.onclick=e=>{if(e.target.closest("a"))dismiss()}
    window.addEventListener("pointermove",e=>{
      if(e.pointerType!=="mouse"||e.buttons||blocked())return
      if(peek){
        if(rail.contains(e.target)||toggle.contains(e.target)){clearTimeout(leave);leave=0}
        else if(!leave)leave=setTimeout(()=>{
          leave=0
          if(!rail.contains(document.activeElement))dismiss()
        },400)
        return
      }
      if(root.dataset.sidebar!=="closed"||e.clientX>12||e.clientY<40){clearTimeout(enter);enter=0;return}
      if(!enter)enter=setTimeout(()=>{
        enter=0
        if(!blocked()&&root.dataset.sidebar==="closed"){peek=true;paint()}
      },300)
    })
    function closeOptions(){
      if(!options.open)return
      if(options.contains(document.activeElement))options.querySelector("summary").focus()
      options.open=false
    }
    options.onclick=e=>{if(e.target.closest("a,button"))closeOptions()}
    for(const event of ["pointerdown","focusin"])document.addEventListener(event,e=>{
      clearTimeout(enter)
      enter=0
      if(!options.contains(e.target))closeOptions()
      if(peek&&!rail.contains(e.target)&&!toggle.contains(e.target))dismiss()
    },true)
    window.addEventListener("keydown",e=>{
      if(e.isComposing||blocked())return
      if(e.key==="Escape"){finish(false);dismiss();closeOptions();return}
      if(!(e.ctrlKey||e.metaKey)||e.shiftKey||e.altKey)return
      const control={k:"#find",",":"#open-settings"}[e.key.toLowerCase()]
      if(control){e.preventDefault();$(control).click()}
    })
    for(const event of ["resize","blur","hashchange"])window.addEventListener(event,()=>{
      finish(false);dismiss();closeOptions();paint()
    })
    paint()
  }
  return {header,directory,mount}
})()
