// Build, development startup, tests and packaging must agree on this contract.
// A matching binary and renderer from an older schema are still incompatible.
import {execFileSync} from "node:child_process"
import {createHash} from "node:crypto"
import {readFile} from "node:fs/promises"
import {createRequire} from "node:module"
import {dirname, join, resolve} from "node:path"
import {fileURLToPath} from "node:url"

const script = fileURLToPath(import.meta.url)
const desktop = dirname(script)
const root = resolve(desktop, "../..")
const {version} = createRequire(import.meta.url)("./package.json")
const expected = Object.freeze({version, protocol:"task_space_v1", schema:8, supported_schemas:Object.freeze([8,9,10,11])})
const executable = process.platform==="win32" ? "agent-daemon.exe" : "agent-daemon"
const launched = join(root, "target", "release", executable)
const configured = resolve(root, process.env.CARGO_TARGET_DIR || "target", "release", executable)

function fail(reason) {
  const steps = ["cargo build --release --locked -p agent-daemon", "npm --prefix apps/desktop run build"]
  if (configured !== launched)
    steps.splice(1,0,"cargo build --release --locked -p agent-daemon --target-dir target")
  throw Error(reason + "\n请在仓库根目录依次执行\n  " + steps.join("\n  "))
}

function contract(info, part) {
  if (info?.version !== version || info.protocol !== expected.protocol || info.schema !== expected.schema ||
      JSON.stringify(info.supported_schemas) !== JSON.stringify(expected.supported_schemas))
    fail(part+"不兼容，需要 "+version+" · "+expected.protocol+" · CTSK "+expected.supported_schemas.join("/")+"。")
}

export function verifyPair(info, hash, probe) {
  contract(info, "桌面构建")
  if (typeof hash !== "string" || !/^[a-f0-9]{64}$/.test(hash) || info.daemonSha256 !== hash)
    fail("桌面构建与 agent-daemon 的 SHA-256 不一致，或当前仅构建了前端。")
  const daemon = probe()
  contract(daemon, "agent-daemon")
}

async function checksum(binary, optional=false) {
  try {
    return createHash("sha256").update(await readFile(binary)).digest("hex")
  } catch (error) {
    if (optional && error.code==="ENOENT") return null
    fail("无法读取 release 版 agent-daemon。")
  }
}

function inspect(binary) {
  try {
    return JSON.parse(execFileSync(binary, ["--build-info"], {
      windowsHide:true, shell:false, timeout:10000, maxBuffer:8192, encoding:"utf8",
      stdio:["ignore","pipe","pipe"],
    }))
  } catch {
    fail("无法核对 agent-daemon --build-info。")
  }
}

// Frontend-only builds are valid for UI development but cannot start the app.
export async function createBuildInfo(binary=configured) {
  const hash = await checksum(binary,true)
  const info = {...expected, daemonSha256:hash}
  if (hash !== null) verifyPair(info, hash, () => inspect(binary))
  return info
}

export async function verifyBuild(binary=launched) {
  let info
  try {
    info = JSON.parse(await readFile(join(desktop,"dist/build-info.json"),"utf8"))
  } catch {
    fail("缺少或无法解析桌面构建信息 dist/build-info.json。")
  }
  // Reject mismatched bytes before executing the file. The development host
  // always launches target/release, irrespective of Cargo's output override.
  const hash = await checksum(binary)
  verifyPair(info,hash,() => inspect(binary))
  return info
}

if (process.argv[1] && resolve(process.argv[1]) === script) {
  try {
    const info = await verifyBuild()
    if (configured !== launched && await checksum(configured) !== info.daemonSha256)
      fail("CARGO_TARGET_DIR 和桌面实际启动的 target/release 中的 agent-daemon 不一致。")
  } catch (error) {
    console.error(error.message)
    process.exitCode = 1
  }
}
