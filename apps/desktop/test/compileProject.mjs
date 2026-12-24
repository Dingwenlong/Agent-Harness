import assert from "node:assert/strict"
import { mkdtempSync, readFileSync, rmdirSync, unlinkSync } from "node:fs"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { join } from "node:path"
import { fileURLToPath } from "node:url"
import { buildSync } from "esbuild"

function buildCompiler() {
  const dir = mkdtempSync(join(tmpdir(), "harness-compiler-"))
  const outfile = join(dir, "compiler.cjs")
  try {
    buildSync({ entryPoints: [fileURLToPath(new URL("../electron/workers/compileProject.ts", import.meta.url))],
      outfile, bundle: true, platform: "node", target: "node22", logLevel: "silent" })
    return createRequire(import.meta.url)(outfile).compileProject
  } finally {
    try { unlinkSync(outfile) } catch (e) { if (e.code !== "ENOENT") throw e }
    rmdirSync(dir)
  }
}

const compile = buildCompiler()
const libs = JSON.parse(readFileSync(new URL("../dist/ecma.json", import.meta.url), "utf8"))
const source = (path, text) => ({ path, text })
const price = source("src/price.ts", "export const price: number = 3")
const checkout = source("src/checkout.ts", [
  'import { price } from "./price.js"',
  'export function checkout(n: number) { return price * n }',
].join("\n"))
const main = source("main.ts", 'export { checkout } from "./src"')
const index = source("src/index.ts", 'export { checkout } from "./checkout"')
const bundle = compile([main, checkout, index, price], libs)
assert.equal(bundle.status, "ok")
assert.deepEqual(Object.keys(bundle.modules).sort(), ["main.ts", "src/checkout.ts", "src/index.ts", "src/price.ts"])
assert.match(bundle.modules["src/checkout.ts"], /require\("\.\/price\.js"\)/)
assert.match(bundle.modules["src/checkout.ts"], /function checkout\(n\)/)

const directory = source("main.ts", 'export { checkout } from "./src/"')
assert.equal(compile([directory, checkout, index, price], libs).status, "ok")
const auxiliary = source("tests/价格.ts", 'import { price } from "../src/price.ts"; export const n = [price].at(0)')
assert.equal(compile([price, auxiliary], libs).status, "ok")
const js = source("src/a.js", 'const {price} = require("./price"); exports.total = (count) => price * count')
assert.equal(compile([js, price], libs).status, "ok")
assert.equal(compile([source("src/unused.ts", 'throw new Error("never run by the compiler")')], libs).status, "ok")

function fails(files, expected = /^!/, types = libs) {
  const result = compile(files, types)
  assert.match(result.status, expected)
  assert.deepEqual(result.modules, {})
  assert.ok(!result.status.includes("hidden data"))
}

fails([price, source("wrong.ts", 'import { price } from "./src/price"\nconst total: string = price')],
  /^!TS2322 wrong\.ts:L2$/)
fails([js, source("src/typed.ts", "const n: number = false"), price], /^!TS2322 src\/typed\.ts:L1$/)
fails([source("strict.ts", "export function f(x) {return x}")], /^!TS7006/)
fails([source("strict.js", 'let text = "hidden data"; text = 1')], /^!TS2322/)
fails([source("browser.ts", "document.title = 'hidden data'")], /^!TS/)
fails([source("node.ts", "process.exit()")], /^!TS/)
fails([source("syntax.ts", "export function {")], /^!TS/)
fails([price, source("SRC/Price.js", "exports.x = 1")])
fails([price], /^!/, {})
for (const path of ["../outside.ts", "/x.ts", "C:/src/test.ts", "src\\rate.ts", "src/.hidden.ts", "src/a.d.ts"])
  fails([source(path, "export const n = 0")])

for (const text of [
  'import "node:fs"',
  'import "./not-selected"',
  'export * from "../../src/price"',
  'require("fs")',
  'require("./" + "price")',
  'const name = "./price"; require(name)',
  'import("./price")',
  '/// <reference path="../src/price.ts" />\nexport const n = 0',
  '/// <reference types="node" />\nexport const n = 0',
  '/// <reference lib="dom" />\nexport const n = 0',
  '// @ts-nocheck\nconst n = "hidden data"',
  '// @ts-ignore\nconst n = "hidden data"',
]) fails([price, source("src/dynamic.js", text)])
console.log("Offline TypeScript and JavaScript compilation, diagnostics and import limits passed")
