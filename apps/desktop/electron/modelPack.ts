import { app, dialog, type BrowserWindow } from "electron"
import { createHash } from "node:crypto"
import { createReadStream, createWriteStream } from "node:fs"
import { lstat, mkdtemp, rename, unlink, rmdir } from "node:fs/promises"
import { join, isAbsolute } from "node:path"
import { pipeline } from "node:stream/promises"
import { Transform } from "node:stream"
import type { ModelSource, Snapshot } from "../shared"

// esbuild embeds this list. The selected folder cannot add code or change the digests.
const manifest: Record<string, string> = require("../models-win.json")
const licenses = ["LICENSE-Qwen", "LICENSE-LLVM-OpenMP", "LICENSE-llama.cpp"]
const approved = [...Object.keys(manifest), ...licenses]
const sourceError = "请选择完整的离线模型目录。请检查模型、引擎、许可文件和剩余空间。"

async function install(root: string, signal: AbortSignal) {
  if (!isAbsolute(root) || root.startsWith("\\\\") || !(await lstat(root)).isDirectory())
    throw Error(sourceError)
  const profile = app.getPath("userData")
  const dest = join(profile, "qwen-pack-v1")
  const existing = await lstat(dest).catch((e: NodeJS.ErrnoException) => {
    if (e.code !== "ENOENT") throw e
    return null
  })
  if (existing) throw Error("已有本机模型包，请校验后启用。")
  let bytes = 0
  for (const name of approved) {
    const stat = await lstat(join(root, name))
    bytes += stat.size
    if (
      !stat.isFile() ||
      stat.isSymbolicLink() ||
      stat.size === 0 ||
      bytes > 1800000000 ||
      (licenses.includes(name) && stat.size > 1024 * 1024)
    )
      throw Error(sourceError)
  }
  const scratch = await mkdtemp(join(profile, ".qwen-import-"))
  let published = false
  try {
    for (const name of approved) {
      signal.throwIfAborted()
      const hash = createHash("sha256")
      const file = join(root, name)
      const stat = await lstat(file)
      if (!stat.isFile() || stat.isSymbolicLink()) throw Error(sourceError)
      let remaining = stat.size
      if (remaining > (licenses.includes(name) ? 1024 * 1024 : 1200000000)) throw Error(sourceError)
      const bounded = new Transform({
        transform(chunk: Buffer, _encoding, cb) {
          remaining -= chunk.length
          if (remaining < 0) return cb(Error(sourceError))
          hash.update(chunk)
          cb(null, chunk)
        },
      })
      await pipeline(
        createReadStream(file),
        bounded,
        createWriteStream(join(scratch, name), { flags: "wx" }),
        { signal },
      )
      if (remaining !== 0 || (manifest[name] && hash.digest("hex") !== manifest[name]))
        throw Error(sourceError)
    }
    signal.throwIfAborted()
    await rename(scratch, dest)
    published = true
  } finally {
    if (!published) {
      // Only files we staged. Never recursively delete the user's input directory.
      for (const name of approved) await unlink(join(scratch, name)).catch(() => {})
      await rmdir(scratch).catch(() => {})
    }
  }
}

type Handle = (channel: string, fn: (arg: any) => Promise<unknown>) => void
export function registerModels(
  win: BrowserWindow,
  handle: Handle,
  send: <T>(cmd: unknown) => Promise<T>,
) {
  let active: AbortController | undefined
  let copying = false
  const abort = () => {
    if (copying) active?.abort()
  }
  win.on("closed", abort)
  win.webContents.on("render-process-gone", abort)
  handle("model-cancel", async () => abort())
  handle("model-pack", async (action: ModelSource | "import") => {
    if (active || !["bundled", "installed", "off", "import"].includes(action))
      throw Error("请等待当前模型操作完成。")
    const attempt = new AbortController()
    active = attempt
    try {
      let source: ModelSource
      if (action === "import") {
        copying = true
        const choice = await dialog.showOpenDialog(win, {
          title: "选择已下载的离线包 resources/models 目录",
          properties: ["openDirectory"],
        })
        if (choice.canceled || choice.filePaths.length !== 1 || attempt.signal.aborted) return null
        try {
          await install(choice.filePaths[0], attempt.signal)
        } catch {
          if (attempt.signal.aborted) return null
          throw Error(sourceError)
        }
        copying = false
        source = "installed"
      } else source = action
      return await send<Snapshot>({ op: "model_select", source })
    } finally {
      copying = false
      active = undefined
    }
  })
}
