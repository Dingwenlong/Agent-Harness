import assert from "node:assert/strict"
import { mkdtempSync, rmdirSync, unlinkSync } from "node:fs"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { fileURLToPath } from "node:url"
import { buildSync } from "esbuild"

// Compile the index itself, never the fixture files or their imports.
function compileIndex() {
  const dir = mkdtempSync(join(tmpdir(), "harness-symbols-"))
  const outfile = join(dir, "symbols.cjs")
  try {
    buildSync({ entryPoints: [fileURLToPath(new URL("../electron/workers/symbols.ts", import.meta.url))],
      outfile, bundle: true, platform: "node", target: "node20", logLevel: "silent" })
    return createRequire(import.meta.url)(outfile).CodeIndex
  } finally {
    try { unlinkSync(outfile) } catch (e) { if (e.code !== "ENOENT") throw e }
    rmdirSync(dir)
  }
}

const CodeIndex = compileIndex()
const source = (id, path, text) => ({ id, path, text })
const index = new CodeIndex([
  source(1, "src/root.tsx", [
    'import { calculateTax } from "./lib"',
    'import React from "react"',
    'const view = () => <span>{calculateTax(3)}</span>',
    'const other = import("./lib/tax.js")',
    'require("./lib/tax")',
    'require("../../outside")',
    'import(unknown)',
    'const sample = "require(hidden)"',
    '// import unused from "./hidden"',
    'throw Error("never execute source code")',
  ].join("\n")),
  source(2, "src/lib/index.ts", 'export { calculateTax } from "./tax.js"'),
  { ...source(3, "src/lib/tax.ts", [
    'import { rate } from "./rate"',
    'export function calculateTax(price: number) {',
    ...Array(15).fill("  // calculate price"),
    '  return price * rate()',
    '}',
  ].join("\r\n")), hash: "worker-only" },
  source(4, "src/lib/rate.js", 'export const rate = () => 0.15'),
  source(5, "src/view.jsx", 'export class Widget {\n  render() { return <div>应付金额</div> }\n}'),
  source(6, "hidden.ts", 'const hidden = true'),
  source(7, "outside.ts", 'const outside = true'),
])
assert.deepEqual(index.detail(1).imports.map((i) => i.id), [2, undefined, 3, 3, undefined])
assert.deepEqual(index.detail(2).imports, [{ specifier: "./tax.js", id: 3, path: "src/lib/tax.ts", line: 1 }])
assert.deepEqual(index.detail(3).usedBy, [
  { id: 1, path: "src/root.tsx", line: 4 }, { id: 2, path: "src/lib/index.ts", line: 1 },
])
assert.deepEqual(index.detail(3).symbols[0], { kind: "函数", name: "calculateTax", line: 2, end: 19 })
assert.equal("hash" in index.detail(3), false)
assert.equal(index.detail(4).symbols[0].kind, "函数")
assert.deepEqual(index.detail(5).symbols.map((s) => s.kind), ["类", "方法"])
assert.equal(index.detail(1).symbols.find((s) => s.name === "sample").kind, "变量")
assert.match(index.detail(1).language, /语法树/)
const hits = index.search("请帮我修改 calculateTax 函数")
assert.equal(hits[0].id, 3)
assert.equal(hits[0].line, 2)
assert.equal(hits[0].end, 13)
assert.match(hits[0].excerpt, /export function/)
assert.deepEqual(hits.map((h) => h.role), ["edit", "reference", "reference", "reference"])
assert.deepEqual(hits.slice(1).map((h) => h.id).sort(), [1, 2, 4])
assert.equal(hits.some((h) => "text" in h || "hash" in h), false)
assert.equal(index.search("请修改 src\\lib\\index.ts 里的 calculateTax")[0].id, 2)
assert.equal(index.search("应付金额")[0].line, 2)
assert.equal(index.search("render")[0].line, 2)
assert.deepEqual(index.search("absentSymbol"), [])
assert.throws(() => index.detail(0))
assert.throws(() => new CodeIndex([source(1, "../oops", "foo")]))
assert.throws(() => new CodeIndex([source(1, "a.ts", "foo"), source(1, "b.ts", "bar")]))

const lexical = new CodeIndex([
  source(1, "pkg/main.py", "from .rates import value\nasync def estimated_cost():\n    return value()\n"),
  source(2, "pkg/rates.py", "def value(): return 1"),
  source(3, "src/lib.rs", "mod tax;\nuse crate::tax::estimate;\npub async fn total() {}"),
  source(4, "src/tax.rs", "pub fn estimate() {}"),
  source(5, "hello.go", 'import "fmt"\nfunc (h Hello) Greet() {}'),
])
assert.match(lexical.detail(1).language, /词法/)
assert.equal(lexical.detail(1).imports[0].id, 2)
assert.equal(lexical.search("estimated_cost")[0].end, 3)
assert.deepEqual(lexical.detail(3).imports.map((i) => i.id), [4, 4])
assert.equal(lexical.detail(4).usedBy.length, 1)
assert.equal(lexical.detail(5).symbols[0].name, "Greet")
assert.equal(lexical.detail(5).imports[0].id, undefined)

const cyclic = new CodeIndex([
  source(1, "a.ts", 'import "./b"\nimport "./c"\nimport "./d"\nconst transform = 1'),
  source(2, "b.ts", 'import "./a"'),
  source(3, "c.ts", 'import "./e"'),
  source(4, "d.ts", 'import "./d"'),
  source(5, "e.ts", 'import "./a"'),
  source(6, "data.ts", 'const unrelated = 1'),
])
assert.equal(cyclic.search("data.ts")[0].id, 6)
const related = cyclic.search("transform")
assert.equal(related.length, 4)
assert.equal(new Set(related.map((h) => h.id)).size, 4)
assert.ok(related.some((h) => h.id === 5 && h.role === "reference"))
assert.deepEqual(cyclic.detail(4).usedBy.map((entry) => entry.id), [1])

const twins = new CodeIndex([
  source(1, "lib/index.ts", "export const normalize = 1"),
  source(2, "src/index.ts", 'export { normalize } from "../lib/index"'),
])
assert.equal(twins.search("修改 src/index.ts 导出的 normalize")[0].id, 2)

const many = new CodeIndex(Array.from({ length: 65 }, (_, i) =>
  source(i + 1, "src/file" + i + ".ts", "export const shared = '" + "x".repeat(300) + "'")))
const browse = many.search("  ")
assert.equal(browse.length, 50)
assert.ok(browse.every((h) => h.role === "other" && h.excerpt.length <= 160))
assert.equal(many.search("shared").length, 50)
assert.equal(many.search("shared").filter((h) => h.role !== "other").length, 1)
console.log("Code index checks passed")
