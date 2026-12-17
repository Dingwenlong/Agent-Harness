import { dialog, type BrowserWindow } from "electron"
import { watch, type FSWatcher } from "node:fs"
import { basename } from "node:path"
import { randomUUID } from "node:crypto"
import type { InboxState } from "../shared"
import { positive, type Handle, type Send } from "./portable"
import { identity, entries, bounded, child, safeName, utf8 } from "./staticFiles"

type Session = {
  path: string
  key: string
  state: InboxState
  files: Map<string, { name: string; stamp: string }>
  watcher?: FSWatcher
  timer?: ReturnType<typeof setTimeout>
  changes?: ReturnType<typeof setTimeout>
  generation: number
  attempts: number
  dirty: number
}
const expired = "文件夹授权或文件版本已变化，请刷新或重新连接。"
export function registerInbox(win: BrowserWindow, handle: Handle, send: Send) {
  let session: Session | undefined
  let opening = false,
    executing = false,
    epoch = 0
  const emit = () => {
    if (!win.isDestroyed() && !win.webContents.isDestroyed())
      win.webContents.send("inbox-update", session?.state ?? null)
  }
  function stop(s: Session) {
    s.generation++
    clearTimeout(s.timer)
    clearTimeout(s.changes)
    s.changes = undefined
    s.watcher?.close()
    s.watcher = undefined
    s.state.watch = "manual"
  }
  function close() {
    epoch++
    if (session) stop(session)
    session = undefined
  }
  win.on("closed", close)
  win.webContents.on("did-start-loading", close)
  win.webContents.on("render-process-gone", close)
  function guard(s: Session) {
    if (s !== session) throw Error(expired)
  }
  async function check(s: Session) {
    let key = ""
    try {
      key = (await identity(s.path, true)).key
    } catch {}
    guard(s)
    if (key !== s.key) {
      close()
      emit()
      throw Error(expired)
    }
  }
  async function refresh(s: Session) {
    await check(s)
    const dirty = s.dirty
    const visible: InboxState["entries"] = []
    const files: Session["files"] = new Map()
    const items = await entries(s.path, 256)
    for (const name of items) {
      if (name.startsWith(".") || !safeName(name) || !/\.(md|txt)$/i.test(name)) continue
      const file = await identity(child(s.path, name), false).catch(() => null)
      if (!file || file.size > 262144 || !file.size) continue
      const id = randomUUID()
      visible.push({ id, name, size: file.size })
      files.set(id, { name, stamp: file.stamp })
    }
    await check(s)
    s.files = files
    s.state = {
      ...s.state,
      entries: visible,
      revision: s.state.revision + 1,
      changed: s.dirty !== dirty,
    }
    emit()
  }

  async function listen(s: Session, generation: number) {
    const live = () => s === session && s.generation === generation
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
  handle("inbox-open", async (board) => {
    if (!positive(board) || opening || session) throw Error("请先断开当前文件夹。")
    opening = true
    const before = epoch
    try {
      await send({ op: "portable_list", board })
      const chosen = await dialog.showOpenDialog(win, {
        title: "选择本地资料收件箱，仅列出当前层的 Markdown 和文本文件",
        buttonLabel: "允许列出文件",
        properties: ["openDirectory", "dontAddToRecent"],
      })
      if (chosen.canceled || chosen.filePaths.length !== 1 || before !== epoch) return null
      const path = chosen.filePaths[0]
      const { key } = await identity(path, true)
      if (epoch !== before) return null
      const s: Session = {
        path,
        key,
        files: new Map(),
        generation: 0,
        attempts: 0,
        dirty: 0,
        state: {
          session: randomUUID(),
          name: basename(path),
          board,
          watch: "manual",
          revision: 0,
          entries: [],
          changed: false,
        },
      }
      session = s
      await refresh(s)
      return s.state
    } catch {
      if (before === epoch) close()
      throw Error("无法连接。请选择最多 256 个条目的本机普通目录。")
    } finally {
      opening = false
    }
  })
  handle("inbox-status", async () => session?.state ?? null)
  handle("inbox-action", async ({ session: id, action }) => {
    const s = session
    if (!s || id !== s.state.session) throw Error(expired)
    if (action === "close") {
      close()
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
        await refresh(s)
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
    const s = session
    const item = s?.files.get(fileId)
    if (executing || !s || !item || s.state.session !== id || s.state.revision !== revision)
      throw Error(expired)
    executing = true
    try {
      const answer = await dialog.showMessageBox(win, {
        type: "question",
        message: "将文件复制到本机资料空间？",
        detail: item.name + "\n仅导入当前版本，之后的变化需要重新确认。",
        buttons: ["取消", "导入此文件"],
        cancelId: 0,
        defaultId: 0,
        noLink: true,
      })
      if (answer.response !== 1) return null
      await check(s)
      const data = await bounded(child(s.path, item.name), 262144, item.stamp)
      if (utf8(data).includes("\0")) throw Error(expired)
      await check(s)
      if (s.state.revision !== revision || !s.files.delete(fileId)) throw Error(expired)
      const snapshot = await send({
        op: "import",
        name: item.name,
        mime: /\.md$/i.test(item.name) ? "text/markdown" : "text/plain",
        data: data.toString("base64"),
      })
      if (s === session) {
        s.state.entries = s.state.entries.filter((e) => e.id !== fileId)
        emit()
      }
      return snapshot
    } catch {
      throw Error(expired)
    } finally {
      executing = false
    }
  })
}
