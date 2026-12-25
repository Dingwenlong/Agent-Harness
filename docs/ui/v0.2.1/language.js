"use strict"
// 供标题栏、导航和复用的 V0.2.2 启航动画使用。
const icons = {
  arrow: "M4 12h16M13 5l7 7-7 7",
  globe: "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M2 12h20M12 2c-6 5-6 15 0 20 6-5 6-15 0-20Z",
  chat: "M14 5H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-8 M9 12l10-10 3 3-10 10-4 1z",
  cockpit: "M4 19a10 10 0 1 1 16 0H4Z M5.5 13H7m10 0h1.5M7.4 8.4l1 1M12 6.5V8m0 6.5 4.8-6M13.5 14.5a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0Z",
  palette: "M12 2a10 10 0 1 0 0 20c4 0 0-6 4-6 4 0 6-1 6-5a10 10 0 0 0-10-9ZM7 11h.5M11 7h.5M16 9h.5M8 16h.5",
  settings: "M9 4l1-2h4l1 2 3 2h2l2 4-2 2 2 2-2 4h-2l-3 2-1 2h-4l-1-2-3-2H4l-2-4 2-2-2-2 2-4h2ZM16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0",
  file: "M5 2h9l5 5v15H5zM14 2v6h5M8 12h8M8 16h8",
  help: "M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M9 9c.3-4 6-4 6 0 0 2-3 2-3 5M12 17v.3",
  type: "M4 8V4h16v4M12 4v16M8 20h8",
  play: "M6 4v16l13-8Z"
}
const svg = name => '<svg aria-hidden="true" viewBox="0 0 24 24"><path d="'+icons[name]+'"/></svg>'

document.addEventListener("DOMContentLoaded", () => {
  const find = selector => document.querySelector(selector)
  const all = selector => document.querySelectorAll(selector)
  const chooser = find("#language")
  const quick = find("#quick-language")
  quick.replaceChildren(...Array.from(chooser.options,option=>option.cloneNode(true)))
  const key = "centaurus.prototype.v0.2.1.uiLocale"
  const root = document.documentElement
  const systemDark = matchMedia("(prefers-color-scheme: dark)")
  const checks = find("#checks")
  const fault = find("#sample-fault")
  const review = find("#sample-review")
  const copy = find("#sample-copy")
  const confirmSample = find("#sample-confirm")
  const cancelSample = find("#sample-cancel")
  const openSample = find("#sample-open")
  const valid = value => typeof value === "string" && value.trim() ? value : undefined
  const localized = id => {
    const simulated = checks.open && id === "chat" ? fault.value : "none"
    const row = simulated === "missing" ? undefined : messages[id]
    const text = simulated === "partial" ? undefined : row?.[chooser.selectedIndex]
    return {text:valid(text) ?? valid(row?.[0]) ?? valid(baseText[id]) ?? "文字暂不可用",
      lang:valid(text) ? chooser.value : "zh-CN"}
  }
  const translate = id => localized(id).text
  const tasks = [
    ["audit", "检查发布分支的接口变更", "zh-CN", "attention", "2026-12-22T09:45:00+08:00"],
    ["brief", "社区图书交换会清单", "zh-CN", "review", "2026-12-21T15:49:00+08:00"],
    ["logo", "Centaurus Brand Kit", "en", "active", "2026-12-20T14:27:00+08:00"],
    ["notes", "新產品訪談紀錄", "zh-TW", "done", "2026-12-18T10:15:00+08:00"]
  ]
  for (const el of all("[data-icon]")) el.innerHTML = svg(el.dataset.icon)
  for (const [id, title, lang, status, created] of tasks) {
    const row = document.createElement("details")
    row.id = id
    row.dataset.status = status
    row.innerHTML = '<summary><b></b><span></span></summary><small></small> <time></time>'
    row.querySelector("b").lang = lang
    row.querySelector("b").textContent = title
    row.querySelector("span").dataset.text = status
    row.querySelector("small").dataset.text = "created"
    row.querySelector("time").dateTime = created
    find("#records").append(row)
  }

  function page(){
    const name = location.hash.slice(1).split("/")[0]
    return ["chat","cockpit"].includes(name) ? name : "settings"
  }
  let result
  const historyDemo = historyPreview(translate)
  function translatePage(){
    root.lang = chooser.value
    document.title = translate(page())+" · Centaurus"
    quick.value = chooser.value
    for (const el of all("[data-text]")) {
      const {text,lang} = localized(el.dataset.text)
      el.textContent = text
      if (lang !== root.lang) el.lang = lang
      else el.removeAttribute("lang")
    }
    for (const el of all("[data-label]")) el.setAttribute("aria-label",translate(el.dataset.label))
    for (const el of all("[data-hint]")) {
      el.title = translate(el.dataset.hint)
      el.setAttribute("aria-label",el.title)
    }
    find("#draft").placeholder = translate("placeholder")
    historyDemo.translate()
    const dates = new Intl.DateTimeFormat(root.lang,{dateStyle:"medium",timeStyle:"short"})
    for (const el of all("time")) el.textContent = dates.format(new Date(el.dateTime))

    // V0.2.2 动画只用于预览。没有该演示资源时仍可走查三语和审批。
    find("#sample-message").textContent = translate("fuel") + translate("flight")
    const line = find("#launch-message")
    find("#replay").hidden = !line
    if (line) {
      const fuel = line.firstElementChild, flight = line.lastElementChild
      fuel.textContent = translate("fuel")
      flight.textContent = translate("flight")
      line.replaceChildren(fuel,flight)
      find("#launch").setAttribute("aria-label",translate("launch"))
      find("#launch button").firstChild.textContent = translate("skip")+" "
    }
    find("#sample-result").textContent = result ? translate(result) : ""
  }

  // 该区只展示本地合成审批，不使用真实凭据，不调用 Runtime。
  const sampleFields = ["sampleTitle","sampleRead","sampleScope","sampleFee","sampleEffect","sampleCancel","sampleConfirm"]
  function reviewGroup(){
    const scenario = fault.value
    const version = scenario === "version" ? 1 : 2
    const required = scenario === "unknown" ? [...sampleFields,"newRisk"] : sampleFields
    if (version !== 2 || !required.every(id=>sampleFields.includes(id))) return
    for (const index of new Set([chooser.selectedIndex,0])) {
      const fields = {}
      for (const id of required) {
        if (id === "sampleFee" && (scenario === "blocked" || (scenario === "fallback" && index !== 0))) break
        fields[id] = valid(messages[id]?.[index])
      }
      if (required.every(id=>fields[id])) return {lang:locales[index],fields}
    }
  }
  function updateGate(){
    confirmSample.disabled = review.hidden || copy.hidden || copy.clientHeight === 0 ||
      copy.scrollTop + copy.clientHeight < copy.scrollHeight - 1
  }
  copy.onscroll = updateGate
  // A size change can reflow the text without scrolling or changing the
  // height of its capped viewport.
  const layout = new ResizeObserver(updateGate)
  layout.observe(copy)
  for (const paragraph of copy.children) layout.observe(paragraph)
  openSample.onclick = () => {
    const group = reviewGroup()
    // 内联预览固定整组文字和原文。后续切语只刷新外层页面。
    const fields = group?.fields
    review.lang = group?.lang ?? chooser.value
    review.dataset.blocked = String(!group)
    find("#sample-title").textContent = fields?.sampleTitle ?? translate("sampleTitle")
    find("#sample-warning").textContent = fields?.sampleRead ?? valid(messages.sampleStop?.[chooser.selectedIndex]) ?? "说明不完整，请取消。"
    find("#sample-scope").textContent = fields?.sampleScope ?? ""
    find("#sample-fee").textContent = fields?.sampleFee ?? ""
    find("#sample-effect").textContent = fields?.sampleEffect ?? ""
    cancelSample.textContent = fields?.sampleCancel ?? valid(messages.sampleCancel?.[chooser.selectedIndex]) ?? "取消"
    confirmSample.textContent = fields?.sampleConfirm ?? translate("sampleConfirm")
    result = undefined
    find("#sample-result").textContent = ""
    fault.disabled = openSample.disabled = true
    review.hidden = false
    copy.hidden = !group
    copy.scrollTop = 0
    updateGate()
    if (group) copy.focus()
    else cancelSample.focus()
  }
  function closeSample(outcome){
    review.hidden = true
    confirmSample.disabled = true
    fault.disabled = openSample.disabled = false
    result = outcome
    find("#sample-result").textContent = outcome ? translate(outcome) : ""
    if (outcome) openSample.focus()
  }
  confirmSample.onclick = () => {
    updateGate()
    if (!confirmSample.disabled) closeSample("sampleComplete")
  }
  cancelSample.onclick = () => closeSample("sampleCancelled")
  fault.onchange = () => {
    closeSample()
    translatePage()
  }
  checks.ontoggle = () => {
    if (checks.open) return
    fault.value = "none"
    closeSample()
    translatePage()
  }

  let hideNotice
  function notice(id){
    clearTimeout(hideNotice)
    find("#notice").textContent = translate(id)
    find("#feedback").hidden = false
    find("#feedback").classList.toggle("error",id !== "saved")
    find("#retry").hidden = id !== "temporary"
    if (id === "saved") hideNotice = setTimeout(()=>find("#feedback").hidden=true,2200)
  }
  function save(){
    try { localStorage.setItem(key,chooser.value) }
    catch { notice("temporary"); return }
    notice("saved")
  }
  let saved
  try { saved = localStorage.getItem(key) }
  catch { notice("readError") }
  chooser.value = locales.includes(saved) ? saved : "zh-CN"
  quick.onchange = chooser.onchange = event => {
    const value = event.target.value
    chooser.value = locales.includes(value) ? value : "zh-CN"
    translatePage()
    save()
  }
  find("#retry").onclick = () => {
    const source = page()==="settings" ? chooser : quick
    source.focus()
    save()
  }

  function select(group,value){
    for (const el of all("#"+group+" button")) el.setAttribute("aria-pressed",el.dataset.value===value)
    if (group==="theme") root.dataset.theme = value==="system" ? (systemDark.matches?"dark":"light") : value
    if (group==="size") root.dataset.size = value
    if (group==="filters") {
      for (const el of all("#records details")) el.hidden = value!=="all" && value!==el.dataset.status
    }
  }
  for (const el of all("[data-value]")) el.onclick = () => select(el.parentElement.id,el.dataset.value)
  systemDark.onchange = () => {
    if (find("#theme [aria-pressed=true]").dataset.value==="system") select("theme","system")
  }
  find("#reset").onclick = () => {select("theme","system");select("size","normal")}

  function navigate(){
    const active = page()
    if (active !== "settings" && checks.open) {
      checks.open = false
      fault.value = "none"
      closeSample()
      translatePage()
    }
    for (const el of all("main > section")) el.hidden = el.id!==active
    for (const link of all(".navitem")) {
      if (link.hash==="#"+active) link.setAttribute("aria-current","page")
      else link.removeAttribute("aria-current")
    }
    document.title = translate(active)+" · Centaurus"
    find("#guide").href = "pages/"+active+".md"
    find("main").scrollTop = 0
    const record = location.hash.split("/")[1]
    historyDemo.navigate(active,record)
    if (active==="cockpit" && tasks.some(([id])=>id===record)) {
      select("filters","all")
      const row = document.getElementById(record)
      row.open = true
      row.querySelector("summary").focus()
    }
  }
  function openLanguage(){
    if (page()!=="settings") location.hash = "settings"
    navigate()
    chooser.focus()
  }
  window.addEventListener("keydown",event=>{
    if (event.key==="Escape" && !review.hidden && !find("#launch")?.open) closeSample("sampleCancelled")
    if (event.ctrlKey && event.key==="," && !find("#launch")?.open) {
      event.preventDefault()
      openLanguage()
    }
  })
  window.addEventListener("hashchange",navigate)
  select("theme","system")
  translatePage()
  navigate()
})
