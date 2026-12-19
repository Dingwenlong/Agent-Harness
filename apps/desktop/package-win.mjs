import { cp, mkdir, copyFile, writeFile, lstat, readFile } from "node:fs/promises"
import { createReadStream } from "node:fs"
import { execFileSync } from "node:child_process"
import { createHash } from "node:crypto"
import { createRequire } from "node:module"
import { dirname, join, resolve } from "node:path"
import { Data, NtExecutable, NtExecutableResource, Resource } from "resedit"

const require = createRequire(import.meta.url)
const { version } = require("./package.json")
const match = /^(\d+)\.(\d+)\.(\d+)(?:-preview\.(\d+))?$/.exec(version)
if (!match) throw Error("Unsupported desktop version")
const [,major,minor,patch,preview] = match
const winVersion = [major, minor, patch, preview ?? 0].join(".")
const folder = "desktop-v" + major + minor + "-text-" + (preview ? "p" + preview : "r" + patch)
const dest = resolve(process.argv[2] === "--personal-output" ? "../../target/" + folder : process.argv[2] || "../../target/desktop")
const binary = resolve(process.argv[3] || "../../target/release/agent-daemon.exe")
if (process.platform !== "win32") throw Error("Windows build required")
const option = process.argv[4] ?? "--lite"
const personal = process.argv[5] === "--personal-local"
if (process.argv.length > (personal ? 6 : 5) || (option.startsWith("--") && option !== "--lite"))
  throw Error("Expected --lite or a verified local model directory")
const models = option === "--lite" ? undefined : resolve(option)
const components = []
const manifest = JSON.parse(await readFile(new URL("./models-win.json", import.meta.url), "utf8"))
const files = [...Object.keys(manifest), "LICENSE-Qwen", "LICENSE-LLVM-OpenMP", "LICENSE-llama.cpp"]
if (models) {
  for (const file of files) {
    const source = join(models, file)
    const stat = await lstat(source)
    if (!stat.isFile() || !stat.size) throw Error("Invalid model component: " + file)
    components.push({ file, bytes: stat.size, sha256: manifest[file] ?? null })
    if (!manifest[file]) continue
    const hash = createHash("sha256")
    for await (const chunk of createReadStream(source)) hash.update(chunk)
    if (hash.digest("hex") !== manifest[file]) throw Error("Model checksum mismatch: " + file)
  }
}
// Explorer reads the executable's icon group. Embed it before computing the
// personal package digest, without changing the shared Electron installation.
async function writeDesktop(runtime) {
  const exe = NtExecutable.from(await readFile(runtime))
  const resources = NtExecutableResource.from(exe)
  const groups = Resource.IconGroupEntry.fromEntries(resources.entries)
  const icons = Data.IconFile.from(await readFile("dist/centaurus.ico")).icons.map(item => item.data)
  if (!groups.length || !icons.length) throw Error("Missing desktop icon resources")
  for (const group of groups) {
    if (group.id === groups[0].id)
      Resource.IconGroupEntry.replaceIconsForResource(resources.entries, group.id, group.lang, icons)
  }
  const versions = Resource.VersionInfo.fromEntries(resources.entries)
  if (!versions.length) throw Error("Missing Windows version resource")
  for (const entry of versions) {
    entry.setFileVersion(winVersion)
    entry.setProductVersion(winVersion)
    for (const language of entry.getAllLanguagesForStringValues())
      entry.setStringValues(language, { ProductName: "Centaurus", FileDescription: "Centaurus",
        OriginalFilename: "Centaurus.exe", ProductVersion: version, FileVersion: winVersion })
    entry.outputToResourceEntries(resources.entries)
  }
  resources.outputResource(exe)
  await writeFile(join(dest, "Centaurus.exe"), Buffer.from(exe.generate()), { flag: "wx" })
}

// Refuse mixed builds before creating any output directory.
const info = JSON.parse(await readFile("dist/build-info.json", "utf8"))
const daemonHash = createHash("sha256").update(await readFile(binary)).digest("hex")
if (info.version !== version || info.daemonSha256 !== daemonHash)
  throw Error("Stale desktop or daemon. Rebuild the release daemon, then npm run build.")
const backend = JSON.parse(execFileSync(binary, ["--build-info"], { windowsHide: true, timeout: 10000, encoding: "utf8" }))
if (backend.version !== version || backend.protocol !== info.protocol || backend.schema !== info.schema)
  throw Error("Incompatible daemon version, task protocol or CTSK schema")
const runtime = require("electron")
await mkdir(dest)
await cp(dirname(runtime), dest, {
  recursive: true,
  filter: file => file !== runtime && !file.endsWith("default_app.asar"),
})
await writeDesktop(runtime)
const app = join(dest, "resources", "app")
await mkdir(app)
await cp("dist", join(app, "dist"), { recursive: true })
for (const file of ["LICENSE.txt", "ThirdPartyNoticeText.txt"]) {
  await copyFile(join(dirname(require.resolve("typescript/package.json")), file), join(app, "typescript-" + file))
}
for (const library of ["quickjs-emscripten-core", "@jitl/quickjs-wasmfile-release-sync", "@jitl/quickjs-ffi-types"]) {
  await copyFile(join("node_modules", library, "LICENSE"), join(app, library.split("/").at(-1) + "-LICENSE.txt"))
}
const documentLicenses = join(app, "document-licenses")
await mkdir(documentLicenses)
for (const library of ["@e965/xlsx", "csv-parse", "fflate", "unpdf", "word-extractor", "xmlchars", "yauzl", "fd-slicer", "buffer-crc32", "pend"]) {
  await copyFile(join("node_modules", library, "LICENSE"), join(documentLicenses, library.split("/").at(-1) + ".txt"))
}
await cp("node_modules/unpdf/dist/licenses", join(documentLicenses, "pdfjs"), { recursive: true })
await copyFile("saxes-LICENSE.txt", join(documentLicenses, "saxes.txt"))
await cp("examples/workspace", join(dest, "examples", "workspace"), { recursive: true })
await cp("examples/portable", join(dest, "examples", "portable"), { recursive: true })
await copyFile(binary, join(dest, "resources", "agent-daemon.exe"))
if (models) {
  const examples = join(dest, "examples")
  await mkdir(examples, { recursive: true })
  for (const file of ["price.ts", "limit.ts", "notes.ts"]) {
    await copyFile(new URL("./examples/project/" + file, import.meta.url), join(examples, file))
  }
  const target = join(dest, "resources", "models")
  await mkdir(target)
  for (const file of files) await copyFile(join(models, file), join(target, file))
  for (const file of ["MODELS.md", "models-win.json"])
    await copyFile(new URL(file, import.meta.url), join(target, file))
}
await writeFile(
  join(app, "package.json"),
  JSON.stringify({
    name: "agent-harness-desktop",
    productName: "Centaurus",
    version,
    main: "dist/main.cjs",
  }),
)
await writeFile(
  join(dest, "resources", "edition.json"),
  JSON.stringify({ edition: models ? "offline" : "lite", components }, null, 2) + "\n",
)
// Existing editions stay offline. Only the explicitly requested local test
// distribution pairs its renderer, privileged main and private Rust service.
if (personal) {
  const hash = async path => {
    const h = createHash("sha256")
    for await (const chunk of createReadStream(path)) h.update(chunk)
    return h.digest("hex")
  }
  const digest = name => hash(join(app, "dist", name))
  const text_files = {}
  for (const name of ["textPreload.cjs","reviewPreload.cjs","text.html","text.js","text.css","review.html","review.css"])
    text_files[name] = await digest(name)
  await writeFile(join(dest, "resources", "personal-preview.json"), JSON.stringify({
    text_capability: "personal_text_v1", text_files,
    capability: "plan_connect_v1", channel: "personal-local-preview",
    desktop: await hash(join(dest, "Centaurus.exe")),
    daemon: await hash(join(dest, "resources", "agent-daemon.exe")),
    main: await digest("main.cjs"), preload: await digest("preload.cjs"),
    web: await digest("app.js"), html: await digest("index.html"),
  }, null, 2) + "\n", {flag:"wx"})
}
