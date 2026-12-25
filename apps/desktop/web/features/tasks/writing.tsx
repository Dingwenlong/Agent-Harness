import { budgetFor, feedbackSeparator, roundTitle } from "../../../shared/rounds"
import { text as tr, uiStatus } from "../../../shared/uiLocale"
import React, { useState } from "react"
import {
  ArrowUpRight,
  CheckCircle2,
  CircleDot,
  Cpu,
  FileText,
  Square,
  X,
  ArrowRight,
  AlertCircle,
} from "lucide-react"
import type { Asset, Atom, ChiefDraft, ChiefRun, CodeDraft, EditRange } from "../../../shared/desktop"
import { KnowledgePicker } from "../knowledge/knowledge"
import { clean } from "../canvas/board"
import { fileRole, useCodeSource, type ProjectSeed } from "../coding/codeSource"
import { ProbeEditor, ProbeResults, readProbes, type ProbeRow } from "../coding/probes"
import "./writing.css"
import { SkillInsert } from "../extensions/portable"

export const isActive = (r: ChiefRun) => r.state === "running" || r.state === "stopping"
const labels = {
  planning: "规划",
  executing: "写稿",
  testing: "自检",
  reviewing: "逐项审查",
  repairing: "返工",
  deciding: "复核决策",
  stopped: "结束",
}
const codingLabels = {
  ...labels,
  planning: "定位代码",
  executing: "单行修改",
  testing: "静态检查",
  reviewing: "独立审查",
}
const projectLabels = { ...codingLabels, planning: "规划修改", executing: "生成变更" }
function stageLabels(r: ChiefRun) {
  if (r.task.cases?.length) return { ...projectLabels, testing: "隔离验证" }
  return r.targets?.length ? projectLabels : r.coding ? codingLabels : labels
}
const results = {
  running: "进行中",
  stopping: "正在停止",
  failed: "执行中断",
  cancelled: "已停止",
  delivered: "已通过模型审查",
  rejected: "未通过审查",
  interrupted: "意外中断",
}
export function stage(r: ChiefRun) {
  if (r.state !== "running") return results[r.state]
  const phases = stageLabels(r)
  return r.progress.stage ? phases[r.progress.stage] : "正在准备"
}
export function ModelDialog({
  boardId,
  coding,
  seed,
  initialGoal,
  available,
  selected,
  atoms,
  ids,
  setIds,
  close,
  start,
  busy,
}: {
  boardId: number
  coding: boolean
  seed?: ProjectSeed
  initialGoal?: string
  available: boolean
  selected: Asset[]
  atoms: Atom[]
  ids: number[]
  setIds: (ids: number[]) => void
  close: () => void
  start: (d: ChiefDraft | CodeDraft, targets?: EditRange[]) => Promise<boolean>
  busy: boolean
}) {
  const title = coding ? "AI 改代码" : "多模型写作"
  const goalLabel = coding ? "修改要求" : "交付目标"
  const [block, setBlock] = useState(!!seed)
  const project = coding && (block || selected.length > 1)
  const source = useCodeSource(
    coding ? selected : [], project, atoms.filter((a) => ids.includes(a.id)), seed,
  )
  const [probeRows, changeProbes] = useState<ProbeRow[]>([])
  const probes = readProbes(selected, project ? probeRows : [])
  const [goal, describe] = useState(seed?.goal ?? initialGoal ?? "")
  const [required, terms] = useState("")
  const [max, limit] = useState("300")
  const [retries, retry] = useState(1)
  const words = [
    ...new Set(
      required
        .split(coding ? /\n/ : /[,，、\n]/)
        .map((t) => t.trim())
        .filter(Boolean),
    ),
  ]
  const missing = ids.some((id) => {
    const a = atoms.find((a) => a.id === id)
    return !a || !a.fresh || a.state !== "active" || (a.requires && !ids.includes(a.requires))
  })
  function warning() {
    if (coding && source.problem) return source.problem
    if (probes.problem) return probes.problem
    if (!available) return "本机模型已停用，可核对历史任务。ChatGPT 协作需单独新建。"
    if (!coding && selected.some((a) => !a.mime.startsWith("text/") && a.mime !== "application/json"))
      return "本机写作只读取文本。请先取消选中的图片或 PDF。"
    if (ids.length > 8 || selected.length > 8)
      return coding ? "最多引用 8 条知识。" : "每次最多选择 8 份文本和 8 条知识。"
    if (missing) return "请勾选所需的关联约束。"
    if (words.length > 3 || words.some((w) => Array.from(w).length > 36 || /\p{Cc}/u.test(w)))
      return coding
        ? "每行一个片段，最多 3 个，每个不超过 36 字且不能含制表符等控制字符。"
        : "最多 3 个必含词，每个不超过 36 字。"
    if (!coding && (!Number.isInteger(+max) || +max < 1 || +max > 300))
      return "字数上限应为 1 至 300。"
    return ""
  }
  const problem = warning()
  const disabled = busy || !goal.trim() || !!problem || (coding && !!source.loading) ||
    (project && !source.targets?.length)
  return (
    <div className="overlay">
      <form
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className={"modal ai-form" + (coding ? " code-form" : "") + (project ? " project-form" : "")}
        onSubmit={async (e) => {
          e.preventDefault()
          if (disabled) return
          const draft: CodeDraft = { goal: goal.trim(), required: words, retries }
          if (probes.cases) draft.cases = probes.cases
          if (await start(coding ? draft : { ...draft, max_chars: +max }, source.targets)) close()
        }}
      >
        <div className="row spread">
          <h2>{title}</h2>
          {coding && (
            <div className="code-method" role="group" aria-label="修改方式">
              <button type="button" aria-pressed={!project}
                disabled={selected.length > 1} onClick={() => setBlock(false)}>
                单行自动定位
              </button>
              <button type="button" aria-pressed={project} onClick={() => setBlock(true)}>
                多行 / 多文件
              </button>
            </div>
          )}
          <button type="button" onClick={close} aria-label={coding ? "关闭编程" : "关闭写作"}>
            <X />
          </button>
        </div>
        <div className="ai-roles">
          <span>
            {coding && !project ? "定位与独立审查" : "规划与审查"}<b>本机规划已停用</b>
          </span>
          <ArrowRight size={15} />
          <span>
            {coding ? "修改、建议用例与返工" : "写稿、自检与返工"}<b>本机执行已停用</b>
          </span>
          <div className="grow" />
          <Cpu size={16} />
          本机推理
        </div>
        <div className="ai-grid">
          {coding && (
            <div className="source-panel">
              <p className="k-desc">
                {project
                  ? "最多 4 份文件，每份不超过 128 KiB、5,000 行。只修改高亮范围。"
                  : "最多 2,048 字节、80 行。模型定位并替换一个非空行。按住 Shift 可多选文件。"}
              </p>
              {source.loading ? <p>读取源码中…</p> : source.preview}
            </div>
          )}
          <div className="ai-brief">
            <label>
              {goalLabel}
              <textarea
                className="field"
                aria-label={goalLabel}
                autoFocus
                value={goal}
                maxLength={500}
                onChange={(e) => describe(e.target.value)}
                placeholder={
                  project
                    ? "例如，将价格和折扣上限同时调高 10%，保留原有变量名与导出方式。"
                    : coding
                      ? "例如，把常量 price 的值从 2 改为 3，保留 export、变量名和分号。"
                      : "例如，为潮汐发布会写一段邀请文案，突出海岸清晨与暮色的对比。"
                }
              />
            </label>
            <SkillInsert board={boardId} goal={goal} insert={describe} />
            {!coding && (
              <div className="ai-inputs">
                <b>选中资料 · {selected.length}</b>
                {selected.map((a) => (
                  <span key={a.id}>
                    <FileText size={13} />
                    {clean(a)} · v{a.version}
                  </span>
                ))}
                {!selected.length && <small>仅使用目标和勾选的知识</small>}
              </div>
            )}
            {project && <ProbeEditor files={selected} rows={probeRows} change={changeProbes} />}
            <KnowledgePicker atoms={atoms} ids={ids} setIds={setIds} title={goal} selected={selected} />
            {!coding && (
              <label>
                正文必含词
                <input
                  aria-label="正文必含词"
                  className="field"
                  value={required}
                  maxLength={120}
                  onChange={(e) => terms(e.target.value)}
                  placeholder="选填，最多 3 个，用逗号分隔"
                />
              </label>
            )}
            <div className="ai-params">
              {coding ? (
                <label>
                  {project ? "新增行" : "修改行"}必含代码片段 · 选填
                  <textarea
                    aria-label="必含代码片段"
                    className="field"
                    value={required}
                    spellCheck={false}
                    maxLength={224}
                    onChange={(e) => terms(e.target.value)}
                    placeholder="每行一条，最多 3 条。例如 price = 3"
                  />
                </label>
              ) : (
                <label>
                  字数上限
                  <input
                    type="number"
                    aria-label="字数上限"
                    className="field"
                    min={1}
                    max={300}
                    value={max}
                    onChange={(e) => limit(e.target.value)}
                  />
                </label>
              )}
              <label>
                最多返工
                <select
                  className="field"
                  aria-label="最多返工"
                  value={retries}
                  onChange={(e) => retry(+e.target.value)}
                >
                  {[0, 1, 2].map((i) => (
                    <option value={i} key={i}>
                      {i} 次
                    </option>
                  ))}
                </select>
              </label>
            </div>
            {project && (
              <p className="k-desc">
                每个片段都须出现在补丁的新增行里，原有上下文和只读文件不计入。
              </p>
            )}
          </div>
        </div>
        <p className={problem ? "k-warning" : "k-desc"} role="status">
          {problem ||
            (probes.cases
              ? "每轮按相同用例重新验证，修改版全部通过并经独立审查后才能交付。不会运行项目全套测试或写回源码。"
              : project
                ? "每份标为修改的文件都需产生变更。审查通过后交付一份补丁，等你验收。不编译、运行或写回源码。"
                : coding
                  ? "建议填写关键片段，便于逐字核对。请人工检查补丁，项目不会编译、运行或写回。"
                  : "逐字核对必含词和字数。资料与知识合计最多 6,000 字节。模型审查通过后，文稿会回到画布等你验收。")}
        </p>
        <div className="row bottom">
          <small>最多 {4 + 3 * retries + Math.max(0, retries - 1)} 次本机推理 · 无 API 费用</small>
          <div className="grow" />
          <button className="outline" type="button" onClick={close}>
            取消
          </button>
          <button className="primary" disabled={disabled}>
            {coding ? "开始修改" : "开始写作"}
            <ArrowUpRight />
          </button>
        </div>
      </form>
    </div>
  )
}

export function RunDetails({ run: r, files = [] }: { run: ChiefRun; files?: Asset[] }) {
  const p = r.progress
  const phases = stageLabels(r)
  const current = p.stage || "planning"
  const high = ["planning", "deciding", "reviewing"].includes(current)
  return (
    <div className="ai-details">
      <div className="ai-line">
        <span>{uiStatus(stage(r))}</span>{tr("workspace.run",{round:p.round||1,calls:p.calls||0})}
        {r.state === "running" && <span>{high ? p.high : p.low}</span>}
      </div>
      {r.state === "running" && (
        <div className="ai-progress">
          {["planning", "executing", "testing", "reviewing"].map((k) => (
            <div
              key={k}
              className={
                k === current ||
                (current === "repairing" && k === "executing") ||
                (current === "deciding" && k === "reviewing")
                  ? "now"
                  : ""
              }
            >
              {uiStatus(phases[k as keyof typeof phases])}
            </div>
          ))}
        </div>
      )}
      {!r.coding && r.state === "delivered" && !r.placed && (
        <p>画布布局已变化或空间不足，文稿已存入资料库，可手动加入画布。</p>
      )}
      {r.state === "interrupted" && <p>上次运行意外中断，系统没有自动重发请求。</p>}
      {!!r.task.cases?.length && !p.history?.length && !isActive(r) && (
        <p className="k-warning">暂无可核对的隔离验证结果。</p>
      )}
      {p.reason && r.state !== "cancelled" && <p className="k-warning">{p.reason}</p>}
      <details open={isActive(r)}>
        <summary>{r.coding ? "查看修改计划与审查记录" : "查看计划与验收记录"}</summary>
        <p>目标 · {roundTitle(r)}</p>
        {r.task.key.startsWith("wp2-")&&<>
          <p>工具反馈 · {r.task.goal.split(feedbackSeparator)[1]}</p>
          <p>正文上限 {r.task.max_chars} 字 · 本机调用上限 {budgetFor(r.task.retries)} 次</p>
        </>}
        <p>
          {r.coding && !r.targets?.length ? "定位 / 独立审查" : "规划 / 审查"} · {p.high || "历史规划模型"}　
          {r.coding ? "修改 / 建议用例" : "写稿 / 自检"} · {p.low || "历史执行模型"}
        </p>
        <p>
          最多返工 {r.task.retries} 次
          {!!r.task.cases?.length && <> · 隔离验证 {r.task.cases.length} 条用例</>}
          {!!r.task.required.length && (
            <>{r.targets?.length ? " · 新增行必含 " : r.coding ? " · 修改行必含 " : " · 必含 "}{r.task.required.join("、")}</>
          )}
        </p>
        {p.plan && <p>计划 · {p.plan}</p>}
        {p.history?.map((h) => {
          const cases = r.task.cases
          const items = cases?.length ? h.items.slice(0, 2 + r.task.required.length) : h.items
          return (
            <div key={h.round} className="ai-round">
              <b>
                第 {h.round} 轮 · {r.coding ? "静态检查通过项" : "正文 " + h.chars + " 字 · 本机校验通过"}{" "}
                {cases?.length
                  ? items.filter((item) => item.validated).length + "/" + items.length
                  : (h.executed - h.failures) + "/" + h.executed}
              </b>
              <p>{r.coding ? "模型建议用例（未运行）" : "自检"} · {h.tests}</p>
              {!!cases?.length && <ProbeResults cases={cases} report={h.verification} files={files} />}
              {items.map((i, index) => (
                <div key={i.criterion} className={i.passed ? "ok" : "bad"}>
                  {i.passed ? <CheckCircle2 size={14} /> : <AlertCircle size={14} />}
                  <div>
                    <b>{i.criterion}</b> · {i.measured}
                    {(!r.coding || index === 0) && (
                      <p>
                        {!i.validated && i.reason === "审查通过" ? (
                          "模型判为通过，但实测不符合要求，已退回。"
                        ) : (
                          <>
                            {!i.validated ? "本机校验未通过，需修订。" : ""}模型意见 · {i.reason}
                          </>
                        )}
                      </p>
                    )}
                  </div>
                </div>
              ))}
            </div>
          )
        })}
        {p.advice && <p>复核决策 · {p.advice}</p>}
      </details>
    </div>
  )
}

export function RunCard({
  run: r,
  sources,
  stop,
}: {
  run: ChiefRun
  sources: Asset[]
  stop: () => void
}) {
  return (
    <article className="ai-card">
      <div className="row">
        <CircleDot color="#3757d3" size={18} />
        <h3>{roundTitle(r)}</h3>
        <div className="grow" />
        {isActive(r) && (
          <button className="outline" onClick={stop} disabled={r.state === "stopping"}>
            <Square size={13} />
            停止任务
          </button>
        )}
      </div>
      {r.coding && (
        <p className="k-desc">
          Coding · {r.targets?.length ? "项目补丁" : "单行补丁"}
          {sources.map((a) => (
            <span key={a.id}>
              {" · "}{a.name} v{a.version}
              {r.targets?.length ? "（" + fileRole(r.targets, a.id) + "）" : ""}
            </span>
          ))}
        </p>
      )}
      <RunDetails run={r} files={sources} />
    </article>
  )
}
