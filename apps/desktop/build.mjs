import { build } from "esbuild"
import { createHash } from "node:crypto"
import { copyFile, readFile, writeFile } from "node:fs/promises"
import { createRequire } from "node:module"
import { dirname, join } from "node:path"

const require = createRequire(import.meta.url)
const { version } = require("./package.json")
if (require("./package-lock.json").version !== version || require("./package-lock.json").packages[""].version !== version)
  throw Error("Desktop manifest and lockfile versions disagree")
const daemon = await readFile("../../target/release/agent-daemon.exe").catch(error => {
  if (error.code !== "ENOENT") throw error
})
const info = { version, protocol: "task_space_v1", schema: 4,
  daemonSha256: daemon ? createHash("sha256").update(daemon).digest("hex") : null }
const label = "Centaurus " + version + " · " + info.protocol + " · CTSK " + info.schema +
  (info.daemonSha256 ? " · " + info.daemonSha256.slice(0, 12) : " · 开发构建")

// ESM keeps PDF.js import.meta intact. The legacy Word reader and SAX parser
// still use CommonJS built-ins. Bundle them into the offline worker.
await build({
  entryPoints: ["electron/documentWorker.ts"],
  outfile: "dist/documentWorker.mjs",
  bundle: true,
  platform: "node",
  format: "esm",
  target: "node22",
  banner: { js: 'import { createRequire as makeRequire } from "node:module"; const require = makeRequire(import.meta.url);' },
})

for (const name of ["main", "preload", "textPreload", "reviewPreload", "indexWorker", "verify"]) {
  await build({
    entryPoints: ["electron/" + name + ".ts"],
    bundle: true,
    platform: "node",
    target: "node22",
    minify: name === "indexWorker" || name === "verify",
    alias: { "@jitl/quickjs-wasmfile-release-sync/emscripten-module":
      require.resolve("@jitl/quickjs-wasmfile-release-sync/emscripten-module") },
    external: ["electron"],
    outfile: "dist/" + name + ".cjs",
  })
}
await build({
  entryPoints: ["web/app.tsx"],
  bundle: true,
  minify: true,
  target: "chrome136",
  loader: { ".svg": "dataurl" },
  outfile: "dist/app.js",
  define: { "process.env.NODE_ENV": '"production"', __BUILD_LABEL__: JSON.stringify(label) },
})
await build({
  entryPoints:["web/text.tsx"],bundle:true,minify:true,target:"chrome136",
  outfile:"dist/text.js",define:{ "process.env.NODE_ENV": '"production"' },
})
for(const file of ["text.html","review.html","review.css","index.html"])
  await copyFile("web/"+file,"dist/"+file)
await copyFile("web/centaurus.ico", "dist/centaurus.ico")

// The verifier uses only the pinned compiler's ECMAScript declarations.
// Follow references at build time so the compiler never searches the user's disk.
const libs = {}
const libDir = dirname(require.resolve("typescript"))
async function include(name) {
  if (Object.hasOwn(libs, name)) return
  if (!/^lib\.[a-z0-9.]+\.d\.ts$/.test(name)) throw Error("Invalid type library")
  const text = await readFile(join(libDir, name), "utf8")
  libs[name] = text
  for (const ref of text.matchAll(/<reference lib="([a-z0-9.]+)"/g))
    await include("lib." + ref[1] + ".d.ts")
}
await include("lib.es2022.d.ts")
await writeFile("dist/ecma.json", JSON.stringify(libs))
await copyFile(require.resolve("@jitl/quickjs-wasmfile-release-sync/wasm"), "dist/emscripten-module.wasm")
await writeFile("dist/build-info.json", JSON.stringify(info) + "\n")
