import { dialog, type BrowserWindow } from "electron"
import { randomUUID } from "node:crypto"
import type { Bundle, ImportReview, Snapshot } from "../../shared/desktop"
import { scan } from "./portableScan"
export type Handle = (channel: string, fn: (value: any) => Promise<unknown>) => void
export type Send = <T>(cmd: unknown) => Promise<T>
export const positive = (n: unknown) => typeof n === "number" && Number.isSafeInteger(n) && n > 0

export function registerPortable(win: BrowserWindow, handle: Handle, send: Send) {
  let pending:
    | {
        path: string
        kind: "file" | "folder"
        token: string
        board: number
        review: Omit<ImportReview, "token">
      }
    | undefined
  let timeout: ReturnType<typeof setTimeout> | undefined
  let epoch = 0
  let busy = false
  const clear = () => {
    epoch++
    pending = undefined
    clearTimeout(timeout)
  }
  win.on("closed", clear)
  win.webContents.on("did-start-loading", clear)
  win.webContents.on("render-process-gone", clear)
  const confirm = async (message: string, detail: string, button: string) => {
    const response = await dialog.showMessageBox(win, {
      type: "question",
      message,
      detail,
      buttons: ["取消", button],
      cancelId: 0,
      defaultId: 0,
      noLink: true,
    })
    return response.response === 1
  }
  const stale = "预览已失效或文件发生变化，请重新选择。"
  handle("portable-preview", async ({ board, kind }) => {
    if (!positive(board) || busy || !["file", "folder"].includes(kind)) throw Error("请选择当前画布。")
    busy = true
    clear()
    const current = epoch
    try {
      await send({ op: "portable_list", board })
      const chosen = await dialog.showOpenDialog(win, {
        title: kind === "file" ? "选择 SKILL.md" : "选择本机插件目录",
        properties: [kind === "file" ? "openFile" : "openDirectory", "dontAddToRecent"],
        ...(kind === "file" ? { filters: [{ name: "技能", extensions: ["md"] }] } : {}),
      })
      if (chosen.canceled || chosen.filePaths.length !== 1) return null
      const path = chosen.filePaths[0]
      const review = await scan(path, kind)
      if (current !== epoch) return null
      const token = randomUUID()
      pending = { path, kind, token, board, review }
      timeout = setTimeout(clear, 300000)
      return { ...review, token }
    } catch {
      throw Error("无法预览。请检查清单、路径、重复键、文件大小与 UTF-8 编码。")
    } finally {
      busy = false
    }
  })
  handle("portable-discard", async (token) => {
    if (pending?.token === token) clear()
  })
  handle("portable-save", async (token) => {
    const grant = pending
    if (busy || !grant || token !== grant.token || grant.review.blocked) throw Error(stale)
    busy = true
    try {
      const { path, kind, board, review } = grant
      const { slug, version, files, connections } = review.bundle
      if (
        !(await confirm(
          review.bundle.origin === "skill" ? "确认导入技能？" : "确认导入插件？",
          slug +
            " · " +
            version +
            "\n" +
            files.length +
            " 份静态文件，" +
            connections.length +
            " 项待配置连接。所有画布可查看，需分别启用。不执行脚本或连接服务。",
          "保存静态内容",
        ))
      )
        return null
      const fresh = await scan(path, kind).catch(() => null)
      if (grant !== pending || !fresh || JSON.stringify(fresh) !== JSON.stringify(review)) {
        clear()
        throw Error(stale)
      }
      clear()
      return await send({ op: "portable_save", board, bundle: fresh.bundle })
    } finally {
      busy = false
    }
  })
  handle("portable-list", async (board) => send({ op: "portable_list", board }))
  handle("portable-read", async ({ board, id, revision }) =>
    send({ op: "portable_read", board, id, revision }),
  )
  handle("portable-switch", async ({ board, id, revision, enabled }) => {
    if (typeof enabled !== "boolean" || !positive(board) || !positive(id) || !positive(revision))
      throw Error(stale)
    if (enabled) {
      const target = (await send<Snapshot>({ op: "state" })).boards.find((b) => b.id === board)
      if (!target) throw Error(stale)
      const b = await send<Bundle>({ op: "portable_read", board, id, revision })
      if (
        !(await confirm(
          "允许画布「" + target.name + "」手动引用此版本？",
          b.slug + " · " + b.version + "\n仅切换此画布的技能版本。其他画布不受影响，外部连接保持关闭。",
          "启用此版本",
        ))
      )
        return null
    }
    return send({ op: "portable_switch", board, id, revision, enabled })
  })
  handle("portable-use", async ({ board, id, revision, item }) =>
    send({ op: "portable_use", board, id, revision, item }),
  )
}
