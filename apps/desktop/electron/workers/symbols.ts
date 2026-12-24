// The host has already selected the source snapshots. No compiler host, module
// loader, tsconfig, repository scripts or filesystem lookups are used here.
import { posix } from "node:path"
import * as ts from "typescript"
import type { IndexDetail, IndexHit } from "../../shared/desktop"

type Source = Pick<IndexDetail, "id" | "path" | "text">
type Location = Pick<IndexHit, "line" | "end">
type Definition = IndexDetail["symbols"][number]
type Candidate = Location & { file: IndexDetail; score: number; reason: string }
const maxSymbols = 256
const maxImports = 128
const maxResults = 50

function definition(file: IndexDetail, name: string, kind: string, line: number, end: number) {
  if (file.symbols.length >= maxSymbols || !name || name.length > 160 || /[\r\n\0]/.test(name)) return
  file.symbols.push({ name, kind, line, end })
}

function dependency(file: IndexDetail, specifier: string, line: number) {
  if (file.imports.length >= maxImports || !specifier || specifier.length > 300 || /[\r\n\0]/.test(specifier)) return
  if (!file.imports.some((item) => item.specifier === specifier)) file.imports.push({ specifier, line })
}

function parseScript(file: IndexDetail, ext: string) {
  const js = [".js", ".jsx", ".mjs", ".cjs"].includes(ext)
  const kind = ext === ".tsx" ? ts.ScriptKind.TSX : ext === ".jsx" ? ts.ScriptKind.JSX
    : js ? ts.ScriptKind.JS : ts.ScriptKind.TS
  const tree = ts.createSourceFile(file.path, file.text, ts.ScriptTarget.Latest, false, kind)
  file.language = (js ? "JavaScript" : "TypeScript") + " · 语法树"
  const row = (pos: number) => tree.getLineAndCharacterOfPosition(pos).line + 1
  const pending: ts.Node[] = [tree]
  while (pending.length) {
    const node = pending.pop()!
    const start = () => row(node.getStart(tree))
    const add = (name: ts.DeclarationName | undefined, kind: string) => {
      if (name && (ts.isIdentifier(name) || ts.isStringLiteral(name) || ts.isPrivateIdentifier(name)))
        definition(file, name.text, kind, start(), row(Math.max(0, node.end - 1)))
    }
    let spec: ts.Expression | undefined
    if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) spec = node.moduleSpecifier
    else if (ts.isImportEqualsDeclaration(node) && ts.isExternalModuleReference(node.moduleReference))
      spec = node.moduleReference.expression
    else if (ts.isCallExpression(node) && (node.expression.kind === ts.SyntaxKind.ImportKeyword ||
      (ts.isIdentifier(node.expression) && node.expression.text === "require"))) spec = node.arguments[0]
    else if (ts.isFunctionDeclaration(node)) add(node.name, "函数")
    else if (ts.isClassDeclaration(node)) add(node.name, "类")
    else if (ts.isMethodDeclaration(node) || ts.isGetAccessorDeclaration(node) || ts.isSetAccessorDeclaration(node))
      add(node.name, "方法")
    else if (ts.isVariableDeclaration(node) || ts.isPropertyDeclaration(node) || ts.isPropertyAssignment(node)) {
      const init = node.initializer
      if (init && (ts.isArrowFunction(init) || ts.isFunctionExpression(init))) add(node.name, "函数")
      else if (init && ts.isClassExpression(init)) add(node.name, "类")
      else if (!ts.isPropertyAssignment(node)) add(node.name, "变量")
    } else if (ts.isTypeAliasDeclaration(node)) add(node.name, "类型")
    else if (ts.isInterfaceDeclaration(node)) add(node.name, "接口")
    else if (ts.isEnumDeclaration(node)) add(node.name, "枚举")
    if (spec && ts.isStringLiteralLike(spec)) dependency(file, spec.text, start())
    if (file.symbols.length >= maxSymbols && file.imports.length >= maxImports) break
    // Iterative preorder traversal, with no retained trees or parent pointers.
    const children: ts.Node[] = []
    ts.forEachChild(node, (child) => { children.push(child) })
    for (let i = children.length - 1; i >= 0; i--) pending.push(children[i])
  }
}

function parseLexical(file: IndexDetail, ext: string) {
  const language = new Map([[".py", "Python"], [".rs", "Rust"], [".go", "Go"]]).get(ext)
  file.language = (language || ext.slice(1).toUpperCase() || "文本") + " · 词法"
  const lines = file.text.split("\n")
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i].slice(0, 1024).trimStart()
    if (!line || line.startsWith("//")) continue
    const symbol = (name: string, kind: string, end = i + 1) => definition(file, name, kind, i + 1, end)
    const link = (name: string) => dependency(file, name, i + 1)
    if (ext === ".py") {
      const decl = /^(?:async\s+)?(class|def)\s+([\p{L}_][\p{L}\p{N}_]*)/u.exec(line)
      if (decl) {
        let end = i + 1
        const indent = lines[i].search(/\S/)
        for (let j = i + 1; j < Math.min(i + 12, lines.length); j++) {
          const at = lines[j].search(/\S/)
          if (at < 0) continue
          if (at <= indent) break
          end = j + 1
        }
        symbol(decl[2], decl[1] === "def" ? "函数" : "类", end)
      }
      const from = /^from\s+([.\w]+)\s+import\s+(\w+)/.exec(line)
      if (from) link(/^\.+$/.test(from[1]) ? from[1] + from[2] : from[1])
      const modules = /^import\s+([^#;]+)/.exec(line)
      if (modules) for (const m of modules[1].split(",")) link(m.trim().split(/\s+/)[0])
    } else if (ext === ".rs") {
      const src = line.replace(/^pub(?:\([^)]*\))?\s+/, "")
      const decl = /^(?:(?:async|unsafe|const)\s+)*(fn|struct|enum|trait|type|mod|const|static)\s+(\w+)/.exec(src)
      if (decl) {
        symbol(decl[2], decl[1] === "fn" ? "函数" : decl[1])
        if (decl[1] === "mod" && src.includes(";")) link(decl[2])
      }
      const use = /^use\s+((?:crate|self|super)::[\w:]+)/.exec(src)
      if (use) link(use[1])
    } else if (ext === ".go") {
      const decl = /^(func|type)\s+(?:\([^)]*\)\s+)?(\w+)/.exec(line)
      if (decl) symbol(decl[2], decl[1] === "func" ? "函数" : "类型")
      const spec = /^import\s+(?:[\w.]+\s+)?"([^"]+)"/.exec(line)
      if (spec) link(spec[1])
    } else {
      const decl = /^(?:(?:export|async|public|private|static|abstract)\s+)*(class|interface|function|fun|func|struct|enum|const|let)\s+([\w$]+)/.exec(line)
      if (decl) symbol(decl[2], decl[1])
      const include = /^#\s*include\s+"([^"]+)"/.exec(line)
      if (include) link(include[1])
    }
  }
}

function extract(src: Source): IndexDetail {
  const file: IndexDetail = { id: src.id, path: src.path, text: src.text, language: "", symbols: [], imports: [], usedBy: [] }
  const ext = posix.extname(src.path).toLowerCase()
  if (/^\.(?:[cm]?[jt]s|[jt]sx)$/.test(ext)) {
    try {
      parseScript(file, ext)
      return file
    } catch {
      // Even deeply nested or malformed input should leave the other files usable.
      file.symbols = []
      file.imports = []
    }
  }
  parseLexical(file, ext)
  return file
}

// Only search the supplied paths. Bare packages and computed modules have
// no authority to load additional code, run resolution hooks or read disk.
function resolveLocal(byPath: Map<string, IndexDetail>, from: string, spec: string) {
  const dir = posix.dirname(from)
  const ext = posix.extname(from).toLowerCase()
  const find = (paths: string[]) => {
    for (const name of paths) {
      if (name.startsWith("../") || posix.isAbsolute(name)) continue
      const match = byPath.get(name)
      if (match) return match
    }
  }
  if (ext === ".py") {
    const dots = spec.match(/^\.+/)?.[0].length || 0
    const module = spec.slice(dots).replaceAll(".", "/")
    const base = dots ? posix.join(dir, "../".repeat(dots - 1), module) : module
    return find([base + ".py", base + "/__init__.py"])
  }
  if (ext === ".rs") {
    let root = dir
    const parts = spec.split("::")
    if (parts[0] === "crate") {
      parts.shift()
      const src = from.lastIndexOf("src/")
      root = src < 0 ? "." : from.slice(0, src + 3)
    } else if (parts[0] === "self") parts.shift()
    while (parts[0] === "super") {
      parts.shift()
      root = posix.dirname(root)
    }
    while (parts.length) {
      const stem = posix.join(root, ...parts)
      const local = find([stem + ".rs", stem + "/mod.rs"])
      if (local) return local
      parts.pop()
    }
    return
  }
  if (ext === ".go" || spec.includes("\\") || posix.isAbsolute(spec)) return
  const base = posix.join(dir, spec)
  if (/^\.(?:c|cc|h|cpp|hpp)$/.test(ext)) return find([base])
  if (!/^\.\.?(?:\/|$)/.test(spec)) return
  const suffixes = [".ts", ".tsx", ".js", ".jsx", ".mts", ".mjs", ".cts", ".cjs", ".d.ts"]
  const stem = base.replace(/\.(?:[cm]?js|jsx)$/, "")
  return find([base, ...suffixes.map((s) => stem + s), ...suffixes.map((s) => posix.join(base, "index" + s))])
}

const stop = new Set(("a an the and or to in for of on from by this is please add fix change update find " +
  "function method variable class file import export return const let async js ts jsx tsx py rs go").split(" "))

function termsOf(query: string) {
  const words = query.match(/[a-z0-9_$]+|[\p{Script=Han}]+/gu) || []
  const terms = words.flatMap((w) => w.split(/请|帮我|修复|修改|调整|定位|查找|更新|函数|方法|变量|文件|问题|逻辑|的/))
    .filter((w) => w.length >= 2 && !stop.has(w))
  if (!terms.length && words.length === 1) return words
  return [...new Set(terms)].sort((a, b) => b.length - a.length).slice(0, 12)
}

function containsPath(query: string, path: string) {
  for (let at = query.indexOf(path); at >= 0; at = query.indexOf(path, at + 1)) {
    if (!/[\w$.-]/.test(query[at - 1] ?? "") && !/[\w$.-]/.test(query[at + path.length] ?? "")) return true
  }
  return false
}

function locate(file: IndexDetail, query: string, terms: string[]): Candidate | undefined {
  const path = file.path.toLowerCase()
  const base = posix.basename(path)
  const stem = posix.basename(base, posix.extname(base))
  // An explicit path wins over a same-named declaration elsewhere.
  const pathScore = path !== base && containsPath(query, path) ? 600
    : containsPath(query, base) ? 300 : terms.includes(stem) ? 85
    : terms.some((word) => word.length >= 3 && stem.includes(word)) ? 55 : 0
  let best: Definition | undefined
  let symbolScore = 0
  for (const symbol of file.symbols) {
    const name = symbol.name.toLowerCase()
    const score = terms.includes(name) ? 160 + Math.min(30, name.length)
      : terms.some((word) => word.length >= 3 && name.includes(word)) ? 95 : 0
    if (score > symbolScore) {
      best = symbol
      symbolScore = score
    }
  }
  if (best) {
    return { file, line: best.line, end: best.end, score: pathScore + symbolScore, reason: best.kind + " · " + best.name }
  }
  const text = file.text.toLowerCase()
  let at = text.indexOf(query)
  let bodyScore = at >= 0 ? 45 : 0
  for (const word of terms) {
    const found = text.indexOf(word)
    if (found < 0) continue
    if (at < 0) at = found
    bodyScore = Math.min(65, bodyScore + 10)
  }
  if (!pathScore && !bodyScore) return
  const line = at < 0 ? 1 : text.slice(0, at).split("\n").length
  let owner: Definition | undefined
  for (const s of file.symbols) if (s.line <= line && line <= s.end && s.end - s.line < 12) owner = s
  return { file, line: owner?.line ?? line, end: owner?.end ?? line, score: pathScore + bodyScore,
    reason: pathScore ? "文件路径" : "正文命中" }
}

function hit(file: IndexDetail, loc: Location, reason: string, role: IndexHit["role"]): IndexHit {
  const { id, path } = file
  const line = loc.line
  const excerpt = (file.text.split("\n", line)[line - 1] ?? "").trim().slice(0, 160)
  return { id, path, line, end: Math.min(loc.end, line + 11), excerpt, reason, role }
}

const firstLine = { line: 1, end: 1 }

export class CodeIndex {
  private files = new Map<number, IndexDetail>()

  constructor(files: Source[]) {
    const byPath = new Map<string, IndexDetail>()
    for (const src of files) {
      if (!Number.isSafeInteger(src.id) || src.id <= 0 || this.files.has(src.id) || byPath.has(src.path) ||
          /[:\\\0]/.test(src.path) || src.path.split("/").some((s) => !s || s === "." || s === ".."))
        throw Error("索引文件编号或路径无效")
      const file = extract(src)
      byPath.set(src.path, file)
      this.files.set(file.id, file)
    }
    for (const file of this.files.values()) {
      const linked = new Set<number>()
      for (const edge of file.imports) {
        const target = resolveLocal(byPath, file.path, edge.specifier)
        if (!target || target === file) continue
        edge.id = target.id
        edge.path = target.path
        if (linked.has(target.id)) continue
        linked.add(target.id)
        target.usedBy.push({ id: file.id, path: file.path, line: edge.line })
      }
    }
  }

  detail(id: number): IndexDetail {
    const file = this.files.get(id)
    if (!file) throw Error("索引中没有该文件")
    return file
  }

  search(query: string): IndexHit[] {
    const q = query.slice(0, 512).trim().replaceAll("\\", "/").toLowerCase()
    const files = [...this.files.values()]
    if (!q) return files.slice(0, maxResults).map((f) => hit(f, f.symbols[0] ?? firstLine, f.language, "other"))
    const terms = termsOf(q)
    const ranked = files.map((f) => locate(f, q, terms)).filter((x): x is Candidate => !!x)
      .sort((a, b) => b.score - a.score || a.file.id - b.file.id)
    const top = ranked[0]
    if (!top) return []
    const results = [hit(top.file, top, top.reason, "edit")]
    const selected = new Set([top.file.id])
    const rankedById = new Map(ranked.map((c) => [c.file.id, c]))
    // At most one hop. Include both directions when possible, including in cycles.
    const related = new Map<number, { file: IndexDetail; loc: Location; reason: string; score: number }>()
    function neighbor(file: IndexDetail, loc: Location, reason: string) {
      if (related.has(file.id)) return
      const match = rankedById.get(file.id)
      related.set(file.id, { file, loc: match ?? loc, reason, score: match?.score ?? 0 })
    }
    for (const edge of top.file.imports) {
      if (!edge.id) continue
      const dep = this.detail(edge.id)
      neighbor(dep, dep.symbols[0] ?? firstLine, "直接依赖")
    }
    for (const edge of top.file.usedBy)
      neighbor(this.detail(edge.id), { line: edge.line, end: edge.line }, "引用目标文件")
    const ordered = [...related.values()].sort((a, b) => b.score - a.score)
    const opposite = ordered.findIndex((n) => n.reason !== ordered[0].reason)
    if (opposite > 1) ordered.splice(1, 0, ...ordered.splice(opposite, 1))
    for (const { file, loc, reason } of ordered) {
      if (selected.has(file.id)) continue
      results.push(hit(file, loc, reason, "reference"))
      selected.add(file.id)
      if (results.length === 4) break
    }
    for (const item of ranked) {
      if (!selected.has(item.file.id)) results.push(hit(item.file, item, item.reason, "other"))
      if (results.length === maxResults) break
    }
    return results
  }
}
