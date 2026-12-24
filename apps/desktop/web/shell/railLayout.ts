import {listenLocale,text} from "../../shared/uiLocale"
// The same interactions are exercised in the standalone design preview.
export function mountRail(root: HTMLElement, persist = true) {
  const bar = root.querySelector<HTMLElement>(".shell-bar")!
  const nav = root.querySelector<HTMLElement>("[data-left-rail]")!
  const grip = root.querySelector<HTMLElement>("[data-left-grip]")!
  const toggle = root.querySelector<HTMLButtonElement>("[data-left-restore]")!
  const key = "centaurus.sidebar.v1"
  const events = new AbortController()
  const options = {signal: events.signal}
  let saved: number | undefined, hidden = false, temporary = false
  let drag: {x:number; width:number; id:number; value:number} | undefined
  let enter = 0, leave = 0
  const preview = !persist
  const compact = () => preview && root.clientWidth <= 1250
  const maximum = () => Math.max(192, Math.min(360, root.clientWidth - (preview ? 880 : 720)))
  const bounded = (x:number) => Math.min(maximum(), Math.max(192, Math.round(x)))
  const width = () => bounded(saved ?? (innerWidth <= 1200 ? 211 : 244))
  const blocked = () => nav.inert || !!document.querySelector("dialog[open]") || (preview && !!root.querySelector(".app.moving,.resizing"))
  if (persist) {
    try {
      const value = JSON.parse(localStorage.getItem(key) || "{}")
      if (Number.isFinite(value?.width) && value.width >= 192 && value.width <= 360) saved = value.width
      hidden = value?.hidden === true
    } catch { /* Missing storage should not prevent access to navigation. */ }
  }
  function save() {
    if (persist) try { localStorage.setItem(key, JSON.stringify({hidden, width:saved})) } catch {}
  }
  function render() {
    const state = temporary ? "peek" : hidden || compact() ? "closed" : "open"
    const w = drag ? bounded(drag.value) : width()
    root.dataset.sidebar = state
    root.style.setProperty("--side-width", w+"px")
    root.toggleAttribute("data-collapse-preview", !!drag && drag.value <= 144)
    toggle.title = state === "open" ? text("nav.hide") : text("nav.show")
    toggle.setAttribute("aria-label",toggle.title)
    toggle.setAttribute("aria-expanded", String(state !== "closed"))
    grip.hidden = state !== "open"
    grip.setAttribute("aria-valuemax",String(maximum()))
    grip.setAttribute("aria-valuenow",String(w))
    grip.setAttribute("aria-valuetext",text("nav.pixels",{size:w}))
  }
  function timers() { window.clearTimeout(enter); window.clearTimeout(leave); enter = leave = 0 }
  function dismiss() {
    timers()
    if (!temporary) return
    temporary = false
    if (nav.contains(document.activeElement)) toggle.focus()
    render()
  }
  function toggleRail() {
    if (blocked() || drag) return
    timers()
    // Pin an edge preview at its saved width. A pinned rail collapses in place.
    hidden = root.dataset.sidebar === "open"
    temporary = !hidden && compact()
    render()
    save()
    if (temporary) nav.querySelector<HTMLElement>("button,a")?.focus()
  }
  function finish(commit:boolean) {
    if (!drag) return
    const {value,id} = drag
    drag = undefined
    if (grip.hasPointerCapture(id)) grip.releasePointerCapture(id)
    root.removeAttribute("data-resizing-left")
    if (commit) {
      hidden = value <= 144
      if (!hidden) saved = bounded(value)
      save()
    }
    render()
    if (hidden) toggle.focus({preventScroll:true})
  }
  function reset() { saved = undefined; hidden = false; temporary = false; timers(); render(); save() }
  grip.addEventListener("pointerdown", e => {
    if (!e.isPrimary || e.button !== 0 || blocked()) return
    const w = width()
    drag = {x:e.clientX, width:w, id:e.pointerId, value:w}
    grip.setPointerCapture(e.pointerId)
    root.setAttribute("data-resizing-left","")
  },options)
  grip.addEventListener("pointermove", e => {
    if (drag?.id !== e.pointerId) return
    drag.value = drag.width + e.clientX - drag.x
    render()
  },options)
  grip.addEventListener("pointerup", e => { if (drag?.id === e.pointerId) finish(true) },options)
  grip.addEventListener("pointercancel", () => finish(false),options)
  grip.addEventListener("lostpointercapture", () => finish(false),options)
  grip.addEventListener("dblclick",reset,options)
  grip.addEventListener("keydown",e=>{
    if (blocked() || e.isComposing || drag) return
    const step = e.shiftKey ? 40 : 10
    if (e.key === "Enter") return reset()
    if (e.key === "Home") hidden = true
    else if (e.key === "End") saved = maximum()
    else if (e.key === "ArrowRight" || e.key === "ArrowLeft")
      saved = bounded(width() + (e.key === "ArrowLeft" ? -step : step))
    else return
    e.preventDefault()
    render()
    save()
    if (hidden) toggle.focus()
  },options)
  toggle.addEventListener("click", toggleRail,options)
  function scheduleClose() {
    if (leave) return
    leave = window.setTimeout(()=>{
      leave = 0
      if (!blocked() && !nav.contains(document.activeElement) && !nav.matches(":hover")) dismiss()
    },400)
  }
  window.addEventListener("pointermove",e=>{
    if (root.dataset.sidebar === "open" || e.pointerType !== "mouse" || e.buttons || drag || blocked()) return
    if (temporary) {
      if (nav.contains(e.target as Node) || toggle.contains(e.target as Node)) {
        window.clearTimeout(leave); leave = 0
      } else scheduleClose()
    } else if (root.dataset.sidebar === "closed" && e.clientX >= root.offsetLeft && e.clientX <= root.offsetLeft+12 && e.clientY >= bar.getBoundingClientRect().bottom) {
      if (!enter) enter = window.setTimeout(()=>{
        enter = 0
        if (!blocked() && root.dataset.sidebar === "closed") {temporary = true; render()}
      },300)
    } else {window.clearTimeout(enter); enter = 0}
  },options)
  window.addEventListener("pointerdown",e=>{
    window.clearTimeout(enter); enter = 0
    if (temporary && !blocked() && !nav.contains(e.target as Node) && !toggle.contains(e.target as Node)) dismiss()
  },{...options,capture:true})
  document.documentElement.addEventListener("pointerleave",()=>{
    window.clearTimeout(enter); enter = 0
    if (temporary) scheduleClose()
  },options)
  nav.addEventListener("focusout",()=>{if(temporary) scheduleClose()},options)
  nav.addEventListener("click",e=>{
    if (temporary && (e.target as Element).closest("button,a")) {
      window.setTimeout(()=>{if (!blocked()) dismiss()},0)
    }
  },options)
  window.addEventListener("keydown",e=>{
    if (e.key!=="Escape" || e.isComposing || blocked() || (!drag && !temporary)) return
    e.stopImmediatePropagation()
    e.preventDefault()
    finish(false)
    dismiss()
  },{...options,capture:true})
  window.addEventListener("resize",()=>{finish(false);dismiss();render()},options)
  window.addEventListener("blur",()=>{finish(false);timers();if(!blocked())dismiss()},options)
  render()
  const off=listenLocale(render)
  return () => { off(); timers(); events.abort() }
}
