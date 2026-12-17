// Run with node crates/agent-proto/tests/project_receipt_vectors.mjs.
// Uses only the standard library. The same immutable vectors are read by Rust.
import assert from "node:assert/strict"
import { createHash } from "node:crypto"
import { readFileSync } from "node:fs"

function canonical(value) {
  if (typeof value === "number")
    assert(Number.isSafeInteger(value) && value >= 0 && !Object.is(value, -0))
  if (value === null || typeof value !== "object") return JSON.stringify(value)
  if (Array.isArray(value)) return "[" + value.map(canonical).join(",") + "]"
  // Sort names as UTF-16 code units. Rebuilding a JS object would silently
  // reorder integer-like keys by numeric value when serializing it.
  return "{" + Object.keys(value).sort()
    .map(k => JSON.stringify(k) + ":" + canonical(value[k])).join(",") + "}"
}

const hash = data => createHash("sha256").update(data, "utf8").digest("hex")
const { values, digests } = JSON.parse(readFileSync(
  new URL("./project_receipt_vectors.json", import.meta.url), "utf8"))
const chain = ["suite", "tree", "action", "request", "intent", "dispatch", "receipt"]
for (const tag of chain) {
  const prefix = tag === "request" ? "" : "agent/project/v1/" + tag + "\0"
  const actual = hash(prefix + canonical(values[tag]))
  assert.equal(actual, digests[tag], tag)
}
assert.equal(values.tree[0].raw_sha256, hash("a\n"))
assert.equal(values.tree[1].raw_sha256, hash("b\r\n"))
assert.equal(values.request.arguments.action_key, digests.action)
assert.equal(values.intent.request_hash, digests.request)
assert.equal(values.intent.input_digest, digests.tree)
assert.equal(values.dispatch.intent_digest, digests.intent)
assert.equal(values.receipt.dispatch_digest, digests.dispatch)
for (const bad of [-1, -0, 0.125, 2 ** 53, Infinity, NaN])
  assert.throws(() => canonical({ nested: [bad] }))
console.log("E19 Node: " + chain.length + " canonical vectors verified")
