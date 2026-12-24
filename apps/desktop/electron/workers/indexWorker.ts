// A worker owns one ephemeral project snapshot. Only paths discovered by
// walking the native picker selection can enter the file table.
import { createHash } from "node:crypto"
import { lstat, open, opendir, realpath } from "node:fs/promises"
import { basename, extname, isAbsolute, join, parse, relative, resolve, sep } from "node:path"
import { parentPort, workerData } from "node:worker_threads"
import { CodeIndex } from "./symbols"

const port = parentPort!
const root = resolve(workerData.root)
const files = new Map<number, { id: number; path: string; text: string; hash: string }>()
const MAX_FILE = 128 * 1024
const MAX_BYTES = 8 * 1024 * 1024
const ignored = new Set([
  "node_modules", "vendor", "target", "build", "dist", "out", "coverage",
  "secrets", "credentials", "private-keys", "private_keys",
  "bin", "obj", "venv", "__pycache__", "generated", "bower_components",
])
const extensions = new Set([
  ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".cts",
  ".py", ".rs", ".go", ".java", ".cs", ".kt", ".swift",
  ".c", ".cpp", ".cc", ".h", ".hpp", ".vue", ".css", ".html", ".sql",
])
const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true })

function permitted(name: string) {
  return name.length > 0 && name.trim() === name && !name.startsWith(".") &&
    !name.endsWith(".") && !name.toLowerCase().endsWith(".asar") &&
    /^[\p{Alphabetic}\p{N} ._()+-]+$/u.test(name) &&
    !/^(con|prn|aux|nul|com[\d¹²³]|lpt[\d¹²³]) *(?:\.|$)/i.test(name)
}
function ordinarySource(name: string) {
  return extensions.has(extname(name).toLowerCase()) &&
    !/(?:^|[._ -])(?:min|secrets?|credentials?|passwords?|tokens?|private[-_]?keys?|env)(?:[._ -]|$)/i.test(name)
}
function identity(stat: { dev: bigint; ino: bigint }) {
  return stat.dev + ":" + stat.ino
}
function inside(path: string) {
  const rel = relative(root, path)
  return rel !== ".." && !rel.startsWith(".." + sep) && !isAbsolute(rel)
}

async function checkDirectory(dir: string) {
  const stat = await lstat(dir, { bigint: true })
  if (!stat.isDirectory() || stat.isSymbolicLink() || !inside(dir) || relative(dir, await realpath(dir)) !== "")
    throw Error()
  return identity(stat)
}

async function readPinned(path: string) {
  const full = join(root, path)
  if (!inside(full) || relative(full, await realpath(full)) !== "") throw Error()
  const before = await lstat(full, { bigint: true })
  if (!before.isFile() || before.isSymbolicLink() || before.nlink !== 1n ||
      before.size <= 0n || before.size > MAX_FILE) throw Error()
  const handle = await open(full, "r")
  try {
    const stat = await handle.stat({ bigint: true })
    if (!stat.isFile() || stat.nlink !== 1n || identity(stat) !== identity(before) ||
        stat.size !== before.size || stat.mtimeNs !== before.mtimeNs ||
        relative(full, await realpath(full)) !== "") throw Error()
    const data = Buffer.alloc(Number(stat.size))
    let offset = 0
    while (offset < data.length) {
      const read = await handle.read(data, offset, data.length - offset, offset)
      if (!read.bytesRead) throw Error()
      offset += read.bytesRead
    }
    const after = await handle.stat({ bigint: true })
    if (stat.size !== after.size || stat.mtimeNs !== after.mtimeNs || after.nlink !== 1n ||
        identity(await lstat(full, { bigint: true })) !== identity(stat)) throw Error()
    const text = decoder.decode(data)
    if (!text.trim() || /[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f\u2028-\u202e\u2066-\u2069]|\r(?!\n)/.test(text) ||
        text.includes("<|") || text.split("\n").some((line) => /^(?:~~~|\x60{3}|<<<<<<<|=======|>>>>>>>)/.test(line.trimStart())) ||
        /-----BEGIN [^-]{0,64}PRIVATE KEY-----/.test(text) ||
        text.replace(/\n$/, "").split("\n", 5001).length > 5000) throw Error()
    return { path, text, hash: createHash("sha256").update(data).digest("hex") }
  } finally {
    await handle.close()
  }
}

async function scan() {
  if (root === parse(root).root || /^(?:\\\\|\/\/)/.test(root) ||
      /(?:^|[\\/])[^\\/]*\.asar(?:[\\/]|$)/i.test(root)) throw Error()
  const rootId = await checkDirectory(root)
  if (workerData.expected && workerData.expected !== rootId) throw Error()
  const queue = [""]
  const names = new Set<string>()
  let bytes = 0, skipped = 0, entries = 0, limited = false
  walk: for (const folder of queue) {
    const dir = join(root, folder)
    try {
      await checkDirectory(dir)
      const candidates: string[] = []
      for await (const item of await opendir(dir)) {
        if (++entries > 10000) { limited = true; break }
        const path = folder ? folder + "/" + item.name : item.name
        if (item.isSymbolicLink() || !permitted(item.name) || Buffer.byteLength(item.name) > 255 || Array.from(path).length > 255) {
          skipped++
          continue
        }
        if (item.isDirectory()) {
          if (ignored.has(item.name.toLowerCase())) skipped++
          else if (path.split("/").length > 14) { skipped++; limited = true }
          else queue.push(path)
        } else if (item.isFile() && ordinarySource(item.name)) candidates.push(path)
        else skipped++
      }
      for (const path of candidates.sort()) {
        if (files.size === 600) { limited = true; break }
        if (names.has(path.toLowerCase())) { skipped++; continue }
        try {
          const file = await readPinned(path)
          const size = Buffer.byteLength(file.text)
          if (bytes + size > MAX_BYTES) { limited = true; break walk }
          const id = files.size + 1
          files.set(id, { ...file, id })
          names.add(path.toLowerCase())
          bytes += size
        } catch {
          skipped++
        }
      }
    } catch {
      if (!folder) throw Error()
      skipped++
    }
    if (files.size >= 600 || entries > 10000 || bytes >= MAX_BYTES) { limited = true; break }
  }
  if (await checkDirectory(root) !== rootId) throw Error()
  const index = new CodeIndex([...files.values()])
  port.on("message", async ({ seq, op, value }) => {
    try {
      let result
      if (op === "search") result = index.search(value)
      else if (op === "detail" && files.has(value)) result = index.detail(value)
      else if (op === "pin") {
        if (await checkDirectory(root) !== rootId) throw Error()
        const pinned = []
        for (const id of value) {
          const file = files.get(id)
          if (!file) throw Error()
          const current = await readPinned(file.path)
          if (current.hash !== file.hash) throw Error()
          pinned.push(current)
        }
        if (await checkDirectory(root) !== rootId) throw Error()
        result = pinned
      } else throw Error()
      port.postMessage({ seq, result })
    } catch {
      port.postMessage({ seq, error: op === "pin" ? "文件已变化或不可访问，请重新索引后再选取。" : "索引查询无效，请重新选择。" })
    }
  })
  // Reuse the authorized snapshot for filename lookup without a second walk.
  const paths = Array.from(files.values(), ({ id, path }) => ({ id, path }))
  port.postMessage({ seq: 0, result: { rootId, name: basename(root), count: files.size, bytes, skipped, limited, paths } })
}

scan().catch(() => port.postMessage({ seq: 0, error: "无法建立索引。请选择可读的本机项目目录，避开磁盘根目录和链接。" }))
