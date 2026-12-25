"use strict"

// Independent in-memory views of synthetic data.
const $ = selector => document.querySelector(selector)
const root = document.documentElement
const language = $("#locale")
const sceneMenu = $("#scene-menu")
const text = (key, locale = root.lang) => {
  const row = messages[key]
  return row?.[["zh-CN", "en", "zh-TW"].indexOf(locale)] || row?.[0] || "—"
}
const pages = {
  cli: { render: terminalExample, cases: "CLI-01–06", work: true },
  mobile: { render: phoneExample, cases: "MOB-01–06", work: true },
  host: { render: hostExample, cases: "HOST-01–06", work: true, cloud: true },
  cloud: { render: cloudExample, cases: "CLOUD-01–06", work: true, cloud: true },
  "cloud-bot": { render: cloudBotExample, cases: "CBOT-01–06", work: true, cloud: true },
  "cloud-routine": { render: cloudRoutineExample, cases: "CRUN-01–06", work: true, cloud: true },
  quality: { render: qualityExample, cases: "EDGE-09–10", work: true, cloud: true },
  background: { render: background, cases: "R1-03 · INT-02" },
  recovery: { render: recovery, cases: "R2-02/03 · R3-03 · INT-01" },
  delegation: { render: delegation, cases: "R5-03/04/05 · INT-08" },
  preview: { render: clientPreview, cases: "BOT-38 · R3-03 · R4-03 · R5-05 · INT-04/05/07" }
}
const examples = new Map()
let page

function endpoint(id, name, status, inactive = false) {
  const node = $(id)
  node.dataset.inactive = inactive
  node.querySelector("b").textContent = text(name)
  node.querySelector("small").textContent = text(status)
}

function fact(label, value) {
  const row = document.createElement("div")
  const term = document.createElement("dt")
  const detail = document.createElement("dd")
  term.textContent = text(label)
  detail.textContent = text(value)
  row.append(term, detail)
  $("#facts").append(row)
}

function decision(title, explanation, blocked = false) {
  $("#decision").dataset.blocked = blocked
  $("#decision").textContent = text(title)
  $("#reason").textContent = text(explanation)
}

function action(label, changes, style = "primary") {
  const control = document.createElement("button")
  control.dataset.action = label
  control.textContent = text(label)
  control.className = style
  control.onclick = () => {
    if (label === "restart") examples.set(page, {})
    else Object.assign(examples.get(page), changes)
    render()
    // The next safe action is first in the tab order. Approval is never the default.
    $("#controls button").focus({ preventScroll: true })
  }
  $("#controls").append(control)
}

// No real approval surface is embedded here. The local user's decision is a sample event.
// Freeze its entire group of strings together, including the cancellation control.
function review(state, explanation, approve, accept, cancel) {
  const keys = ["localReview", explanation, "decline", approve]
  const index = ["zh-CN", "en", "zh-TW"].indexOf(state.frozen)
  const complete = column => keys.every(key => messages[key]?.[column]?.trim())
  const locale = complete(index) ? state.frozen : "zh-CN"
  const group = $(".panel")
  group.lang = locale
  $("#decision").textContent = text("localReview", locale)
  $("#reason").textContent = text(explanation, locale)
  action("decline", cancel, "outline")
  $("#controls button").textContent = text("decline", locale)
  if (complete(0) || complete(index)) {
    action(approve, accept)
    $("#controls button:last-child").textContent = text(approve, locale)
  } else {
    $("#reason").textContent = text("unavailable", locale)
  }
}

function background(s) {
  const eligible = !s.exited || s.permit
  endpoint("#left", "desktopA", s.exited ? "closed" : "foreground", s.exited)
  endpoint("#right", "webB", "readOnly")
  $("#center small").textContent = text(s.claimed ? "done" : eligible ? "active" : "blocked")
  fact("permission", s.permit ? "valid" : s.expired ? "expired" : "none")
  fact("first", s.settled ? "settled" : "pending")
  fact("next", s.claimed ? "claimed" : "unclaimed")
  if (!s.exited) {
    decision("working", "twoProjects")
    action("exit", { exited: true })
    action(s.permit ? "removePermit" : "withPermit", { permit: !s.permit }, "outline")
  } else if (!s.settled) {
    decision(eligible ? "permitOk" : "hold", "settleOnly", !eligible)
    action("settle", { settled: true })
  } else if (s.claimed) {
    decision("finished", "localOnly")
  } else if (s.denied) {
    decision("stopped", "observerOnly", true)
  } else {
    decision("recheck", eligible ? "checkLease" : "observerOnly", !eligible)
    action("claim", eligible ? { claimed: true } : { denied: true })
  }
  if (s.exited && s.permit && !s.claimed) action("expire", { permit: false, expired: true }, "outline")
}

function recovery(s) {
  const detached = s.refreshed && !s.paired
  endpoint("#left", "browser", detached ? "offlineWeb" : s.paired ? "newSession" : "connected", detached)
  endpoint("#right", "trusted", s.pairing ? "checkCode" : s.paired ? "verified" : "available")
  $("#center small").textContent = text(s.sent ? "accepted" : "active")
  fact("intent", s.sent ? "oneIntent" : "noIntent")
  fact("proof", s.refreshed ? "invalid" : s.sent ? "firstSession" : "none")
  fact("cursor", s.paired ? "snapshot" : s.refreshed ? "discarded" : "stream")
  fact("webResult", detached ? "cleared" : s.found ? "original" : s.paired ? "pendingLookup" : s.sent ? "lost" : "none")
  if (!s.sent) {
    decision("prepare", "submitOnce")
    action("lose", { sent: true })
  } else if (!s.refreshed) {
    decision("noReply", "lookupOnly", true)
    action("refresh", { refreshed: true })
  } else if (s.pairing) {
    review(s, "pairScope", "restore", { paired: true, pairing: false }, { pairing: false })
  } else if (!s.paired) {
    decision("mustPair", s.mismatch ? "wrongRegistration" : "privateCleared", true)
    action("pair", { pairing: true, frozen: root.lang })
    action("switchClient", { mismatch: true }, "outline")
  } else {
    if (s.stale) decision("rejected", "snapshotOnly", true)
    else if (s.found) decision("recovered", "noReplay")
    else decision("sameRegistration", "getOriginal")
    action("lookup", { found: true, stale: false })
    action("oldCursor", { stale: true }, "outline")
  }
}

function delegation(s) {
  endpoint("#left", "external", s.revoked ? "revoked" : s.granted ? "oneCheck" : "readOnly", s.revoked)
  endpoint("#right", "trusted", s.review ? "toReview" : "available")
  $("#center small").textContent = text(s.sent ? "accepted" : "active")
  fact("scope", s.revoked ? "none" : s.granted ? "limited" : "ruleOnly")
  fact("roots", s.sent ? "twoRoots" : "oneRoot")
  fact("mcpResult", s.revoked ? "noAccess" : s.unknown ? "noMatch" : s.found ? "receipt" :
    s.sent ? "lost" : s.denied && !s.granted ? "denied" : "none")
  if (s.found && !s.revoked && !s.unknown) fact("qEvidence", "qExternal")
  if (s.revoked) {
    decision(s.refused ? "refused" : "revoked", "retain", true)
    action("status", { refused: true }, "outline")
  } else if (!s.denied) {
    decision("ruleFound", "readRule")
    action("delegate", { denied: true })
  } else if (s.review) {
    review(s, "delegationScope", "grant", { granted: true, review: false }, { review: false })
  } else if (!s.granted) {
    decision("denied", "noAuthority", true)
    action("request", { review: true, frozen: root.lang })
  } else if (!s.sent) {
    decision("authorized", "submitNew")
    action("sendAndLose", { sent: true })
  } else {
    if (s.unknown) decision("noMatch", "noResubmit", true)
    else if (s.found) decision("recovered", "noRoot")
    else decision("noReply", "queryKey", true)
    action("status", { found: true, unknown: false })
    action("unknown", { unknown: true }, "outline")
  }
  if (s.granted && !s.revoked) action("revoke", { revoked: true }, "danger")
}

function render() {
  const state = examples.get(page)
  document.title = text(page) + " · Centaurus"
  $("#title").textContent = text(page)
  $("#intro").textContent = text(page + "Intro")
  $("#cases").textContent = pages[page].cases
  $("#guide").href = "pages/" + page + ".md"
  const preview = page === "preview"
  const work = pages[page].work
  $("#workbench").hidden = !work
  $("#workbench").replaceChildren()
  $("#client-preview").hidden = !preview
  $(".card").hidden = $("#ledger").parentElement.hidden = preview || !!work
  $("#client-preview").replaceChildren()
  if (preview || work) return pages[page].render(state)
  $(".panel").lang = root.lang
  $("#decision").dataset.blocked = false
  $("#facts").replaceChildren()
  $("#controls").replaceChildren()
  pages[page].render(state)
  if (!$("#controls").childElementCount) action("restart", {}, "outline")
}

function navigate() {
  const id = location.hash.slice(1)
  if ((page === "preview" || pages[page]?.work) && id !== page) examples.delete(page)
  page = Object.hasOwn(pages, id) ? id : "cli"
  sceneMenu.value = page
  if (!examples.has(page)) examples.set(page, {})
  for (const link of document.querySelectorAll(".navitem")) {
    if (link.hash === "#" + page) link.setAttribute("aria-current", "page")
    else link.removeAttribute("aria-current")
  }
  render()
  $("main").scrollTop = 0
}

function localize() {
  root.lang = language.value
  for (const node of document.querySelectorAll("[data-text]")) node.textContent = text(node.dataset.text)
  sceneMenu.replaceChildren(...Object.keys(pages).map(id => new Option(text(id), id)))
  if (page) sceneMenu.value = page
  for (const [selector, key] of [["#locale", "language"], ["#theme", "dark"], ["#guide", "guide"], ["nav", "scenes"]]) {
    $(selector).setAttribute("aria-label", text(key))
    $(selector).title = text(key)
  }
}

function theme(dark) {
  root.dataset.theme = dark ? "dark" : "light"
  $("#theme").setAttribute("aria-pressed", String(dark))
}

language.onchange = () => { localize(); render() }
sceneMenu.onchange = () => { location.hash = sceneMenu.value }
$("#theme").onclick = () => theme(root.dataset.theme !== "dark")
$("#reset").onclick = () => { examples.set(page, {}); render() }
window.addEventListener("hashchange", navigate)
theme(matchMedia("(prefers-color-scheme: dark)").matches)
localize()
navigate()
