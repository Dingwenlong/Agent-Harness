// Compile an immutable set of virtual modules. This host never consults
// tsconfig, node_modules, the process environment or the filesystem.
import * as ts from "typescript"
import { posix } from "node:path"

type Source = { path: string; text: string }
type Compilation = { status: string; modules: Record<string, string> }
const root = "/src/"
const sdk = "/ecma/"

function failed(status: string): Compilation {
  return { status, modules: {} }
}

function validPath(path: string) {
  return Array.from(path).length <= 255 && /\.(ts|js)$/.test(path) && !/\.d\.ts$/i.test(path)
    && path.split("/").every((s) => /^[\p{Alphabetic}\p{N} ._()+-]+$/u.test(s)
      && !s.startsWith(".") && !s.endsWith(".") && s === s.trim())
}

// Resolve the same literal relative specifiers as the guest module loader.
// Normalize *relative* names first, so an upward escape cannot alias a root file.
function resolve(files: Map<string, string>, from: string, spec: string): ts.ResolvedModuleFull | undefined {
  if (!from.startsWith(root) || !/^\.\.?\//.test(spec) || /[\\:\0]/.test(spec)) return
  const base = posix.join(posix.dirname(from.slice(root.length)), spec).replace(/\/$/, "")
  if (base === "." || base === ".." || base.startsWith("../")) return
  const candidates = base.endsWith(".ts") ? [base]
    : base.endsWith(".js") ? [base, base.slice(0, -3) + ".ts"]
    : [base + ".ts", base + ".js", base + "/index.ts", base + "/index.js"]
  const path = candidates.find((name) => files.has(root + name))
  if (path) return { resolvedFileName: root + path, extension: path.endsWith(".ts") ? ts.Extension.Ts : ts.Extension.Js }
}

// TypeScript can omit diagnostics for some side-effect and JS imports.
// Validate the source syntax independently before any emit.
function supported(source: ts.SourceFile, files: Map<string, string>) {
  if (source.referencedFiles.length || source.typeReferenceDirectives.length || source.libReferenceDirectives.length ||
      source.hasNoDefaultLib || /^\s*\/\/\/\s*<(?:reference|amd-)/im.test(source.text) ||
      /@ts-(?:nocheck|ignore|expect-error)\b/i.test(source.text)) return false
  const pending: ts.Node[] = [source]
  while (pending.length) {
    const node = pending.pop()!
    let spec: ts.Expression | undefined
    if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) spec = node.moduleSpecifier
    if (ts.isExternalModuleReference(node)) spec = node.expression
    if (ts.isImportTypeNode(node) || node.kind === ts.SyntaxKind.ImportKeyword) return false
    if (ts.isIdentifier(node) && node.text === "require") {
      const call = node.parent
      if (!ts.isCallExpression(call) || call.expression !== node || call.arguments.length !== 1) return false
      spec = call.arguments[0]
    }
    if (spec && (!ts.isStringLiteralLike(spec) || !resolve(files, source.fileName, spec.text))) return false
    ts.forEachChild(node, (child) => { pending.push(child) })
  }
  return true
}

function diagnostic(error: ts.Diagnostic) {
  const file = error.file
  if (!file || error.start === undefined || !file.fileName.startsWith(root)) return failed("!TS" + error.code)
  const line = file.getLineAndCharacterOfPosition(error.start).line + 1
  const name = Array.from(file.fileName.slice(root.length)).slice(-52).join("")
  return failed("!TS" + error.code + " " + name + ":L" + line)
}

export function compileProject(files: Source[], libs: Record<string, string>): Compilation {
  try {
    if (files.length < 1 || files.length > 4) return failed("!请选择一至四份源码")
    const sources = new Map<string, string>()
    const stems = new Set<string>()
    for (const { path, text } of files) {
      const stem = path.slice(0, -3).toLowerCase()
      if (!validPath(path) || stems.has(stem) || Buffer.byteLength(text) > 132 * 1024)
        return failed("!不支持的源码或重复的模块名")
      sources.set(root + path, text)
      stems.add(stem)
    }
    for (const [name, text] of Object.entries(libs)) {
      if (/^lib\.(?:es5|es20(?:1[5-9]|2[0-2])(?:\.[\w.]+)?|decorators(?:\.legacy)?)\.d\.ts$/.test(name))
        sources.set(sdk + name, text)
    }
    if (!sources.has(sdk + "lib.es5.d.ts") || !sources.has(sdk + "lib.es2022.d.ts"))
      return failed("!缺少编译器类型库")

    const modules: Record<string, string> = {}
    const host: ts.CompilerHost = {
      getCurrentDirectory: () => "/",
      getDefaultLibFileName: () => sdk + "lib.es2022.d.ts",
      getEnvironmentVariable: () => undefined,
      getCanonicalFileName: (name) => name,
      useCaseSensitiveFileNames: () => true,
      getNewLine: () => "\n",
      fileExists: (name) => sources.has(name),
      readFile: (name) => sources.get(name),
      getSourceFile(name, options) {
        const text = sources.get(name)
        if (text === undefined) return
        const source = ts.createSourceFile(name, text, options, true)
        if (name.startsWith(root) && !supported(source, sources)) throw new Unsupported()
        return source
      },
      resolveModuleNameLiterals: (specs, from) =>
        specs.map((s) => ({ resolvedModule: resolve(sources, from, s.text) })),
      writeFile(_name, code, _bom, _onError, inputs) {
        const name = inputs?.[0]?.fileName
        if (inputs?.length !== 1 || !name?.startsWith(root) || code.length > 512 * 1024) throw Error()
        modules[name.slice(root.length)] = code
      },
    }
    const program = ts.createProgram([...sources.keys()], {
      target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS,
      moduleDetection: ts.ModuleDetectionKind.Force,
      rootDir: root, outDir: "/out", noLib: true, types: [], skipLibCheck: true,
      strict: true, allowJs: true, checkJs: true, noImplicitAny: files.every((f) => f.path.endsWith(".ts")),
      noUncheckedSideEffectImports: true, removeComments: true,
    }, host)
    const error = ts.getPreEmitDiagnostics(program).find((d) => d.category === ts.DiagnosticCategory.Error)
    if (error) return diagnostic(error)
    const result = program.emit()
    if (result.emitSkipped || result.diagnostics.length || Object.keys(modules).length !== files.length)
      return failed("!无法生成全部模块")
    return { status: "ok", modules }
  } catch (error) {
    return failed(error instanceof Unsupported ? "!请检查依赖和编译指令" : "!编译中断")
  }
}

class Unsupported extends Error {}
