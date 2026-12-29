import { build } from "esbuild"
import { createBuildInfo } from "./verify-build.mjs"
import { copyFile, readFile, writeFile } from "node:fs/promises"
import { createRequire } from "node:module"
import { dirname, join } from "node:path"

const require = createRequire(import.meta.url)
const { version } = require("./package.json")
if (require("./package-lock.json").version !== version || require("./package-lock.json").packages[""].version !== version)
  throw Error("Desktop manifest and lockfile versions disagree")
const info = await createBuildInfo()
const label = "Centaurus " + version + " · " + info.protocol + " · CTSK " + info.supported_schemas.join("/") +
  (info.daemonSha256 ? " · " + info.daemonSha256.slice(0, 12) : " · 开发构建")

// ESM keeps PDF.js import.meta intact. The legacy Word reader and SAX parser
// still use CommonJS built-ins. Bundle them into the offline worker.
await build({
  entryPoints: ["electron/workers/documentWorker.ts"],
  outfile: "dist/documentWorker.mjs",
  bundle: true,
  platform: "node",
  format: "esm",
  target: "node22",
  banner: { js: 'import { createRequire as makeRequire } from "node:module"; const require = makeRequire(import.meta.url);' },
})

// Runtime lookups and packaging use stable filenames in dist.
const entries = {
  main: "electron/main.ts",
  preload: "electron/preload.ts",
  textPreload: "electron/window/textPreload.ts",
  reviewPreload: "electron/window/reviewPreload.ts",
  indexWorker: "electron/workers/indexWorker.ts",
  verify: "electron/workers/verify.ts",
}
for (const [name, entry] of Object.entries(entries)) {
  await build({
    entryPoints: [entry],
    bundle: true,
    platform: "node",
    target: "node22",
    minify: name === "indexWorker" || name === "verify",
    alias: { "@jitl/quickjs-wasmfile-release-sync/emscripten-module":
      require.resolve("@jitl/quickjs-wasmfile-release-sync/emscripten-module") },
    external: ["electron"],
    define: {
      __TASK_CENTER__: JSON.stringify(process.argv.includes("--task-center")),
      __BOTS__: JSON.stringify(process.argv.includes("--task-center") && process.argv.includes("--bots")),
      __LEARNING__: JSON.stringify(process.argv.includes("--learning")),
      __LAUNCH__: JSON.stringify(process.argv.includes("--launch")),
    },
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
  define: {
    "process.env.NODE_ENV": '"production"',
    __APP_VERSION__: JSON.stringify(version.split(/[+-]/, 1)[0]),
    __BUILD_LABEL__: JSON.stringify(label),
  },
})
await build({
  entryPoints:["web/views/text/text.tsx"],bundle:true,minify:true,target:"chrome136",
  outfile:"dist/text.js",define:{ "process.env.NODE_ENV": '"production"' },
})
await build({entryPoints:["web/views/review/review.css"],bundle:true,minify:true,target:"chrome136",outfile:"dist/review.css"})
await copyFile("web/index.html", "dist/index.html")
await copyFile("web/views/text/text.html", "dist/text.html")
await copyFile("web/views/review/review.html", "dist/review.html")
await copyFile("web/assets/centaurus.ico", "dist/centaurus.ico")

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
