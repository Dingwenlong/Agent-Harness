import React, { useEffect, useId, useRef, useState } from "react"
import type { RoundSource } from "../../../shared/rounds"
import type { Snapshot } from "../../../shared/desktop"
import type { LoopRef, LoopRequest, LoopStep, LoopView } from "../../../shared/toolLoop"
import { isActive } from "./writing"
import "./toolLoop.css"

type Props = {
  source: RoundSource
  state: Snapshot
  busy: boolean
  refresh: () => Promise<unknown>
  open: (key: string) => void
}

const actions: Record<LoopStep["action"], string> = {
  dedupe: "资料去重", measure: "正文统计", outline: "清单统计", preview: "报告预览",
  repair: "修复缺口", save: "保存报告", stop: "停止"
}
const noGrants = { allowText:false, allowOutline:false, allowPreview:false, allowRepair:false, allowSave:false }
const examples = [
  { label:"统计清单", goal:"统计 Markdown 标题、待办项和已完成项的数量，统计后结束。",
    grants:{ ...noGrants, allowText:true, allowOutline:true } },
  { label:"排查覆盖缺口", goal:"统计正文并预览报告。覆盖不全时，排除非文本和空白资料，重新预览一次后停止。",
    grants:{ ...noGrants, allowText:true, allowPreview:true, allowRepair:true } }
]
const labels: Record<LoopView["status"], string> = {
  idle: "由本机模型根据每一步结果选择工具。",
  planning: "正在规划下一步", executing: "正在执行工具", confirming: "请在系统窗口核对授权",
  saved: "报告已保存，请核对成果。", stopped: "本次规划已结束。", cancelled: "已取消本次规划。",
  interrupted: "上次规划已中断，未自动续跑。", unavailable: "本机模型或工具暂不可用。",
  invalid: "请检查规划目标和授权范围。", busy: "已有任务运行中，请稍后再试。",
  changed: "来源或权限已变化，请重新核对。", failed: "本次规划失败，请核对执行记录。",
  unknown: "未能确认执行结果，请先到任务中心核对。", limit: "达到本次执行上限，已停止。"
}
const running = (v: LoopView) => ["planning","executing","confirming"].includes(v.status)

export function ToolLoopPanel(props: Props) {
  const { kind, id, board, output, accepted } = props.source
  if (!accepted) return null
  return <Session key={[kind,id,board,output].join("/")} {...props}/>
}

function Session({ source, state, busy, refresh, open }: Props) {
  const { kind, id, board } = source
  const ref: LoopRef = { kind, id, board }
  const current = state.boards.find(b => b.id === board)
  const [revision, setRevision] = useState<number>()
  const [goal, setGoal] = useState("去重并统计正文，预览报告，覆盖完整就保存")
  const [grants, setGrants] = useState(noGrants)
  const { allowText, allowOutline, allowPreview, allowRepair, allowSave } = grants
  const [view, setView] = useState<LoopView>()
  const [pending, setPending] = useState(false)
  const [lost, setLost] = useState(false)
  const [synced, setSynced] = useState(false)
  const version = useRef(0)
  const locked = useRef(false)
  const inSession = useRef(false)
  const timer = useRef<number | undefined>(undefined)
  const latestRefresh = useRef(refresh)
  latestRefresh.current = refresh
  const toggle = useRef<HTMLButtonElement>(null)
  const formId = useId()

  // A manual stop supersedes any outstanding read. Late polls must never
  // restart the timer, reopen another task or overwrite the stop result.
  async function request(op: "status" | "start" | "stop", input?: LoopRequest) {
    if (locked.current) return
    if (op === "start") inSession.current = true
    const token = ++version.current
    clearTimeout(timer.current)
    if (op !== "status") {
      locked.current = true
      setPending(true)
    }
    try {
      const api = window.harness
      const next = op === "start" ? await api.loopStart(input!)
        : op === "stop" ? await api.loopStop(ref) : await api.loopStatus(ref)
      if (version.current !== token) return
      inSession.current = running(next)
      setView(next)
      setLost(false)
      if (running(next)) {
        setRevision(undefined)
        timer.current = window.setTimeout(() => request("status"), 700)
      } else if (next.status === "saved") {
        setRevision(undefined)
        if ((await latestRefresh.current()) === false) throw Error("工具记录未刷新")
        if (version.current === token) setSynced(true)
      }
    } catch {
      if (version.current === token) setLost(true)
    } finally {
      if (version.current === token) {
        locked.current = false
        setPending(false)
      }
    }
  }
  useEffect(() => {
    void request("status")
    return () => {
      ++version.current
      clearTimeout(timer.current)
      if (inSession.current) void window.harness.loopStop(ref).catch(() => {})
    }
  }, [])
  useEffect(() => {
    if (revision !== undefined) document.getElementById(formId)?.scrollIntoView({block:"nearest"})
  }, [revision, formId])

  const chars = Array.from(goal).length
  const invalid = !goal.trim() || chars > 200 || /[\p{Cc}\p{Cf}\p{Cs}\p{Zl}\p{Zp}]/u.test(goal)
  const active = view && running(view)
  const saved = view?.status === "saved"
  const row = view?.row
  const uncertain = lost || view?.status === "unknown"
  const expanded = revision !== undefined && !active && !saved && !uncertain
  const choices = view?.available?.filter(a => a !== "stop" && (a !== "dedupe" || view?.inspector !== false))
  const steps = view?.steps ?? []
  const repaired = steps.some(step => step.action === "repair")
  // The linked report, if any, is counted in the preview but is not an original.
  // The saved input list also survives restarts when live steps may be absent.
  const result = saved && row ? state.mode_tasks.find(t => "mode:" + t.id === row && t.board === board) : undefined
  const retained = result ? result.inputs.length - (result.after === null ? 0 : 1) : undefined
  const problem = !state.modelsReady || state.modelPack?.blocked ? "本机模型已停用，仍可手动使用工具。"
    : state.runs.some(isActive) ? "请等待当前本机任务结束。"
    : !current || current.revision !== revision ? "画布已变化，请收起后重新核对。"
    : view?.inspector === false && !allowText ? "去重不可用，请先启用资料检查插件，或选择需要的正文工具。"
    : invalid ? "请输入 1 至 200 字的目标，去掉隐藏的控制字符。" : ""
  const disabled = busy || pending
  return <div className="tool-loop" role="region" aria-label="多步工具">
    <div className="loop-line">
      <h3>多步工具</h3>
      <small role="status">{lost ? "暂时无法核对当前状态。" : view ? labels[view.status] : "正在核对记录…"}
        {!!view?.calls && <> · 已决策 {view.calls} / 8 次 · 工具 {steps.filter(s => s.action !== "stop").length} / 7 次</>}
      </small>
      {active && <button type="button" className="outline" disabled={pending}
        onClick={() => void request("stop")}>停止规划</button>}
      {uncertain ? <button type="button" className="outline" disabled={disabled}
        onClick={() => void request("status")}>重新核对状态</button>
      : saved ? <button type="button" className="outline" disabled={disabled || !synced || !row}
        onClick={() => row && open(row)}>查看生成的报告</button>
      : !active && <button type="button" className="outline" ref={toggle}
        aria-expanded={expanded} aria-controls={expanded ? formId : undefined}
        disabled={disabled || !current || !view}
        onClick={() => { setGrants(noGrants); setRevision(expanded ? undefined : current?.revision) }}>
        {expanded ? "收起规划设置" : "让模型规划下一步"}
      </button>}
    </div>
    {!lost && view && (view.inspector !== undefined || choices) && <div className="loop-tools" role="group" aria-label="可用工具">
      {view.inspector !== undefined && <small>{view.inspector ? "资料检查插件可用" : "资料检查插件不可用，无法去重"}</small>}
      {choices && <small>{active ? "本步可用工具" : view.calls ? "末轮可用工具" : "当前可用工具"} · {choices.length
        ? choices.map(a => actions[a]).join("、") : view.available?.includes("stop") ? "仅可停止" : "暂无可用工具"}</small>}
    </div>}
    {!!steps.length && <ol aria-label="工具执行记录" aria-live="polite" aria-relevant="additions">
      {steps.map((step,i) => <li key={i}>
        <b>{actions[step.action]}</b><span>{step.summary}</span>
      </li>)}
    </ol>}
    {(repaired || (retained !== undefined && retained < source.total)) &&
      <div className="loop-coverage" aria-live="polite">
        <b>选材范围已缩小</b>
        {retained !== undefined ? <>原始 {source.total} 份资料中保留 {retained} 份。</> : <>原始选材共 {source.total} 份，仅保留可读部分。</>}
        后续覆盖率按保留范围计算。{kind === "report" && "预览另计前置报告。"}
      </div>}
    {expanded && <form id={formId} onSubmit={e => {
      e.preventDefault()
      if (disabled || problem || locked.current || revision === undefined) return
      void request("start", {...ref, revision, goal:goal.trim(), ...grants})
      setRevision(undefined)
      setGrants(noGrants)
    }} onKeyDown={e => {
      if (e.key === "Escape" && !e.nativeEvent.isComposing && !disabled) {
        e.preventDefault()
        e.stopPropagation()
        setRevision(undefined)
        toggle.current?.focus()
      }
    }}>
      <label className="loop-goal">
        <span>规划目标 <small>{chars} / 200</small></span>
        <textarea className="field" rows={2} aria-label="规划目标" value={goal}
          aria-invalid={invalid} disabled={disabled} onChange={e => setGoal(e.target.value)}/>
      </label>
      <div className="loop-examples" role="group" aria-label="只读示例">
        <small>只读示例</small>
        {examples.map(example => <button type="button" key={example.label} disabled={disabled}
          onClick={() => { setGoal(example.goal); setGrants(example.grants) }}>{example.label}</button>)}
      </div>
      <fieldset disabled={disabled}>
        <legend>本次范围 · {source.total} 份资料</legend>
        <div className="loop-grants">
          <label>
            <input type="checkbox" checked={allowText} aria-label="允许读取正文"
              onChange={e => setGrants(e.target.checked ? {...grants, allowText:true} : noGrants)}/>
            允许读取正文并统计字数
          </label>
          <label>
            <input type="checkbox" checked={allowOutline} disabled={!allowText} aria-label="允许统计清单"
              onChange={e => setGrants({...grants, allowOutline:e.target.checked})}/>
            允许统计标题和清单
          </label>
          <label>
            <input type="checkbox" checked={allowPreview} disabled={!allowText} aria-label="允许预览报告"
              onChange={e => setGrants(e.target.checked ? {...grants, allowPreview:true}
                : {...grants, allowPreview:false, allowRepair:false, allowSave:false})}/>
            允许在统计后预览报告
          </label>
          <label>
            <input type="checkbox" checked={allowRepair} disabled={!allowPreview} aria-label="允许修复覆盖缺口"
              onChange={e => setGrants({...grants, allowRepair:e.target.checked})}/>
            允许修复覆盖缺口
          </label>
          <label>
            <input type="checkbox" checked={allowSave} disabled={!allowPreview} aria-label="允许申请保存报告"
              onChange={e => setGrants({...grants, allowSave:e.target.checked})}/>
            允许申请保存报告，写入前需再次确认
          </label>
        </div>
        {allowOutline && <small>按行统计 Markdown 标题、待办项和已完成项的数量。</small>}
        {allowRepair && <small>首次预览覆盖不全时，可自动排除非文本和空白资料，再预览一次。报告只保留可读部分。</small>}
        {kind === "report" && allowPreview && <small>预览与保存时会附上来源报告前 320 字。撤回来源验收后，新报告也会失效。</small>}
        <small>{!allowText ? "未授权正文，仅在检查插件可用时按 SHA-256 去重。" : !allowSave ? "本次只读，不保存报告。" : "同一来源最多保存一份报告。"}
          本机模型 只接收目标和统计，不接收资料正文。</small>
      </fieldset>
      {problem && <p role="alert">{problem}</p>}
      <div className="loop-line">
        <small>限时 10 分钟 · 最多调用 7 次工具，模型最多决策 8 次。</small>
        <button type="submit" className="primary" disabled={disabled || !!problem}>核对并开始规划</button>
      </div>
    </form>}
  </div>
}
