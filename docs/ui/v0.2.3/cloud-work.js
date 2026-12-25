"use strict"

// Each page has its own fixture. Navigation resets the example and its grants.
function cloudView(s, stages, track) {
  const step = s.step || "start"
  const [stage, title, note, review] = stages[step]
  const view = workView(s, title, note, review)
  const { add, t, body, surface } = view
  const strip = add(surface, "ol", null, "cloud-track")
  surface.insertBefore(strip, body)
  track.forEach((label, i) => {
    const item = add(strip, "li")
    if (i === stage) item.setAttribute("aria-current", "step")
    if (i < stage) item.dataset.past = ""
    add(item, "span", i < stage ? "✓" : String(i + 1))
    item.append(t(label))
  })
  function log(label, value, warning = false) {
    const note = add(body, "div", null, "cloud-log" + (warning ? " warning" : ""))
    add(note, "b", t(label))
    add(note, "span", value)
  }
  return { ...view, step, log }
}

function hostExample(s) {
  const { step, field, log, button, t } = cloudView(s, {
    start: [0, "hostStart", "ownService"],
    review: [1, "compareHost", "compareHelp", true],
    blocked: [1, "hostBlocked", "blockedHelp"],
    online: [2, "hostReady", "boundHelp"],
    offline: [2, "hostLost", "hostLostHelp"],
    draining: [2, "hostDraining", "drainHelp"],
    stopped: [2, "drainDone", "stoppedHelp"]
  }, ["serviceStage", "pairStage", "healthStage"])

  if (step === "start") {
    field("instance", "Atlas NAS · H-03")
    field("serviceStage", t("hostInstalled"))
    field("targetSpace", "Demo")
    button("inspectHost", "review")
  } else if (step === "review") {
    field("instance", "Atlas NAS · H-03")
    field("targetSpace", "Demo")
    field("deviceScope", t("adminScope"))
    field("taskAdmission", t("selfCheckOnly"))
    log("fingerprint", "H-03 · 4F8C  09B1  7AA6")
    button("decline", "start", "outline")
    button("pairHost", "online")
    button("mismatchHost", "blocked", "text")
  } else if (step === "blocked") {
    log("identityChanged", t("pairFailure"), true)
    button("restart", "start", "outline")
  } else if (step === "offline") {
    field("lastContact", "14:32")
    button("recoverHost", "online", "primary", { recovered: true })
  } else {
    field("instance", "Atlas NAS · H-03")
    field("taskAdmission", t(step === "online" ? "selfCheckOnly" : "denyNew"))
    field("inFlight", step === "stopped" ? "0" : "1")
    if (step === "online") {
      log("runtimeChecks", t(s.recovered ? "sameAuthority" : "allReady"))
      field("qEvidence", t("qHostChecks"))
      button("loseHost", "offline", "outline")
      button("drainHost", "draining", "outline")
    } else if (step === "draining") {
      log("originalJob", t("waitingReceipt"), true)
      button("settleHost", "stopped")
    } else {
      log("originalJob", t("settledReceipt"))
      button("restart", "start", "outline")
    }
  }
}

function cloudBotExample(s) {
  const { step, field, log, button, t } = cloudView(s, {
    start: [0, "chooseRole", "cleanTemplate"],
    draft: [0, "draftReady", "draftHelp"],
    bound: [1, "trialScope", "trialOnly", true],
    failed: [1, "trialFailed", "noActivation"],
    tested: [1, "testResult", "notYetActive"],
    review: [2, "checkBinding", "readBackHelp", true],
    mismatch: [2, "bindingMismatch", "noActivation"],
    active: [2, "botActive", "activeHelp"],
    paused: [2, "botPaused", "pausedBotHelp"]
  }, ["botDraft", "botTrial", "botBinding"])
  field("jobTitle", t("architectRole"))
  if (step === "start") {
    field("responsibility", t("reviewGoals"))
    button("importBot", "draft")
    button("newCloudBot", "draft", "outline")
    return
  }
  field("workspaceCloud", t(step === "draft" ? "notBound" : "demoSpace"))
  field("botMemory", t(step === "draft" ? "emptyMemory" : "memoryScope"))
  if (step === "draft") {
    log("responsibility", t("reviewGoals"))
    button("bindBot", "bound")
    button("decline", "start", "outline")
    return
  }
  field("assignedSkills", t("reviewSkills"))
  field("workInput", "design.md · v3")
  if (step === "bound") {
    field("trialBudget", t("fixtureTrial"))
    button("decline", "start", "outline")
    button("tryBot", "tested")
    button("failBot", "failed", "text")
  } else if (step === "failed" || step === "mismatch") {
    log("blockReason", t(step === "failed" ? "missingEvidence" : "wrongBinding"), true)
    button("backToDraft", "draft", "outline")
  } else if (step === "tested") {
    log("trialEvidence", t("trialPassed"))
    button("reviewBot", "review")
    button("backToDraft", "draft", "outline")
  } else if (step === "review") {
    log("pendingBinding", t("botVersion") + "\n" + t("reviewGoals"))
    button("decline", "tested", "outline")
    button("activateBot", "active")
    button("testMismatch", "mismatch", "text")
  } else {
    log("effectiveBinding", t("botVersion") + "\n" + t(step === "active" ? "readbackDone" : "futureBlocked"))
    if (step === "active") {
      button("pauseBot", "paused", "danger")
      qualityLink(t)
    }
    else button("restart", "start", "outline")
  }
}

function cloudRoutineExample(s) {
  const { step, field, log, button, t } = cloudView(s, {
    start: [0, "chooseTrigger", "draftOff"],
    reminder: [0, "reminderOnly", "reminderHelp"],
    notified: [0, "waitingDecision", "nothingRun"],
    reviewOnce: [1, "reviewOnce", "onceScope", true],
    ranOnce: [2, "reportReady", "onceConsumed"],
    remindedAgain: [2, "waitingDecision", "stillReminders"],
    review: [1, "automaticScope", "automaticHelp", true],
    enabled: [1, "enabledRoutine", "cloudClock"],
    ran: [2, "reportReady", "routineEvidence"],
    deduped: [2, "ignoredDuplicate", "dedupeHelp"],
    limited: [2, "atLimit", "limitHelp"],
    revoked: [2, "permitCancelled", "cancelledHelp"]
  }, ["triggerStage", "permissionStage", "historyStage"])
  field("jobTitle", t("architectRole") + " · v1")
  field("workspaceCloud", t("demoSpace"))
  if (step === "start") {
    button("chooseTime", "reminder", "primary", { event: false })
    button("chooseEvent", "reminder", "outline", { event: true })
    return
  }
  field("triggerStage", t(s.event ? "designEvent" : "monday"))
  if (step === "reminder" || step === "notified") {
    field("taskCount", "0")
    if (step === "reminder") button("fireReminder", "notified")
    else {
      log("historyStage", t("firstOccurrence"))
      button("reviewOnce", "reviewOnce")
    }
    button("allowRoutine", "review", "outline", { previous: step })
    button("restart", "start", "text")
    return
  }
  if (step === "review" || step === "reviewOnce") {
    const once = step === "reviewOnce"
    field("workInput", once ? "O-01 · design.md · v3" : t("designSources"))
    field("cloudRoute", t("allowedWork"))
    field("billTo", t("demoBilling"))
    field("cloudBudget", once ? "≤ 1" : t("weeklyBudget"))
    field("validWindow", t(once ? "oncePeriod" : "validPeriod"))
    button("decline", once ? "notified" : s.previous || "reminder", "outline")
    if (once) button("runOnce", "ranOnce", "primary", { ran: true })
    else button("enableRoutine", "enabled")
    return
  }
  field("taskCount", s.ran ? "1" : "0")
  field("cloudUsage", s.ran ? "0.6 / 1" : "0 / 1")
  if (step === "ranOnce" || step === "remindedAgain") {
    log("historyStage", t("singleReport") + (step === "remindedAgain" ? "\n" + t("nextNotice") : ""))
    if (step === "ranOnce") button("nextRoutine", "remindedAgain")
    button("restart", "start", "outline")
    return
  }
  if (step === "revoked") {
    if (s.ran) log("originalJob", t("untouchedReport"))
    button("restart", "start", "outline")
    return
  }
  if (step === "enabled") {
    log("automaticScope", t("weeklyBudget"))
    button("fireRoutine", "ran", "primary", { ran: true })
  } else {
    log("historyStage", t("oneOccurrence") + (step === "limited" ? "\n" + t("secondBlocked") : ""), step === "limited")
    if (step === "ran") button("duplicateRoutine", "deduped", "outline")
    if (step !== "limited") button("nextRoutine", "limited", "outline")
  }
  button("revokeRoutine", "revoked", "danger")
  if (s.ran) qualityLink(t)
}
