import {applicationLocale} from "./runtime/applicationLocale"
import {languages,listenLocale,text} from "../shared/uiLocale"
import { app, BrowserWindow, dialog, ipcMain, Menu, nativeTheme, powerMonitor, safeStorage, session, Tray } from "electron"
import { release } from "node:os"
import { basename, extname, join } from "node:path"
import { pathToFileURL } from "node:url"
import { startDaemon } from "./runtime/daemon"
import { desktopWindow } from "./runtime/desktopWindow"
import { lstat, writeFile } from "node:fs/promises"
import { desktopProfile } from "./runtime/profile"
import { captionHeight, type Command, type Snapshot, type WorkAppearance } from "../shared/desktop"
import { registerPortable } from "./extensions/portable"
import { registerInbox } from "./native/inbox"
import { bounded } from "./security/staticFiles"
import { documentExtensions, documentLimit, FileImportError, importDocument, isDocument, isImageOnlyPdfError, readOriginal } from "./native/documents"
import { hasContent, registerLibrary } from "./native/library"
import { registerPersonal } from "./ipc/personal"
import { reservedPlanKey } from "./approval/planGate"
import { createRoundGate } from "./approval/roundGate"
import { registerIndex } from "./native/indexHost"
import { projectExitGuard } from "./tasks/projectLoop"
import { registerProjectTasks } from "./ipc/projectTasks"
import { retiredTaskMessage } from "../shared/transition"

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
let firstProfile: string | undefined
// Keep personal assets out of the Windows roaming profile. Preserve explicitly isolated test profiles.
if (
  process.platform === "win32" &&
  process.env.LOCALAPPDATA &&
  !app.commandLine.hasSwitch("user-data-dir")
) {
  const profile = desktopProfile(process.env.LOCALAPPDATA, app.isPackaged)
  firstProfile = profile.proof
  app.setPath("userData", profile.dir)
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

// Keep the native caption buttons on the same row as the workspace header.
const caption = (dark: boolean) => ({
  height: captionHeight,
  color: "#00000000",
  symbolColor: dark ? "#f2f4f9" : "#191d27",
})

// DWM composites the blurred desktop behind the client area. Keep the native
// window frame so resizing, snapping and the caption buttons remain available.
const acrylic = process.platform === "win32" && Number(release().split(".")[2]) >= 22621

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
      titleBarOverlay: caption(nativeTheme.shouldUseDarkColors),
      ...(acrylic && {backgroundMaterial: "acrylic" as const}),
    }),
    icon: join(__dirname, "centaurus.ico"),
    backgroundColor: acrylic ? "#00000000" : "#f5f7fa",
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
  const daemon=startDaemon(firstProfile)
  firstProfile=undefined
  let active=daemon
  const send = async <T>(cmd:unknown):Promise<T> => {
    checkStudio(cmd)
    if(await active.reattached)await projects.ensureLedger()
    return active.studio<T>(cmd)
  }
  let workspaceReady=false
  const handle = (channel: string, fn: (input: any) => Promise<unknown>) => {
    ipcMain.handle(channel, (event, value) => {
      if (
        (!workspaceReady&&channel!=="runtime"&&channel!=="shell-caption-theme"&&channel!=="locale") ||
        event.sender !== win.webContents ||
        event.senderFrame !== win.webContents.mainFrame ||
        event.senderFrame.url !== pathToFileURL(page).href
      )
        throw Error("无权访问")
      return fn(value)
    })
  }
  const locale=applicationLocale(snapshot=>{
    if(!win.isDestroyed()&&win.webContents.getURL()===pathToFileURL(page).href)
      win.webContents.send("locale-changed",snapshot)
  },async (language,revision)=>{
    if(win.isDestroyed()||!win.isVisible()||!win.isFocused()||!win.isEnabled()||win.contentView.children.length)return false
    const {response}=await dialog.showMessageBox(win,{
      type:"warning",title:text("locale.resolveUnknown"),message:text("locale.resolveTitle"),
      detail:text("locale.resolveDetail",{language:languages[language],revision:String(revision)}),
      buttons:[text("common.cancel"),text("locale.resolveUnknown")],cancelId:0,defaultId:0,noLink:true,
    })
    return response===1&&!win.isDestroyed()&&win.isVisible()&&win.isFocused()&&win.isEnabled()&&!win.contentView.children.length
  })
  handle("locale",async input=>{
    if(input?.action!=="current"&&(!win.isVisible()||!win.isFocused()||!win.isEnabled()||win.contentView.children.length))
      throw Error("ERR_LOCALE_FOCUS")
    if(input?.action==="revoke"&&Object.keys(input).length===1){
      const {response}=await dialog.showMessageBox(win,{
        type:"warning",title:text("locale.revoke"),message:text("locale.revokeTitle"),detail:text("locale.revokeDetail"),
        buttons:[text("common.cancel"),text("locale.revoke")],cancelId:0,defaultId:0,noLink:true,
      })
      if(response!==1||win.isDestroyed()||!win.isVisible()||!win.isFocused())return locale.invoke({action:"current"})
    }
    return locale.invoke(input)
  })
  win.on("focus",locale.refresh)
  win.once("closed",locale.dispose)
  let appearance:WorkAppearance={theme:"light",size:"standard"}
  let syncWorkAppearance:(look:WorkAppearance)=>void=()=>{}
  const validHex=(v:unknown):v is string=>typeof v==="string"&&/^#[0-9a-f]{6}$/i.test(v)
  const luminance=(hex:string)=>{
    const [r,g,b]=[1,3,5].map(i=>parseInt(hex.slice(i,i+2),16)/255)
      .map(c=>c<=0.04045?c/12.92:((c+0.055)/1.055)**2.4)
    return 0.2126*r+0.7152*g+0.0722*b
  }
  const contrast=(a:string,b:string)=>{
    const x=luminance(a),y=luminance(b)
    return (Math.max(x,y)+0.05)/(Math.min(x,y)+0.05)
  }
  if (process.platform === "win32") {
    handle("shell-caption-theme", async value => {
      const {theme,size,colors,followSystem=false}=value??{}
      if ((theme!=="light"&&theme!=="dark")||!["compact","standard","large"].includes(size)||typeof followSystem!=="boolean")
        throw Error("无效的外观")
      let clean:WorkAppearance["colors"]
      if (colors!==undefined) {
        if (!colors||typeof colors!=="object"||Array.isArray(colors)||
            Object.keys(colors).some(k=>!["accent","fill","paper","ink"].includes(k))||
            !validHex(colors.accent)||!validHex(colors.fill)||!validHex(colors.paper)||!validHex(colors.ink))
          throw Error("无效的外观")
        clean={
          accent:colors.accent.toUpperCase(),
          fill:colors.fill.toUpperCase(),
          paper:colors.paper.toUpperCase(),
          ink:colors.ink.toUpperCase(),
        }
        if (contrast(clean.ink,clean.paper)<4.5||contrast(clean.fill,"#FFFFFF")<4.5||contrast(clean.accent,clean.paper)<3)
          throw Error("无效的外观")
      }
      appearance={theme,size,...(clean?{colors:clean}:{})}
      const source=followSystem?"system":theme
      if(nativeTheme.themeSource!==source)nativeTheme.themeSource=source
      if(!acrylic)win.setBackgroundColor(clean?.paper??(theme==="dark"?"#16181d":"#f5f7fa"))
      win.setTitleBarOverlay(caption(theme === "dark"))
      syncWorkAppearance(appearance)
    })
  }
  win.once("ready-to-show", () => win.show())
  const host=await desktopWindow(win,daemon,handle,()=>win.loadFile(page))
  if(!host)return
  active=host.daemon
  const initialLocale=app.isPackaged&&process.platform==="win32"?locale.attach(active):Promise.resolve()
  const projects=registerProjectTasks(win, handle, active.tasks, send, active.closed,importSelection,
    {releaseRuns:active.releaseRuns,storage:safeStorage},active.history)
  powerMonitor.on("lock-screen",projects.invalidateDispatch)
  powerMonitor.on("suspend",projects.invalidateDispatch)
  win.once("closed",()=>{
    powerMonitor.off("lock-screen",projects.invalidateDispatch)
    powerMonitor.off("suspend",projects.invalidateDispatch)
  })
  if(active!==daemon||await active.reattached)await projects.ensureLedger()
  if(app.isPackaged && process.platform==="win32"){
    // Only the already-confirmed project loop can outlive this process. The
    // ordinary document lease is revoked on both exits, including background.
    const beforeClose=projectExitGuard(projects,{
      closed:()=>win.isDestroyed(),
      choose:async()=>(await dialog.showMessageBox(win,{
        title:text("exit.title"),message:text("exit.question"),
        detail:text("exit.detail"),
        type:"question",buttons:[text("common.cancel"),text("exit.continue"),text("exit.stop")],defaultId:0,cancelId:0,noLink:true,
      })).response,
      quit:()=>app.quit(),
      pending:()=>dialog.showErrorBox("Centaurus",text("exit.pending")),
    })
    app.on("before-quit",beforeClose)
    win.on("close",beforeClose)
    win.once("closed",()=>app.removeListener("before-quit",beforeClose))
  }else{
    // Keep the native host and its pipe alive only for previously approved
    // background work. A real Quit always releases the lease and closes stdin.
    let quitting=false,tray:Tray|undefined
    app.once("before-quit",()=>{quitting=true})
    const restore=()=>{if(!win.isDestroyed()){win.show();win.focus()}}
    const syncTray=()=>{
      tray?.setToolTip(text("tray.title"))
      tray?.setContextMenu(Menu.buildFromTemplate([
        {label:text("tray.show"),click:restore},
        {label:text("tray.quit"),click:()=>app.quit()},
      ]))
    }
    win.once("closed",listenLocale(syncTray))
    const clearTray=()=>{tray?.destroy();tray=undefined}
    win.on("close",event=>{
      if(quitting||!projects.background())return
      event.preventDefault()
      if(!tray){
        try{
          tray=new Tray(join(__dirname,"centaurus.ico"))
          syncTray()
          tray.on("click",restore)
        }catch{
          clearTray()
          win.minimize()
          return
        }
      }
      win.hide()
    })
    win.on("show",clearTray)
    win.once("closed",clearTray)
  }
  registerLibrary(win, handle, send, projects.list)
  syncWorkAppearance=registerPersonal(win, handle, send, ()=>appearance, projects, active).syncAppearance
  const workFocused=()=>!win.isDestroyed()&&win.isVisible()&&win.isFocused()&&win.isEnabled()&&!win.contentView.children.length
  handle("tool-loop-start",retiredStart)
  handle("tool-loop-status",retiredStart)
  handle("tool-loop-stop",retiredStart)
  const rounds=createRoundGate(send,retiredStart,workFocused)
  handle("work-rounds-start",retiredStart)
  const resetLocal=()=>rounds.reset()
  win.webContents.on("did-start-navigation",(_event,_url,_same,main)=>{if(main)resetLocal()})
  win.webContents.on("render-process-gone",resetLocal)
  win.on("closed",resetLocal)
  registerIndex(win, handle, send)
  registerPortable(win,handle,send)
  registerInbox(win,handle,send)
  handle("tool-search", ({ board, mode, query }) => send({ op: "tool_search", board, task_mode: mode, query }))
  handle("tool-describe", (binding) => send({ op: "tool_describe", binding }))
  handle("chief-progress", ({ key, known }) => send({ op: "chief_progress", key, known }))
  handle("has-studio",hasContent)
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
        "delete_board",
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
    if (cmd.op === "delete_board") {
      if (!Number.isSafeInteger(cmd.board) || cmd.board <= 0 || !Number.isSafeInteger(cmd.revision) || cmd.revision <= 0)
        throw Error("画布参数无效")
      return projects.deleteBoard(cmd.board,cmd.revision)
    }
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
  handle("import", async (arg?: number | { previous?: number; space?: string }) => {
    const previous = typeof arg === "number" ? arg : arg?.previous
    const space = typeof arg === "object" && arg !== null ? arg.space : undefined
    if (space !== undefined && (typeof space !== "string" || !/^[0-9a-f]{32}$/.test(space)))
      throw Error("项目参数无效。")
    const pick = await dialog.showOpenDialog(win, {
      title: previous ? "选择同格式的新版本" : "导入到本机资料库",
      properties: previous ? ["openFile"] : ["openFile", "multiSelections"],
      filters: [{ name: "文档、源码或图片", extensions: [...new Set([...Object.keys(types), ...sourceTypes, ...documentExtensions])] }],
    })
    if (pick.canceled || !pick.filePaths.length) return null
    if (pick.filePaths.length > 16) throw Error("每次最多导入 16 份资料。")
    return importSelection(pick.filePaths,space,previous)
  })
  async function importSelection(paths:string[],space?:string,previous?:number){
    const ids: number[] = []
    let snapshot!: Snapshot
    try {
      for (const file of paths) {
        const name = basename(file)
        if (isDocument(name)) {
          const data = await bounded(file, documentLimit(name)).catch(() => {
            throw new FileImportError("请选择本机普通文件。文本、CSV 最大 1 MiB，Office、PDF 最大 7 MiB。")
          })
          try {
            snapshot = await importDocument(send, name, data, previous, undefined, space)
          } catch (e) {
            if (extname(name).toLowerCase() !== ".pdf" || !isImageOnlyPdfError(e)) throw e
            // Scans can still be preserved as original-only assets outside the AI intake.
            snapshot = await send<Snapshot>({op:"import",name,mime:"application/pdf",data:data.toString("base64"),previous,...(space?{space}:{})})
          }
          ids.push(snapshot.result!)
          continue
        }
        const info = await lstat(file)
        const extension = extname(file).slice(1).toLowerCase()
        const mime = sourceTypes.has(extension) ? "text/plain" : Object.hasOwn(types, extension) ? types[extension] : undefined
        if (!mime) throw new FileImportError("文件格式不受支持，请选择文档、源码或图片。")
        if (!info.isFile() || info.size > 8 * 1024 * 1024)
          throw new FileImportError("请选择不超过 8 MiB 的普通文件。")
        if ((mime.startsWith("text/") || mime === "application/json") && info.size > 1024 * 1024)
          throw new FileImportError("源码和文本文件不能超过 1 MiB。")
        const data = (await bounded(file,8*1024*1024)).toString("base64")
        snapshot = await send<Snapshot>({ op: "import", name: basename(file), mime, data, previous, ...(space ? { space } : {}) })
        ids.push(snapshot.result!)
      }
    } catch (e) {
      if (ids.length)
        throw new FileImportError("已导入前 " + ids.length + " 份到资料库，其余未导入。"+
          (e instanceof FileImportError ? e.message : "请检查文件格式和大小。"))
      throw e
    }
    return { ids, snapshot }
  }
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
  workspaceReady=true
  // Never infer the locale from Chromium or the operating system. If the
  // writer is unreachable, display the bundled default and keep listening.
  let deadline:ReturnType<typeof setTimeout>|undefined
  try{await Promise.race([initialLocale,new Promise<void>(resolve=>{deadline=setTimeout(resolve,2500)})])}
  finally{clearTimeout(deadline)}
  await host.ready()
}
if (!app.requestSingleInstanceLock()) app.quit()
else {
  app.on("second-instance", () => {
    const w = BrowserWindow.getAllWindows()[0]
    w?.show()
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
