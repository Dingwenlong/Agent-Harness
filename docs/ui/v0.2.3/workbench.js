"use strict"

// Every action here advances an in-memory example. No terminal, credential or service access.
function workView(s, heading, note, frozen = false) {
  const host = $("#workbench")
  host.dataset.scene = page
  host.dataset.state = s.step || "start"
  const locale = frozen ? s.frozen : root.lang
  const t = key => text(key, locale)
  function add(parent, tag, content, cls) {
    const el = document.createElement(tag)
    if (content) el.textContent = content
    if (cls) el.className = cls
    parent.append(el)
    return el
  }

  const surface = add(host, "article", null, "work-surface")
  surface.lang = locale
  if (frozen) surface.dataset.review = ""
  const bar = add(surface, "div", null, "work-bar")
  const icon = $('.navitem[aria-current="page"] svg').cloneNode(true)
  bar.append(icon)
  add(bar, "b", t(page === "quality" && s.step === "revoked" ? "quality" : pages[page].cloud ? "cloudHost" : "thisComputer"))
  add(bar, "small", t("sample"))
  const body = add(surface, "div", null, "work-body")
  const title = add(body, "h2", t(heading))
  title.tabIndex = -1
  title.setAttribute("aria-live", "polite")
  const fields = add(body, "dl")
  function field(name, value) {
    const pair = add(fields, "div")
    add(pair, "dt", t(name))
    add(pair, "dd", value)
  }
  function progress() {
    const count = t("pausedAt")
    const meter = add(body, "progress")
    meter.max = 3
    meter.value = 1
    meter.setAttribute("aria-label", count)
    add(body, "small", count)
  }
  add(surface, "p", t(note), "work-note")
  const buttons = add(surface, "div", null, "work-buttons")
  function button(key, next, cls = "primary", extra = {}) {
    const el = add(buttons, "button", t(key), cls)
    el.dataset.action = key
    el.onclick = () => {
      if (!el.isConnected) return
      if (next === "start") examples.set(page, {})
      else Object.assign(s, { step: next, frozen: root.lang }, extra)
      render()
      const heading = $("#workbench h2")
      heading.focus({ preventScroll: true })
      heading.scrollIntoView({ block: "nearest" })
    }
    return el
  }
  function result() {
    add(body, "blockquote", "01   核对场地\n02   确认出席名单\n03   安排彩排")
  }
  return { field, progress, button, result, add, body, t, surface }
}

function terminalExample(s) {
  const stage = s.step || "start"
  const info = {
    start: ["cliInitial", "commandScope"],
    ready: ["cliBound", "cliSafe"],
    following: ["cliFollowing", "cliPermission"],
    detached: ["cliDetached", "cliPermission"],
    answer: ["answered", "commandScope"],
    continued: ["continued", "commandScope"],
    unknown: ["cliUnknown", "verifyAgain"],
    found: ["cliFound", "cliSafe"]
  }
  const { add, body, button, t } = workView(s, ...info[stage])
  const log = add(body, "pre", null, "cli-log")
  const line = (value, cls) => add(log, "span", value, cls)
  const command = value => line("❯ centaurus " + value, "command")
  line("PS  .\\launch    ·    " + t("launchProject"), "path")
  command("bind --project demo")
  if (stage === "start") {
    line(t("currentFolder") + "  ·  demo  ·  15 min")
    button("bindDirectory", "ready")
    return
  }
  line("✓  demo   ·   agenda.md v3", "success")
  if (stage === "ready") {
    button("cliRun", "following")
    button("cliScript", "unknown", "outline")
    return
  }
  if (stage === "unknown" || stage === "found") {
    line("❯ Get-Content -Raw .\\agenda.md | centaurus run --stdin --json --key demo-01", "command")
    line("stderr   ·   " + t("lost") + "   [exit 6]", "warn")
    if (stage === "unknown") button("cliLookup", "found")
    else {
      command("status --key demo-01 --json")
      line(JSON.stringify({ version: 1, state: "running", code: "ok", location: "local", task_ref: "L-24" }), "success")
      add(body, "p", t("qCliReceipt"), "quality-caption")
      button("restart", "start", "outline")
    }
    return
  }
  command("chat")
  line("› 请按 agenda.md 整理发布会清单")
  line("✓  L-24    1 / 3   " + t("readSelected"), "success")
  if (s.resumed) command("follow L-24")
  if (stage === "following") {
    line("⠿  L-24    2 / 3   " + t("inProgress"))
    button("showReply", "answer")
    button("detach", "detached", "outline")
  } else if (stage === "detached") {
    line("^C    L-24   ·   " + t("active") + "   [exit 130]", "warn")
    button("follow", "following", "primary", { resumed: true })
  } else {
    line("✓  L-24    3 / 3   " + t("done"), "success")
    line("核对场地、确认出席名单、安排彩排。")
    add(body, "p", t("qCliFacts"), "quality-caption")
    if (stage === "answer") button("followUp", "continued")
    else {
      line("› 只列出最后一步")
      line("安排彩排。")
      button("restart", "start", "outline")
    }
  }
}

function phoneExample(s) {
  const stage = s.step || "start"
  const info = {
    start: ["mobilePair", "pairingHelp"],
    review: ["confirmDevice", "mobileScope", true],
    online: ["mobileTask", "pausePrompt", true],
    viewer: ["mobileTask", "viewOnlyHint"],
    recheck: ["refreshRequired", "disconnectedReview"],
    expired: ["timedOut", "expiredHelp"],
    paused: ["paused", "pauseHint"],
    offline: ["mobileOffline", "offlineHint"],
    revoked: ["revoked", "revokedHelp"]
  }
  const { field, button, progress, add, body, t } = workView(s, ...info[stage])
  if (stage === "start") {
    add(body, "div", "842 107", "pair-code")
    button("pairPhone", "review")
  } else if (stage === "review") {
    field("sampleTask", "L-24 · " + t("launchProject"))
    field("deviceScope", t("mobileOnly") + " · 15 min")
    button("decline", "start", "outline")
    button("allowPhone", "online")
    button("viewOnlyPhone", "viewer", "text")
  } else if (stage === "offline") {
    field("lastContact", "14:32")
    button("reconnect", s.returnTo)
  } else if (stage === "revoked") {
    button("restart", "start", "outline")
  } else {
    field("sampleTask", "L-24 · " + t("launchProject"))
    field("workScope", t(stage === "viewer" ? "readOnly" : "mobileOnly"))
    if (stage === "paused") field("qEvidence", t("qMobileReceipt"))
    progress()
    if (stage === "online") {
      button("pauseTask", "paused")
      button("simulateExpiry", "expired", "outline")
    }
    if (stage === "expired" || stage === "recheck") button("verifyTask", "online")
    button("goOffline", "offline", "outline", { returnTo: stage === "online" ? "recheck" : stage })
    button("revokePhone", "revoked", "danger")
  }
}

function cloudExample(s) {
  const stage = s.step || "start"
  const info = {
    start: ["cloudFile", "cloudLimits"],
    blocked: ["privateBlocked", "privateHelp"],
    review: ["checkCloud", "cloudFee", true],
    unknown: ["cloudUnknown", "verifyAgain"],
    running: ["cloudRunning", "cloudFee"],
    stopped: ["cloudStopped", "cloudSettled"],
    candidate: ["cloudCandidate", "cloudResult", true],
    accepted: ["cloudAccepted", "cloudResult"]
  }
  const { field, button, result, progress, t, add, body } = workView(s, ...info[stage])
  if (stage === "start" || stage === "blocked") {
    field("sampleTask", t("mobileTask"))
    field("workInput", t("noFiles"))
    button("pickCloud", "review")
    if (stage !== "blocked") button("blockPrivate", "blocked", "outline")
    return
  }
  const identified = stage !== "review" && stage !== "unknown"
  field("sampleTask", (identified ? "C-91 · " : "") + t("mobileTask"))
  field("workInput", t("oneFile"))
  if (stage === "review") {
    field("cloudRoute", t("cloudMethod"))
    field("billTo", t("demoBilling"))
    field("cloudRetention", t("cloudOwner"))
  }
  field("cloudBudget", t("budgetValue") + " · 10 min")
  if (stage === "review") {
    button("decline", "start", "outline")
    button("submitCloud", "unknown")
  } else if (stage === "unknown") {
    button("cloudLookup", "running")
  } else if (stage === "running") {
    progress()
    button("cloudFinish", "candidate")
    button("cloudStop", "stopped", "danger")
  } else {
    field("cloudUsage", stage === "stopped" ? "0.2 / 1" : "0.6 / 1")
    if (stage !== "stopped") {
      field("cloudVersion", "C-91 · v1")
      field("qExecution", t("qCloudRead"))
      field("qEvidence", t("qCloudEvidence"))
      field("qDecision", t(stage === "accepted" ? "qAccepted" : "qCandidate"))
      result()
      const source = add(body, "details")
      add(source, "summary", t("qSourceDetails"))
      add(source, "blockquote", "agenda.md v3 · L4–6\n04   确认活动场地\n05   核对出席人员\n06   安排彩排")
      add(source, "small", t("qSourceNote"))
    }
    if (stage === "candidate") button("cloudAccept", "accepted")
    else button("restart", "start", "outline")
  }
}
