// Only synthetic data. No bridge, storage, external requests or real authorizations.
const root = document.documentElement
const {page, active} = document.body.dataset
const one = s => document.querySelector(s)
const all = s => [...document.querySelectorAll(s)]
const paths = {
  home:"M14 5H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-8 M9 12l10-10 3 3-10 10-4 1z",
  tasks:"M3 6l2 2 4-5 M3 13l2 2 4-5 M3 20l2 2 4-5 M12 6h9m-9 7h9m-9 7h9",
  library:"M2 18V6q0-2 2-2h5l3 3h7q2 0 2 2M3 20l3-9h16l-3 9Z",
  knowledge:"M12 6Q8 3 2 5v14q6-2 10 1 4-3 10-1V5q-6-2-10 1v14",
  plugins:"M3 3h7v7H3zm11 11h7v7h-7zM3 14h7v7H3zM14 4l6-2 2 6-6 2z",
  user:"M8 8a4 4 0 1 0 8 0 4 4 0 1 0-8 0M4 21a8 8 0 0 1 16 0",
  settings:"M9 3l1-2h4l1 2 3 2 2-.3 2 4-2 2v3l2 2-2 4-3-1-2 1-1 3h-4l-1-3-2-1-3 1-2-4 2-2v-3l-2-2 2-4 2 .3zM8 12a4 4 0 1 0 8 0 4 4 0 1 0-8 0",
  search:"M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0M15 15l7 7",
  bell:"M3 18q2-3 2-7 0-8 7-8t7 8q0 4 2 7zM10 21h4",
  sidebar:"M2 4h20v16H2zM8 4v16",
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
const nav = [
  link("home","新对话"),link("tasks","任务记录"),link("library","资料库"),link("extensions","扩展中心","plugins")
].join("")
const brand='<img src="../../centaurus.svg" alt="">'
const topBar='<header class="bar">'+(isolated?'':'<button id="fold" aria-label="切换侧栏">'+svg("sidebar")+'</button>')+
  '<a class="brand" href="../index.html" target="_top">'+brand+'<span>Centaurus</span><span class="shell-beta">Alpha <span class="shell-version">v0.2.0</span></span></a>'+
  (isolated?'':'<a class="btn find" href="search.html">'+svg("search")+'<span>搜索工作区</span><kbd>Ctrl K</kbd></a>')+
  '<span class="demo">离线回归样例</span><a class="btn" href="../index.html#'+page+'" target="_top">目录</a><a class="btn" href="'+page+'.md" target="_blank" rel="noopener">说明</a>'+
  '<button class="theme" aria-label="切换明暗">'+svg("moon")+'</button>'+
  (isolated?'':'<a class="btn" aria-label="收件提醒" href="notifications.html">'+svg("bell")+'</a>')+'</header>'
const rail='<nav class="rail" aria-label="主导航">'+nav+
  '<div class="group">项目<a href="projects.html#create" aria-label="添加项目">'+svg("plus")+'</a></div>'+
  '<div class="row"><button class="navitem grow" aria-expanded="'+(active==="canvas")+'" data-toggle="project-tree">'+svg("folder")+'个人项目</button><a class="btn" href="project-rules.html" aria-label="项目设置 · 个人项目">'+svg("sliders")+'</a><a class="btn" href="home.html" aria-label="新对话 · 个人项目">'+svg("plus")+'</a></div>'+
  '<div class="nested" id="project-tree"'+(active==="canvas"?'':' hidden')+'>'+link("conversation","筹备产品体验会","chat")+
  '<button data-toggle="boards" class="navitem" aria-expanded="'+(active==="canvas")+'">'+svg("down")+'画布 <small>1</small></button>'+
  '<div id="boards"'+(active==="canvas"?'':' hidden')+'>'+link("canvas","体验会筹备","canvas")+'</div></div>'+
  '<a class="navitem" href="projects.html">'+svg("folder")+'产品文档</a>'+
  '<div class="group"><a href="projects.html#recent">最近对话</a><a href="projects.html#options" aria-label="对话列表选项">…</a></div>'+
  '<a class="navitem" href="conversation.html">'+svg("chat")+'资料清点</a>'+
  '<div class="grow"></div><div class="push"><a class="navitem grow" href="personal-space.html"'+(active==="personal-space"?' aria-current="page"':'')+'>'+
  '<span class="avatar">'+svg("user")+'</span><span>个人空间<small>仅在本机</small></span></a>'+link("settings","设置")+'</div></nav>'
document.body.insertAdjacentHTML("afterbegin",topBar+(isolated?'':rail))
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
one("#fold")?.addEventListener("click",()=>{
  document.body.classList.toggle(innerWidth<=820?"expanded":"collapsed")
})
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
  if(e.key==="Escape")document.body.classList.remove("expanded")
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
  project.onchange=()=>{
    if(board){board.selectedIndex=0;board.options[1].textContent=project.selectedIndex?"产品文档 · 画布":"体验会筹备"}
    if(one("#project-name"))one("#project-name").textContent=project.value
    for(const field of all("#attach input"))field.checked=false
    one("#attach").dispatchEvent(new Event("change"))
  }
  function sync(){send.disabled=!goal.value.trim()}
  goal.oninput=sync
  const routes=all("[data-route]")
  let route=""
  function selectRoute(value){
    route=value
    choice.textContent=(value==="ChatGPT"?"示例 A · Token Plan":value==="OpenAI"?"OpenAI · API Key":value)+" · "+one("#effort").value+"　⌄"
    for(const option of routes)option.setAttribute("aria-pressed",String(option.dataset.route===value))
  }
  function showCloud(){
    const isChatGPT=route==="ChatGPT"
    one("#local-card").hidden=true
    one("#cloud-card").hidden=false
    one("#model-text").textContent="打开 "+route
    one("#model-text").href=isChatGPT?"chatgpt-text.html":"custom-models.html#"+route
    one("#model-plan").hidden=!isChatGPT
  }
  for(const option of routes)option.onclick=()=>{
    selectRoute(option.dataset.route)
    goal.focus()
  }
  if(page==="conversation"){
    const initial=routes.find(b=>b.dataset.route===location.hash.slice(1))
    if(initial){selectRoute(initial.dataset.route);showCloud()}
  }
  one("#attach").addEventListener("change",()=>{
    const count=all("#attach input:checked").length
    const trigger=one('[data-open="attach"]')
    trigger.innerHTML=svg("plus")+(count?" "+count+" 份":"")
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
    if(remote&&page==="home"){location.href="conversation.html#"+route;return}
    if(remote)showCloud()
    if(page==="home"){location.href="conversation.html";return}
    const message=document.createElement("p")
    message.className="bubble"
    message.textContent=goal.value.trim()
    one("#more-chat").append(message)
    goal.value=""
    sync()
    toast("离线稿仅预览追加的消息。")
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
