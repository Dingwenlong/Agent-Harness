import { dialog, type BrowserWindow } from "electron"
import { randomUUID } from "node:crypto"
import { join } from "node:path"
import { Worker } from "node:worker_threads"
import type { IndexInfo, IndexName, Snapshot } from "../../shared/desktop"

type Handle = (channel: string, fn: (input: any) => Promise<unknown>) => void
type Pending = { resolve: (result: any) => void; reject: (error: Error) => void }
type Ready = Omit<IndexInfo, "session" | "board"> & { rootId: string; paths: IndexName[] }
const expired = "项目授权已失效，请重新选择目录。"
const positive = (id: unknown) => typeof id === "number" && Number.isSafeInteger(id) && id > 0
const validId = (id: number) => positive(id) && id <= 600

// Absolute paths stay in the main process and its worker. Renderer IDs have meaning only
// within one random grant and never form a path or a daemon command directly.
export function registerIndex(win: BrowserWindow, handle: Handle, send: <T>(cmd: unknown) => Promise<T>) {
  let active: ReturnType<typeof start> | undefined
  let generation = 0
  let choosing = false

  function revoke() {
    generation++
    const old = active
    active = undefined
    old?.stop()
  }
  function current(session: unknown) {
    if (!active || active.session !== session) throw Error(expired)
    return active
  }
  function start(root: string, board: number, expected?: string) {
    const session = randomUUID()
    const worker = new Worker(join(__dirname, "indexWorker.cjs"), {
      workerData: { root, expected },
      resourceLimits: { maxOldGenerationSizeMb: 256 },
    })
    const pending = new Map<number, Pending>()
    let sequence = 0
    let stopped = false
    let idle: ReturnType<typeof setTimeout> | undefined
    function retireWhenIdle() {
      clearTimeout(idle)
      if (!stopped && pending.size === 0)
        idle = setTimeout(() => { if (!pending.size) stop() }, 300_000)
    }
    const ready = new Promise<Ready>((resolve, reject) => pending.set(0, { resolve, reject }))
    function stop(message = expired) {
      if (stopped) return
      stopped = true
      clearTimeout(idle)
      clearTimeout(timeout)
      if (active?.session === session) active = undefined
      for (const p of pending.values()) p.reject(Error(message))
      pending.clear()
      void worker.terminate()
      if (!win.isDestroyed?.() && !win.webContents.isDestroyed?.())
        win.webContents.send?.("index-closed", session)
    }
    const timeout = setTimeout(() => stop("索引超时，请选择更小的项目目录。"), 60000)
    worker.on("message", ({ seq, result, error }) => {
      const p = pending.get(seq)
      if (!p) return
      pending.delete(seq)
      if (seq === 0) clearTimeout(timeout)
      if (error) {
        p.reject(Error(error))
        if (seq === 0) stop()
      } else p.resolve(result)
      retireWhenIdle()
    })
    worker.on("error", () => stop("无法读取项目索引，请缩小目录范围重试。"))
    worker.on("exit", () => stop())
    async function query(op: "search" | "detail" | "pin", value: unknown) {
      if (stopped || pending.has(0)) throw Error(expired)
      if (pending.size >= 16) throw Error("查询过于频繁，请稍后再试。")
      clearTimeout(idle)
      const seq = ++sequence
      const result = await new Promise<unknown>((resolve, reject) => {
        pending.set(seq, { resolve, reject })
        worker.postMessage({ seq, op, value })
      })
      current(session)
      return result
    }
    return { root, board, session, ready, query, stop }
  }
  async function connect(root: string, board: number, expected?: string): Promise<IndexInfo> {
    revoke()
    try {
      active = start(root, board, expected)
    } catch {
      throw Error("无法启动本地索引。")
    }
    const { session, ready } = active
    const { name, count, bytes, skipped, limited } = await ready
    current(session)
    return { session, board, name, count, bytes, skipped, limited }
  }

  win.on("closed", revoke)
  win.webContents.on("did-start-loading", revoke)
  win.webContents.on("render-process-gone", revoke)
  handle("index-open", async (board) => {
    if (!positive(board) || choosing) throw Error("请先选择可用画布。")
    choosing = true
    const version = generation
    try {
      const state = await send<Snapshot>({ op: "state" })
      if (version !== generation || !state.boards.some((b) => b.id === board)) throw Error(expired)
      const result = await dialog.showOpenDialog(win, {
        title: "选择本机源码目录（只读）",
        buttonLabel: "允许只读索引",
        properties: ["openDirectory", "dontAddToRecent"],
      })
      if (result.canceled || result.filePaths.length !== 1) return null
      if (version !== generation) throw Error(expired)
      return await connect(result.filePaths[0], board)
    } finally {
      choosing = false
    }
  })
  handle("index-refresh", async (session) => {
    const grant = current(session)
    const { rootId } = await grant.ready
    current(session)
    return connect(grant.root, grant.board, rootId)
  })
  handle("index-close", async (session) => {
    current(session)
    revoke()
  })
  handle("index-names", async (input) => {
    const grant = current(input?.session)
    if (input.board !== grant.board) throw Error(expired)
    // Reading the path projection must not extend the worker's idle lease.
    const { paths } = await grant.ready
    current(grant.session)
    return paths
  })
  handle("index-search", async (input) => {
    if (typeof input?.query !== "string" || input.query.length > 512) throw Error("请输入最多 512 个字符。")
    return current(input.session).query("search", input.query)
  })
  handle("index-detail", async (input) => {
    if (!validId(input?.id)) throw Error("无效文件编号。")
    return current(input.session).query("detail", input.id)
  })
  handle("index-import", async (input) => {
    const { session, revision, ids } = input ?? {}
    if (!positive(revision) || !Array.isArray(ids) || ids.length < 1 || ids.length > 4 ||
        !ids.every(validId) || new Set(ids).size !== ids.length)
      throw Error("请选取 1 至 4 份不同的源码。")
    const grant = current(session)
    const files = await grant.query("pin", ids)
    current(session)
    const result = await send<Snapshot & { ids: number[] }>({
      op: "index_import", board: grant.board, revision, files,
    })
    const { ids: saved, ...snapshot } = result
    return { ids: saved, snapshot }
  })
}
