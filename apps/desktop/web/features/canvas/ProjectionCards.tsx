import {useListPage} from "../../hooks/ListPage"
import React, { useEffect, useRef, useState } from "react"
import { createPortal } from "react-dom"
import { ArrowUpRight, ClipboardList, FileText, GripHorizontal, Link2, MessageSquare, Plus, RefreshCw, Scan, X } from "lucide-react"
import type { Board } from "../../../shared/desktop"
import type { OutcomeDetail } from "../../../shared/outcomes"
import type { ProjectionCard, ProjectionInput, ProjectionRef, ProjectionState } from "../../../shared/projections"
import { taskStatus } from "../../../shared/projectTasks"
import type { ProjectNavigation } from "../search/workspaceEntries"
import { Sheet } from "../../shell/centaurus"
import "./projectionCards.css"

type Point = { x: number; y: number }
type Props = {
  space: string
  board: Board
  open: ProjectNavigation["open"]
  surface: React.RefObject<HTMLDivElement | null>
  scale: number
  hand: boolean
  center: Point
  clear: () => void
  fit: () => Promise<void>
  onCards: (cards: Point[]) => void
}
type Option = { ref: ProjectionRef; label: string; note: string }
const api = window.harness.projects
const labels = { task: "任务", artifact: "成果", session: "会话" }
const icons = { task: ClipboardList, artifact: FileText, session: MessageSquare }
const states: Record<string, string> = {
  open: "可查看", archived: "已归档", queued: "排队中", running: "执行中", paused: "已暂停", waiting_approval: "待授权",
  needs_review: "待核对", blocked: "受阻", failed: "执行失败", cancelled: "已取消", pending: "待验收",
  withdrawn:"已撤回", invalidated:"引用失效", accepted: "已验收", rejected: "未采用", partial: "部分通过", inconclusive: "待核对", superseded: "历史版本",
}
const version = (ref: ProjectionRef) => ref.kind === "artifact" ? " · v" + ref.version : ""
const identity = (ref: ProjectionRef) => ref.kind + "/" + ref.id + version(ref)

async function artifacts(space: string) {
  const result = await api.outcome({ action: "list", space })
  if (!result || !("entries" in result)) throw Error("unavailable")
  return result.entries.filter(item => item.space === space && item.status !== "withdrawn" && !item.invalidated)
}

// Keep reference cards outside scene.nodes. Moving or removing them cannot
// silently add inputs, start a job, or alter a previously saved Studio asset.
export function ProjectionCards({ space, board, open, surface, scale, hand, center, clear, fit, onCards }: Props) {
  const scope = { space, board: board.id, revision: board.revision }
  const [value, setValue] = useState<ProjectionState>()
  const state = value?.space === space && value.board === scope.board && value.revision === scope.revision ? value : undefined
  const [loading, setBusy] = useState(false)
  const [fitting, setFitting] = useState(false)
  const busy = fitting || loading
  const [error, setError] = useState("")
  const [picker, setPicker] = useState(false)
  const [detail, setDetail] = useState<OutcomeDetail>()
  const [offset, setOffset] = useState<(Point & { node: string })>()
  const serial = useRef(0)
  const drag = useRef<(Point & { card: ProjectionCard; layout: number }) | null>(null)
  const writing = useRef(false)

  function close() {
    setPicker(false)
    setDetail(undefined)
  }

  async function update(input: ProjectionInput) {
    if (writing.current) return
    const id = ++serial.current
    writing.current = input.action !== "sync"
    setBusy(true)
    setError("")
    try {
      const result = await api.projection(input)
      if (serial.current !== id) return
      if (!result || result.space !== space || result.board !== board.id || result.revision !== board.revision)
        throw Error("stale")
      setValue(result)
      onCards(result.cards)
      setDetail(previous => previous && result.cards.some(card =>
        card.ref.kind === "artifact" && card.ref.id === previous.artifact && card.ref.version === previous.version &&
        card.hash === previous.hash && card.revision === previous.decision && card.state === previous.status
      ) ? previous : undefined)
      if (input.action === "attach") close()
    } catch {
      if (serial.current !== id) return
      close()
      setValue(undefined)
      onCards([])
      setError("请刷新画布引用，原任务和成果仍保存在项目中。")
    } finally {
      if (serial.current === id) {
        writing.current = false
        setBusy(false)
      }
    }
  }

  const sync = () => void update({ ...scope, action: "sync" })
  useEffect(() => {
    close()
    setOffset(undefined)
    sync()
    const refresh = () => {
      if (!drag.current && !document.hidden) sync()
    }
    window.addEventListener("focus", refresh)
    return () => {
      window.removeEventListener("focus", refresh)
      serial.current++
      writing.current = false
      drag.current = null
    }
  }, [space, board.id, board.revision])

  // Fitting persists a new board revision. Do not open the old reference
  // while that save can still invalidate the read and close the sheet.
  async function locate() {
    if (busy) return
    setFitting(true)
    try { await fit() }
    catch { setError("定位未保存，请刷新画布引用。") }
    finally { setFitting(false) }
  }

  async function show(card: ProjectionCard) {
    const ref = card.ref
    if (busy) return
    if (ref.kind !== "artifact") {
      open({ kind: ref.kind, ref: { space, id: ref.id } })
      return
    }
    const id = ++serial.current
    setBusy(true)
    try {
      if (!card.hash) throw Error("unavailable")
      const result = await api.outcome({ action: "read", space, artifact: ref.id, version: ref.version,
        decision: card.revision, hash: card.hash })
      if (serial.current !== id) return
      if (!result || !("output" in result) || result.space !== space || result.artifact !== ref.id ||
          result.version !== ref.version || result.hash !== card.hash || result.status === "withdrawn" || result.invalidated) throw Error("stale")
      setDetail(result)
    } catch {
      if (serial.current === id) sync()
    } finally {
      if (serial.current === id) setBusy(false)
    }
  }

  function attach(ref: ProjectionRef) {
    if (!state) return
    const occupied = [...board.scene.nodes, ...state.cards]
    // Prefer an open position close to the viewport center.
    let point = { x: center.x - 142, y: center.y - 70 }
    for (let i = 0; i <= occupied.length; i++) {
      if (occupied.every(p => Math.abs(p.x - point.x) >= 318 || Math.abs(p.y - point.y) >= 239)) break
      const ring = Math.floor(i / 4) + 1
      point = { x: center.x - 142 + [0, 1, -1, 0][i % 4] * 326 * ring,
        y: center.y - 70 + [1, 0, 0, -1][i % 4] * 245 * ring }
    }
    void update({ ...scope, action: "attach", layout: state.layout, ref, ...point })
  }

  function move(card: ProjectionCard, point: Point) {
    if (state && !busy) void update({ ...scope, action: "move", layout: state.layout, node: card.node, x: point.x, y: point.y })
  }

  function render(card: ProjectionCard) {
    const Icon = icons[card.ref.kind]
    const point = offset?.node === card.node ? offset : card
    return <article className={"projection-card pc-" + card.ref.kind} key={card.node}
      style={{ transform: "translate(" + point.x + "px," + point.y + "px)" }}
      aria-label={labels[card.ref.kind] + "卡片 · " + card.label}
      onKeyDown={e => { if (e.key === "Delete") e.stopPropagation() }}
      onPointerDown={e => { if (!hand && !e.altKey && !e.button) { e.stopPropagation(); clear() } }}>
      <div className="pc-top">
        <button aria-label="移动引用" title="拖动或使用方向键移动" className="pc-handle" disabled={busy || hand}
          onPointerDown={e => {
            if (!state || e.button || e.altKey) return
            e.currentTarget.setPointerCapture(e.pointerId)
            drag.current = { card, layout: state.layout, x: e.clientX, y: e.clientY }
          }}
          onPointerMove={e => {
            const start = drag.current
            if (!start || start.card.node !== card.node || !state || start.layout !== state.layout) return
            setOffset({ node: card.node, x: card.x + (e.clientX-start.x)/scale, y: card.y + (e.clientY-start.y)/scale })
          }}
          onPointerUp={e => {
            const start = drag.current
            drag.current = null
            setOffset(undefined)
            if (!start || start.card.node !== card.node || !state || start.layout !== state.layout ||
                (e.clientX === start.x && e.clientY === start.y)) return
            move(card, { x: card.x + (e.clientX-start.x)/scale, y: card.y + (e.clientY-start.y)/scale })
          }}
          onLostPointerCapture={() => { drag.current = null; setOffset(undefined) }}
          onKeyDown={e => {
            const dx = Number(e.key === "ArrowRight") - Number(e.key === "ArrowLeft")
            const dy = Number(e.key === "ArrowDown") - Number(e.key === "ArrowUp")
            if (dx || dy) { e.preventDefault(); move(card, { x: card.x + dx*16, y: card.y + dy*16 }) }
          }}>
          <Icon size={16} />{labels[card.ref.kind]}{version(card.ref)}<GripHorizontal size={16} />
        </button>
        <button disabled={busy} aria-label="移除引用" title="仅从画布移除" onClick={() => state &&
          void update({ ...scope, action: "remove", node: card.node, layout: state.layout })}><X size={15}/></button>
      </div>
      <button disabled={busy} className="pc-open" onClick={() => void show(card)}>
        <strong>{card.label}</strong>
        <span>{states[card.state] ?? "待核对"}<ArrowUpRight size={15}/></span>
      </button>
    </article>
  }

  return <>
    {surface.current && state && createPortal(state.cards.map(render), surface.current)}
    <div className="pc-tools">
      {!!state?.cards.length && <button disabled={busy} onClick={locate} aria-label="定位画布引用"
        title={"查看画布上的 " + state.cards.length + " 项引用"}><Scan size={15}/>{state.cards.length} 项引用</button>}
      {error ? <button disabled={busy} onClick={sync} title={error}><RefreshCw size={15}/>刷新引用</button> :
        <button disabled={busy || !state} onClick={() => { clear(); setPicker(true) }}>
          <Link2 size={15}/>添加引用
          {!!state?.pending.length && <span>{state.pending.length} 待回填</span>}
        </button>}
    </div>
    {picker && state && <Picker state={state} close={close} busy={busy} attach={attach}/>}
    {detail && <Sheet title="成果版本" close={close}>
      <strong>{detail.filename || "文字成果"} · v{detail.version}</strong>
      <p>{states[detail.status]} · 仅在本机</p>
      <pre className="pc-output">{detail.output}</pre>
      <p>{detail.evidence}</p>
      <button className="outline" onClick={() => open({ kind:"task", ref:{space,id:detail.task} })}>查看来源任务</button>
    </Sheet>}
  </>
}

function Picker({state, close, busy, attach}:{
  state: ProjectionState; close: () => void; busy: boolean; attach: (ref: ProjectionRef) => void
}) {
  const { space } = state
  const [tab, setTab] = useState<ProjectionRef["kind"]>("task")
  const [options, setOptions] = useState<Option[]>()
  const [more, setMore] = useState<number|null>(null)
  const [page, setPage] = useState<number|null>(null)
  const [message, setMessage] = useState("")
  useEffect(() => {
    let live = true
    setMessage("")
    if (!page) setOptions(undefined)
    setMore(null)
    async function load(): Promise<Option[]> {
      if (tab === "session") {
        const rows = await api.sessions(space,false,page)
        if (live) setMore(rows.before)
        return rows.entries.map(row => ({ref:{kind:"session",id:row.id}, label:row.title || "会话", note:row.summary}))
      }
      if (tab === "artifact") return (await artifacts(space)).map(row => ({
        ref:{kind:"artifact",id:row.artifact,version:row.version}, label:row.filename || "文字成果",
        note:"v" + row.version + " · " + states[row.status] + " · " + row.hash.slice(0,10),
      }))
      return (await api.list()).tasks.filter(row => row.space === space).map(row => ({
        ref:{kind:"task",id:row.id}, label:row.goal, note:taskStatus(row),
      }))
    }
    load().then(rows => {
      if (live) setOptions(prev => page ? [...(prev ?? []),...rows] : rows)
    }, () => { if (live) setMessage("暂时无法获取项目记录。") })
    return () => { live = false }
  }, [tab,space,page])

  const optionsPage=useListPage(options??[],space+":"+tab,16)
  const choice = ({ref,label,note}:Option) => {
    const linked = state.cards.some(item => identity(item.ref) === identity(ref))
    return <button key={identity(ref)} className="pc-option" disabled={busy || linked} onClick={() => attach(ref)}>
      <span><strong>{label}</strong><small>{note}</small></span>{linked ? "已添加" : <Plus size={16}/>}
    </button>
  }
  return <Sheet title="添加引用" close={close}>
    <p>仅添加项目引用，不会重新执行任务。移除卡片后，原记录保留在项目中。</p>
    {!!state.pending.length && <div className="pc-pending">
      <strong>待回填的成果</strong>
      {state.pending.map(item => choice({ref:item.ref,label:item.label,
        note:"v" + item.ref.version + (item.conflict ? " · 画布布局已变化，点击重新放置" : " · 点击放置到当前画布")}))}
    </div>}
    <div className="pc-tabs">
      {(["task","artifact","session"] as const).map(kind =>
        <button key={kind} aria-pressed={tab === kind} onClick={() => {setTab(kind);setPage(null)}}>{labels[kind]}</button>)}
    </div>
    {tab!=="session"&&optionsPage.controls}
    <div className="pc-options">
      {message ? <p role="alert">{message}</p> : !options ? <p>正在读取项目记录…</p> :
        options.length ? (tab==="session"?options:optionsPage.visible).map(choice) : <p>当前项目还没有可添加的{labels[tab]}。</p>}
      {more && <button className="link" onClick={() => setPage(more)}>更多会话</button>}
    </div>
  </Sheet>
}
