"use strict"

// A separate, read-only history fixture. Visiting it never reuses another scene's grants.
function qualityLink(t) {
  const link = document.createElement("a")
  link.textContent = t("qView")
  link.className = "btn text"
  link.href = "#quality"
  $("#workbench .work-buttons").append(link)
}

function qualityExample(s) {
  const step = s.step || "start"
  const copy = {
    start: ["architectRole", "qFoot"],
    overview: ["architectRole", "qFoot"],
    partial: ["qPartial", "qNoScore"],
    evidence: ["qEvidenceTitle", "qNoResume"],
    requested: ["qDraft", "qDraftHelp"],
    downgraded: ["qReduced", "qReducedHelp"],
    trial: ["qTrialTitle", "qTrialHelp", true],
    failed: ["qFailed", "qNoUpgrade"],
    tested: ["qPassed", "qNoUpgrade"],
    review: ["qGrantTitle", "qFutureOnly", true],
    restored: ["qRestored", "qFutureOnly"],
    revoked: ["qNoAccess", "qCleared"]
  }
  const { button, field: fact, add, t, body } = workView(s, ...copy[step])
  if (step === "revoked") {
    examples.set(page, { step })
    return
  }
  const title = body.querySelector("h2")
  const back = () => button("qBack", "overview", "outline")
  const revoke = () => button("qRevoke", "revoked", "danger")
  const model = s.switched ? "Demo-B" : "Demo-A"
  const reduced = s.switched && !s.restored
  const scope = "H-03 · " + t("demoSpace") + " · " + t("architectRole") + " v1"
  if (step === "start" || step === "overview") {
    add(title, "span", "v1", "tag")
    add(body, "p", "H-03 · " + t("demoSpace") + " · " + t("qRange"), "quality-scope")
    add(body, "small", t("qHistory"))
    const breakdown = [["qDirect", 9], ["qRework", 2], ["qStopped", 1], ["qOther", 0]]
    const totals = add(body, "div", null, "quality-totals")
    for (const [key, count] of [["qTotal", breakdown.reduce((n, item) => n + item[1], 0)], ...breakdown]) {
      const item = add(totals, "div")
      add(item, "strong", String(count))
      add(item, "span", t(key))
    }
    add(body, "p", t("qCounting"), "quality-caption")
    const row = (caption, badge, cls, note, action) => {
      const area = add(body, "section", null, "quality-row")
      const detail = add(area, "div")
      const heading = add(detail, "h3", caption)
      add(heading, "span", t(badge), cls)
      add(detail, "p", t(note))
      area.append(action)
    }
    row("C-94 · " + t("qTask"), "paused", "wait", s.requested ? "qAwaiting" : "qStalled",
      button("qInspect", "evidence", "outline"))
    const change = s.restored ? button("qInspectPermit", "restored", "outline")
      : reduced ? button("qCheckAgain", s.tested ? "tested" : "downgraded", "outline")
      : button("qChange", "downgraded", "outline", { switched: true })
    row(model, reduced ? "qL2" : "qL3", reduced ? "wait" : "ok",
      s.restored ? "qBound" : reduced ? "qNoUpgrade" : "qScope", change)
    button("qHide", "partial", "text")
  } else if (step === "partial") {
    button("qReload", "overview", "outline")
  } else if (step === "evidence" || step === "requested") {
    fact("originalJob", "C-94 · Demo-A · " + t("qTask"))
    fact("qExecution", t("qRead"))
    fact("qBusiness", t("qNotDelivered"))
    fact("qEvidence", "E-94 · design.md v3 · " + t("qReadReceipt"))
    fact("qUnit", t("qUsage"))
    fact("qDecision", t("qNoDecision"))
    fact("qRejected", t("qReason"))
    add(body, "p", t(step === "requested" || s.requested ? "qAwaiting" : "qAsk"), "quality-question")
    back()
    if (!s.requested) button("qAskDraft", "requested", "primary", { requested: true })
  } else {
    fact("workspaceCloud", scope)
    fact("qAction", t("qScope"))
    fact("qModel", "Demo-B · " + t(s.restored ? "qL3" : "qL2"))
    fact("qRunning", t("qOldRun"))
    if (step === "trial" || step === "review" || step === "restored") {
      const trial = step === "trial"
      fact("workInput", t(trial ? "qSamples" : "designSources"))
      fact("billTo", t(trial ? "qFreeTrial" : "demoBilling"))
      fact("validWindow", t(trial ? "qTrialLimits" : "qCap"))
      if (!trial) {
        fact("triggerStage", t("monday"))
        fact("qChecks", t("qFour"))
      }
      if (step === "restored") {
        fact("qProof", "B-12 v2 · R-07 v2 · " + t("qVerified"))
        back()
      } else if (trial) {
        button("decline", "downgraded", "outline")
        button("qTest", "tested", "primary", { tested: true })
        button("qFail", "failed", "text")
      } else {
        button("decline", "tested", "outline")
        button("qApprove", "restored", "primary", { restored: true })
      }
    } else {
      if (step === "tested" || step === "failed") fact("qChecks", t(s.tested ? "qFour" : "qMissingStop"))
      back()
      if (s.tested) button("qPermit", "review")
      else button("qPreviewTrial", "trial")
    }
  }
  revoke()
}
