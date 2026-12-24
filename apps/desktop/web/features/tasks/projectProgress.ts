// E33 offline projection only. Never authorizes an action or opens a transport.
// The trusted main process resolves this opaque view key from owner, space,
// task, session, grant, policy and execution generation. Rotate it on reconnect.
export interface ProjectStatus {
  view: string
  sequence: number
  scope: "function" | "project"
  required: number
  executed: number
  outcome: "pending" | "failed" | "verified"
  approval: "not_requested" | "pending" | "approved" | "revoked"
  unresolvedSinceMs: number | null
}

export interface ProjectCursor {
  view: string
  minimum: number
  snapshotRequired: boolean
  status?: ProjectStatus
}

export function resetProject(view: string, minimum = 0): ProjectCursor {
  return { view, minimum, snapshotRequired: true }
}

const count = (value: number) => Number.isSafeInteger(value) && value >= 0

// Deltas are complete, sanitized summaries, never lists of raw case data.
// A gap hides stale details and fences late snapshots below the observed head.
export function projectProgress(
  cursor: ProjectCursor,
  source: "snapshot" | "delta",
  frame: ProjectStatus,
): ProjectCursor {
  if (!cursor.view || frame.view !== cursor.view) return cursor
  const { sequence, scope, executed, required, outcome, approval, unresolvedSinceMs } = frame
  if (!count(sequence)) return resetProject(cursor.view, cursor.minimum)
  if (sequence < cursor.minimum || (cursor.status && sequence <= cursor.minimum)) return cursor
  if (
    (source !== "snapshot" && (source !== "delta" || cursor.snapshotRequired || sequence !== cursor.minimum + 1)) ||
    !["function", "project"].includes(scope) ||
    !["not_requested", "pending", "approved", "revoked"].includes(approval) ||
    !["pending", "verified", "failed"].includes(outcome) ||
    !count(executed) || !count(required) || executed > required || required > 16 ||
    (unresolvedSinceMs !== null && !count(unresolvedSinceMs)) ||
    approval === "revoked"
  ) return resetProject(cursor.view, sequence)

  // Explicit allowlist. Drop transport extras and never elevate a partial count.
  const confirmed = required > 0 && executed === required && unresolvedSinceMs === null &&
    (scope === "function" || approval === "approved")
  return {
    view: cursor.view,
    minimum: sequence,
    snapshotRequired: false,
    status: {
      view: cursor.view, sequence, scope, executed, required, approval, unresolvedSinceMs,
      outcome: outcome === "verified" && !confirmed ? "pending" : outcome,
    },
  }
}

export function projectSummary(cursor: ProjectCursor, nowMs: number) {
  const row = cursor.status
  if (cursor.snapshotRequired || !row) return { refresh: true, writeback: "disabled" }
  const since = row.unresolvedSinceMs
  if (since !== null && (!count(nowMs) || nowMs < since)) return { refresh: true, writeback: "disabled" }
  return {
    refresh: false,
    scope: row.scope,
    executed: row.executed,
    required: row.required,
    approval: row.approval,
    outcome: row.outcome,
    projectVerified: row.scope === "project" && row.outcome === "verified",
    unresolvedAgeMs: since === null ? null : nowMs - since,
    reviewRequired: since !== null,
    writeback: "disabled",
  }
}
