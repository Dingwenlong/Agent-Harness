import { lstat, realpath, open, opendir } from "node:fs/promises"
import { join, resolve, isAbsolute } from "node:path"

export function safeName(name: string) {
  return (
    !!name &&
    !/[<>:"/\\|?*\x00-\x1f\u202a-\u202e\u2066-\u2069]/u.test(name) &&
    !/[. ]$/.test(name) &&
    !/^(con|prn|aux|nul|com[0-9]|lpt[0-9])(\.|$)/i.test(name) &&
    Buffer.byteLength(name) <= 180
  )
}
export async function identity(path: string, dir: boolean) {
  if (!isAbsolute(path) || path.startsWith("\\\\") || path.startsWith("//")) throw Error("local only")
  const m = await lstat(path, { bigint: true })
  if (m.isSymbolicLink() || (dir ? !m.isDirectory() : !m.isFile() || m.nlink !== 1n))
    throw Error("not a plain path")
  const actual = resolve(await realpath(path))
  if (
    process.platform === "win32"
      ? actual.toLowerCase() !== resolve(path).toLowerCase()
      : actual !== resolve(path)
  )
    throw Error("link")
  return {
    key: String(m.dev) + ":" + String(m.ino),
    stamp: [m.dev, m.ino, m.size, m.mtimeNs, m.ctimeNs].join(":"),
    size: Number(m.size),
  }
}
export async function entries(path: string, limit: number) {
  const before = await identity(path, true)
  const names = new Set<string>(),
    result: string[] = []
  const dir = await opendir(path)
  for await (const item of dir) {
    const key = item.name.normalize("NFC").toLowerCase()
    if (names.has(key) || result.length >= limit) throw Error("directory limit")
    names.add(key)
    result.push(item.name)
  }
  if ((await identity(path, true)).key !== before.key) throw Error("changed")
  return result.sort()
}
export async function bounded(path: string, limit: number, stamp?: string) {
  const before = await identity(path, false)
  if (before.size < 1 || before.size > limit || (stamp && stamp !== before.stamp))
    throw Error("changed or too large")
  const handle = await open(path, "r")
  try {
    const stat = await handle.stat({ bigint: true })
    if ([stat.dev, stat.ino, stat.size, stat.mtimeNs, stat.ctimeNs].join(":") !== before.stamp)
      throw Error("file replaced")
    const data = Buffer.alloc(before.size + 1)
    let pos = 0
    while (pos < data.length) {
      const { bytesRead } = await handle.read(data, pos, data.length - pos, pos)
      if (!bytesRead) break
      pos += bytesRead
    }
    if (pos !== before.size || (await identity(path, false)).stamp !== before.stamp)
      throw Error("changed")
    return data.subarray(0, pos)
  } finally {
    await handle.close()
  }
}
export const utf8 = (data: Buffer) => new TextDecoder("utf-8", { fatal: true }).decode(data)
export function child(dir: string, name: string) {
  if (!safeName(name)) throw Error("invalid path")
  return join(dir, name)
}
