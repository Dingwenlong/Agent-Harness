import type { ChiefDelta, ChiefRun, Snapshot } from "../../../shared/desktop"

function upsert<T extends { id: number }>(rows: T[], item?: T): T[] {
  if (!item) return rows
  if (rows.some((row) => row.id === item.id)) return rows.map((row) => (row.id === item.id ? item : row))
  return [item, ...rows]
}

export function mergeProgress(state: Snapshot | undefined, expected: ChiefRun, delta: ChiefDelta) {
  const run = delta.run
  if (!state || !run || expected.task.key !== run.task.key) return state
  const current = state.runs.find((row) => row.task.key === expected.task.key)
  if (!current || current.state !== expected.state || !["running", "stopping"].includes(current.state))
    return state
  if (current.state === "stopping" && run.state === "running") return state
  const board = delta.board
  return {
    ...state,
    modelsReady: delta.modelsReady ?? state.modelsReady,
    modelPack: delta.modelPack ?? state.modelPack,
    runs: state.runs.map((row) => (row === current ? run : row)),
    assets: upsert(state.assets, delta.asset),
    jobs: upsert(state.jobs, delta.job),
    mode_tasks: upsert(state.mode_tasks, delta.mode),
    boards: board
      ? state.boards.map((row) => (row.id === board.id && row.revision < board.revision ? board : row))
      : state.boards,
  }
}
