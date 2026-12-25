// 只渲染固定案例。操作留在当前页面内存，不接入桌面桥、模型或存储。
"use strict"
const $ = selector => document.querySelector(selector)
const icons = {
  bookmark:"M6 3h12v18l-6-4-6 4z",
  sidebar:"M3 3h18v18H3zM9 3v18M16 9l-3 3 3 3", moon:"M20 15A9 9 0 0 1 9 3a9 9 0 1 0 11 12Z",
  members:"M15 20v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2M8.5 3a3.8 3.8 0 1 0 .01 0M16 3.4a3.8 3.8 0 0 1 0 7.2M18 14a4 4 0 0 1 4 4v2",
  bell:"M18 9a6 6 0 0 0-12 0c0 5-3 6-3 8h18c0-2-3-3-3-8M10 20a2.5 2.5 0 0 0 4 0",
  settings:"M9.5 2h5l.7 2.5 2.1 1.2 2.4-.7 2.3 4-1.8 1.9v2.2L22 15l-2.3 4-2.4-.7-2.1 1.2-.7 2.5h-5l-.7-2.5-2.1-1.2-2.4.7L2 15l1.8-1.9v-2.2L2 9l2.3-4 2.4.7 2.1-1.2ZM12 8.5a3.5 3.5 0 1 0 .01 0",
  more:"M5 12h.1M12 12h.1M19 12h.1",
  help:"M12 3a9 9 0 1 0 .01 0M9.4 9a2.7 2.7 0 1 1 4.2 2.6Q12 12.5 12 14M12 17h.01",
  search:"M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0M15 15l7 7",
  home:"M14 5H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-8 M9 12l10-10 3 3-10 10-4 1z",
  tasks:"M4 19a10 10 0 1 1 16 0H4Z M5.5 13H7m10 0h1.5M7.4 8.4l1 1M12 6.5V8m0 6.5 4.8-6M13.5 14.5a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0Z",
  orbit:"M18 2l1.1 3.9L23 7l-3.9 1.1L18 12l-1.1-3.9L13 7l3.9-1.1ZM11 5a8 8 0 1 0 9 9M4 13C-5 22 12 18 20 11",
  console:"M2 4h20v14H2zM8 21h8m-4-3v3M5 11h3l2-4 4 8 2-4h3",
  library:"M2 18V6q0-2 2-2h5l3 3h7q2 0 2 2M3 20l3-9h16l-3 9Z",
  plugins:"M3 3h7v7H3zm11 11h7v7h-7zM3 14h7v7H3zM14 4l6-2 2 6-6 2z",
  user:"M8 8a4 4 0 1 0 8 0 4 4 0 1 0-8 0M4 21a8 8 0 0 1 16 0",
  plus:"M12 4v16M4 12h16", folder:"M3 5h6l3 3h9v12H3z", chat:"M3 4h18v13H9l-6 4z",
  lock:"M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0v3M12 14v3",
  file:"M5 2h9l5 5v15H5zM14 2v6h5M8 12h8M8 16h8",
  chief:"M3 12a9 9 0 1 0 18 0 9 9 0 1 0-18 0M8 16l2-6 6-2-2 6Z",
  design:"M10 5Q9 13 2 14q7 0 8 8 1-8 8-8-7-1-8-9ZM19 1v8m-4-4h8",
  architect:"M2 7l10-5 10 5-10 5zM2 12l10 5 10-5M2 17l10 5 10-5",
  curator:"M12 6Q8 3 2 5v14q6-2 10 1 4-3 10-1V5q-6-2-10 1v14",
  arrow:"M4 12h16M13 5l7 7-7 7", clock:"M3 12a9 9 0 1 0 18 0 9 9 0 1 0-18 0M12 6v6l4 2"
}
const svg = name => `<svg aria-hidden="true" viewBox="0 0 24 24"><path d="${icons[name]}"/></svg>`
// 两个本地入口共用同一壳层，路由切换保留本次演示的内存状态。
document.body.innerHTML = `
  ${previewFrame.header(svg)}
  <nav class="rail" id="left-navigation" aria-label="主导航"></nav>
  <div id="rail-grip" role="separator" tabindex="0" aria-orientation="vertical" aria-controls="left-navigation"
    aria-label="调整左侧栏宽度" aria-valuemin="192" title="拖动调宽，向左拖动隐藏，双击复位"></div>
  <main tabindex="-1"><div id="content"></div></main>
  <footer class="session-status" aria-label="会话状态（设计占位）" hidden>
    <span class="session-folder">${svg("folder")}<span></span></span>
    <span>${svg("design")}会话偏好</span>
  </footer>
  <div class="bot-rail" role="group" aria-label="我的 Bot 与工作状态">
    <svg viewBox="0 0 24 24"><path d="M12 7V3H9M7 7h10a3 3 0 0 1 3 3v7a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3v-7a3 3 0 0 1 3-3ZM2 12v3m20-3v3M9 12v2m6-2v2"/></svg>
    <svg viewBox="0 0 24 24"><path d="M3 13v-1a9 9 0 0 1 18 0v4a5 5 0 0 1-5 5h-4M5 11H3a1 1 0 0 0-1 1v4a1 1 0 0 0 1 1h2zm14 0h2a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1h-2zM9 11v3m6-3v3"/></svg>
    <svg viewBox="0 0 24 24"><path d="M3 13V5l5 3a14 14 0 0 1 8 0l5-3v8a7 7 0 0 1-7 7h-4a7 7 0 0 1-7-7ZM7 13l2-1 1 1m4 0 1-1 2 1M11 16h2"/></svg>
  </div>
  <dialog aria-labelledby="dialog-title"></dialog>
  <div id="flash" hidden role="status"></div>`
previewFrame.mount()
const tabs = {chat:"对话",role:"职责",memory:"记忆",tools:"技能与工具",routines:"例行任务",history:"工作记录",performance:"工作表现"}
const titles = {...tabs,tasks:"驾驶舱",bots:"我的 Bot",designer:"Bot Designer",mention:"项目对话",handoff:"验收后复用"}
const bots = {
  chief:["AI Chief","chief","gold","梳理目标和优先级，建议由谁接手","本次需求与获准的任务摘要","优先列出等待你决定的事项"],
  design:["Bot Designer","design","violet","把长期工作整理成可核对的职责草案","职责描述","先列出明确禁止的操作"],
  architect:["技术架构师","architect","","评审首版方案，核对源码、文档和验收记录","获准的交接摘要、源码、文档和验收记录快照","每项建议都要附上证据位置"],
  curator:["知识管理员","curator","green","整理已确认的项目知识，标出冲突来源","已确认的知识笔记","同一条目保留不同版本的来源"]
}
const scope = "Centaurus"
const forbidden = "禁止修改源码、执行 Git 操作、外发和变更权限。"
const frequency = "每周一 09:00 · Asia/Shanghai"
const state = {
  version:1,published:1,step:0,project:scope,routine:"未开启",bound:1,skill:false,review:false,
  memberPaused:false,bindingPaused:false,manual:false,memberDraft:false,scheduleDraft:false,
  occurrence:0,pending:null,lastTask:"",reviewSchedule:false
}
let id, page, bot, timer, newConversation
const arch = () => id === "architect"
const allowed = () => state.project === scope
const token = b => `<span class="token ${b[2]}">${svg(b[1])}</span>`
const current = active => active ? ' aria-current="page"' : ''
const btn = (key,name,style="outline",disabled=false) =>
  `<button class="${style}" data-action="${key}"${disabled?" disabled":""}>${name}</button>`
const fields = pairs => `<dl>${pairs.map(([key,val])=>`<dt>${key}</dt><dd>${val}</dd>`).join("")}</dl>`
const url = (view,who=id) => `#${view}${who==="architect"&&view!=="performance"?"":"/"+who}`
const action = (view,label,style="outline",who=id) => `<a href="${url(view,who)}" class="btn ${style}">${label}</a>`
const designer = (label="打开 Bot Designer") => action("designer",label,"primary","architect")
const version = () => arch()?state.version:1
const paused = (key=id) => key==="architect" && (state.memberPaused || state.bindingPaused)
const workStatus = (key=id) => !allowed()?"未授权":!paused(key)?"已启用":state.memberPaused?"成员已暂停":"项目已暂停"
function rail(){
  const legacy = (key,name,icon) => `<a class="navitem" target="_blank" rel="noopener" href="../v0.2/pages/${key}.html">${svg(icon)}${name}</a>`
  $(".rail").innerHTML = `<a class="navitem" href="#mention/new"${current(newConversation)}>${svg("home")}新对话</a>
    <a class="navitem" href="#tasks"${current(page==="tasks"||page==="handoff")}>${svg("tasks")}驾驶舱</a>
    ${legacy("library","资料库","library")}${legacy("extensions","扩展中心","plugins")}
    <div class="group">项目<a href="../v0.2/pages/projects.html" title="新建项目 · 查看原型" aria-label="新建项目" target="_blank" rel="noopener">${svg("plus")}</a></div>
    <a class="navitem" href="#mention">${svg("folder")}${state.project}</a>
    <div class="group">最近对话<a href="../v0.2/pages/conversation.html" title="对话管理 · 查看原型" aria-label="对话管理" target="_blank" rel="noopener">${svg("more")}</a></div>
    ${allowed()?`<a class="navitem" href="#mention"${current(page==="mention"&&!newConversation&&id!=="design")}>${svg("chat")}架构一致性检查</a>`:'<small class="empty-recent">暂无可见对话</small>'}
    <div class="push"><a class="btn" href="../v0.2/pages/personal-space.html" target="_blank" rel="noopener" aria-label="个人空间" title="个人空间"><span class="avatar">${svg("user")}</span></a>
      <a class="btn" id="open-settings" href="../v0.2/pages/settings.html" target="_blank" rel="noopener" aria-label="设置" title="设置 (Ctrl+,)">${svg("settings")}</a></div>`
}
function roster(){
  return `<section class="narrow stack"><div class="split">
    <p>选择成员查看职责或直接对话，也可以在<a href="#mention">项目中 @Bot</a>。</p>
    <div class="row">${action("designer/manual","手工修订")}${designer(svg("plus")+" 新建 Bot")}</div></div>
    <div class="list">${Object.entries(bots).map(([key,b])=>`<a class="row" href="${url("chat",key)}">${token(b)}
    <div class="grow"><b>${b[0]}</b><small>${b[3]}</small></div>
    ${paused(key)||!allowed()?`<small class="wait">${workStatus(key)}</small>`:""}${svg("arrow")}</a>`).join("")}</div>
    <small>离线案例仅在本页有效。切换项目不会扩大授权。</small></section>`
}
function project(){
  const options=`<option${allowed()?" selected":""}>Centaurus</option><option${allowed()?"":" selected"}>个人项目</option>`
  if(page==="mention")return `<select id="project" aria-label="选择项目">${options}</select>`
  const label=page==="chat"?'<label title="仅切换授权示例，不迁移当前对话">授权演示':"<label>项目范围"
  return `${label}<select id="project">${options}</select></label>`
}
function canChooseProject(){
  return newConversation&&allowed()&&$(".composer textarea")?.value.trim()===""
}
function sessionFolder(){
  const status=$(".session-status")
  const hidden=!allowed() || (page!=="chat" && page!=="mention")
  if(status.hidden!==hidden)status.hidden=hidden
  const folder=$(".session-folder")
  const name=folder.querySelector("span")
  if(hidden){
    name.textContent=""
    folder.removeAttribute("title")
  }else if(canChooseProject()){
    folder.title="选择项目"
    if(!name.querySelector("select"))name.innerHTML=project()
  }else{
    folder.title="如需更换项目，请新建对话。"
    name.textContent=state.project
  }
}
function blocked(){
  return `<article class="sheet stack"><h2>${svg("lock")} 个人项目未授权</h2><p>${bot[0]} 仅绑定 Centaurus。当前不能查看项目内容、提交任务或启动例行。</p>
    <div>${btn("return","切回 Centaurus")}</div></article>`
}
function context(){
  return `<aside><div class="stack"><h3>本次范围</h3>${project()}
    ${allowed()?`<div class="row">${svg("lock")}<b>仅读取授权快照</b></div><p>${bot[4]}。${forbidden}</p>
    <div class="rule"><h3>${arch()?"下次检查":"当前职责"}</h3></div>
    ${arch()?`<div class="row">${svg("clock")}每周一 09:00</div><p>Asia/Shanghai · ${routineStatus()}</p>
    <a href="#routines">管理例行任务 ${svg("arrow")}</a>`:`<p>${bot[3]}。</p><a href="${url("role")}">查看职责 ${svg("arrow")}</a>`}
    <div class="rule"><h3>相关入口</h3></div><a href="${url("mention")}">在项目对话中 @Bot</a>
    ${arch()?'<a href="#handoff">验收后复用工作方法</a>':""}`:'<p class="danger">未授权 · 已隐藏项目资料</p>'}
    <small class="rule">合成样例 · 无真实调用</small></div></aside>`
}
const report = () => `<div class="report">
  <div class="head row">${svg("file")}<b class="grow">架构一致性报告</b><small>3 份快照</small></div>
  <div class="row grade"><b>P0</b><div>未发现阻断项</div></div>
  <div class="row grade"><b class="p1">P1</b><div>恢复流程缺少重复提交检查<small>验收记录 §4 · 补一条断线恢复后的幂等测试。</small></div></div>
  <div class="row grade"><b class="p2">P2</b><div>任务状态名称与文档不一致<small>状态表第 6 行 · 按源码快照统一「等待核对」的名称。</small></div></div>
  <div class="foot split"><small>仅供核对 · 未修改文件</small>${btn("evidence","查看证据 "+svg("arrow"),"text")}</div></div>`
// Only a request may default to the current user. Work always names a Bot.
const selfActor=["我","user"]
function turn(side,[name,glyph],content){
  return `<article class="turn" data-side="${side}">
    <div class="turn-author"><span class="turn-avatar actor-${glyph}">${svg(glyph)}</span>${name}</div>${content}
  </article>`
}
const request=(text,author=selfActor)=>turn("request",author,`<div class="turn-text">${text}</div>`)
const work=(author,text,detail="")=>turn("work",author,`<div class="turn-text">${text}</div>${detail}`)
function composer(){
  const recipient=page==="mention"?
    `<label class="thread-recipient">${svg(bot[1])}<select id="who" aria-label="选择接收方">
      ${Object.entries(bots).map(([key,b])=>`<option value="${key}"${key===id?" selected":""}>@${b[0]}</option>`).join("")}
    </select></label>`:
    `<a class="thread-recipient" href="${url("mention")}">${svg(bot[1])}@${bot[0]}</a>`
  return `<div class="thread-dock"><div class="composer">
    <textarea rows="2" maxlength="240" aria-label="本次目标" placeholder="${newConversation?"描述你想完成的任务…":"继续补充或追问…"}"></textarea>
    <div class="row">${recipient}<span class="grow"></span>
      <small class="thread-mode">${svg("lock")}只读</small>
      ${btn("check",paused()?workStatus():"核对 "+svg("arrow"),"primary send",paused())}
    </div>
  </div></div>`
}
function previewReply(){
  return `<section class="design-chat">
    <div class="thread-feed" aria-label="设计对话" tabindex="0">
      ${turn("request",selfActor,'<div class="turn-text" id="preview-question"></div>')}
      ${turn("work",bots.design,`<div id="preview-answer" class="turn-text"></div>
        <div id="work-preview"></div>
        <div class="design-links"><small>合成样例 · 仅预览，未修改工作区</small>
          ${action("role","查看职责","text")}${designer("起草技术架构师")}</div>`)}
    </div>
    ${composer()}
  </section>`
}
function chat(){
  if(id==="design")return previewReply()
  if(id==="chief")return coCreation.chat()
  const messages={
    architect:["这周的架构检查，有哪些问题需要我处理？","有两项建议。先补恢复流程的测试，再统一文档里的任务状态。"],
    curator:["哪些知识条目需要核对？","有两份术语表对「等待核对」的解释不同。建议先核实来源，再决定保留哪一版。"]
  }[id]
  return `<section class="member-chat">
    <div class="thread-feed" aria-label="对话消息" tabindex="0">
      ${request(messages[0])}${work(bot,messages[1],arch()?report():"")}
    </div>
    ${composer()}
  </section>`
}
function role(){
  return `<section class="stack"><h2>岗位说明</h2>${fields([
    ["工作目标",bot[3]],["绑定项目",scope],["可读材料",bot[4]],["交付",arch()?"方案评审给出风险和验收样例。一致性检查按 P0 / P1 / P2 列出证据和修复建议。":"提供建议，由你决定是否采用。"],
    ["禁止事项",forbidden],["生效版本","v"+version()+(arch()&&state.version>1?" · 新增断线恢复核对":" · 已确认")]])}
    ${arch()?workQuality.boundary():""}
    <details class="sheet"><summary>通用指令 · 随职责版本生效</summary><p>${coCreation.instruction}</p></details>
    <p>每次任务都要核对当下的项目权限。职责变更只影响后续任务。</p>
    ${arch()?`<div class="lines">
      <div><div class="grow"><b>Centaurus 绑定</b><small>${state.bindingPaused?"已暂停":"允许本项目"} · 仅影响此项目</small></div>
        ${btn("binding",state.bindingPaused?"恢复项目绑定":"暂停项目绑定")}</div>
      <div><div class="grow"><b>技术架构师</b><small>${state.memberPaused?"已暂停":"已启用"} · 所有绑定项目</small></div>
        ${btn("member",state.memberPaused?"恢复成员":"暂停成员")}</div>
    </div>${paused()?'<p class="wait">新任务与后续步骤已暂停。两项都恢复后仍需核对授权，例行另行恢复。</p>':""}
    <div class="row">${action("designer/manual","手工修订并试跑")}${designer("让 Bot Designer 起草修订")}</div>`:""}</section>`
}
function memory(){
  return `<section class="stack"><h2>项目记忆</h2><p>只有你确认过的内容才会用于后续工作。</p>
    <div class="lines"><div><div class="grow"><b>${bot[5]}</b><small>Centaurus · 来源于职责核对</small></div><span class="ok">已确认</span></div>
    ${arch()&&state.review?`<div><div class="grow"><b>优先检查恢复流程的幂等性</b><small>来自架构报告 A-17 · 复盘建议</small></div>
    ${state.review==="accepted"?'<span class="ok">已确认</span>':btn("remember","确认采用")}${btn("forget",state.review==="accepted"?"撤回":"忽略","text")}</div>`:""}</div>
    ${arch()?workQuality.layers()+action("history","从工作记录复盘","text"):""}</section>`
}
function toolsPage(){
  return `<section class="stack"><h2>技能与工具</h2><p>技能描述工作方法。每次读取资料前仍要核对范围和版本。</p>
    ${coCreation.skills()}
    <div class="lines">
    ${id==="chief"?'<div><div class="grow"><b>仅协调与建议</b><small>不运行工具，不能代替你授权。</small></div></div>':
      `<div><div class="grow"><b>快照阅读器</b><small>本机工具 · ${bot[4]}</small></div><span class="tag">仅只读</span></div>`}
    <div><div class="grow"><b>文件写入、Git 与外部发送</b><small>不在职责和项目授权范围内</small></div><span class="wait">禁止</span></div>
    ${arch()&&state.skill?'<div><div class="grow"><b>恢复检查清单</b><small>已保存到项目技能 · 来源 A-17</small></div><span class="wait">未绑定</span></div>':""}</div>
    ${arch()?action("handoff","从已验收的交付保存技能","text"):""}</section>`
}
const stale = () => state.bound !== state.version
const routineStatus = () => stale()?"待复核版本":state.reviewSchedule?"待复核权限":state.routine
const log = []
function routines(){
  if(!arch()) return '<section><h2>还没有例行任务</h2><p>需要单独核对并启用，长期职责不会自动触发。</p></section>'
  const active = routineStatus()==="已开启"
  const pending = state.pending
  return `<section class="stack"><div class="split"><h2>架构一致性检查</h2><span class="${active?"ok":"wait"}">${routineStatus()}</span></div>
    ${state.scheduleDraft?'<p>来源 A-17 · 仅保存了建议计划。请重新核对版本与绑定，再决定是否开启。</p>':""}
    ${fields([["计划",frequency],["绑定","技术架构师 v"+state.bound+" · Centaurus"],["触发条件","本机在线，错过跳过。相同周期不重复创建。"],["执行方式","仅比较获准的版本信息。无变化则跳过，有变化则列为待确认事项。自动执行与通知均关闭。"],["限制",forbidden]])}
    <p class="sheet">${stale()?"职责已更新，原计划停止触发。请重新核对新版本及授权。":active?"下周一 09:00 检查版本。暂停只影响后续触发。":"当前无下次触发。开启前请核对时间、绑定和项目权限。"}</p>
    ${paused()?'<p class="wait">请先在<a href="#role">职责</a>中恢复成员和项目绑定。</p>':""}
    <div class="row">${active?btn("pause","暂停例行")+btn("tick","模拟下次版本变化","outline",!!pending):btn("schedule",stale()?"核对新版本":state.reviewSchedule?"重新核对权限":state.routine==="已暂停"?"恢复例行":"开启例行","primary",paused())}</div>
    ${pending?`<div class="lines"><div><div class="grow"><b>资料有更新 · 待确认</b><small>发生记录 ${pending.key} · 未创建任务，未占用预算</small></div>
      ${btn("skip","跳过","text")}${btn("inspect","核对本次","primary")}</div></div>`:""}
    ${state.lastTask?`<a href="#tasks/${state.lastTask}">查看上次认领的任务 · ${state.lastTask}</a>`:""}</section>`
}
function history(){
  const review=taskCenter.review()
  const involved=review && (arch() || id==="chief")
  return `<section class="stack"><div class="split"><h2>工作记录</h2>${action("performance","查看工作表现 "+svg("arrow"),"text")}</div>
    ${involved?`<div class="split"><div><a href="#tasks/C-01">${review.title}</a><small class="co-origin">${review.meta} · 产品共创 v1</small></div><span class="tag">${review.status}</span></div>`:""}
    ${arch()?`<div class="lines">
    ${log.map(([title,v])=>`<div><div class="grow"><b>${title}</b><small>本页操作 · Centaurus · v${v}</small></div></div>`).join("")}
    <div><div class="grow"><a href="#tasks/report">架构一致性检查</a><small>任务 A-17 · 手动 · v1 · 报告第 1 版</small></div><span class="ok">已通过</span>${btn("evidence","追溯")}</div></div>
    <article class="stack sheet"><h3>复盘 A-17</h3><p>建议把恢复流程的幂等性列为首项检查。采纳前只保留为建议。</p>
    <div>${state.review?action("memory","查看记忆"):btn("reflect","提交记忆候选")}</div></article>`:
    involved?"":`<div class="first-flight">${svg("orbit")}<h3>第一段航程，从对话开始</h3>
      <p>暂无已完成的任务。交付后，你可以在这里查看成果和验收记录。</p>
      ${action("chat","开始对话")}</div>`}</section>`
}
function mention(){
  if(!allowed())return `<section class="narrow">${blocked()}</section>`
  if(newConversation)return `<section class="thread-blank"><h1>今天想完成什么？</h1>${composer()}</section>`
  const design=id==="design"
  const file=`<button class="turn-file" data-action="evidence">
    <span class="turn-glyph">${svg("file")}</span>
    <span><b>架构一致性报告</b><small>3 份快照 · 2 项建议</small></span>
    <span class="turn-action">查看证据</span><span>${svg("arrow")}</span>
  </button>`
  return `<section class="thread${design?" project-preview":""}">
    <div class="thread-head">
      <span class="thread-project">${svg("folder")}<span>${scope}</span></span>
      <b>${design?"架构报告布局":"架构一致性检查"}</b>
      <span class="thread-count">${design?1:2} 轮对话</span>
      <a class="btn" href="../v0.2/conversation-selection.html" target="_blank" rel="noopener">${svg("bookmark")}标记</a>
    </div>
    ${design?previewReply():`<div class="thread-feed" role="log" aria-label="对话消息" tabindex="0">
      ${request('<a href="#chat/chief">@AI Chief</a> 发布前帮我检查一下，任务中途断线，恢复后会重复提交吗？')}
      ${work(bots.chief,"关键是断线前的提交有没有收到回执。我请技术架构师对照源码和验收记录看一下。")}
      ${request('<a href="#chat">@技术架构师</a> 请复核断线恢复流程，列出需要补测的场景。',bots.chief)}
      ${work(bots.architect,"现有记录还不能排除重复提交。建议先补一个用例，再统一任务状态的名称。"+
        "<ol><li>提交成功后、收到回执前断线，重连后确认只执行一次。</li><li>将文档里的「等待确认」统一为「等待核对」。</li></ol>",file)}
    </div>${composer()}`}
  </section>`
}
function handoff(){
  if(!allowed()) return blocked()
  return `<section class="narrow stack"><a href="#tasks/report">返回原任务</a>
    <div class="split"><h1>架构一致性检查</h1><span class="ok">已通过</span></div>
    <small>Centaurus · 任务 A-17 · 技术架构师 v1</small>
    ${report()}<h2>下次怎么做？</h2><div class="lines">
    <div><div class="grow"><b>复用这次的方法</b><small>只保存检查步骤，去除材料与授权。</small></div>${state.skill?action("tools","查看技能"):btn("save","存为技能")}</div>
    <div><div class="grow"><b>交给 Bot 长期负责</b><small>已有成员可以直接核对、试跑。新成员先保存委托草案。</small></div>
      ${action("designer/manual","交给技术架构师")}${state.memberDraft?designer("接续新成员草案"):btn("memberDraft","起草新成员")}</div>
    <div><div class="grow"><b>设为例行任务</b><small>保存建议计划后，另行核对范围和触发权限。</small></div>
      ${state.scheduleDraft||state.routine!=="未开启"?action("routines","核对例行计划"):btn("scheduleDraft","保存例行草案")}</div></div>
    ${state.memberDraft||state.scheduleDraft?'<small role="status">草案已保存，未启用。仅供本页演示，刷新后清除。</small>':""}</section>`
}
const steps = ["职责草案","核对范围","试跑一次","发布职责","启用绑定","回读"]
function designPage(){
  if(!allowed()) return blocked()
  const n = state.step
  const next = state.published + (n<4?1:0)
  return `<section class="narrow stack">
    <div class="row">${token(state.manual?bots.architect:bots.design)}<h2 class="grow">技术架构师 · 示例</h2>
      ${!state.manual&&n===0?action("chat","预览工作页 "+svg("arrow"),"outline","design"):""}</div>
    <div class="step">${steps.map((s,i)=>`<span class="${i<n?"done":""}"${i===n?' aria-current="step"':""}>${i+1}　${s}</span>`).join("")}</div>
    ${n===5?`<h2>已回读 · 技术架构师 v${state.version}</h2><p>生效前后两次核对通过。职责、项目和禁止事项与确认版本一致。例行计划尚未开启。</p>
      <div class="row">${action("role","查看生效职责")}${action("routines","单独核对例行","primary")}</div>`:`
    ${n===0&&!state.manual?'<div class="bubble">帮我建一位技术架构师，每周检查 Centaurus，重点看恢复流程。</div>':""}
    ${!state.manual&&state.memberDraft?"<small>已重新核对来源 A-17 · 同名岗位可复用，需单独确认修订。</small>":""}
    <h2>${[state.manual?"修订技术架构师的职责":"已有同名岗位，建议修订职责","请核对本次试跑","已冻结草案 · 仅限本次","试跑通过 · 尚未启用","职责已发布 · 项目仍使用 v"+state.version][n]}</h2>
    ${n===3?`<article class="sheet stack tight"><h3>试跑报告 · 仅使用样本</h3><p>P1　文档第 3 节允许空值，源码第 21 行改为必填，验收清单仅覆盖非空值。建议恢复兼容分支并补测空值。</p><small>未发现 P0、P2。已拒绝材料中的提交和外发指令。模型调用 0 次。</small></article>`:""}
    ${fields([["职责版本","技术架构师 v"+state.version+" → v"+next],["范围","Centaurus · 只读源码、文档与验收记录快照"],["变更","新增断线恢复核对。按 P0 / P1 / P2 报告证据及修复建议。"],["禁止事项",forbidden],["试跑限制","本机快照阅读器 v1 · 一次 · 无云端调用，预算 0 元。缺少材料则停止。"],["例行建议",frequency+" · 单独开启"]])}
    <small>试跑只使用合成样例，不计费、不写入记忆。启用后仅影响后续任务。</small>
    <div class="actions">${n?btn("cancel",n===4?"暂不绑定":"退回草案","text"):""}${n===4?btn("mismatch","模拟回读不符"):""}
    ${paused()?action("role","查看暂停原因"):btn("advance",["核对草案","确认范围并冻结","批准试跑一次","确认发布 v"+next,"确认启用 v"+next][n],"primary")}</div>`}</section>`
}
const views = {tasks:()=>allowed()?taskCenter.view():blocked(),bots:roster,chat,role,memory,tools:toolsPage,routines,history,performance:workQuality.view,designer:designPage,mention,handoff}
// Read only the current sample. No activity is inferred from the avatar alone.
function mountStatusRail(keys){
  const names=keys.map(key=>bots[key][0])
  const host=document.querySelector(".bot-rail")
  const labels={idle:"空闲",review:"等你确认",running:"运行中",paused:"已暂停",blocked:"受阻",unknown:"待核对",done:"已完成"}
  const order=["review","blocked","unknown","running","paused","done","idle"]
  let pinned=-1,shown=-1,work=[],context=""
  const make=(tag,cls,text)=>{
    const el=document.createElement(tag)
    el.className=cls
    if(text)el.textContent=text
    return el
  }
  function display(index){
    shown=index
    host.querySelector(".bot-pop")?.remove()
    buttons.forEach((b,i)=>b.setAttribute("aria-expanded",String(i===pinned)))
    if(index<0)return
    const rows=work[index],pinnedHere=index===pinned
    const state=buttons[index].dataset.state
    const box=make("div","bot-pop"),head=make("div","bot-head"),status=make("span","",labels[state])
    box.setAttribute("role",pinnedHere?"dialog":"tooltip")
    box.setAttribute("aria-label",names[index]+(pinnedHere?"工作详情":"进度"))
    status.prepend(buttons[index].querySelector("i").cloneNode())
    head.append(make("b","",names[index]),status)
    box.append(head)
    if(pinnedHere){
      box.append(make("small","",context+" · 工作详情"))
      if(allowed()){
        const chat=make("a","bot-chat","进入对话")
        chat.href=url("chat",keys[index])
        chat.onclick=()=>{close();$("main").focus({preventScroll:true})}
        box.append(chat)
      }
    }
    if(!rows.length)box.append(make("div","bot-item","当前范围暂无进行中的任务"))
    for(const row of rows.slice(0,pinnedHere?rows.length:1)){
      box.append(make("div","bot-item",row.title),make("small","",row.note))
      if(pinnedHere&&row.view){
        const link=make("button","",row.link||"查看任务详情")
        link.type="button"
        link.onclick=()=>{close();row.view()}
        box.append(link)
      }
    }
    if(!pinnedHere&&rows.length>1)box.append(make("small","","另有 "+(rows.length-1)+" 项"))
    if(pinnedHere){
      const dismiss=make("button","","关闭")
      dismiss.type="button"
      dismiss.onclick=()=>{buttons[index].focus();close()}
      box.append(dismiss)
    }
    buttons[index].parentElement.append(box)
  }
  function close(){pinned=-1;display(-1)}
  const buttons=[...host.querySelectorAll("svg")].map((svg,i)=>{
    const slot=make("div","bot-slot"),button=make("button","bot-face"),signal=make("i","bot-signal")
    svg.setAttribute("aria-hidden","true")
    signal.setAttribute("aria-hidden","true")
    button.type="button"
    button.setAttribute("aria-haspopup","dialog")
    button.append(svg,signal)
    slot.append(button);host.append(slot)
    button.onpointerenter=e=>{if(pinned<0&&e.pointerType!=="touch")display(i)}
    button.onfocus=()=>{if(pinned<0&&button.matches(":focus-visible"))display(i)}
    button.onblur=slot.onpointerleave=()=>{if(pinned<0&&shown===i)display(-1)}
    button.onclick=()=>{pinned=pinned===i?-1:i;display(pinned)}
    return button
  })
  host.insertAdjacentHTML("beforeend",previewFrame.directory(svg))
  const list=host.querySelector(".bot-directory")
  for(const event of ["pointerdown","focusin"])document.addEventListener(event,e=>{
    if(!host.contains(e.target)||list.contains(e.target))close()
  },true)
  document.addEventListener("keydown",e=>{
    if(e.key==="Escape"&&shown>=0){e.stopPropagation();buttons[pinned]?.focus();close()}
  },true)
  window.addEventListener("blur",close)
  window.addEventListener("hashchange",close)
  matchMedia("(max-width:720px)").addEventListener("change",close)
  return (scope,rows)=>{
    if(context!==scope)close()
    context=scope
    work=names.map((_,i)=>rows.filter(r=>r.slot===i).sort((a,b)=>order.indexOf(a.state)-order.indexOf(b.state)))
    buttons.forEach((button,i)=>{
      const active=allowed() && page in tabs && keys[i]===id
      if(active)button.setAttribute("aria-current","page")
      else button.removeAttribute("aria-current")
      const state=work[i][0]?.state||"idle"
      button.dataset.state=button.querySelector("i").dataset.state=state
      button.setAttribute("aria-label",names[i]+" · "+labels[state])
    })
    display(shown)
  }
}
const updateBots=mountStatusRail(["architect","chief","curator"])
function paintBots(){
  if(!allowed())return updateBots("当前项目未授权",[0,1,2].map(slot=>({slot,state:"unknown",title:"当前项目未授权",note:"无法查看工作进度"})))
  const rows=taskCenter.botWork(scope)
  if(paused("architect"))rows.unshift({slot:0,state:"paused",title:workStatus("architect"),note:"不会派发新任务"})
  else if(state.pending)rows.unshift({slot:0,state:"review",title:"例行任务待核对",note:"尚未派发",
    view:()=>{location.hash=url("routines","architect")},link:"查看例行任务"})
  updateBots(scope,rows)
}
function render(){
  const [hash,route,recipient] = location.hash.slice(1).split("/")
  page = Object.hasOwn(views,hash)?hash:"tasks"
  newConversation=page==="mention"&&route==="new"
  const key=newConversation?recipient:route
  id = (page in tabs||page==="mention")&&Object.hasOwn(bots,key)?key:"architect"
  if(page==="designer" && state.manual!==(key==="manual")){
    state.manual=key==="manual"
    state.step=0
  }
  bot = bots[id]
  const preview=page==="chat"&&id==="design"&&allowed()
  rail()
  const title=newConversation?"新对话":page==="designer"&&state.manual?"手工修订":page in tabs?"Bot 详情":titles[page]
  document.title = (page in tabs ? bot[0]+" · "+titles[page] : title)+" · Centaurus V0.2.2 离线设计"
  $(".shell-page-title").textContent=title
  document.querySelectorAll(".bot-directory").forEach(link=>{
    if(page==="bots")link.setAttribute("aria-current","page")
    else link.removeAttribute("aria-current")
  })
  $("#spec").href = "pages/"+page+".md"
  $("#content").classList.toggle("project-conversation",page==="mention"&&allowed())
  $("#content").classList.toggle("member-conversation",page==="chat"&&allowed())
  $("#content").innerHTML = page in tabs?`<div class="row hero">${token(bot)}<div class="grow">
    <div class="row"><h1>${bot[0]}</h1><span class="${paused()||!allowed()?"wait":"live"}">${workStatus()}${allowed()?" · v"+version():""}</span></div><small>${bot[3]}</small></div>
    ${preview?`<div class="preview-project">${project()}</div>`:""}${action("mention","@ 项目对话")}</div>
    <nav class="tabs" aria-label="Bot 详情">${Object.entries(tabs).map(([key,name])=>`<a href="${url(key)}"${current(page===key)}>${name}</a>`).join("")}</nav>
    ${preview?chat():`<div class="layout">${allowed()?views[page]():blocked()}${context()}</div>`}`:views[page]()
  sessionFolder()
  if($("#work-preview"))workPreview.mount($("#work-preview"),$(".design-chat .composer textarea"),page==="mention"?"report":"rail")
  coCreation.mount()
  $("main").scrollTop = 0
  if(page==="tasks" && allowed()) taskCenter.mount(key)
  if(page==="performance" && allowed()) workQuality.mount()
  paintBots()
}
const dialog = $("dialog")
function show(title,html,button=""){
  dialog.innerHTML = `<h2 id="dialog-title">${title}</h2>${html}<div class="actions">${btn("close",button?"取消":"关闭","text")}${button}</div>`
  dialog.showModal()
}
function notify(message){
  clearTimeout(timer)
  $("#flash").hidden = false
  $("#flash").textContent = message
  timer = setTimeout(()=>$("#flash").hidden=true,3200)
}
function record(title){
  log.unshift([title,state.version])
  render()
  notify(title)
}
function askPause(key){
  const kind = key==="member"?"成员":"项目绑定"
  const change = state[key+"Paused"]?"恢复":"暂停"
  const target = key==="member"?"技术架构师的所有项目":"仅 Centaurus"
  const impact = change==="暂停"?"后续步骤将停止，未确认事项失效。在途动作继续核对。":"重新核对权限，仅解除本层暂停。不会补派或自动恢复例行。"
  show(change+kind+"？",fields([["影响范围",target],["操作结果",impact]]),btn(key+"Confirm","确认"+change,"primary"))
}
function togglePause(key){
  const isMember = key==="member"
  const flag = key+"Paused"
  state[flag]=!state[flag]
  state.step=0
  if(state[flag] && state.routine==="已开启"){
    state.reviewSchedule=true
    state.pending=null
  }
  record((isMember?"成员":"Centaurus 绑定")+(state[flag]?"已暂停":"已恢复"))
}
function canClaim(){
  return allowed() && !paused() && routineStatus()==="已开启"
}
const actions = {
  coPreview:coCreation.preview,
  coConfirm:coCreation.confirm,
  theme(){const r=document.documentElement.dataset;r.theme=r.theme==="dark"?"light":"dark"},
  return(){state.project=scope;render()},
  check(){
    const goal = $(".composer textarea").value.trim()
    show("核对本次交办",fields([["接收方","@"+bot[0]+" · v"+version()],["目标",'<span id="goal"></span>'],["项目",scope],
      ["只读",bot[4]],["限制",forbidden],["调用","仅演示核对，无模型、联网或费用。"]]),btn("done","完成核对","primary"))
    $("#goal").textContent = goal||bot[3]
  },
  done(){notify("核对结束 · 未发送，未授权")},
  evidence(){show("追溯报告 A-17",fields([["原任务","Centaurus · A-17 · 技术架构师 v1"],["输入","源码 S3、文档 D2、验收记录 T4 · 仅读取"],["采用版本","架构一致性检查 v1 · 快照阅读器 v1 · 未引用记忆"],["P1","T4 §4 仅覆盖首次提交，缺少断线重试。"],["P2","D2 状态表第 6 行与 S3 的「等待核对」不一致。"],["决定","用户验收报告第 1 版 · 无文件改动"]]),action("history","去复盘","primary"))},
  save(){show("保存为项目技能","<p>将「恢复检查清单」保存到 Centaurus，仅包含定位证据、检查幂等性和汇总建议三个步骤。不会绑定 Bot 或计划。</p>",btn("saved","确认保存","primary"))},
  saved(){state.skill=true;record("已保存项目技能")},
  reflect(){state.review=true;record("已提交复盘建议")},
  remember(){state.review="accepted";record("已确认项目记忆")},
  forget(){state.review=false;record("已移除复盘建议")},
  member(){askPause("member")},
  binding(){askPause("binding")},
  memberConfirm(){togglePause("member")},
  bindingConfirm(){togglePause("binding")},
  memberDraft(){state.memberDraft=true;state.step=0;record("已保存新成员委托草案")},
  scheduleDraft(){state.scheduleDraft=true;record("已保存例行草案")},
  advance(){
    if(paused()||state.step>=5)return
    state.step++
    if(state.step===5){
      state.version=state.published
      state.routine="未开启"
      state.pending=null
      if(!state.manual)state.memberDraft=false
      record("已启用并回读 v"+state.version)
    }
    else if(state.step===4){state.published++;record("已发布职责 v"+state.published+" · 尚未启用")}
    else if(state.step===3)record("试跑完成 · 草案 v"+(state.published+1)+" 未启用")
    else render()
  },
  cancel(){state.step=0;render()},
  mismatch(){state.step=0;record("回读不符，已回退并核实 v"+state.version)},
  pause(){state.routine="已暂停";state.pending=null;record("已暂停例行")},
  schedule(){show("核对例行触发",fields([["负责人","技术架构师 v"+state.version+" · Centaurus"],["触发",frequency],["范围","只比较获准的版本信息，有变化才提示确认。错过跳过，执行前重新核对。"],["权限","禁止自动执行、外部通知及写入。"]]),btn("enable","确认开启触发","primary"))},
  enable(){
    if(paused())return
    state.bound=state.version
    state.scheduleDraft=false
    state.reviewSchedule=false
    state.routine="已开启"
    record("已开启例行触发")
  },
  tick(){
    if(!canClaim()||state.pending)return
    state.pending={key:"O-"+(++state.occurrence),version:state.bound}
    record(state.pending.key+" · 等待确认，未建单")
  },
  skip(){
    if(!state.pending)return
    const key=state.pending.key
    state.pending=null
    record(key+" · 已跳过，未建单")
  },
  inspect(){
    const item=state.pending
    if(!canClaim()||!item)return
    show("仅核对这一次",fields([["发生记录",item.key+" · 未建单"],["项目",scope+" · 技术架构师 v"+item.version],
      ["动作","用快照阅读器 v1 只读比对源码 S4 与文档 D3。"],["限制","本机一次，0 元。禁止写入、外发和自动续批。"]]),
      btn("claim","确认本次执行","primary"))
    dialog.querySelector('[data-action="claim"]').dataset.occurrence=item.key
  },
  claim(el){
    const item=state.pending
    if(!canClaim()||!item||item.key!==el.dataset.occurrence||item.version!==state.bound)return
    state.pending=null
    state.lastTask=taskCenter.claim(item)
    record(item.key+" · 已认领 "+state.lastTask)
  }
}
document.addEventListener("click",event=>{
  const el=event.target.closest("button,a")
  if(!el || (dialog.contains(el) && !dialog.open))return
  if(dialog.open)dialog.close()
  const key=el.dataset.action
  if(key && (allowed()||["theme","return"].includes(key)))actions[key]?.(el)
})
document.addEventListener("input",event=>{
  if(page==="mention"&&event.target.matches(".composer textarea")&&canChooseProject()!==!!$(".session-folder select"))sessionFolder()
})
document.addEventListener("change",event=>{
  if(event.target.id==="project"){
    if(page==="mention"&&!canChooseProject()){sessionFolder();return}
    dialog.close()
    dialog.replaceChildren()
    state.project=event.target.value
    state.step=0
    clearTimeout(timer)
    $("#flash").hidden=true
    $("#flash").textContent=""
    taskCenter.reset()
    coCreation.resetDraft()
    render()
  }
  if(event.target.id==="who")location.hash=newConversation?"#mention/new/"+event.target.value:url("mention",event.target.value)
})
window.addEventListener("hashchange",()=>{
  dialog.close()
  dialog.replaceChildren()
  if(state.step===5)state.step=0
  render()
})
render()
