"use strict"

// This walkthrough uses fixed examples. Real history and permissions stay in the Runtime.
function historyPreview(t) {
  const el = id => document.getElementById(id)
  const draft = el("draft"), scope = el("history-scope"), picker = el("history-picker")
  const trigger = el("pick-history"), sources = el("history-sources"), origin = el("history-origin")
  const status = el("history-state"), examples = document.querySelectorAll("[data-example]")
  const questions = {
    project: "上次定的顶栏高度是多少？",
    thread: "把上一条缩短一半。",
    choice: "继续昨天的方案。",
    legacy: "旧版的窗口布局是怎样的？"
  }
  const rows = [
    {session:1, title:"顶栏调整", role:"humanRole", text:"保留 Windows 的三个窗口按钮，把顶栏稍微缩小。"},
    {session:1, title:"顶栏调整", role:"replyRole", text:"顶栏从 46 px 调整到 40 px，三个系统按钮与顶栏同高。"},
    {session:2, title:"侧栏方案", role:"replyRole", text:"侧栏收起后，内容区贴齐窗口左边。"},
    {session:3, title:"发布通知", role:"humanRole", text:"写一条界面更新通知。", current:true},
    {session:3, title:"发布通知", role:"replyRole", text:"新版顶栏更紧凑。切换项目时，你可以同时展开多个目录，快速找回之前的工作。", current:true},
    {session:4, title:"旧版布局", role:"replyRole", text:"当时的搜索框位于窗口顶部中央，标题显示在正文内。", local:true}
  ]
  let active = false, scene = "project", personalDraft = "", exampleDraft = questions.project
  const included = new Set(), excluded = new Set()
  let skip = false
  const node = (tag, text) => {
    const n = document.createElement(tag)
    n.textContent = text
    return n
  }
  function button(label, act) {
    const b = node("button",t(label))
    b.onclick = act
    return b
  }
  function showSource(row) {
    el("history-title").textContent = row.title
    const body = origin.lastElementChild
    body.replaceChildren()
    for (const item of rows.filter(r=>r.session===row.session)) {
      const role = node("b",t(item.role))
      role.lang = document.documentElement.lang
      const turn = node("p",item.text)
      if (row===item) turn.className = "highlight"
      body.append(role,turn)
    }
    origin.showModal()
  }
  origin.querySelector("button").onclick = () => origin.close()
  function togglePicker(open) {
    picker.hidden = !open
    trigger.setAttribute("aria-expanded",String(open))
  }
  function card(row, select) {
    const item = node("div","")
    item.className = "history-row"
    const name = node("span",row.title)
    name.lang = "zh-CN"
    const info = node("div","")
    info.className = "history-line"
    const identity = node("b","")
    identity.append(name," · ",t(row.role))
    const actions = node("div","")
    actions.append(button("seeSource",()=>showSource(row)))
    if (!row.local) {
      actions.append(button(select?"addOnce":"dropSource",()=>{
        if (select) {
          included.add(row)
          excluded.delete(row)
          sources.open = true
        } else {
          included.delete(row)
          excluded.add(row)
        }
        togglePicker(false)
        render()
        if (sources.hidden) trigger.focus()
        else sources.querySelector("summary").focus()
      }))
    }
    info.append(identity,actions)
    const content = node("p",row.local?t("localRecord"):row.text)
    if (!row.local) content.lang = "zh-CN"
    item.append(info,content)
    return item
  }
  function render() {
    if (!active) return
    const input = draft.value.trim()
    const project = scope.value==="project"
    const auto = !skip && scope.value!=="off" && input
    const chosen = [...included]
    const suggestions = []
    status.replaceChildren()
    if (auto) {
      if (/上一条|改短/.test(input)) {
        if (scene==="thread") chosen.push(rows[3],rows[4])
        else if (!included.size) status.textContent = t("noPrevious")
      } else if (project && /旧版/.test(input)) suggestions.push(rows[5])
      else if (project && !included.size && /顶栏/.test(input)) chosen.push(rows[0],rows[1])
      else if (project && !included.size && /侧栏/.test(input)) chosen.push(rows[2])
      else if (project && /方案/.test(input) && !included.size) {
        status.textContent = t("historyPick")
        suggestions.push(rows[1],rows[2])
      }
    }
    if (skip && !included.size) status.textContent = t("historyOff")
    const current = [...new Set(chosen)].filter(r=>!excluded.has(r))
    const candidates = rows.filter(r=>(!r.current || scene==="thread") && !current.includes(r))
    picker.replaceChildren(...candidates.map(r=>card(r,true)))
    if (picker.hidden) status.append(...suggestions.map(r=>card(r,true)))
    sources.hidden = !current.length
    sources.querySelector("summary").textContent = t("historyCount")
      .replace("{n}",current.length).replace("{c}",new Set(current.map(r=>r.session)).size)
    el("history-list").replaceChildren(...current.map(r=>card(r,false)))
  }
  function resetSelection() {
    skip = false
    included.clear()
    togglePicker(false)
    sources.open = true
    render()
  }
  for (const control of examples) control.onclick = () => {
    scene = control.dataset.example
    excluded.clear()
    draft.value = questions[scene]
    scope.value = scene==="thread"?"thread":"project"
    resetSelection()
    translate()
  }
  draft.addEventListener("input",render)
  scope.onchange = resetSelection
  trigger.onclick = () => {togglePicker(picker.hidden);render()}
  el("skip-history").onclick = () => {
    skip = true
    included.clear()
    togglePicker(false)
    render()
    draft.focus()
  }
  el("chat").addEventListener("keydown",e=>{
    if (e.key!=="Escape" || origin.open) return
    if (!picker.hidden) {togglePicker(false);render();trigger.focus()}
    else if (!sources.hidden && sources.open) {sources.open=false;sources.querySelector("summary").focus()}
  })
  function translate() {
    for (const b of examples) b.setAttribute("aria-pressed",String(b.dataset.example===scene))
    render()
  }
  function navigate(page,mode) {
    const show = page==="chat" && mode==="history"
    if (active===show) return
    if (origin.open) origin.close()
    if (show) {personalDraft=draft.value;draft.value=exampleDraft}
    else {exampleDraft=draft.value;draft.value=personalDraft}
    active = show
    el("chat").classList.toggle("history-demo",active)
    el("history-examples").hidden = el("history-reference").hidden = !active
    el("try-history").hidden = active
    translate()
  }
  scope.value = "project"
  return {translate,navigate}
}
