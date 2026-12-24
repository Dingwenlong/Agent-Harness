import { createHash } from "node:crypto"
import { lstat } from "node:fs/promises"
import { basename, dirname, join } from "node:path"
import { bounded, child, entries, identity, safeName, utf8 } from "../security/staticFiles"
import type { Bundle, ImportReview, Resource } from "../../shared/desktop"

const namePattern = /^[a-z0-9][a-z0-9_.+-]{0,79}$/i
export const secret =
  /(?:-----BEGIN [^-\r\n]*PRIVATE KEY-----|\b(?:bearer\s+[a-z0-9_.-]+|sk-[a-z0-9_-]{16,}|gh[pousr]_[a-z0-9]{20,})|(?:password|token|api[_-]?key|secret|authorization)\s*["']?\s*[:=]\s*["']?[^\s"']+)/i
const unsafe = /[\0\u202a-\u202e\u2066-\u2069]/u
function dimensions(width: number, height: number) {
  if (!width || !height || width > 4096 || height > 4096 || width * height > 4194304)
    throw Error("image too large")
}
export function manifest(data: Buffer) {
  const raw = utf8(data)
  const value = JSON.parse(raw)
  if (!value || typeof value !== "object" || Array.isArray(value)) throw Error("manifest")
  const stack: Set<string>[] = []
  // JSON.parse validates syntax; additionally reject duplicate and escaped aliases of a key.
  for (const token of raw.matchAll(/"(?:\\.|[^"\\])*"|[{}[\]]/g)) {
    if (token[0] === "{" || token[0] === "[") stack.push(new Set())
    else if (token[0] === "}" || token[0] === "]") stack.pop()
    else if (/^\s*:/.test(raw.slice(token.index! + token[0].length))) {
      const key = JSON.parse(token[0])
      const obj = stack.at(-1)!
      if (obj.has(key) || ["__proto__", "prototype", "constructor"].includes(key))
        throw Error("manifest key")
      obj.add(key)
    }
    if (stack.length > 12) throw Error("manifest depth")
  }
  return value as Record<string, any>
}

export async function scan(path: string, kind: "file" | "folder"): Promise<Omit<ImportReview, "token">> {
  const direct = kind === "file"
  if (direct && basename(path).toLowerCase() !== "skill.md") throw Error("not skill")
  const root = direct ? dirname(path) : path
  const before = await identity(root, true)
  const top = direct ? [basename(path)] : await entries(root, 256)
  const notes = new Set<string>()
  const sources: string[][] = []
  const files: Resource[] = []
  let total = 0,
    blocked = false,
    mcp = false,
    serial = 0,
    firstName = ""
  const capture = async (rel: string, max: number) => {
    if (++serial > 40 || rel.split("/").some((x) => !safeName(x)) || Buffer.byteLength(rel) > 260)
      throw Error("limit")
    const data = await bounded(join(root, rel), max)
    total += data.length
    if (total > 746000) throw Error("limit")
    sources.push([rel, createHash("sha256").update(data).digest("hex")])
    return data
  }
  const rootMeta = top.includes("plugin.json") ? manifest(await capture("plugin.json", 65536)) : null
  const legacy =
    top.includes(".codex-plugin") &&
    (await entries(child(root, ".codex-plugin"), 16)).includes("plugin.json")
      ? manifest(await capture(".codex-plugin/plugin.json", 65536))
      : null
  const info = rootMeta ?? legacy
  const dsh =
    top.some((n) => /^(?:cordis(?:\.config)?|dsh)(?:\.|$)/i.test(n)) || !!info?.cordis || !!info?.dsh
  const origin: Bundle["origin"] = dsh
    ? "dsh"
    : rootMeta?.host_api
      ? "native"
      : rootMeta
        ? "codex"
        : legacy
          ? "legacy"
          : "skill"
  if (dsh) notes.add("DSH · 只提取独立静态内容。Cordis、补丁和初始化均已隔离。")
  if (rootMeta && legacy) {
    if (
      [
        "name",
        "id",
        "version",
        "skills",
        "mcpServers",
        "mcp",
        "hooks",
        "apps",
        "extensions",
        "permissions",
        "requires",
      ].some((k) => JSON.stringify(rootMeta[k]) !== JSON.stringify(legacy[k]))
    ) {
      blocked = true
      notes.add("两份清单的标识、版本或能力声明冲突。请保留一份清单或单独导入技能。")
    } else notes.add("两份清单一致，采用根清单。")
  }
  const ext = info?.extensions?.["com.openai"]
  if (ext) notes.add("OpenAI 扩展仅作识别，未继承界面、账号、权限或市场信任。")
  if (
    !dsh &&
    (top.includes("mcp.json") ||
      top.includes(".mcp.json") ||
      info?.mcpServers ||
      info?.mcp ||
      ext?.mcpServers ||
      ext?.mcp)
  ) {
    mcp = true
    notes.add(
      "MCP · 待重新配置。仅保存存在连接声明这一信息，不读取独立配置文件，不保留端点、命令或密钥。",
    )
  }
  if (info?.hooks || ext?.hooks || top.includes("hooks"))
    notes.add("Hooks · 不可用。不会执行生命周期钩子。")
  if (info?.apps || info?.interface || ext?.apps || ext?.interface || top.includes(".app.json"))
    notes.add("应用与自定义前端 · 不可用。")
  if (info?.permissions || info?.dependencies || info?.runtime || info?.contributes?.tools)
    notes.add("运行时、工具、权限和依赖均不会转移。只可单独使用审核过的说明。")
  if (info?.required || info?.requires || info?.requiredCapabilities || ext?.required || ext?.requires) {
    notes.add("清单包含无法满足的必需项，请单独导入技能。")
    blocked = true
  }
  function reportCode(names: string[]) {
    if (
      names.some((n) =>
        /^(scripts?|hooks|node_modules|dist|src|package\.json)$|\.(?:m?js|cjs|ts|py|sh|bat|exe|ps1|dll|wasm|html|svg)$/i.test(
          n,
        ),
      )
    )
      notes.add("脚本、可执行模块与动态页面 · 不可用，未读取或执行。")
  }
  reportCode(top)
  async function resource(rel: string, skill: boolean) {
    const pic = /\.(png|jpe?g)$/i.test(rel)
    const data = await capture(rel, pic ? 131072 : 65536)
    if (pic) {
      // Limit decoded dimensions before allowing a raster into the preview.
      if (/\.png$/i.test(rel)) {
        if (data.length < 24 || data.toString("ascii", 12, 16) !== "IHDR") throw Error("png")
        dimensions(data.readUInt32BE(16), data.readUInt32BE(20))
      } else {
        let at = 2,
          found = false
        while (at + 9 < data.length && data[at] === 255) {
          const tag = data[at + 1],
            length = data.readUInt16BE(at + 2)
          if (length < 2 || at + length + 2 > data.length) break
          if ([192, 193, 194].includes(tag)) {
            dimensions(data.readUInt16BE(at + 7), data.readUInt16BE(at + 5))
            found = true
            break
          }
          at += length + 2
        }
        if (!found) throw Error("jpeg")
      }
      if (
        /\.png$/i.test(rel)
          ? data.subarray(0, 8).toString("hex") !== "89504e470d0a1a0a"
          : data.subarray(0, 3).toString("hex") !== "ffd8ff"
      )
        throw Error("invalid image")
      files.push({ kind: "image", path: rel, body: data.toString("base64") })
      return
    }
    let body = utf8(data).replace(/\r\n/g, "\n").trim()
    if (skill && body.startsWith("---\n")) {
      const m = /^---\n([\s\S]*?)\n---(?:\n|$)/.exec(body)
      if (!m) throw Error("front matter")
      const slug = /^name:\s*["']?([a-z0-9_.+-]+)["']?\s*$/im.exec(m[1])?.[1]
      if (!firstName && slug && namePattern.test(slug)) firstName = slug
      if (/^(?:allowed-tools|hooks|permissions|requires|dependencies):/im.test(m[1]))
        notes.add("技能中的工具与权限声明已忽略。")
      body = body.slice(m[0].length).trim()
    }
    if (!body || unsafe.test(body) || secret.test(body) || secret.test(rel)) {
      notes.add("已排除空白、含控制字符或疑似凭据的文本。")
      return
    }
    files.push({ kind: skill ? "skill" : "document", path: rel, body })
  }
  async function docs(base: string, names: string[]) {
    for (const sub of ["references", "assets", "docs"]) {
      if (!names.includes(sub)) continue
      const dir = base + sub
      const list = await entries(join(root, dir), 48)
      reportCode(list)
      for (const n of list) {
        if (n.startsWith(".") || !/\.(?:txt|md|png|jpe?g)$/i.test(n) || n.toLowerCase() === "skill.md") {
          notes.add("仅接受一级说明文档和 PNG、JPEG 静态图片。")
          continue
        }
        await resource(dir + "/" + n, false)
      }
    }
  }
  async function skillDir(base: string, names: string[]) {
    reportCode(names)
    const file = names.find((n) => n.toLowerCase() === "skill.md")
    if (file) await resource(base + file, true)
    if (!direct && (file || (!base && (info || dsh)))) await docs(base, names)
  }
  await skillDir("", top)
  if (!direct) {
    // Fixed, validated local roots only. Do not follow arbitrary manifest paths.
    const declared = info?.skills
    let dir = "skills"
    if (typeof declared === "string") {
      dir = declared.replace(/^\.\//, "").replace(/\/$/, "")
      if (!safeName(dir) || dir.startsWith(".")) throw Error("unsafe skill root")
    } else if (declared !== undefined) {
      notes.add("不支持自定义技能路径列表。请单独选择技能文件。")
      blocked = true
    }
    if (top.includes(dir)) {
      const names = await entries(child(root, dir), 48)
      reportCode(names)
      for (const n of names) {
        if (!safeName(n) || n.startsWith(".") || /^(scripts?|hooks|node_modules|dist|src)$/i.test(n))
          continue
        const folder = child(child(root, dir), n)
        const item = await lstat(folder)
        if (item.isSymbolicLink()) throw Error("link")
        if (item.isDirectory()) await skillDir(dir + "/" + n + "/", await entries(folder, 48))
      }
    }
  }
  if (files.length > 32) throw Error("too many resources")
  if (!files.length && !mcp) {
    blocked = true
    notes.add("没有可导入的静态内容。")
  }
  if ((await identity(root, true)).key !== before.key) throw Error("root changed")
  const source_hash = createHash("sha256")
    .update(JSON.stringify([sources, mcp, origin]))
    .digest("hex")
  const name = info?.name ?? info?.id ?? (firstName || basename(root))
  const slug =
    typeof name === "string" && namePattern.test(name) && !secret.test(name)
      ? name.toLowerCase()
      : "local-" + source_hash.slice(0, 12)
  const version = String(info?.version ?? "local-" + source_hash.slice(0, 12))
  if (!namePattern.test(version) || secret.test(version)) throw Error("invalid version")
  return {
    bundle: { slug, origin, version, source_hash, files, connections: mcp ? ["mcp-pending"] : [] },
    notes: [...notes],
    blocked,
  }
}
