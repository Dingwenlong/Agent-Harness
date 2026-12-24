import React, { useEffect, useId, useRef, useState } from "react"
import type { Snapshot } from "../../../shared/desktop"
import { budgetFor, effectiveLimit, findFollowup, type RoundRequest, type RoundSource } from "../../../shared/rounds"
import { isActive, stage } from "./writing"
import "./rounds.css"

type Props = {
  source: RoundSource
  state: Snapshot
  busy: boolean
  suggestion?: string
  message: string
  start: (request: RoundRequest) => void
  open: (key: string) => void
}

const length = (value: string) => Array.from(value).length
const hidden = (value: string) => /[\p{Cc}\p{Cf}\p{Cs}\p{Zl}\p{Zp}]/u.test(value)

export function RoundPanel(props: Props) {
  const { source, state, busy, open } = props
  const run = findFollowup(state, source)
  if (run) return <section className="round-panel" aria-label="本机迭代">
    <div className="round-heading">
      <h3>本机迭代</h3>
      <small>第 {run.progress.round || 1} 轮 · {stage(run)}</small>
      <button type="button" className="outline" disabled={busy} onClick={() => open(run.task.key)}>
        查看本机迭代
      </button>
    </div>
  </section>
  if (!source.accepted) return <p className="round-pending">验收通过后，可根据结果在本机规划、写稿和返工。</p>
  return <RoundEditor {...props} key={[source.board, source.kind, source.id, source.output].join("/")} />
}

function RoundEditor({ source, state, busy, suggestion, message, start }: Props) {
  const board = state.boards.find(b => b.id === source.board)
  const report = source.kind === "report"
  const [revision, setRevision] = useState<number>()
  const expanded = revision !== undefined
  const [goal, setGoal] = useState(() => suggestion?.trim() || (report
    ? "根据报告涉及的资料整理一份简明摘要，突出关键信息。"
    : "根据检查统计写一段核查说明，说明资料数量、大小和重复情况。"))
  const [terms, setTerms] = useState("")
  const [limit, setLimit] = useState("300")
  const [retries, setRetries] = useState(2)
  const toggle = useRef<HTMLButtonElement>(null)
  const formId = useId()
  useEffect(() => {
    if (expanded) document.getElementById(formId)?.scrollIntoView({block:"nearest"})
  }, [expanded, formId])
  const max = Number(limit)
  const required = [...new Set(terms.split(/[,，、]/u).map(w => w.trim()).filter(Boolean))]
  const badGoal = !goal.trim() || length(goal) > 200 || goal.includes("【本机工具反馈】") || hidden(goal.replaceAll("\n", ""))
  const badTerms = hidden(terms) || required.length > 3 || required.some(w => length(w) > 36)
  const badLimit = !Number.isInteger(max) || max < 1 || max > 300
  const actual = badGoal ? max : effectiveLimit(goal,max)
  const tooLong = !badLimit && required.some(w => length(w) > actual)
  const problem = !state.modelsReady || state.modelPack?.blocked ? "本机模型已停用。可另建 ChatGPT 协作任务，原资料不会发送。"
    : !board || board.revision !== revision ? "画布已变化，请收起后重新核对。"
    : state.runs.some(isActive) ? "已有本机任务运行中，请在它结束后启动。"
    : badGoal ? "请填写 1 至 200 字的目标，去掉隐藏的控制字符。"
    : badTerms ? "最多填写 3 个必含词，每个不超过 36 字，不含控制字符。"
    : badLimit ? "字数上限应为 1 至 300 的整数。"
    : !actual ? "目标中的字数上限必须大于零。"
    : tooLong ? "单个必含词不能长于实际字数上限。"
    : ""

  return <section className="round-panel" aria-label="本机迭代" onKeyDown={e => {
    if (expanded && e.key === "Escape" && !busy && !e.nativeEvent.isComposing) {
      e.preventDefault()
      e.stopPropagation()
      setRevision(undefined)
      toggle.current?.focus()
    }
  }}>
    <div className="round-heading">
      <h3>本机迭代</h3>
      <small>规划、写稿与复核均在本机完成，不外发。</small>
      <button type="button" className="outline" ref={toggle}
        aria-expanded={expanded} aria-controls={expanded ? formId : undefined}
        disabled={busy || !board} onClick={() => setRevision(expanded ? undefined : board?.revision)}>
        {expanded ? "收起迭代设置" : "根据结果继续"}
      </button>
    </div>
    {expanded && <form id={formId} onSubmit={e => {
      e.preventDefault()
      if (busy || problem || revision === undefined) return
      start({kind:source.kind, id:source.id, board:source.board, revision,
        goal:goal.trim(), required, max_chars:max, retries})
    }}>
      <div className="round-scope">
        <b>{source.total} 份资料 · 去重后 {source.unique} 份 · {source.atoms} 条知识</b>
        <p>{report
          ? "按完整 SHA-256 摘要去重，每组只读首份资料的全文，沿用已选知识。"
          : "仅使用数量、大小和重复统计，不读取原件。"}</p>
      </div>
      <fieldset disabled={busy}>
        <label>
          <span>交付目标 <small>{length(goal)} / 200</small></span>
          <textarea className="field" rows={2} aria-label="交付目标" value={goal}
            aria-invalid={badGoal} onChange={e => setGoal(e.target.value)} />
        </label>
        <div className="round-limits">
          <label>正文必含词
            <input className="field" aria-label="正文必含词" value={terms} maxLength={224}
              placeholder="选填，最多 3 个，逗号分隔" aria-invalid={badTerms || tooLong}
              onChange={e => setTerms(e.target.value)} />
          </label>
          <label>字数上限
            <input className="field" type="number" aria-label="字数上限" min={1} max={300} value={limit}
              aria-invalid={badLimit} onChange={e => setLimit(e.target.value)} />
          </label>
          <label>最多返工
            <select aria-label="最多返工" value={retries} onChange={e => setRetries(Number(e.target.value))}>
              <option value={0}>0 次</option>
              <option value={1}>1 次</option>
              <option value={2}>2 次</option>
            </select>
          </label>
        </div>
      </fieldset>
      <small aria-live="polite">
        {!badLimit&&actual<max&&<>按目标收紧至 {actual} 字 · </>}
        最多调用本机模型 {budgetFor(retries)} 次 · 限时 15 分钟
      </small>
      {(problem || message) && <p className="round-warning" role="alert">{problem || message}</p>}
      <div className="round-launch">
        <small>系统窗口核对授权后启动。最终文稿由你验收。</small>
        <button type="submit" className="primary" disabled={busy || !!problem}>核对并启动</button>
      </div>
    </form>}
  </section>
}
