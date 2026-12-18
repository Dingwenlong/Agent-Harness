// Exercise the bundled worker directly. All fixtures, including the out-of-root
// targets for junctions and hard links, belong to a single temporary directory.
import assert from "node:assert/strict"
import { createHash } from "node:crypto"
import { once } from "node:events"
import {
  linkSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, unlinkSync, writeFileSync,
} from "node:fs"
import { tmpdir } from "node:os"
import { basename, dirname, join } from "node:path"
import { Worker } from "node:worker_threads"

async function inspect(root, expected, check) {
  const worker = new Worker(new URL("../dist/indexWorker.cjs", import.meta.url), { workerData: { root, expected } })
  let seq = 0
  async function request(op, value) {
    const response = once(worker, "message", { signal: AbortSignal.timeout(30000) })
    if (op) worker.postMessage({ seq: ++seq, op, value })
    const [reply] = await response
    assert.equal(reply.seq, seq)
    if (reply.error) throw Error(reply.error)
    return reply.result
  }
  try {
    const info = await request()
    await check(info, request)
    return info.rootId
  } finally {
    await worker.terminate()
  }
}

const temp = realpathSync(tmpdir())
const scratch = mkdtempSync(join(temp, "harness-worker-"))
const folder = (name) => {
  const path = join(scratch, name)
  mkdirSync(path, { recursive: true })
  return path
}
const junction = (from, to) => symlinkSync(from, to, process.platform === "win32" ? "junction" : "dir")

try {
  const root = folder("project")
  const lib = folder("project/lib")
  const outside = folder("outside")
  const target = join(lib, "index.ts")
  const price = 'import { rate } from "./rate.js"\nexport function price() {\n  return rate + 1\n}\n'
  const main = 'import { price } from "./lib"\nconsole.log(price())\n'
  const rate = 'export const rate = 3\n'
  writeFileSync(join(root, "main.ts"), main)
  writeFileSync(target, price)
  writeFileSync(join(lib, "rate.ts"), rate)
  const excluded = "export const excluded = 1"
  for (const dir of [".git", "node_modules", "dist", "secrets", ".private", "hidden.asar"]) {
    writeFileSync(join(folder("project/" + dir), "source.ts"), excluded)
  }
  for (const name of ["secret.ts", "a.credentials.js", "token.py", ".env.ts", "app.min.js", "note.txt"]) {
    writeFileSync(join(root, name), excluded)
  }
  writeFileSync(join(root, "oversize.ts"), "x".repeat(128 * 1024 + 1))
  writeFileSync(join(root, "long.ts"), "x\n".repeat(5001))
  writeFileSync(join(root, "binary.js"), Buffer.from([65, 0, 66]))
  writeFileSync(join(root, "invalid.py"), Buffer.from([0xff, 0xfe]))
  writeFileSync(join(root, "marker.ts"), "// -----BEGIN TEST PRIVATE KEY-----")
  writeFileSync(join(outside, "source.ts"), excluded)
  linkSync(join(outside, "source.ts"), join(root, "alias.ts"))
  const redirect = join(root, "redirect")
  junction(outside, redirect)
  const id = await inspect(root, undefined, async (info, request) => {
    assert.ok(info.rootId)
    assert.equal(info.count, 3)
    assert.deepEqual(info.paths, [
      { id: 1, path: "main.ts" },
      { id: 2, path: "lib/index.ts" },
      { id: 3, path: "lib/rate.ts" },
    ])
    assert.equal(info.limited, false)
    assert.equal(info.bytes, Buffer.byteLength(main + price + rate))
    assert.ok(info.skipped >= 18)
    assert.deepEqual(await request("search", "excluded"), [])
    const hits = await request("search", "修改 price 函数")
    assert.deepEqual(hits.map((h) => h.role), ["edit", "reference", "reference"])
    const edit = hits[0]
    assert.deepEqual([edit.path, edit.line, edit.end], ["lib/index.ts", 2, 4])
    const detail = await request("detail", edit.id)
    assert.equal(detail.text, price)
    assert.equal("hash" in detail, false)
    assert.equal(detail.imports[0].path, "lib/rate.ts")
    assert.equal(detail.usedBy[0].path, "main.ts")
    const [pinned] = await request("pin", [edit.id])
    assert.equal(pinned.text, price)
    assert.equal(pinned.hash, createHash("sha256").update(price).digest("hex"))
    await assert.rejects(request("detail", "../outside/source.ts"), /索引查询无效/)
    await assert.rejects(request("pin", [edit.id, 10000]), /重新索引/)
    await assert.rejects(request("pin", ["../outside/source.ts"]), /重新索引/)

    // A same-length edit invalidates the entire selection, even after a valid ID.
    writeFileSync(target, price.replace("+ 1", "+ 2"))
    await assert.rejects(request("pin", [detail.usedBy[0].id, edit.id]), /重新索引/)
    assert.equal((await request("detail", edit.id)).text, price)
    writeFileSync(target, price)
    linkSync(target, join(outside, "second.ts"))
    await assert.rejects(request("pin", [edit.id]), /重新索引/)
    unlinkSync(join(outside, "second.ts"))
  })
  await inspect(root, id, (info) => assert.equal(info.count, 3))
  await assert.rejects(inspect(outside, id, () => assert.fail("unexpected root")), /无法建立索引/)
  await assert.rejects(inspect(redirect, undefined, () => assert.fail("unexpected junction")), /无法建立索引/)
  unlinkSync(redirect)

  const many = folder("many")
  for (let n = 0; n < 601; n++) {
    writeFileSync(join(many, String(n).padStart(3, "0") + ".ts"), "export const value = " + n)
  }
  await inspect(many, undefined, async (info, request) => {
    assert.equal(info.count, 600)
    assert.equal(info.limited, true)
    assert.equal((await request("search", "")).length, 50)
    assert.equal(info.paths.length, 600)
    assert.deepEqual(info.paths.at(-1), { id: 600, path: "599.ts" })
    await assert.rejects(request("detail", 601), /索引查询无效/)
  })

  const large = folder("large")
  const comment = "//".padEnd(128 * 1024)
  for (let n = 0; n < 65; n++) writeFileSync(join(large, n + ".js"), comment)
  await inspect(large, undefined, (info) => {
    assert.equal(info.bytes, 8 * 1024 * 1024)
    assert.equal(info.count, 64)
    assert.equal(info.limited, true)
  })
} finally {
  assert.equal(dirname(realpathSync(scratch)), temp)
  assert.ok(basename(scratch).startsWith("harness-worker-"))
  rmSync(scratch, { recursive: true, force: true, maxRetries: 3 })
}
console.log("Project worker checks passed")
