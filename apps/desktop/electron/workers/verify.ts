// This one-shot helper receives only pinned source, function names and input values.
// The daemon keeps the expectations, decides pass/fail and records the evidence.
import { readFileSync } from "node:fs"
import { join } from "node:path"
import { newQuickJSWASMModuleFromVariant, type QuickJSWASMModule } from "quickjs-emscripten-core"
import release from "@jitl/quickjs-wasmfile-release-sync"
import { compileProject } from "./compileProject"

type File = { path: string; text: string }
type Probe = { path: string; symbol: string; args: unknown[] }
type Request = { binding: string; before: File[]; after: File[]; cases: Probe[] }

// The loader itself is interpreted inside QuickJS. There is no callback to Node,
// module loader, console, host handle or filesystem exposed to a guest.
const guest = String.raw`
(input => {
  "use strict"
  const [pairs, probe] = input
  const files = new Map(pairs)
  const cache = new Map()
  const missing = Symbol()
  const apply = Reflect.apply
  const factory = Function
  const own = Object.prototype.hasOwnProperty.call.bind(Object.prototype.hasOwnProperty)
  function load(path) {
    if (cache.has(path)) return cache.get(path).exports
    if (!files.has(path)) throw Error()
    const module = {exports: Object.create(null)}
    cache.set(path, module)
    function local(spec) {
      if (typeof spec !== "string" || !/^\.\.?\//.test(spec) || spec.includes("\\")) throw Error()
      const parts = path.split("/").slice(0,-1)
      for (const s of spec.split("/")) {
        if (s === "..") {
          if (!parts.length) throw Error()
          parts.pop()
        } else if (s && s !== ".") parts.push(s)
      }
      const base = parts.join("/")
      const names = base.endsWith(".js") ? [base,base.slice(0,-3)+".ts"]
        : base.endsWith(".ts") ? [base]
        : [base+".ts",base+".js",base+"/index.ts",base+"/index.js"]
      for (const name of names) if (files.has(name)) return load(name)
      throw Error()
    }
    const fn = factory("exports", "require", "module", files.get(path))
    fn(module.exports, local, module)
    return module.exports
  }
  const exports = load(probe.path)
  if (!exports || !own(exports,probe.symbol)) return undefined
  const fn = exports[probe.symbol]
  if (typeof fn !== "function") return undefined
  const result = apply(fn, undefined, probe.args)
  return result === undefined ? missing : result
})
`

function run(engine: QuickJSWASMModule, modules: Record<string, string>, probe: Probe): string {
  const rt = engine.newRuntime()
  try {
    rt.setMemoryLimit(16 * 1024 * 1024)
    rt.setMaxStackSize(256 * 1024)
    const end = performance.now() + 300
    let interrupted = false
    rt.setInterruptHandler(() => (interrupted ||= performance.now() > end))
    const vm = rt.newContext()
    try {
      const data = JSON.stringify([Object.entries(modules), probe])
      const result = vm.evalCode(guest + "(" + data + ")", "case.js", { type: "global" })
      if (result.error) {
        result.error.dispose()
        return interrupted ? "!超时" : "!执行异常"
      }
      const v = result.value
      try {
        if (interrupted || performance.now() > end) return "!超时"
        if (vm.eq(v, vm.null)) return "null"
        if (vm.eq(v, vm.true)) return "true"
        if (vm.eq(v, vm.false)) return "false"
        switch (vm.typeof(v)) {
          case "undefined": return "!未找到导出函数"
          case "number": {
            const n = vm.getNumber(v)
            if (Number.isInteger(n) && n >= -2147483648 && n <= 2147483647) return String(n)
            break
          }
          case "string": {
            const text = vm.getString(v)
            if (text.length > 128 || [...text].length > 64 || /[\x00-\x1f\x7f-\x9f\u2028-\u202e\u2066-\u2069]/.test(text)) break
            // Reject any lossy conversion across the WASM UTF-8 boundary.
            const copy = vm.newString(text)
            try {
              if (vm.eq(v, copy)) return JSON.stringify(text)
            } finally {
              copy.dispose()
            }
            break
          }
        }
        return "!返回类型不支持"
      } finally {
        v.dispose()
      }
    } finally {
      vm.dispose()
    }
  } finally {
    rt.dispose()
  }
}

async function verify() {
  const raw = readFileSync(0)
  if (raw.length > 3 * 1024 * 1024) throw Error()
  const req: Request = JSON.parse(raw.toString("utf8"))
  if (!/^[0-9a-f]{64}$/.test(req.binding) || req.cases.length < 1 || req.cases.length > 4 ||
      req.before.length < 1 || req.before.length > 4 || req.after.length !== req.before.length) throw Error()
  const libs = JSON.parse(readFileSync(join(__dirname, "ecma.json"), "utf8"))
  const engine = await newQuickJSWASMModuleFromVariant(release)
  function suite(files: File[]) {
    const { status, modules } = compileProject(files, libs)
    const values = req.cases.map((probe) => status === "ok" ? run(engine, modules, probe) : "!编译未通过")
    return { status, values }
  }
  process.stdout.write(JSON.stringify({ binding: req.binding, before: suite(req.before), after: suite(req.after) }))
}
verify().catch(() => { process.exitCode = 1 })
