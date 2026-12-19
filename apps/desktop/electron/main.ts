import { app, BrowserWindow, dialog, ipcMain, Menu, session } from "electron"
import { spawn } from "node:child_process"
import { basename, extname, join } from "node:path"
import { pathToFileURL } from "node:url"
import { createInterface } from "node:readline"
import { lstat, readFile, writeFile } from "node:fs/promises"
import { mkdirSync } from "node:fs"
import type { Command, Snapshot, WorkAppearance } from "../shared"
import { registerPortable } from "./portable"
import { registerInbox } from "./inbox"
import { bounded } from "./staticFiles"
import { documentExtensions, documentLimit, importDocument, isDocument, isImageOnlyPdfError, readOriginal } from "./documents"
import { registerLibrary } from "./library"
import { registerModels } from "./modelPack"
import { registerPersonal } from "./personal"
import { reservedPlanKey } from "./planGate"
import { createRoundGate } from "./roundGate"
import { createToolLoop } from "./toolLoop"
import { captionHeight } from "./textHost"
import { registerIndex } from "./indexHost"
import { registerProjectTasks } from "./projectTasks"
import { retiredTaskMessage } from "../transition"

const page = join(__dirname, "index.html")
// Also guard non-renderer callers (old plan, round and plug-in helpers).
// Reject before opening Studio, reading source data or requesting approval.
const retired = new Set(["run","mode_preview","mode_submit","inspect_selection","poster_selection",
  "chief_start","code_start","project_start","work_step_start","work_inspect_groups"])
function checkStudio(cmd:unknown){
  if(cmd && typeof cmd==="object" && "op" in cmd && typeof cmd.op==="string" && retired.has(cmd.op))
    throw Error(retiredTaskMessage)
}
async function retiredStart():Promise<never>{ throw Error(retiredTaskMessage) }
// Keep personal assets out of the Windows roaming profile. Preserve explicitly isolated test profiles.
if (
  process.platform === "win32" &&
  process.env.LOCALAPPDATA &&
  !app.commandLine.hasSwitch("user-data-dir")
) {
  // Keep previous previews usable. They cannot read the upgraded chief ledger.
  const dir = join(
    process.env.LOCALAPPDATA,
    app.isPackaged && app.getVersion().startsWith("2.9.") ? "Centaurus 2.9 Preview" :
      app.isPackaged ? "Agent Harness 2.7.2 Preview" : "Agent Harness Dev 2.7.2",
  )
  mkdirSync(dir, { recursive: true })
  app.setPath("userData", dir)
}
// Source imports become UTF-8 snapshots. Their extensions never grant execution.
const sourceTypes = new Set([
  "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "go", "java", "kt", "cs",
  "c", "h", "cpp", "hpp", "swift", "html", "css", "sql", "toml", "yaml", "yml", "vue",
])
const types: Record<string, string> = {
  txt: "text/plain",
  md: "text/markdown",
  csv: "text/csv",
  json: "application/json",
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  webp: "image/webp",
  pdf: "application/pdf",
}

function connect(args: string[]) {
  const bin = process.platform === "win32" ? "agent-daemon.exe" : "agent-daemon"
  const path = app.isPackaged
    ? join(process.resourcesPath, bin)
    : join(app.getAppPath(), "../../target/release", bin)
  const child = spawn(path, args, {
    windowsHide: true,
    stdio: ["pipe", "pipe", "ignore"],
    shell: false,
  })
  const pending: { resolve: (v: any) => void; reject: (e: Error) => void }[] = []
  let stopped = false
  function close() {
    stopped = true
    while (pending.length) pending.shift()!.reject(new Error("本地服务已停止，请重新打开应用。"))
  }
  child.on("error", close)
  child.on("exit", close)
  child.stdin.on("error", close)
  createInterface({ input: child.stdout }).on("line", (line) => {
    const p = pending.shift()
    if (!p) return
    try {
      const response = JSON.parse(line)
      if (response.error) p.reject(new Error(response.error))
      else p.resolve(response.ok)
    } catch {
      p.reject(new Error("本地回复无效"))
    }
  })
  app.on("before-quit", () => child.stdin.end())
  return function send<T>(cmd: unknown): Promise<T> {
    return new Promise((resolve, reject) => {
      const line = JSON.stringify(cmd) + "\n"
      if (stopped || !child.stdin.writable) throw Error("本地服务不可用。")
      if (Buffer.byteLength(line) > 12 * 1024 * 1024 || pending.length > 255)
        throw Error("文件或请求过大。")
      pending.push({ resolve, reject })
      child.stdin.write(line)
    })
  }
}
// Keep the native caption buttons on the same row as the workspace header.
const caption = (dark: boolean) => ({
  height: captionHeight,
  color: "#00000000",
  symbolColor: dark ? "#f2f4f9" : "#191d27",
})

async function open() {
  session.defaultSession.setPermissionRequestHandler((_wc, _perm, cb) => cb(false))
  session.defaultSession.setPermissionCheckHandler(() => false)
  session.defaultSession.webRequest.onBeforeRequest(
    { urls: ["http://*/*", "https://*/*", "ws://*/*", "wss://*/*"] },
    (_d, cb) => cb({ cancel: true }),
  )
  const win = new BrowserWindow({
    width: 1440,
    height: 920,
    minWidth: 960,
    minHeight: 660,
    title: "Centaurus",
    ...(process.platform === "win32" && {
      titleBarStyle: "hidden",
      titleBarOverlay: caption(false),
    }),
    icon: join(__dirname, "centaurus.ico"),
    backgroundColor: "#f5f7fa",
    show: false,
    webPreferences: {
      preload: join(__dirname, "preload.cjs"),
      sandbox: true,
      contextIsolation: true,
      nodeIntegration: false,
      webviewTag: false,
      webSecurity: true,
    },
  })
  Menu.setApplicationMenu(null)
  win.webContents.setWindowOpenHandler(() => ({ action: "deny" }))
  win.webContents.on("will-navigate", (e) => e.preventDefault())
  // Opening the application or completing a project task must not initialize Studio.
  let studio: ReturnType<typeof connect> | undefined
  const send = <T>(cmd:unknown) => {
    checkStudio(cmd)
    studio ??= connect(["workspace", join(app.getPath("userData"), "studio.sqlite3")])
    return studio<T>(cmd)
  }
  const handle = (channel: string, fn: (input: any) => Promise<unknown>) => {
    ipcMain.handle(channel, (event, value) => {
      if (
        event.sender !== win.webContents ||
        event.senderFrame !== win.webContents.mainFrame ||
        event.senderFrame.url !== pathToFileURL(page).href
      )
        throw Error("无权访问")
      return fn(value)
    })
  }
  let appearance:WorkAppearance={theme:"light",size:"standard"}
  if (process.platform === "win32") {
    handle("shell-caption-theme", async value => {
      const {theme,size}=value??{}
      if ((theme!=="light"&&theme!=="dark")||!["compact","standard","large"].includes(size))
        throw Error("无效的外观")
      appearance={theme,size}
      win.setTitleBarOverlay(caption(theme === "dark"))
    })
  }
  const projects=registerProjectTasks(win, handle, connect, send)
  registerLibrary(win, handle, send, projects.list)
  registerPersonal(win, handle, send, ()=>appearance, projects)
  const workFocused=()=>!win.isDestroyed()&&win.isVisible()&&win.isFocused()&&win.isEnabled()&&!win.contentView.children.length
  const loop=createToolLoop(send,retiredStart,workFocused)
  win.on("blur",()=>{if(!win.isFocused())loop.blur()})
  handle("tool-loop-start",retiredStart)
  handle("tool-loop-status",value=>loop.status(value))
  handle("tool-loop-stop",value=>loop.stop(value))
  const rounds=createRoundGate(send,retiredStart,workFocused)
  handle("work-rounds-start",retiredStart)
  const resetLocal=()=>{rounds.reset();loop.reset()}
  win.webContents.on("did-start-navigation",(_event,_url,_same,main)=>{if(main)resetLocal()})
  win.webContents.on("render-process-gone",resetLocal)
  win.on("closed",resetLocal)
  registerIndex(win, handle, send)
  registerModels(win, handle, send)
  registerPortable(win,handle,send)
  registerInbox(win,handle,send)
  handle("tool-search", ({ board, mode, query }) => send({ op: "tool_search", board, task_mode: mode, query }))
  handle("tool-describe", (binding) => send({ op: "tool_describe", binding }))
  handle("chief-progress", ({ key, known }) => send({ op: "chief_progress", key, known }))
  handle("has-studio", async () => {
    try { return (await lstat(join(app.getPath("userData"), "studio.sqlite3"))).isFile() }
    catch (e) { if ((e as NodeJS.ErrnoException).code === "ENOENT") return false; throw e }
  })
  handle("workspace", async (cmd: Command) => {
    checkStudio(cmd)
    if (
      !cmd || reservedPlanKey(cmd) ||
      ![
        "state",
        "mode_default",
        "mode_decide",
        "board",
        "rename",
        "save",
        "note",
        "favorite",
        "decide",
        "plugin_configure",
        "propose",
        "review_atom",
        "chief_cancel",
        "chief_hold",
      ].includes(cmd.op)
    )
      throw Error("操作无效")
    if (cmd.op === "mode_decide") {
      const state = await send<Snapshot>({ op: "state" })
      const task = state.mode_tasks.find((t) => t.id === cmd.id && t.revision === cmd.revision)
      if (!task || !["accept", "reject", "revoke"].includes(cmd.decision))
        throw Error("任务结论已变化，请刷新后重试。")
      const revoke = cmd.decision === "revoke"
      if (task.outcome !== (revoke ? "accepted" : "pending"))
        throw Error("当前任务不能执行此操作。")
      const action = revoke ? "撤回验收" : cmd.decision === "accept" ? "验收通过" : "不采用"
      const detail = task.task_mode === "coding"
        ? "仅确认这份成果。未运行项目全套测试，也不会写回源码。"
        : "正文覆盖 " + task.covered + "/" + task.total + " 份资料。"
      const { response } = await dialog.showMessageBox(win, {
        type: "question",
        title: "任务验收",
        defaultId: 0,
        cancelId: 0,
        buttons: ["取消", action],
        message: action + " · " + task.title,
        detail: task.name + "\nSHA-256  " + task.hash + "\n\n" +
          (revoke ? "依赖这份成果的后续验收将失效，历史文件仍会保留。" : detail),
      })
      if (response !== 1) throw Error("已取消操作")
    }
    if (cmd.op === "review_atom" && cmd.decision !== "reject") {
      const state = await send<Snapshot>({ op: "state" })
      const atom = state.atoms.find((a) => a.id === cmd.id && a.board === cmd.board)
      const board = state.boards.find((b) => b.id === cmd.board)
      if (!atom || !board) throw Error("找不到这条知识")
      const approve = cmd.decision === "approve"
      const action = approve ? "确认生效" : "停用知识"
      const { response } = await dialog.showMessageBox(win, {
        type: "question",
        buttons: ["取消", action],
        cancelId: 0,
        defaultId: 0,
        title: "知识审核",
        message: action + " · " + atom.name + " v" + atom.version,
        detail:
          "适用画布 · " +
          board.name +
          "\n\n" +
          atom.body +
          "\n\n" +
          (approve
            ? "确认后可用于新简报，已有同名生效版本将被替换。"
            : "停用后新任务无法再引用这条知识，历史任务保留原版本。"),
      })
      if (response !== 1) throw Error("已取消操作")
    }
    if(cmd.op==="decide"&&(!Number.isSafeInteger(cmd.id)||cmd.id<=0||typeof cmd.accept!=="boolean"))
      throw Error("无效的验收请求。")
    if(cmd.op==="decide"&&cmd.accept&&!await rounds.canAccept(cmd.id))
      throw Error("原任务或交付依据已变化，请重新核对。")
    return send(cmd)
  })
  async function bytes(id: number) {
    if (!Number.isSafeInteger(id)) throw Error("找不到资料")
    return (await send<{ data: string }>({ op: "read", id })).data
  }
  handle("content", bytes)
  handle("find", async (query: string) => (await send<{ ids: number[] }>({ op: "search", query })).ids)
  handle("import", async (previous?: number) => {
    const pick = await dialog.showOpenDialog(win, {
      title: previous ? "选择同格式的新版本" : "导入到本机资料空间",
      properties: previous ? ["openFile"] : ["openFile", "multiSelections"],
      filters: [{ name: "文档、源码或图片", extensions: [...new Set([...Object.keys(types), ...sourceTypes, ...documentExtensions])] }],
    })
    if (pick.canceled || !pick.filePaths.length) return null
    if (pick.filePaths.length > 16) throw Error("每次最多导入 16 份资料。")
    const ids: number[] = []
    let snapshot!: Snapshot
    try {
      for (const file of pick.filePaths) {
        const name = basename(file)
        if (isDocument(name)) {
          const data = await bounded(file, documentLimit(name)).catch(() => {
            throw Error("请选择本机普通文件。文本、CSV 最大 1 MiB，Office、PDF 最大 7 MiB。")
          })
          try {
            snapshot = await importDocument(send, name, data, previous)
          } catch (e) {
            if (extname(name).toLowerCase() !== ".pdf" || !isImageOnlyPdfError(e)) throw e
            // Scans can still be preserved as original-only assets outside the AI intake.
            snapshot = await send<Snapshot>({op:"import",name,mime:"application/pdf",data:data.toString("base64"),previous})
          }
          ids.push(snapshot.result!)
          continue
        }
        const info = await lstat(file)
        const extension = extname(file).slice(1).toLowerCase()
        const mime = sourceTypes.has(extension) ? "text/plain" : Object.hasOwn(types, extension) ? types[extension] : undefined
        if (!mime || !info.isFile() || info.size > 8 * 1024 * 1024)
          throw Error("请选择不超过 8 MB 的普通文件。")
        if ((mime.startsWith("text/") || mime === "application/json") && info.size > 1024 * 1024)
          throw Error("源码和文本文件不能超过 1 MB。")
        const data = (await readFile(file)).toString("base64")
        snapshot = await send<Snapshot>({ op: "import", name: basename(file), mime, data, previous })
        ids.push(snapshot.result!)
      }
    } catch (e) {
      if (ids.length)
        throw Error("已导入前 " + ids.length + " 份到资料空间，其余未导入。请检查文件格式和大小。")
      throw e
    }
    return { ids, snapshot }
  })
  handle("export", async (id: number) => {
    const state = await send<Snapshot>({ op: "state" })
    const asset = state.assets.find((a) => a.id === id)
    if (!asset) throw Error("找不到资料")
    const original = await readOriginal(send, asset)
    const ext = original?.ext ?? (
      asset.mime === "text/x-diff" ? "patch" :
      asset.mime === "image/svg+xml" ? "svg" : Object.keys(types).find((k) => types[k] === asset.mime))
    if (!ext) throw Error("不支持导出此文件类型。")
    const name = basename(asset.name).replace(/\.[^.]+$/, "").replace(/[<>:"|?*]/g, "_")
    const result = await dialog.showSaveDialog(win, {
      defaultPath: name + "." + ext,
      filters: [{ name: "导出新文件", extensions: [ext] }],
    })
    if (result.canceled || !result.filePath) return false
    if (extname(result.filePath).toLowerCase() !== "." + ext) throw Error("请保留原文件类型。")
    const data = original?.bytes ?? Buffer.from(await bytes(id), "base64")
    try {
      await writeFile(result.filePath, data, { flag: "wx" })
    } catch {
      throw Error("无法写入，请选择尚不存在的文件名。")
    }
    return true
  })
  win.once("ready-to-show", () => win.show())
  await win.loadFile(page)
}
if (!app.requestSingleInstanceLock()) app.quit()
else {
  app.on("second-instance", () => {
    const w = BrowserWindow.getAllWindows()[0]
    w?.restore()
    w?.focus()
  })
  app.on("window-all-closed", () => app.quit())
  app
    .whenReady()
    .then(open)
    .catch(() => {
      dialog.showErrorBox("Centaurus", "启动失败，请检查程序文件。")
      app.quit()
    })
}
