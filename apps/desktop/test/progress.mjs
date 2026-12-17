import assert from "node:assert/strict"
import { readFile } from "node:fs/promises"
import { transform } from "esbuild"

const source = await readFile(new URL("../web/progress.ts", import.meta.url), "utf8")
const { code } = await transform(source, { loader: "ts", format: "esm", target: "node22" })
const { mergeProgress } = await import(
  "data:text/javascript;base64," + Buffer.from(code).toString("base64")
)
const task = { key: "task-key" }
const running = { task, state: "running" }
const initial = {
  runs: [running],
  boards: [
    { id: 1, revision: 4 },
    { id: 2, revision: 9 },
  ],
  assets: [{ id: 1 }],
  jobs: [],
  mode_tasks: [],
}
const stopped = { ...running, state: "stopping" }
const delivered = { ...running, state: "delivered" }
const result = {
  run: delivered,
  asset: { id: 2 },
  job: { id: 11, output: 2 },
  board: { id: 1, revision: 5 },
}
const merged = mergeProgress(initial, running, result)
assert.deepEqual(merged.assets, [{ id: 2 }, { id: 1 }])
assert.deepEqual(merged.jobs, [result.job])
assert.equal(merged.boards[0].revision, 5)
assert.equal(merged.boards[1], initial.boards[1])
assert.equal(mergeProgress(merged, running, result), merged)
assert.equal(mergeProgress(merged, running, { run: running }), merged)
assert.equal(mergeProgress(initial, running, { run: null }), initial)
assert.equal(mergeProgress(initial, running, { run: { ...running, task: { key: "another" } } }), initial)
const blocked = mergeProgress(initial, running, {
  run: { ...running, state: "failed" }, modelsReady: false, modelPack: { blocked: true }
})
assert.equal(blocked.modelsReady, false)
assert.equal(blocked.modelPack.blocked, true)
const closing = { ...initial, runs: [stopped] }
assert.equal(mergeProgress(closing, stopped, { run: running }), closing)
const codeResult = mergeProgress(initial, running, {
  run: delivered,
  mode: { id: 17 },
  asset: { id: 3 },
  board: { id: 1, revision: 2 },
})
assert.equal(codeResult.boards[0], initial.boards[0])
assert.deepEqual(codeResult.mode_tasks, [{ id: 17 }])
assert.equal(codeResult.jobs, initial.jobs)
console.log(
  "Progress merge, cancellation, duplicate delivery, stale board and cross-task rejection passed",
)
