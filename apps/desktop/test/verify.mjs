// Exercise the packaged compiler and WASM engine over their actual stdio protocol.
// Only these synthetic source strings enter the guest. No repository is executed.
import assert from "node:assert/strict"
import { spawnSync } from "node:child_process"
import { createHash } from "node:crypto"
import { fileURLToPath } from "node:url"

const helper = fileURLToPath(new URL("../dist/verify.cjs", import.meta.url))
const source = (path, text) => ({ path, text })
const probe = (path, symbol, ...args) => ({ path, symbol, args })

function invoke(payload) {
  const child = spawnSync(process.execPath, ["--max-old-space-size=256", helper], {
    input: JSON.stringify(payload), encoding: "utf8", shell: false, windowsHide: true,
    timeout: 15000, killSignal: "SIGKILL", maxBuffer: 128 * 1024,
    env: process.platform === "win32" ? { SystemRoot: process.env.SystemRoot } : {},
  })
  assert.ifError(child.error)
  assert.equal(child.signal, null)
  return child
}

function verify(before, after, cases) {
  const binding = createHash("sha256").update(JSON.stringify([before, after, cases])).digest("hex")
  const child = invoke({ binding, before, after, cases })
  assert.equal(child.status, 0, child.stderr.slice(0, 200))
  const report = JSON.parse(child.stdout)
  assert.equal(report.binding, binding)
  assert.equal(report.before.values.length, cases.length)
  assert.equal(report.after.values.length, cases.length)
  return report
}

// Freeze both interface expectations. A breaks legacy empty input, B fixes it
// and reruns all probes, including the ones that already passed on A.
const api = source("src/api.ts", [
  'import { allowed } from "./lib/allowed.js"',
  'export const legacy = (name: string) => allowed(name, false)',
  'export const current = (name: string) => allowed(name, true)',
].join("\n"))
const project = (body) => [
  source("src/lib/allowed.ts", "export function allowed(value: string, required: boolean) { return " + body + " }"),
  api,
]
const cases = [
  probe(api.path, "current", ""), probe(api.path, "legacy", ""),
  probe(api.path, "current", "valid"), probe(api.path, "legacy", "valid"),
]
const base = project("true")
const first = verify(base, project("value.length > 0"), cases)
const next = verify(base, project("!required || value.length > 0"), cases)
assert.notEqual(first.binding, next.binding)
assert.deepEqual(first.before, { status: "ok", values: ["true", "true", "true", "true"] })
assert.deepEqual(next.before, first.before)
assert.deepEqual(first.after, { status: "ok", values: ["false", "false", "true", "true"] })
assert.deepEqual(next.after, { status: "ok", values: ["false", "true", "true", "true"] })

const scalar = [source("echo.js", "exports.echo = value => value")]
const values = [null, false, '!错误 "quoted" \\ 📦', -2147483648]
const echoed = verify(scalar, scalar, values.map((x) => probe("echo.js", "echo", x)))
assert.deepEqual(echoed.after, { status: "ok", values: values.map((x) => JSON.stringify(x)) })
assert.deepEqual(echoed.before, echoed.after)

const isolated = [source("safe.ts", [
  'let value = 0',
  'export function counter(delta: number) { return value += delta }',
  'export function isolated() {',
  '  const names = ["process", "Buffer", "require", "module", "fs", "fetch", "XMLHttpRequest", "WebSocket", "Deno", "Bun"]',
  '  return names.every(name => !(name in globalThis))',
  '}',
].join("\n"))]
const fresh = verify(isolated, isolated, [
  probe("safe.ts", "counter", 4), probe("safe.ts", "counter", 8),
  probe("safe.ts", "isolated"), probe("safe.ts", "missing"),
])
assert.deepEqual(fresh.before, { status: "ok", values: ["4", "8", "true", "!未找到导出函数"] })
assert.deepEqual(fresh.after, fresh.before)

const errors = [source("x.ts", [
  'export function stuck() { for (;;) {} }',
  'export function fail() { throw Error("not a diagnostic") }',
  'export function unsupported() { return {ok: true} }',
  'export function alive() { return 42 }',
].join("\n"))]
const bad = [source("x.ts", 'export const invalid: number = "not a diagnostic"')]
const results = verify(bad, errors, ["stuck", "fail", "unsupported", "alive"].map((s) => probe("x.ts", s)))
assert.deepEqual(results.before, { status: "!TS2322 x.ts:L1", values: Array(4).fill("!编译未通过") })
assert.deepEqual(results.after, { status: "ok", values: ["!超时", "!执行异常", "!返回类型不支持", "42"] })

const unavailable = verify([source("x.ts", 'import "./missing"')], [source("x.ts", 'import "node:fs"')], [
  probe("x.ts", "anything"),
])
for (const version of [unavailable.before, unavailable.after]) {
  assert.match(version.status, /^!/)
  assert.deepEqual(version.values, ["!编译未通过"])
}
const invalid = invoke({ binding: "invalid", before: base, after: base, cases })
assert.equal(invalid.status, 1)
assert.equal(invalid.stdout, "")
console.log("Isolated baseline, regression, repair, scalar, failure and timeout checks passed")
