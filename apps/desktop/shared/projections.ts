// The renderer may request a view edit, never supply file bytes, write flags,
// an operator identity, or a receipt key. Those belong to the main process.
export type ProjectionRef =
  | { kind: "task" | "session"; id: string }
  | { kind: "artifact"; id: string; version: number }

type View = { space: string; board: number; revision: number }
type Position = { x: number; y: number }
export type ProjectionInput = View & (
  | { action: "sync" }
  | { action: "attach"; layout: number; ref: ProjectionRef } & Position
  | { action: "move"; layout: number; node: string } & Position
  | { action: "remove"; layout: number; node: string }
  | { action: "deliver"; layout: number }
)
export type ProjectionCard = Position & {
  node: string; ref: ProjectionRef; label: string; state: string; revision: number; task?: string; hash?: string
}
export type ProjectionState = View & {
  layout: number
  cards: ProjectionCard[]
  pending: {
    task: string; ref: Extract<ProjectionRef, { kind: "artifact" }>; label: string; conflict: boolean
  }[]
}
