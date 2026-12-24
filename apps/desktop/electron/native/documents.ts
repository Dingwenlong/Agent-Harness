import { createHash } from "node:crypto"
import { extname, join } from "node:path"
import { Worker } from "node:worker_threads"
import type { Asset, Snapshot } from "../../shared/desktop"
import type { Send } from "../extensions/portable"
import { safeName } from "../security/staticFiles"

const formats = {
  txt: "text/plain", md: "text/markdown", markdown: "text/markdown", csv: "text/csv",
  doc: "text/plain", docx: "text/plain", xls: "text/csv", xlsx: "text/csv", pdf: "text/plain",
}
const MiB = 1024 * 1024
// Only fixed, user-facing validation messages may cross the project IPC boundary.
export class FileImportError extends Error {}
export const pdfWithoutText = "PDF 没有可提取的文字，请先进行 OCR 识别。"
export const isImageOnlyPdfError = (error: unknown) => error instanceof Error && error.message === pdfWithoutText
const extension = (name: string) => extname(name).slice(1).toLowerCase()
export const documentExtensions = Object.keys(formats)
export const isDocument = (name: string) => Object.hasOwn(formats, extension(name))
export function documentLimit(name: string) {
  if (!isDocument(name)) return 0
  return /^(txt|md|markdown|csv)$/.test(extension(name)) ? MiB : 7 * MiB
}

// Preserve the original bytes when transcoding a file with a UTF-16 BOM.
export function decodeDocumentText(bytes: Uint8Array) {
  const encoding = bytes[0] === 255 && bytes[1] === 254 ? "utf-16le"
    : bytes[0] === 254 && bytes[1] === 255 ? "utf-16be" : "utf-8"
  let text: string
  try {
    text = new TextDecoder(encoding, { fatal: true }).decode(bytes)
  } catch {
    throw new FileImportError("无法解码，请将文件另存为 UTF-8 或带字节序标记的 UTF-16。")
  }
  if (text.includes("\0")) throw new FileImportError("文件含二进制内容，请选择纯文本。")
  return text
}

// The per-worker V8 heap cap does not cover backing buffers. All main-process
// document entry points share this limit. Do not queue additional byte copies.
let activeParsers = 0

// The parser receives only a byte copy and a known extension. Do not hand
// filenames, folder permissions, callbacks or renderer-provided URLs to it.
function extract(ext: string, bytes: Buffer): Promise<string> {
  if (activeParsers >= 2) return Promise.reject(new FileImportError("已有两份文档正在解析，请稍后重试。"))
  activeParsers++
  return new Promise<string>((resolve, reject) => {
    const data = Uint8Array.from(bytes)
    const worker = new Worker(join(__dirname, "documentWorker.mjs"), {
      workerData: { ext, data }, transferList: [data.buffer],
      resourceLimits: { maxOldGenerationSizeMb: 192, maxYoungGenerationSizeMb: 16 },
      env: {}, stdout: true, stderr: true,
    })
    worker.stdout.resume()
    worker.stderr.resume()
    let done = false
    const finish = (message?: string, text?: string) => {
      if (done) return
      done = true
      clearTimeout(timer)
      // Release the slot only after the old worker has fully exited.
      void worker.terminate().then(() => {
        if (text !== undefined) resolve(text)
        else reject(new FileImportError(message || "无法解析文件。请确认格式正确、文件未损坏或加密。"))
      }, () => reject(new FileImportError("未能结束文档解析，请稍后重试。")))
    }
    const timer = setTimeout(() => finish("解析超时，请拆分文件后重试。"), 20000)
    worker.once("error", () => finish())
    worker.once("exit", () => finish())
    worker.once("message", ({ error, text }) => finish(error, text))
  }).finally(() => { activeParsers-- })
}

export async function parseDocument(name: string, bytes: Buffer) {
  if (!safeName(name) || !isDocument(name)) throw new FileImportError("文件名或文档格式不受支持。")
  if (!bytes.length || bytes.length > documentLimit(name))
    throw new FileImportError("文件为空或超过限制。文本和 CSV 最多 1 MiB，Office 和 PDF 最多 7 MiB。")
  const ext = extension(name) as keyof typeof formats
  const text = ["txt", "md", "markdown"].includes(ext)
    ? decodeDocumentText(bytes)
    : await extract(ext, bytes)
  if (!text.trim() || text.includes("\0")) throw new FileImportError("未找到可提炼的文字。")
  if (Buffer.byteLength(text) > MiB) throw new FileImportError("提取出的文本超过 1 MiB，请拆分文件后重试。")
  return { text, mime: formats[ext] }
}

export async function importDocument(
  send: Send, name: string, bytes: Buffer, previous?: number, folderKey?: string, space?: string,
) {
  return saveParsedDocument(send, name, bytes, await parseDocument(name, bytes), previous, folderKey, space)
}

// Only the main process keeps this pair. A project draft may approve the same
// snapshot much later, after the file on disk has been replaced or deleted.
export function saveParsedDocument(
  send: Send, name: string, bytes: Buffer, { text, mime }: { text: string; mime: string },
  previous?: number, folderKey?: string, space?: string,
) {
  const extracted = Buffer.from(text)
  return send<Snapshot>({
    op: "import_document", name, mime, data: extracted.toString("base64"), previous,
    original: extracted.equals(bytes) ? undefined : bytes.toString("base64"),
    folder_key: folderKey,
    ...(space ? { space } : {}),
  })
}

export async function readOriginal(send: Send, asset: Asset) {
  if (!asset.original_hash) return null
  if (!isDocument(asset.name) || asset.origin !== "import") throw Error("原件类型不符。")
  const { data } = await send<{ data: string }>({ op: "read_original", id: asset.id })
  const bytes = Buffer.from(data, "base64")
  if (createHash("sha256").update(bytes).digest("hex") !== asset.original_hash)
    throw Error("无法验证文档原件，请重新导入。")
  return { ext: extension(asset.name), bytes }
}
