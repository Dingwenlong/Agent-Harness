import React, { useState } from "react"
import {
  ArrowLeftRight,
  ArrowUpRight,
  BriefcaseBusiness,
  Check,
  CodeXml,
  FileDiff,
  FileSearch,
  Pin,
  PinOff,
  Undo2,
  X,
} from "lucide-react"
import type {
  Asset,
  Atom,
  Board,
  ChiefRun,
  ModeAction,
  ModeDraft,
  ModeOutcome,
  ModePreview,
  ModeTask,
  Snapshot,
  TaskMode,
} from "../../../shared/desktop"
import { KnowledgePicker } from "../knowledge/knowledge"
import { RunDetails } from "./writing"
import { probeSummary } from "../coding/probes"
import { fileRole } from "../coding/codeSource"
import "./taskModes.css"

const names = { work: "Work", coding: "Coding" }
const actions: Record<ModeAction, string> = {
  report: "覆盖报告",
  review: "源码检查",
  patch: "生成补丁",
  verified_patch: "生成补丁并验证",
}
const outcomes: Record<ModeOutcome, string> = {
  pending: "待验收",
  partial: "部分完成",
  blocked: "等待验证",
  accepted: "已验收",
  rejected: "已拒绝",
  revoked: "已撤回",
  stale: "前置失效",
}
export function modeStatus(outcome: ModeOutcome) {
  if (outcome === "pending") return "待处理"
  if (outcome === "accepted") return "已验收"
  if (["stale", "blocked", "partial"].includes(outcome)) return "有缺口"
  return "已关闭"
}
const isPatch = (action: ModeAction) => action === "patch" || action === "verified_patch"
const role = (i: number) => (i === 0 ? "基线" : "候选")
type Show = (a: Asset) => void
export type ModeDecision = (t: ModeTask, d: "accept" | "reject" | "revoke") => void
export type Prepared = { draft: ModeDraft; preview: ModePreview }

export function ModeSwitch({
  mode,
  board,
  busy,
  change,
  pin,
}: {
  mode: TaskMode
  board: Board
  busy: boolean
  change: (m: TaskMode) => void
  pin: () => void
}) {
  const pinned = mode === board.default_task_mode
  return (
    <div className="mode-switch row">
      <div role="group" aria-label="任务工作方式">
        {(["work", "coding"] as const).map((m) => (
          <button key={m} aria-pressed={m === mode} disabled={busy} onClick={() => change(m)}>
            {m === "work" ? <BriefcaseBusiness size={15} /> : <CodeXml size={16} />}
            {names[m]}
          </button>
        ))}
      </div>
      <button
        className="mode-pin"
        aria-label={pinned ? "已设为画布默认" : "设为画布默认"}
        title={pinned ? names[mode] + " 是此画布的默认方式" : "设为画布默认"}
        disabled={busy || pinned}
        onClick={pin}
      >
        {pinned ? <Pin size={16} /> : <PinOff size={16} />}
      </button>
    </div>
  )
}

export function ModeComposer({
  board,
  taskMode,
  title,
  setTitle,
  selected,
  swap,
  tasks,
  assets,
  atoms,
  ids,
  setIds,
  busy,
  preview,
}: {
  board: Board
  taskMode: TaskMode
  title: string
  setTitle: (t: string) => void
  selected: Asset[]
  swap: () => void
  tasks: ModeTask[]
  assets: Asset[]
  atoms: Atom[]
  ids: number[]
  setIds: (ids: number[]) => void
  busy: boolean
  preview: (draft: ModeDraft) => void
}) {
  const [patch, setPatch] = useState(false)
  const [verify, setVerify] = useState(false)
  const [after, setAfter] = useState<number | null>(null)
  const coding = taskMode === "coding"
  const action = !coding ? "report" : !patch ? "review" : verify ? "verified_patch" : "patch"
  const parents = tasks.filter((t) => t.board === board.id && t.outcome === "accepted")
  const parent = parents.find((t) => t.id === after)
  const linked = parent && assets.find((a) => a.id === parent.output)
  const inputs = linked ? [...selected, linked] : selected
  const invalidKnowledge =
    ids.length > 16 ||
    ids.some((id) => {
      const a = atoms.find((a) => a.id === id)
      return !a || !a.fresh || a.state !== "active" || (a.requires && !ids.includes(a.requires))
    })
  function warning() {
    if (after !== null && !linked) return "前置成果已失效，请重新选择。"
    if (selected.some((a) => a.origin === "output"))
      return "请移除选中的成果。仅可通过前置任务引用已验收的成果。"
    if (invalidKnowledge) return "请补齐关联知识，最多引用 16 条。"
    if (coding && inputs.some((a) => a.excerpt === null)) return "请移除图片和 PDF，只保留文本。"
    if (patch && inputs.length !== 2) return "请按顺序选中一份基线、一份候选。"
    if (patch && inputs[0].hash === inputs[1].hash) return "两个版本内容相同，无法生成补丁。"
    if (inputs.length > (coding ? 16 : 64))
      return coding ? "最多检查 16 份文本。" : "最多核对 64 份资料。"
    return ""
  }
  const problem = warning()
  const placeholder =
    action === "report" ? "资料覆盖报告" : action === "review" ? "源码检查" : "变更补丁"
  const disabled = busy || !!problem || !inputs.length
  return (
    <>
      {coding && (
        <>
          <h3>开发任务</h3>
          <div className="actions">
            <button className={!patch ? "active" : ""} onClick={() => setPatch(false)}>
              <FileSearch size={17} />
              源码检查
            </button>
            <button className={patch ? "active" : ""} onClick={() => setPatch(true)}>
              <FileDiff size={17} />
              生成补丁
            </button>
          </div>
        </>
      )}
      <form
        className="mode-form"
        onSubmit={(e) => {
          e.preventDefault()
          if (!disabled)
            preview({
              key: crypto.randomUUID(),
              board: board.id,
              revision: board.revision,
              task_mode: taskMode,
              action,
              title: title.trim() || placeholder,
              inputs: selected.map((a) => a.id),
              atoms: ids,
              after,
            })
        }}
      >
        <p className="hint">
          {!coding
            ? "逐份核对选区中的文本。图片、PDF 和空白文件计入总数，并列出未处理原因。"
            : patch
              ? "比较两份文本并导出 .patch 文件。不会改动源文件。"
              : "导入源码或选中笔记，检查文本并标注问题行号。不会运行程序。"}
        </p>
        {patch && inputs.length === 2 && (
          <div className="mode-order">
            {inputs.map((a, i) => (
              <div key={i}>
                <b>{role(i)}</b>
                <span title={a.name}>{a.name}</span>
                <small>v{a.version}</small>
              </div>
            ))}
            {!linked && (
              <button type="button" className="link" onClick={swap}>
                <ArrowLeftRight size={14} />
                交换版本
              </button>
            )}
          </div>
        )}
        <input
          className="field"
          aria-label="任务标题"
          value={title}
          placeholder={placeholder}
          maxLength={90}
          onChange={(e) => setTitle(e.target.value)}
        />
        {(parents.length > 0 || after !== null) && (
          <>
            <select
              className="field"
              aria-label="引用前置成果"
              value={after ?? ""}
              onChange={(e) => setAfter(Number(e.target.value) || null)}
            >
              <option value="">不引用前置成果</option>
              {parents.map((t) => (
                <option key={t.id} value={t.id}>
                  {t.title} · #{t.id}
                </option>
              ))}
            </select>
            {linked && (
              <p className="mode-help">
                追加到输入末尾 · {linked.name} v{linked.version}
              </p>
            )}
          </>
        )}
        <KnowledgePicker atoms={atoms} ids={ids} setIds={setIds} selected={inputs} title={title} />
        {patch && (
          <label className="mode-check">
            <input type="checkbox" checked={verify} onChange={(e) => setVerify(e.target.checked)} />
            要求测试通过
          </label>
        )}
        {patch && verify && (
          <p className="mode-attention">
            手动对比不会执行用例。补丁可导出，任务将等待验证。验证 JS / TS 函数请使用「AI 改代码」的多行模式。
          </p>
        )}
        {problem && (inputs.length > 0 || after !== null || invalidKnowledge) && (
          <p className="mode-attention">{problem}</p>
        )}
        <button className="primary wide" disabled={disabled}>
          预览任务 <ArrowUpRight size={16} />
        </button>
      </form>
    </>
  )
}

function Outcome({ action, evidence, run }: {
  action: ModeAction
  evidence: ModePreview | ModeTask
  run?: ChiefRun
}) {
  const { covered, total, added, removed, outcome } = evidence
  return (
    <div className="mode-evidence">
      <span className={"mode-state " + outcome}>{outcomes[outcome]}</span>
      {isPatch(action) ? (
        <>
          <b className="mode-add">+{added}</b>
          <b className="mode-remove">−{removed}</b>
          <span>
            {probeSummary(run) || (action === "verified_patch" ? "要求运行通过 · 测试未运行" : "仅交付补丁 · 测试未运行")}
          </span>
        </>
      ) : (
        <span>
          {action === "report" ? "覆盖 " : "静态检查 "}
          {covered}/{total}
          {action === "review" && " · 未运行项目"}
        </span>
      )}
    </div>
  )
}

export function TaskPreview({
  prepared: { draft, preview },
  state,
  busy,
  close,
  submit,
}: {
  prepared: Prepared
  state: Snapshot
  busy: boolean
  close: () => void
  submit: () => void
}) {
  const current = state.boards.find((b) => b.id === draft.board)
  const exists = state.mode_tasks.some((t) => t.key === draft.key)
  const stale = !exists && current?.revision !== draft.revision
  const parent = state.mode_tasks.find((t) => t.id === draft.after)
  return (
    <div className="overlay">
      <div className="modal mode-preview" role="dialog" aria-label="任务预览" aria-modal="true">
        <div className="row spread">
          <h2>{draft.title}</h2>
          <button title="关闭" disabled={busy} onClick={close}>
            <X />
          </button>
        </div>
        <p>
          {names[draft.task_mode]} · {actions[draft.action]} · {current?.name}
        </p>
        <h3>确认输入 · {preview.inputs.length} 份</h3>
        <div className="mode-inputs">
          {preview.inputs.map((id, i) => {
            const a = state.assets.find((a) => a.id === id)!
            return (
              <div key={id}>
                <b>{isPatch(draft.action) ? role(i) : i + 1}</b>
                <span>
                  {a.name}
                  {parent?.output === id && "（前置成果）"}
                </span>
                <small>v{a.version}</small>
                <code title={a.hash}>{a.hash.slice(0, 10)}</code>
              </div>
            )
          })}
        </div>
        {draft.atoms.length > 0 && (
          <p>
            知识依据 ·{" "}
            {draft.atoms
              .map((id) => {
                const a = state.atoms.find((a) => a.id === id)!
                return a.name + " v" + a.version
              })
              .join("、")}
          </p>
        )}
        <h3>预计交付</h3>
        <p>{preview.name}</p>
        <Outcome action={draft.action} evidence={preview} />
        <p>仅在本机处理，不调用模型。确认提交后可在任务中心查看成果。</p>
        {stale && <p className="mode-attention">画布已变化，请返回重新预览。</p>}
        <div className="row bottom">
          <div className="grow" />
          <button autoFocus className="outline" disabled={busy} onClick={close}>
            返回编辑
          </button>
          <button className="primary" disabled={busy || stale} onClick={submit}>
            {exists ? "查看已提交的成果" : "确认提交"}
          </button>
        </div>
      </div>
    </div>
  )
}

export function ModeEvidence({
  task,
  state,
  show,
  run,
}: {
  task: ModeTask
  state: Snapshot
  show: Show
  run?: ChiefRun
}) {
  const ranges = run?.targets
  const parent = state.mode_tasks.find((t) => t.id === task.after)
  return (
    <>
      <Outcome action={task.action} evidence={task} run={run} />
      <details className="mode-details">
        <summary>输入与交付依据</summary>
        <div className="chips">
          {task.inputs.map((id, i) => {
            const a = state.assets.find((a) => a.id === id)!
            return (
              <button key={id} title={a.hash} onClick={() => show(a)}>
                {isPatch(task.action) && (ranges?.length ? fileRole(ranges, id) : role(i)) + " · "}
                {a.name} · v{a.version}
              </button>
            )
          })}
          {task.atoms.map((id) => {
            const a = state.atoms.find((a) => a.id === id)!
            return (
              <button
                key={"k" + id}
                title={a.body}
                onClick={() => show(state.assets.find((s) => s.id === a.source)!)}
              >
                知识 · {a.name} v{a.version}
              </button>
            )
          })}
        </div>
        {parent && (
          <p>
            前置任务 #{parent.id} · {parent.title} · {outcomes[parent.outcome]}
          </p>
        )}
        <p>
          配置 v{task.profile_revision} · 成果 SHA-256 <code>{task.hash}</code>
        </p>
      </details>
    </>
  )
}

export function ModeDecisions({
  task,
  busy,
  decide,
}: {
  task: ModeTask
  busy: boolean
  decide: ModeDecision
}) {
  if (task.outcome === "accepted")
    return (
      <button className="link" disabled={busy} onClick={() => decide(task, "revoke")}>
        <Undo2 size={15} />
        撤回验收
      </button>
    )
  if (task.outcome !== "pending") return null
  return (
    <>
      <button className="link" disabled={busy} onClick={() => decide(task, "reject")}>
        不采用
      </button>
      <button className="primary" disabled={busy} onClick={() => decide(task, "accept")}>
        <Check size={16} />
        验收通过
      </button>
    </>
  )
}

export function ModeJob({
  task,
  run,
  state,
  show,
  date,
}: {
  task: ModeTask
  state: Snapshot
  show: Show
  run?: ChiefRun
  date: string
}) {
  const asset = state.assets.find((a) => a.id === task.output)!
  return (
    <article className="job mode-job">
      <div className={"job-icon " + task.outcome}>
        {task.task_mode === "work" ? <BriefcaseBusiness /> : <CodeXml />}
      </div>
      <div className="job-info">
        <h3>{task.title}</h3>
        <p>
          {names[task.task_mode]} · {run?.targets?.length ? "项目补丁" : run ? "AI 改代码" : actions[task.action]} · {date} ·{" "}
          {state.boards.find((b) => b.id === task.board)?.name}
        </p>
        <ModeEvidence task={task} state={state} show={show} run={run} />
        {run && <RunDetails run={run} files={state.assets} />}
      </div>
      <button
        className={task.outcome === "pending" ? "primary" : "outline"}
        onClick={() => show(asset)}
      >
        查看成果
      </button>
    </article>
  )
}

// Render opaque text only. Keep line numbers out of the copied patch.
export function PatchViewer({ text }: { text: string }) {
  if (!text) return null
  const lines = text.split("\n")
  if (lines.length > 3000) return <pre className="patch-plain">{text}</pre>
  let left = 0,
    right = 0,
    oldRemaining = 0,
    newRemaining = 0
  return (
    <pre className="patch-body">
      {lines.map((line, i) => {
        const range = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(line)
        if (range) {
          left = Number(range[1])
          oldRemaining = Number(range[2] ?? 1)
          right = Number(range[3])
          newRemaining = Number(range[4] ?? 1)
        }
        // Hunk counts distinguish a new file header from removed or inserted
        // content whose first characters also look like "---" or "+++".
        const marker = line[0]
        const inHunk = !range && (oldRemaining > 0 || newRemaining > 0)
        const header = !inHunk && (line.startsWith("--- a/") || line.startsWith("+++ b/"))
        const kind =
          range || header ? "range" : marker === "+" ? "add" : marker === "-" ? "remove" : "context"
        const hasNumber = inHunk && marker && marker !== "\\"
        if (hasNumber && kind !== "add") oldRemaining--
        if (hasNumber && kind !== "remove") newRemaining--
        return (
          <span className={"patch-row " + kind} key={i}>
            <span aria-hidden="true">{hasNumber && kind !== "add" ? left++ : ""}</span>
            <span aria-hidden="true">{hasNumber && kind !== "remove" ? right++ : ""}</span>
            <code>{line}</code>
          </span>
        )
      })}
    </pre>
  )
}
