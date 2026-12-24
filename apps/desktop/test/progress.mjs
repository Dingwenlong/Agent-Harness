import assert from "node:assert/strict"
import { readFile } from "node:fs/promises"
import { transform } from "esbuild"

const source = await readFile(new URL("../web/features/tasks/progress.ts", import.meta.url), "utf8")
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

// E33. Only synthetic authorized summaries. No subscription, IPC or VM.
const projection = await readFile(new URL("../web/features/tasks/projectProgress.ts", import.meta.url), "utf8")
const compiled = await transform(projection, { loader: "ts", format: "esm", target: "node22" })
const { resetProject, projectProgress, projectSummary } = await import(
  "data:text/javascript;base64," + Buffer.from(compiled.code).toString("base64")
)
const frame = {
  view: "owner-1/session-1/task", sequence: 1, scope: "function", executed: 4, required: 4,
  approval: "approved", outcome: "verified", unresolvedSinceMs: null, privateText: "omit",
}
const snapshot = projectProgress(resetProject(frame.view), "snapshot", frame)
assert.equal(projectSummary(snapshot, 20).projectVerified, false)
assert.equal("privateText" in snapshot.status, false)
const project = { ...frame, scope: "project", sequence: 2, executed: 3 }
const partial = projectProgress(snapshot, "delta", project)
assert.equal(projectSummary(partial, 20).outcome, "pending")
assert.equal(projectSummary(partial, 20).executed, 3)
assert.equal(projectProgress(partial, "delta", project), partial)
const gap = projectProgress(partial, "delta", { ...project, sequence: 4 })
assert.deepEqual(projectSummary(gap, 20), { refresh: true, writeback: "disabled" })
assert.equal(projectProgress(gap, "snapshot", project), gap)
assert.equal(projectProgress(gap, "delta", { ...project, sequence: 5 }).snapshotRequired, true)
const cleaning = projectProgress(gap, "snapshot",
  { ...project, sequence: 5, executed: 4, unresolvedSinceMs: 12 })
assert.equal(projectSummary(cleaning, 20).unresolvedAgeMs, 8)
assert.equal(projectSummary(cleaning, 20).projectVerified, false)
assert.equal(projectSummary(cleaning, 20).reviewRequired, true)
const verified = projectProgress(cleaning, "delta", { ...project, sequence: 6, executed: 4 })
assert.equal(projectSummary(verified, 20).projectVerified, true)
assert.equal(projectSummary(verified, 20).writeback, "disabled")
for (const view of ["owner-2/session-1/task", "owner-1/session-2/task"]) {
  const switched = resetProject(view)
  assert.equal(projectProgress(switched, "snapshot", project), switched)
  assert.equal(projectProgress(switched, "delta", project), switched)
  assert.equal(projectSummary(switched, 20).refresh, true)
}
for (const invalid of [{ approval: "revoked" }, { executed: 5 }, { required: -1 }]) {
  assert.equal(projectProgress(verified, "delta", { ...project, sequence: 7, ...invalid }).status, undefined)
}
console.log("Project scope, sequence gaps, cleanup and account isolation checks passed")
