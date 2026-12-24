import { dialog, type BrowserWindow } from "electron"
import { watch, type FSWatcher } from "node:fs"
import { basename } from "node:path"
import { createHash, randomUUID } from "node:crypto"
import type { Asset, InboxEntry, InboxState, Snapshot } from "../../shared/desktop"
import { positive, type Handle, type Send } from "../extensions/portable"
import { identity, entries, bounded, child, safeName } from "../security/staticFiles"
import { documentLimit, importDocument, isDocument } from "./documents"

type Session = {
  path: string
  key: string
  state: InboxState
  files: Map<string, { name: string; stamp: string; source: string; change?: InboxEntry["change"] }>
  watcher?: FSWatcher
  timer?: ReturnType<typeof setTimeout>
  changes?: ReturnType<typeof setTimeout>
  generation: number
  attempts: number
  dirty: number
}
const expired = "文件夹授权或文件版本已变化，请刷新或重新连接。"
const hash = (input: string | Buffer) => createHash("sha256").update(input).digest("hex")
const canonical = (name: string) => process.platform === "win32" ? name.toLowerCase() : name
const maxFolders = 12

function latest(assets: Asset[]) {
  const bySource = new Map<string, Asset>()
  for (const asset of assets) {
    if (asset.folder_key && asset.version > (bySource.get(asset.folder_key)?.version ?? 0))
      bySource.set(asset.folder_key, asset)
  }
  return bySource
}

export function registerInbox(win: BrowserWindow, handle: Handle, send: Send) {
  // Only session IDs authorize operations. A card fingerprint never grants read access.
  const sessions = new Map<string, Session>()
  const states = () => Array.from(sessions.values(), s => s.state).filter(info => info.revision > 0)
  const liveSession = (s: Session) => sessions.get(s.state.session) === s
  let opening = false,
    executing = false,
    epoch = 0
  const emit = () => {
    if (!win.isDestroyed() && !win.webContents.isDestroyed())
      win.webContents.send("inbox-update", states())
  }
  function stop(s: Session) {
    s.generation++
    clearTimeout(s.timer)
    if (s.changes) {
      clearTimeout(s.changes)
      s.changes = undefined
      s.state.changed = true
    }
    s.watcher?.close()
    s.watcher = undefined
    s.state.watch = "manual"
  }
  function close(s: Session) {
    sessions.delete(s.state.session)
    stop(s)
  }
  function disconnect(board?: number) {
    epoch++
    for (const s of sessions.values()) if (!board || s.state.board === board) close(s)
  }
  win.on("closed", () => disconnect())
  win.webContents.on("did-start-loading", () => disconnect())
  win.webContents.on("render-process-gone", () => disconnect())
  function guard(s: Session) {
    if (!liveSession(s)) throw Error(expired)
  }
  async function check(s: Session) {
    guard(s)
    let key = ""
    try {
      key = (await identity(s.path, true)).key
    } catch {}
    guard(s)
    if (key !== s.key) {
      close(s)
      emit()
      throw Error(expired)
    }
  }
  async function refresh(s: Session, state: Snapshot) {
    await check(s)
    const dirty = s.dirty
    const visible: InboxEntry[] = []
    const files: Session["files"] = new Map()
    const sources = latest(state.assets)
    const before = new Map(Array.from(s.files.values(), item => [item.source, item]))
    let skipped = 0
    const items = await entries(s.path, 256)
    for (const name of items) {
      if (name.startsWith(".") || !safeName(name) || !isDocument(name)) continue
      guard(s)
      const file = await identity(child(s.path, name), false).catch(() => null)
      if (!file || file.size > documentLimit(name) || !file.size) {
        skipped++
        continue
      }
      const source = hash(JSON.stringify([s.state.card, canonical(name)]))
      const old = before.get(source)
      before.delete(source)
      const previous = sources.get(source)
      const change = old && old.stamp !== file.stamp ? "modified" :
        !old && s.state.revision > 0 ? "added" : old?.change
      const id = randomUUID()
      visible.push({ id, name, size: file.size, previous: previous?.id, change })
      files.set(id, { name, stamp: file.stamp, source, change })
    }
    await check(s)
    if (s.dirty === dirty) {
      clearTimeout(s.changes)
      s.changes = undefined
    }
    s.files = files
    s.state = {
      ...s.state,
      entries: visible.sort((a, b) => Number(!!b.change) - Number(!!a.change)),
      skipped,
      deleted: Array.from(before.values(), file => file.name),
      revision: s.state.revision + 1,
      changed: s.dirty !== dirty,
    }
    emit()
  }

  async function listen(s: Session, generation: number) {
    const live = () => liveSession(s) && s.generation === generation
    await check(s)
    if (!live()) return
    let failed = false
    const retry = () => {
      if (!live() || failed) return
      failed = true
      s.watcher?.close()
      s.watcher = undefined
      s.state.changed = true
      if (++s.attempts > 3) {
        s.state.watch = "stopped"
        emit()
        return
      }
      s.state.watch = "retrying"
      emit()
      s.timer = setTimeout(
        () => {
          if (live()) void listen(s, generation).catch(() => {})
        },
        1000 * 2 ** (s.attempts - 1),
      )
    }
    try {
      s.watcher = watch(s.path, { recursive: false, persistent: false }, () => {
        if (!live() || failed) return
        s.dirty++
        if (s.state.changed || s.changes) return
        s.changes = setTimeout(() => {
          s.changes = undefined
          if (live()) {
            s.state.changed = true
            emit()
          }
        }, 300)
      })
      s.watcher.once("error", retry)
      s.watcher.once("close", retry)
      s.state.watch = "watching"
      emit()
    } catch {
      retry()
    }
  }
  handle("inbox-open", async ({ board, card }) => {
    if (!positive(board) || opening || (card !== undefined && (typeof card !== "string" || !/^[a-f0-9]{64}$/.test(card))))
      throw Error("请选择当前画布。")
    if (sessions.size >= maxFolders) throw Error("每张画布最多同时连接 12 个文件夹。")
    if (states().some(s => s.board !== board)) throw Error("请先断开其他画布的文件夹。")
    opening = true
    const before = epoch
    let pending: Session | undefined
    let reason = "无法连接。请选择最多 256 个条目的本机普通目录。"
    try {
      const state = await send<Snapshot>({ op: "state" })
      if (!state.boards.some(b => b.id === board) || before !== epoch) throw Error(expired)
      const chosen = await dialog.showOpenDialog(win, {
        title: "连接本机文件夹，仅列出当前层的文档名称和大小",
        buttonLabel: "允许列出文件",
        properties: ["openDirectory", "dontAddToRecent"],
      })
      if (chosen.canceled || chosen.filePaths.length !== 1 || before !== epoch) return null
      const path = chosen.filePaths[0]
      const { key } = await identity(path, true)
      if (epoch !== before) return null
      // Include the directory identity to avoid updating unrelated imports if a
      // different folder is created at the old location. Paths remain in memory.
      const fingerprint = hash(JSON.stringify(["inbox-v1", board, key, canonical(path)]))
      if (card && card !== fingerprint) {
        reason = "所选目录与原卡片不一致。如需连接其他目录，请使用「连接文件夹」。"
        throw Error(expired)
      }
      if (Array.from(sessions.values()).some(s => s.key === key)) {
        reason = "该文件夹已经连接。"
        throw Error(expired)
      }
      const s: Session = {
        path,
        key,
        files: new Map(),
        generation: 0,
        attempts: 0,
        dirty: 0,
        state: {
          session: randomUUID(),
          card: fingerprint,
          name: basename(path) || "本机文件夹",
          board,
          watch: "manual",
          revision: 0,
          entries: [],
          skipped: 0,
          deleted: [],
          changed: false,
        },
      }
      pending = s
      sessions.set(s.state.session, s)
      await refresh(s, state)
      return s.state
    } catch {
      if (pending && liveSession(pending)) {
        close(pending)
        emit()
      }
      throw Error(reason)
    } finally {
      opening = false
    }
  })
  handle("inbox-status", async () => states()[0] ?? null)
  handle("inbox-list", async () => states())
  handle("inbox-disconnect", async board => {
    if (!positive(board)) throw Error(expired)
    disconnect(board)
    emit()
  })
  handle("inbox-action", async ({ session: id, action }) => {
    const s = sessions.get(id)
    if (!s) throw Error(expired)
    if (action === "close") {
      close(s)
      emit()
      return null
    }
    if (action === "pause") {
      stop(s)
      emit()
      return s.state
    }
    if (executing) throw Error("请稍候。")
    executing = true
    try {
      if (action === "refresh") {
        await refresh(s, await send<Snapshot>({ op: "state" }))
      } else if (action === "watch") {
        if (!["manual", "stopped"].includes(s.state.watch)) throw Error(expired)
        const generation = s.generation
        const answer = await dialog.showMessageBox(win, {
          type: "question",
          buttons: ["取消", "允许监听"],
          cancelId: 0,
          defaultId: 0,
          noLink: true,
          message: "允许本次会话持续监听文件夹变化？",
          detail:
            s.state.name +
            "\n仅监听当前目录的变化信号，不自动读取正文、导入文件或启动任务。切换画布或退出后断开。",
        })
        guard(s)
        if (answer.response === 1 && generation === s.generation) {
          s.attempts = 0
          await listen(s, generation)
        }
      } else throw Error(expired)
      return s.state
    } catch {
      throw Error(expired)
    } finally {
      executing = false
    }
  })
  handle("inbox-import", async ({ session: id, revision, id: fileId }) => {
    const s = sessions.get(id)
    const item = s?.files.get(fileId)
    const entry = s?.state.entries.find(e => e.id === fileId)
    if (executing || !s || !item || !entry || s.state.revision !== revision || s.state.changed)
      throw Error(expired)
    executing = true
    let failure = expired
    try {
      const answer = await dialog.showMessageBox(win, {
        type: "question",
        message: entry.previous ? "核对并更新资料版本？" : "将文件复制到本机资料库？",
        // Show the full source in the trusted native prompt so two folders
        // with the same display name are still unambiguous at consent time.
        detail: child(s.path, item.name) +
          (entry.previous ? "\n内容相同会复用已导入的副本。内容变化会保存新版本，相关知识需要复核。" : "") +
          "\n只在本机读取并保存当前版本，不修改源文件。之后的变化需要重新确认。",
        buttons: ["取消", "导入此文件"],
        cancelId: 0,
        defaultId: 0,
        noLink: true,
      })
      if (answer.response !== 1) return null
      const path = child(s.path, item.name)
      const verify = async () => {
        await check(s)
        const file = await identity(path, false)
        guard(s)
        if (file.stamp !== item.stamp || s.state.revision !== revision || s.state.changed)
          throw Error(expired)
      }
      await verify()
      const data = await bounded(path, documentLimit(item.name), item.stamp)
      const state = await send<Snapshot>({ op: "state" })
      const previous = latest(state.assets).get(item.source)
      if (previous?.id !== entry.previous) throw Error(expired)
      await verify()
      let snapshot: Snapshot
      if (previous && hash(data) === (previous.original_hash ?? previous.hash)) {
        snapshot = { ...state, result: previous.id }
      } else {
        failure = "文档解析失败，请检查文件格式、大小和加密状态。"
        // The worker may have spent time parsing Office/PDF. Recheck the
        // exact session and file version immediately before the durable write.
        const guarded: Send = async <T>(cmd: unknown) => {
          failure = expired
          await verify()
          return send<T>(cmd)
        }
        const boardSpace = state.boards.find(b => b.id === s.state.board)?.space ?? undefined
        snapshot = await importDocument(guarded, item.name, data, previous?.id, item.source, boardSpace)
      }
      if (liveSession(s) && snapshot.result) {
        // Rotate the single-use file handle, retaining metadata for explicit reuse.
        const next = randomUUID()
        s.files.delete(fileId)
        s.files.set(next, {...item, change: undefined})
        s.state.entries = s.state.entries.map(e => e.id === fileId
          ? { id: next, name: e.name, size: e.size, previous: snapshot.result! } : e)
        emit()
      }
      return snapshot
    } catch {
      throw Error(failure)
    } finally {
      executing = false
    }
  })
}
