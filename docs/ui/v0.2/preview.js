// Only synthetic data. No bridge, storage, external requests or real authorizations.
const root = document.documentElement
const {page, active} = document.body.dataset
const one = s => document.querySelector(s)
const all = s => [...document.querySelectorAll(s)]
const paths = {
  pulse:"M2 12h5l3-10 4 20 3-10h5",more:"M5 12h.1M12 12h.1M19 12h.1",
  robot:"M12 7V3H9M7 7h10a3 3 0 0 1 3 3v7a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3v-7a3 3 0 0 1 3-3ZM2 12v3m20-3v3M9 12v2m6-2v2",
  headset:"M3 13v-1a9 9 0 0 1 18 0v4a5 5 0 0 1-5 5h-4M5 11H3a1 1 0 0 0-1 1v4a1 1 0 0 0 1 1h2zM19 11h2v6h-2zM9 11v2m6-2v2",
  cat:"M3 4l5 3a16 16 0 0 1 8 0l5-3v10a9 7 0 0 1-18 0ZM8 12v1m8-1v1m-5 3h2",
  home:"M14 5H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-8 M9 12l10-10 3 3-10 10-4 1z",
  tasks:"M3 6l2 2 4-5 M3 13l2 2 4-5 M3 20l2 2 4-5 M12 6h9m-9 7h9m-9 7h9",
  library:"M2 18V6q0-2 2-2h5l3 3h7q2 0 2 2M3 20l3-9h16l-3 9Z",
  knowledge:"M12 6Q8 3 2 5v14q6-2 10 1 4-3 10-1V5q-6-2-10 1v14",
  plugins:"M3 3h7v7H3zm11 11h7v7h-7zM3 14h7v7H3zM14 4l6-2 2 6-6 2z",
  user:"M8 8a4 4 0 1 0 8 0 4 4 0 1 0-8 0M4 21a8 8 0 0 1 16 0",
  settings:"M9 3l1-2h4l1 2 3 2 2-.3 2 4-2 2v3l2 2-2 4-3-1-2 1-1 3h-4l-1-3-2-1-3 1-2-4 2-2v-3l-2-2 2-4 2 .3zM8 12a4 4 0 1 0 8 0 4 4 0 1 0-8 0",
  search:"M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0M15 15l7 7",
  bell:"M3 18q2-3 2-7 0-8 7-8t7 8q0 4 2 7zM10 21h4",
  sidebar:"M3 3h18v18H3zM9 3v18M16 9l-3 3 3 3",
  moon:"M20 15A9 9 0 0 1 9 3a9 9 0 1 0 11 12Z",
  chat:"M3 4h18v13H9l-6 4z", plus:"M12 4v16M4 12h16", down:"M6 9l6 6 6-6",
  folder:"M3 5h6l3 3h9v12H3z", archive:"M3 3h18v5H3zM5 8v13h14V8M10 12h4",
  back:"M20 12H4M11 5l-7 7 7 7", up:"M12 21V3M4 11l8-8 8 8",
  canvas:"M3 4h18v16H3zM3 9h18M10 9v11", lock:"M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0v3M12 14v3",
  file:"M5 2h9l5 5v15H5zM14 2v6h5M8 12h8M8 16h8", code:"M7 6l-6 6 6 6M17 6l6 6-6 6M14 3l-4 18",
  star:"M10 5Q9 13 2 14q7 0 8 8 1-8 8-8-7-1-8-9ZM19 1v8m-4-4h8",
  bookmark:"M6 3h12v18l-6-4-6 4z", trash:"M4 6h16M6 6l1 15h10l1-15M9 6V3h6v3M10 10v7M14 10v7",
  sliders:"M3 6h5m4 0h9M3 18h9m4 0h5M8 4v4h4V4zM12 16v4h4v-4z",
  swap:"M6 21V3L2 7M6 3l4 4M18 3v18l4-4M18 21l-4-4"
}
const svg = n => '<svg aria-hidden="true" viewBox="0 0 24 24"><path d="'+paths[n]+'"/></svg>'
const isolated = active==="isolated"
const link = (id,label,icon) => '<a class="navitem" href="'+id+'.html"'+((active===id||active==="plugins"&&id==="extensions")?' aria-current="page"':'')+'>'+svg(icon||id)+label+'</a>'
const inDocs=new URLSearchParams(location.search).get("project")==="docs"
const currentProject=inDocs?"产品文档":"个人项目"
const nav = [
  link("home","新对话"),link("tasks","任务记录"),
  '<a class="navitem" href="../agent-console.html">'+svg("pulse")+'Agent 控制台</a>',
  link("library","资料库"),link("extensions","扩展中心","plugins")
].join("")
const topBar=`<header class="workbar">
  <div class="workbar-start">
    <a href="../index.html" target="_top" aria-label="Centaurus · 设计目录" class="work-logo"><img src="../../centaurus.svg" alt=""></a>
    ${isolated?"":`<button id="fold" aria-label="切换侧栏" aria-controls="left-navigation">${svg("sidebar")}</button>
    <a href="search.html" class="btn" title="全局搜索 (Ctrl+K)" aria-label="全局搜索">${svg("search")}</a>`}
    <span class="work-sr-only">Centaurus</span><span class="shell-beta">Alpha <span class="shell-version">v0.2.0</span></span>
  </div>
  <strong class="workbar-title"></strong>
  <details class="work-options">
    <summary title="原型选项" aria-label="原型选项">${svg("more")}</summary>
    <div><small>离线设计 · 合成样例</small>
      <button class="theme">${svg("moon")}切换明暗</button>
      <a href="../index.html#${page}" target="_top">${svg("library")}页面目录</a>
      <a href="${page}.md" target="_blank" rel="noopener">${svg("file")}页面说明</a>
    </div>
  </details>
  ${isolated?"":`<a class="btn" aria-label="收件提醒" title="收件提醒" href="notifications.html">${svg("bell")}</a>`}
</header>`
function branch(name,key,query=""){
  const open=active==="conversation"&&currentProject===name||active==="canvas"&&!query
  const boards=active==="canvas"&&!query
  return `<div class="row project-row">
    <button class="navitem grow" aria-expanded="${open}" data-toggle="${key}">${svg("folder")}${svg("down")}${name}</button>
    <a class="btn" href="project-rules.html" aria-label="项目设置 · ${name}">${svg("sliders")}</a>
    <a class="btn" href="home.html${query}" aria-label="新对话 · ${name}">${svg("plus")}</a>
  </div>
  <div class="nested" id="${key}"${open?"":" hidden"}>
    ${!query||open?`<a href="conversation.html${query}" class="navitem"${open&&active==="conversation"?' aria-current="page"':""}>${svg("chat")}筹备产品体验会</a>`:'<small>暂无对话</small>'}
    <button data-toggle="${key}-boards" class="navitem" aria-expanded="${boards}">${svg("down")}画布 <small>1</small></button>
    <div id="${key}-boards"${boards?"":" hidden"}>${link("canvas",query?"产品文档 · 画布":"体验会筹备","canvas")}</div>
  </div>`
}
const rail=`<nav class="rail" id="left-navigation" aria-label="主导航">${nav}
  <div class="work-nav-scroll">
    <div class="group">项目<a href="projects.html#create" aria-label="添加项目">${svg("plus")}</a></div>
    ${branch("个人项目","project-tree")}${branch("产品文档","docs-tree","?project=docs")}
    <div class="group"><a href="projects.html#recent">最近对话</a><a href="projects.html#options" aria-label="对话列表选项">…</a></div>
    <a class="navitem" href="conversation.html">${svg("chat")}资料清点</a>
  </div>
  <div class="push">
    <a class="btn" href="personal-space.html" aria-label="个人空间" title="个人空间"${active==="personal-space"?' aria-current="page"':""}><span class="avatar">${svg("user")}</span></a>
    <a class="btn" href="settings.html" aria-label="设置" title="设置"${active==="settings"?' aria-current="page"':""}>${svg("settings")}</a>
  </div>
</nav>
<div id="work-grip" tabindex="0" role="separator" aria-orientation="vertical" aria-label="调整左侧栏宽度" aria-controls="left-navigation" title="拖动调宽，双击复位"></div>
<div class="work-assistants" aria-label="助手工作状态">
  ${["代码助手","规划助手","文档助手"].map((name,i)=>`<a href="../agent-console.html" aria-label="${name} · 空闲" title="${name} · 空闲">${svg(["robot","headset","cat"][i])}</a>`).join("")}
</div>`
document.body.insertAdjacentHTML("afterbegin",topBar+(isolated?"":rail))
const pageName=page==="knowledge"?"资料库":document.title.split(" · ")[0]
one(".workbar-title").textContent=pageName
const heading=one("main h1")
if(heading?.textContent.trim()===pageName&&!heading.closest(".identity")){
  heading.classList.add("work-sr-only")
}
document.body.insertAdjacentHTML("beforeend",'<div id="flash" hidden role="status"></div>')
for (const i of all("[data-icon]")) i.innerHTML=svg(i.dataset.icon)
let timer
function toast(message){
  const el=one("#flash")
  el.textContent=message
  el.hidden=false
  clearTimeout(timer)
  timer=setTimeout(()=>{el.hidden=true},3000)
}
function theme(dark){
  root.dataset.theme=dark?"dark":"light"
  one(".theme").setAttribute("aria-pressed",String(dark))
}
theme(location.hash==="#dark")
one(".theme").onclick=()=>theme(root.dataset.theme!=="dark")
const optionsMenu=one(".work-options")
document.addEventListener("click",e=>{
  if(!optionsMenu.querySelector("summary").contains(e.target))optionsMenu.open=false
})
if(!isolated){
  const grip=one("#work-grip"),fold=one("#fold"),body=document.body
  const compact=matchMedia("(max-width:820px)")
  let width,drag
  function layout(){
    const max=Math.min(360,Math.max(192,innerWidth-720))
    const size=Math.max(192,Math.min(width??(innerWidth<=1200?211:244),max))
    const open=compact.matches?body.classList.contains("expanded"):!body.classList.contains("collapsed")
    body.style.setProperty("--rail",size+"px")
    grip.hidden=!open||compact.matches
    grip.setAttribute("aria-valuemin","192")
    grip.setAttribute("aria-valuemax",max)
    grip.setAttribute("aria-valuenow",size)
    fold.setAttribute("aria-expanded",open)
    fold.title=open?"收起侧栏":"展开侧栏"
    fold.setAttribute("aria-label",fold.title)
  }
  fold.onclick=()=>{body.classList.toggle(compact.matches?"expanded":"collapsed");layout()}
  grip.onpointerdown=e=>{
    if(!e.isPrimary||e.button!==0)return
    grip.setPointerCapture(e.pointerId)
    drag={x:e.clientX,width:Number(grip.getAttribute("aria-valuenow"))}
  }
  grip.onpointermove=e=>{
    if(!drag||!grip.hasPointerCapture(e.pointerId))return
    width=Math.round(drag.width+e.clientX-drag.x)
    layout()
  }
  grip.onlostpointercapture=()=>{drag=null}
  grip.ondblclick=()=>{width=undefined;layout()}
  grip.onkeydown=e=>{
    if(e.key==="Enter")width=undefined
    else if(["ArrowLeft","ArrowRight"].includes(e.key))width=Number(grip.getAttribute("aria-valuenow"))+(e.key==="ArrowLeft"?-10:10)
    else return
    e.preventDefault()
    layout()
  }
  document.addEventListener("pointerdown",e=>{
    if(body.classList.contains("expanded")&&!e.target.closest("#left-navigation,#fold")){body.classList.remove("expanded");layout()}
  })
  window.addEventListener("resize",layout)
  layout()
}
function choose(group,value){
  for(const el of all('[data-switch="'+group+'"]')) el.setAttribute("aria-pressed",String(el.dataset.value===value))
  for(const el of all('[data-show="'+group+'"]')) el.hidden=!el.dataset.when.split(" ").includes(value)
}
function refreshFilters(){
  const controls=all("[data-filter]")
  const items=all("[data-match]")
  for(const item of items){
    item.hidden=controls.some(c=>{
      const v=c.matches("button") ? (c.getAttribute("aria-pressed")==="true"?c.dataset.value:"") : c.value.trim()
      if(!v)return false
      if(c.dataset.filter==="query")return !item.textContent.toLowerCase().includes(v.toLowerCase().replace(/^\*\./,"."))
      return !(item.dataset[c.dataset.filter]||"").split(" ").includes(v)
    })
  }
  if(page==="library"||page==="knowledge"){
    const match=items.find(i=>!i.hidden&&i.getAttribute("aria-pressed")==="true")||items.find(i=>!i.hidden)
    choose("file",match?.dataset.value??"")
  }
  if(page==="knowledge"){
    one("#batch").hidden=one("#atom").hidden||!one("#atom").dataset.state.includes("pending")
    one("#select-all").checked=false
    one("#ignore-selection").hidden=one("#approve-selection").hidden=true
  }
  if(one("[data-empty]")) one("[data-empty]").hidden=items.some(i=>!i.hidden)
}
document.addEventListener("click",e=>{
  const b=e.target.closest("button")
  if(!b)return
  const d=b.dataset
  if(d.swap){
    const old=b.textContent
    b.textContent=d.swap
    d.swap=old
    b.setAttribute("aria-pressed",String(b.getAttribute("aria-pressed")!=="true"))
  }
  if(d.tip)toast(d.tip)
  if(d.open)document.getElementById(d.open).showModal()
  if("close" in d)b.closest("dialog").close()
  if(d.toggle){
    const area=document.getElementById(d.toggle)
    area.hidden=!area.hidden
    b.setAttribute("aria-expanded",String(!area.hidden))
  }
  if(d.switch){
    choose(d.switch,d.value)
    if(d.switch==="theme")theme(d.value==="auto"?matchMedia("(prefers-color-scheme:dark)").matches:d.value==="dark")
    if(d.switch==="size")root.style.setProperty("--body",d.value+"px")
    if(d.filter)refreshFilters()
  }
})
for (const c of all("input[data-filter],select[data-filter]"))c.oninput=refreshFilters
if(one("[data-filter]"))refreshFilters()
document.addEventListener("keydown",e=>{
  if(e.isComposing||one("dialog[open]"))return
  if(e.key==="Escape"&&optionsMenu.open){optionsMenu.open=false;optionsMenu.querySelector("summary").focus();return}
  if(e.key==="Escape"&&document.body.classList.contains("expanded")){one("#fold").click();return}
  if(e.key==="Escape"&&page==="settings"){location.href="home.html";return}
  if(isolated)return
  const key=e.key.toLowerCase()
  const dest=e.ctrlKey&&key==="k"?"search":e.ctrlKey&&key===","?"settings":e.altKey&&key==="n"?"home":""
  if(dest){e.preventDefault();location.href=dest+".html"}
})

// The catalogue only receives a stable screen name, never text entered on a page.
if(parent!==window)parent.postMessage({screen:page},"*")
if(page==="projects"){
  const activeRows=one("#active-sessions"),archivedRows=one("#archived-sessions")
  const actions=one("#row-actions"),toggle=one("#toggle-archive")
  function options(){
    if(location.hash==="#create")one("#create").hidden=false
    if(location.hash==="#options")one("#list-actions").showPopover()
    if(["#archive","#recent"].includes(location.hash))choose("projects",location.hash.slice(1))
  }
  const nameInput=one("#create input")
  one("#add-project").onclick=()=>{
    if(!nameInput.value.trim())return nameInput.focus()
    const row=document.createElement("div")
    row.textContent=nameInput.value.trim()
    one("#project-list").append(row)
    nameInput.value=""
    one("#create").hidden=true
  }
  nameInput.onkeydown=e=>{
    if(e.isComposing)return
    if(e.key==="Enter")one("#add-project").click()
    if(e.key==="Escape")one("#create").hidden=true
  }
  options()
  window.addEventListener("hashchange",options)
  for(const row of all("#active-sessions a,#archived-sessions a")){
    const show=e=>{
      e.preventDefault()
      const restoring=row.parentElement===archivedRows
      toggle.textContent=restoring?"恢复对话":"归档对话"
      toggle.onclick=()=>{
        actions.hidePopover()
        if(row.dataset.show)row.dataset.when=restoring?"recent":"archive"
        const list=restoring?activeRows:archivedRows
        list.append(row)
      }
      const rect=row.getBoundingClientRect()
      actions.showPopover()
      actions.style.margin="0"
      actions.style.left=Math.max(8,Math.min(e.clientX||rect.left,innerWidth-actions.offsetWidth-8))+"px"
      actions.style.top=Math.max(8,Math.min(e.clientY||rect.bottom,innerHeight-actions.offsetHeight-8))+"px"
      toggle.focus()
    }
    row.oncontextmenu=show
    row.onkeydown=e=>{if(e.key==="ContextMenu"||e.shiftKey&&e.key==="F10")show(e)}
  }
}
if(page==="project-rules"){
  one("main").oninput=()=>{
    one("#network").textContent=one("#privacy").checked?"纯本机模式":"允许联网"
    one("#dirty").textContent="有未保存修改"
  }
}
if(page==="review"){
  const disclosure=one("#disclosure"), confirmButton=one("#simulate")
  function progress(){
    confirmButton.disabled=disclosure.scrollTop+disclosure.clientHeight<disclosure.scrollHeight-1
    one("#gate").textContent=confirmButton.disabled?"向下滚动，核对全部内容":"已读至末尾 · 仅供演示"
  }
  disclosure.onscroll=progress
  new ResizeObserver(progress).observe(disclosure)
  progress()
}
// Shared workspace interactions
if(page==="home"||page==="conversation"){
  const goal=one("#goal")
  const send=one(".send")
  const choice=one("#choice")
  const board=one('[aria-label="选择画布"]')
  const project=one('[aria-label="切换当前项目"]')
  if(project){
    if(inDocs){project.selectedIndex=1;board.options[1].textContent="产品文档 · 画布"}
    project.onchange=()=>{
      board.options[1].textContent=project.selectedIndex?"产品文档 · 画布":"体验会筹备"
      sync()
    }
    board.onchange=sync
  }else{
    one("#project-name").textContent=one("#session-project").textContent=currentProject
  }
  function sync(){
    send.disabled=!goal.value.trim()
    if(!project)return
    const locked=!!goal.value.trim()||board.selectedIndex>0||!!one("#attach input:checked")
    project.hidden=project.disabled=locked
    one("#bound-project").hidden=!locked
    one("#bound-project span:last-child").textContent=project.value
  }
  sync()
  goal.oninput=sync
  const routes=all("[data-route]")
  let route=""
  function selectRoute(value){
    route=value
    choice.textContent=(value==="ChatGPT"?"示例 A":value)+" · "+one("#effort").value+"　⌄"
    for(const option of routes)option.setAttribute("aria-pressed",String(option.dataset.route===value))
  }
  one("#effort").onchange=()=>{if(route)selectRoute(route)}
  for(const option of routes)option.onclick=()=>{
    selectRoute(option.dataset.route)
    goal.focus()
  }
  if(page==="conversation"){
    const initial=routes.find(b=>b.dataset.route===location.hash.slice(1))
    if(initial)selectRoute(initial.dataset.route)
  }
  one("#attach").addEventListener("change",()=>{
    const count=all("#attach input:checked").length
    const trigger=one('[data-open="attach"]')
    trigger.innerHTML=svg("plus")+(count?" "+count+" 份":"")
    sync()
  })
  goal.onkeydown=e=>{
    if(e.key==="Enter"&&!e.shiftKey&&!e.isComposing){
      e.preventDefault()
      if(!send.disabled)send.click()
    }
  }
  send.onclick=()=>{
    const remote=!!route
    if(remote&&(board?.selectedIndex>0||one("#attach input:checked"))){
      toast("请先移除附件和画布，再打开云端模型。")
      return
    }
    if(page==="home"){
      location.href="conversation.html"+(project.selectedIndex?"?project=docs":"")+(remote?"#"+route:"")
      return
    }
    const feed=one(".thread-feed")
    const message=feed.querySelector('[data-side="request"]').cloneNode(true)
    message.querySelector(".turn-text").textContent=goal.value.trim()
    feed.append(message)
    one(".thread-count").textContent=feed.querySelectorAll('[data-side="request"]').length+" 轮对话"
    feed.scrollTop=feed.scrollHeight
    goal.value=""
    sync()
    toast("仅在此页预览，未发送给模型。")
  }
}
if(page==="search"){
  const input=one("input")
  input.focus()
  document.addEventListener("keydown",e=>{
    if(e.isComposing)return
    if(e.key==="Escape"){location.href="home.html";return}
    const hits=all("[data-match]:not([hidden])")
    if(!hits.length)return
    if(e.key==="Enter"&&e.target===input){e.preventDefault();hits[0].click()}
    if(["ArrowDown","ArrowUp"].includes(e.key)){
      e.preventDefault()
      const i=hits.indexOf(document.activeElement)
      if(i===0&&e.key==="ArrowUp")input.focus()
      else hits[i<0?0:Math.min(hits.length-1,i+(e.key==="ArrowDown"?1:-1))].focus()
    }
  })
}
if(page==="task-detail"&&location.hash==="#accepted")choose("result","yes")
if(page==="library"){
  if(location.hash==="#doc"||location.hash==="#old")choose("file","doc")
  if(location.hash==="#note")one("#note").showModal()
  const documentRow=one('[data-value="doc"][data-match]')
  const favorite=one("#favorite")
  favorite.onclick=()=>{
    const enabled=favorite.getAttribute("aria-pressed")!=="true"
    favorite.setAttribute("aria-pressed",String(enabled))
    favorite.textContent=enabled?"已收藏":"收藏"
    documentRow.dataset.kind=enabled?"doc all favorite":"doc all"
    documentRow.querySelector("small").textContent="文档 · v2"+(enabled?" · 已收藏":"")
    refreshFilters()
  }
  one("#file-version").onchange=e=>{
    choose("preview","file")
    favorite.hidden=e.target.value==="old"
    one("#related-doc").textContent=e.target.value==="old"?"原定签到时间 · 待复核":"签到开放时间 · 待确认"
    one("#extract-doc").hidden=e.target.value==="old"
    one("#related-doc").href=e.target.value==="old"?"knowledge.html#old":"knowledge.html#source"
    one("#file-copy").textContent=e.target.value==="old"?"周五下午开放签到。":"周五 14 点开放签到，15 点开始产品演示。"
  }
  if(location.hash==="#old"){one("#file-version").value="old";one("#file-version").dispatchEvent(new Event("change"))}
}
if(page==="canvas"){
  const selected=()=>all("[data-tile][aria-pressed=true]").map(b=>b.dataset.tile)
  for(const tile of all("[data-tile]"))tile.onclick=()=>{
    tile.setAttribute("aria-pressed",String(tile.getAttribute("aria-pressed")!=="true"))
    one("#selection").textContent="已选资料 · "+selected().length
    one("#picked").textContent=selected().join("、")||"点选资料卡"
  }
  for(const b of all("[data-fill]"))b.onclick=()=>one("aside textarea").value=b.dataset.fill
}
if(page==="inbox"){
  for(const c of all("input"))c.onchange=()=>one("#files").textContent="已选 "+all("input:checked").length+" / 8"
}
if(page==="plugins"){
  for(const b of all("[data-tool]"))b.onclick=()=>{
    const enabled=b.textContent==="启用"
    b.textContent=enabled?"停用":"启用"
    const article=b.closest("article")
    article.querySelector("a").hidden=!enabled
    const badge=article.querySelector("h3 span")
    badge.textContent=enabled?"已启用":"已停用"
    badge.className=enabled?"ok":"tag"
    all("[data-match]")[Number(b.dataset.tool)].dataset.kind=enabled?"work":"off"
    refreshFilters()
  }
}
if(page==="knowledge"){
  const item=one("#atom")
  function changeState(state,text){
    item.dataset.state=state==="past"?state:"current "+state
    one('[data-when="start"] .actions').hidden=state!=="pending"
    one("#pending-count").textContent=state==="pending"?"1":""
    item.querySelector("span").textContent=text
    const badge=one("#badge")
    badge.textContent=text
    badge.className=state==="approved"?"ok":"wait"
    one('input[type="search"]').value=""
    choose("state",state)
    refreshFilters()
  }
  one("#source-file").onchange=e=>one("#begin").disabled=!e.target.checked
  one("#begin").onclick=()=>{
    one("#source-file").checked=false
    one("#begin").disabled=true
    one('[data-toggle="sources"]').click()
    changeState("pending","待确认")
  }
  one("#select-all").onchange=e=>one("#ignore-selection").hidden=one("#approve-selection").hidden=!e.target.checked
  one("#ignore-selection").onclick=()=>one("#skip").click()
  one("#approve-selection").onclick=()=>one("#approve").click()
  one("#extract").onclick=()=>changeState("pending","待确认")
  if(location.hash==="#extract")changeState("pending","待确认")
  if(location.hash==="#old")choose("file","place")
  one("#approve").onclick=()=>changeState("approved","使用中")
  one("#skip").onclick=()=>changeState("past","已忽略")
  one("#scope-choice").onchange=()=>{
    one("#source-file").checked=false
    one("#begin").disabled=true
    if(!one("#sources").hidden)one('[data-toggle="sources"]').click()
    changeState("pending","待确认")
    toast("已重置示例。正式版按所选范围独立读取。")
  }
}
if(page==="custom-models"){
  const examples=new Map()
  const modelField=one('input[aria-label="模型 ID"]')
  function showModels(){
    const key=one("#vendor").textContent
    if(!examples.has(key))examples.set(key,[key.toLowerCase()+"-example"])
    const list=examples.get(key)
    const models=one("#model-list")
    models.replaceChildren()
    one("#active-model").textContent="当前模型 · "+list[0]
    for(const id of list){
      const item=document.createElement("button")
      item.textContent=id
      item.setAttribute("aria-pressed",String(id===list[0]))
      item.onclick=()=>{list.splice(list.indexOf(id),1);list.unshift(id);showModels()}
      models.append(item)
      if(list.length>1){
        const remove=document.createElement("button")
        remove.setAttribute("aria-label","移除 "+id)
        remove.textContent="×"
        remove.onclick=()=>{list.splice(list.indexOf(id),1);showModels()}
        models.append(remove)
      }
    }
  }
  one("#add-model").onclick=()=>{
    const id=modelField.value.trim()
    const list=examples.get(one("#vendor").textContent)
    if(!id||list.includes(id))return toast("请填写未关联的示例模型 ID")
    if(list.length>=32)return toast("单个厂商最多关联 32 个模型。")
    list.push(id)
    modelField.value=""
    showModels()
  }
  showModels()
  function toolPolicy(){
    for(const c of all('input[type="checkbox"]')){
      c.disabled=one("#policy").value==="关闭全部工具"
      if(c.disabled)c.checked=false
    }
  }
  one("#policy").onchange=toolPolicy
  for(const b of all("[data-switch=vendor]"))b.onclick=()=>{
    one("#vendor").textContent=b.dataset.value
    showModels()
    one("#billing").textContent="由 "+b.dataset.value+" API 计费"
    one('input[aria-label="模型 ID"]').value=""
    one("textarea").value=""
    one("#policy").selectedIndex=0
    for(const c of all('input[type="checkbox"]'))c.checked=false
    toolPolicy()
  }
}
if(page==="api-history"){
  for(const b of all("[data-switch=vendor]"))b.onclick=()=>location.href="custom-models.html#"+b.dataset.value
}
if(page==="custom-models"){
  const vendor=all("[data-switch=vendor]").find(b=>b.dataset.value===location.hash.slice(1))
  if(vendor)vendor.click()
}

if(page==="extensions"&&location.hash==="#skill")choose("extensions","skill")
for(const tabs of all(".tabs")){
  tabs.onkeydown=e=>{
    const children=[...tabs.children]
    const i=children.indexOf(e.target)
    if(i<0)return
    const next={ArrowLeft:(i+children.length-1)%children.length,ArrowRight:(i+1)%children.length,Home:0,End:children.length-1}[e.key]
    if(next===undefined)return
    e.preventDefault()
    children[next].focus()
    children[next].click()
  }
}

if(page==="chatgpt-account"){
  const models=all("[data-plan]")
  function updatePlans(){
    const enabled=models.filter(item=>item.checked).map(item=>item.dataset.plan)
    for(const button of all('[data-switch="plan"]'))button.hidden=!enabled.includes(button.dataset.value)
    const active=one('[data-switch="plan"][aria-pressed="true"]')
    if(!active||active.hidden)choose("plan",enabled[0]||"none")
    one("#chatgpt-go").hidden=!enabled.length
  }
  for(const item of models)item.onchange=updatePlans
  for(const button of all("#plan-all,#plan-none"))button.onclick=()=>{
    for(const item of models)item.checked=button.id==="plan-all"
    updatePlans()
  }
}
