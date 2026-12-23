"use strict"

// A viewer for synthetic client responses. The selector never grants access.
const previewClients = {
  web: { name: "Web", modes: ["liveView", "oldView", "changedView", "lostView", "freshView", "revokedView"] },
  editor: { name: "VS Code", modes: ["boundView", "movedView", "untrustedView", "revokedView"] },
  mcp: { name: "MCP", modes: ["noResult", "allowedResult", "revokedView"] },
  sdk: { name: "SDK", modes: ["noResult", "allowedResult", "revokedView"] },
}

function clientPreview(s) {
  const container = $("#client-preview")
  const client = s.client ??= "web"
  const { modes } = previewClients[client]
  s.modes ??= {}
  const mode = s.modes[client] ?? modes[0]
  container.innerHTML = `
    <div class="client-bar">
      <div role="group" aria-label="${text("clientChoice")}"></div>
      <label>${text("clientState")}<select id="preview-state"></select></label>
    </div>
    <div id="preview-view"></div>`

  function change(next, state) {
    // Retain only the example selection per client. Never transfer a draft.
    s.client = next
    s.modes[next] = state
    delete s.controls
    delete s.draft
    delete s.evidenceOpen
    render()
  }
  for (const [key, { name }] of Object.entries(previewClients)) {
    const item = document.createElement("button")
    item.textContent = name
    item.dataset.client = key
    item.setAttribute("aria-pressed", String(client === key))
    item.onclick = () => {
      if (client === key) return
      change(key, s.modes[key])
      $(`[data-client="${key}"]`).focus({ preventScroll: true })
    }
    $(".client-bar [role=group]").append(item)
  }
  const state = $("#preview-state")
  for (const key of modes) state.add(new Option(text(key), key))
  state.value = mode
  state.onchange = () => {
    change(client, state.value)
    $("#preview-state").focus({ preventScroll: true })
  }

  const view = $("#preview-view")
  if (client === "web" && mode === "liveView") {
    view.innerHTML = `
      <p class="bubble" id="preview-question" lang="zh-CN"></p>
      <p id="preview-answer" lang="zh-CN"></p>
      <div id="work-preview"></div>
      <label class="client-draft">${text("webDraft")}
        <small>${text("draftHint")}</small>
        <textarea rows="2" maxlength="240" autocomplete="off"></textarea>
      </label>`
    const composer = $(".client-draft textarea")
    composer.value = s.draft ?? ""
    composer.oninput = () => { s.draft = composer.value }
    workPreview.mount($("#work-preview"), composer, "report", {
      fixed: true, local: s.controls ??= new Map(), t: key => text(key),
    })
    return
  }

  const external = client === "mcp" || client === "sdk"
  const summary = ["oldView", "freshView", "boundView", "movedView"].includes(mode)
  const delivered = external && mode === "allowedResult"
  const title = delivered ? "limitedDelivery" : summary ? "summaryOnly" : "noPreview"
  view.innerHTML = `<article class="client-reading">
    <small></small>
    <div role="status"><h2>${text(title)}</h2><p>${text(mode + "Hint")}</p></div>
  </article>`
  const article = view.querySelector("article")
  article.querySelector("small").textContent = {
    web: "Web", editor: "VS Code", mcp: "MCP · task_result", sdk: "SDK · delegation.result",
  }[client]
  if (summary || delivered) {
    const result = document.createElement("blockquote")
    result.lang = "zh-CN"
    result.textContent = delivered ? "接口检查完成。请补充重复提交的测试用例。" : workPreview.reportSummary
    article.append(result)
    if (summary && client === "editor") {
      const snapshot = document.createElement("details")
      snapshot.innerHTML = `<summary>${text("viewEvidence")}</summary><p lang="zh-CN"></p>`
      snapshot.querySelector("p").textContent = workPreview.reportEvidence
      snapshot.open = !!s.evidenceOpen
      snapshot.ontoggle = () => { if (snapshot.isConnected) s.evidenceOpen = snapshot.open }
      article.append(snapshot)
    }
  }
}
