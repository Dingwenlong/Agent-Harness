import React, { useEffect, useLayoutEffect, useRef, useState } from "react"
import {
  Hand,
  MousePointer2,
  Maximize,
  Minus,
  Plus,
  Undo2,
  Redo2,
  Trash2,
  Image as ImageIcon,
  FileText,
  Check,
  Expand,
  Group,
  Ungroup,
} from "lucide-react"
import type { Board, Scene, Asset, InboxState } from "../../../shared/desktop"
import type { FolderImport } from "./folders"
import { fileDrag, FolderLinks, FolderTile, useFolderCards } from "./folderCards"
import type { ProjectNavigation } from "../search/workspaceEntries"
import { ProjectionCards } from "./ProjectionCards"

export const size = (n: number) =>
  n < 1024 ? n + " B" : n < 1048576 ? (n / 1024).toFixed(1) + " KB" : (n / 1048576).toFixed(1) + " MB"
export const format = (a: Asset) =>
  a.mime.split("/")[1].replace("svg+xml", "svg").replace("markdown", "md").toUpperCase()
export const isImage = (a: Asset) => a.mime.startsWith("image/")
export const clean = (a: Asset) => a.name.replace(/\.(svg|png|jpe?g|webp|md|txt|pdf|csv|json)$/i, "")
const W = 310,
  H = 231
export function Picture({ asset }: { asset: Asset }) {
  const [src, setSrc] = useState("")
  useEffect(() => {
    let active = true
    setSrc("")
    window.harness
      .read(asset.id)
      .then((data) => {
        if (active) setSrc("data:" + asset.mime + ";base64," + data)
      })
      .catch(() => {
        if (active) setSrc("error")
      })
    return () => {
      active = false
    }
  }, [asset.id])
  return src && src !== "error" ? (
    <img draggable={false} src={src} alt={asset.name} onError={() => setSrc("error")} />
  ) : (
    <span className="placeholder">{src ? "无法预览图片" : "正在载入…"}</span>
  )
}

export function CardFace({ asset: a }: { asset: Asset }) {
  const lines = (a.excerpt || "").trim().replaceAll("# ", "").split(/\n+/)
  const box = useRef<HTMLDivElement>(null)
  const [near, setNear] = useState(false)
  useEffect(() => {
    if (!isImage(a)) return
    const observer = new IntersectionObserver(([entry]) => setNear(entry.isIntersecting), {
      rootMargin: "240px",
    })
    observer.observe(box.current!)
    return () => observer.disconnect()
  }, [a.id])
  return (
    <>
      <div ref={box} className={"face " + (isImage(a) ? "photo" : "paper")}>
        {isImage(a) ? (
          near && <Picture asset={a} />
        ) : (
          <>
            <small>
              <FileText size={13} />
              {format(a)} · {size(a.size)}
            </small>
            <strong>{lines[0] || a.name}</strong>
            <p>
              {lines.slice(1).join("\n") ||
                (a.mime === "application/pdf" ? "PDF 文件 · 可导出查看" : "")}
            </p>
          </>
        )}
      </div>
      <div className="card-title">
        {isImage(a) ? <ImageIcon size={15} /> : <FileText size={15} />}
        <span>{clean(a)}</span>
        <small>v{a.version}</small>
      </div>
    </>
  )
}
export function fitScene(scene: Scene, cards: { x: number; y: number }[] = []): Scene {
  const bounds = [...scene.nodes, ...cards]
  if (!bounds.length) return { ...scene, x: 0, y: 0, zoom: 1 }
  const left = Math.min(...bounds.map((n) => n.x)),
    top = Math.min(...bounds.map((n) => n.y))
  const right = Math.max(...bounds.map((n) => n.x)) + W,
    bottom = Math.max(...bounds.map((n) => n.y)) + H
  const zoom = Math.max(0.15, Math.min(1, 690 / (right - left), 540 / (bottom - top)))
  return { ...scene, zoom, x: (340 - (left + right) / 2) * zoom, y: (265 - (top + bottom) / 2) * zoom }
}
type Props = {
  board: Board
  inbox: InboxState[]
  onFolderImport: FolderImport
  affected?: (asset: number) => number
  projects?: ProjectNavigation
  assets: Asset[]
  selected: number[]
  select: (ids: number[]) => void
  preview: (a: Asset) => void
  save: (s: Scene) => Promise<boolean | undefined>
  remove: () => void
  undo: () => void
  redo: () => void
  canUndo: boolean
  canRedo: boolean
  importFile: () => void
  note: () => void
  active: boolean
  canDeleteBoard?: boolean
  deleteBoard?: () => void
  onEmptyChange?: (empty: boolean) => void
}
type Drag = {
  action: "node" | "pan" | "box"
  startX: number
  startY: number
  scene: Scene
  ids: number[]
}
export function Canvas(p: Props) {
  const ref = useRef<HTMLDivElement>(null)
  const surface = useRef<HTMLDivElement>(null)
  const [cards, setCards] = useState<{x:number;y:number}[]>([])
  const [dims, setDims] = useState([900, 700])
  const [hand, setHand] = useState(false)
  const [draft, setDraft] = useState<Scene>()
  const [box, setBox] = useState<React.CSSProperties>()
  const drag = useRef<Drag | null>(null)
  const folders = useFolderCards(p.board, p.inbox, cards,
    positions => void p.save(fitScene(p.board.scene, positions)), p.onFolderImport, p.affected)
  // Negative IDs exist only during canvas interactions. They must never
  // reach a Studio scene, task input, or knowledge source.
  const scene = p.board.scene
  const v = draft ?? {...scene, nodes: [...scene.nodes, ...folders.cards]}
  const isEmpty = !v.nodes.length && !cards.length
  useEffect(() => {
    p.onEmptyChange?.(isEmpty)
  }, [isEmpty])
  const selectedIds = [...p.selected, ...folders.chosen]
  const select = (ids: number[]) => {
    folders.choose(ids.filter(id => id < 0))
    p.select(ids.filter(id => id > 0))
  }
  const save = async (next: Scene) => {
    const nodes = next.nodes.filter(n => n.id > 0)
    const changed = next.x !== scene.x || next.y !== scene.y || next.zoom !== scene.zoom ||
      nodes.some((n, i) => n !== scene.nodes[i])
    if (!changed || await p.save({...next, nodes})) folders.position(next)
  }
  const remove = () => {
    if (folders.chosen.length) void folders.remove(folders.chosen)
    if (p.selected.length) p.remove()
  }
  // One owner for both regular and folder cards. Hidden pages, rail buttons,
  // search and editors must never edit the underlying scene.
  useLayoutEffect(() => {
    if (!p.active) return
    function keys(e: KeyboardEvent) {
      if (e.defaultPrevented || e.isComposing || document.querySelector("dialog[open]") ||
          (e.target instanceof Element && e.target.closest("input,textarea,select,[contenteditable=true]"))) return
      if (e.key === "Escape") { folders.choose([]); return }
      if (e.target !== document.body &&
          (!(e.target instanceof Element) || !e.target.closest(".canvas-shell"))) return
      if (e.key === "Delete" && selectedIds.length) {
        e.preventDefault()
        remove()
      } else if (e.ctrlKey && e.key.toLowerCase() === "z") {
        e.preventDefault()
        e.shiftKey ? p.redo() : p.undo()
      }
    }
    window.addEventListener("keydown", keys)
    return () => window.removeEventListener("keydown", keys)
  })
  const canUngroup = v.nodes.some((n) => selectedIds.includes(n.id) && n.group)
  function toggleGroup() {
    const group = canUngroup ? undefined : 1 + Math.max(0, ...v.nodes.map((n) => n.group ?? 0))
    const members = new Set(
      v.nodes.filter((n) => selectedIds.includes(n.id) && n.group).map((n) => n.group),
    )
    void save({
      ...v,
      nodes: v.nodes.map((n) =>
        (canUngroup ? members.has(n.group) : selectedIds.includes(n.id)) ? { ...n, group } : n,
      ),
    })
  }
  const unit = Math.min(1.08, (dims[0] - 64) / 690, (dims[1] - 124) / 540)
  const scale = v.zoom * unit
  const x = dims[0] / 2 + v.x * unit - 340 * scale,
    y = (dims[1] - 55) / 2 + v.y * unit - 265 * scale
  useLayoutEffect(() => {
    const obs = new ResizeObserver(([e]) => setDims([e.contentRect.width, e.contentRect.height]))
    obs.observe(ref.current!)
    return () => obs.disconnect()
  }, [])
  const wheelTimer = useRef<number | undefined>(undefined)
  useEffect(() => () => window.clearTimeout(wheelTimer.current), [])
  function zoom(mult: number, ev?: React.WheelEvent) {
    const z = Math.max(0.15, Math.min(3, v.zoom * mult)),
      f = z / v.zoom
    const bounds = ref.current!.getBoundingClientRect()
    const ox = ev ? (ev.clientX - bounds.left - dims[0] / 2) / unit : 0,
      oy = ev ? (ev.clientY - bounds.top - (dims[1] - 55) / 2) / unit : 0
    const next = { ...v, zoom: z, x: ox - (ox - v.x) * f, y: oy - (oy - v.y) * f }
    window.clearTimeout(wheelTimer.current)
    if (!ev) {
      setDraft(undefined)
      void save(next)
      return
    }
    setDraft(next)
    wheelTimer.current = window.setTimeout(() => {
      setDraft(undefined)
      void save(next)
    }, 160)
  }
  function down(e: React.PointerEvent, id?: number) {
    if (e.button !== 0 && e.button !== 1) return
    e.stopPropagation()
    e.currentTarget.setPointerCapture(e.pointerId)
    const pan = hand || e.button === 1 || e.altKey
    const multi = e.shiftKey || e.ctrlKey || e.metaKey
    let ids = selectedIds
    if (!pan) {
      if (id === undefined) ids = multi ? ids : []
      else {
        const group = v.nodes.find((n) => n.id === id)?.group
        const members = group ? v.nodes.filter((n) => n.group === group).map((n) => n.id) : [id]
        if (multi)
          ids = ids.includes(id)
            ? ids.filter((i) => !members.includes(i))
            : [...new Set([...ids, ...members])]
        else if (!ids.includes(id)) ids = members
      }
      select(ids)
    }
    drag.current = {
      action: pan ? "pan" : id === undefined ? "box" : "node",
      startX: e.clientX,
      startY: e.clientY,
      scene: v,
      ids,
    }
  }
  function move(e: React.PointerEvent) {
    const g = drag.current
    if (!g) return
    const dx = e.clientX - g.startX,
      dy = e.clientY - g.startY
    if (g.action === "pan") setDraft({ ...g.scene, x: g.scene.x + dx / unit, y: g.scene.y + dy / unit })
    else if (g.action === "node")
      setDraft({
        ...g.scene,
        nodes: g.scene.nodes.map((n) =>
          g.ids.includes(n.id) ? { ...n, x: n.x + dx / scale, y: n.y + dy / scale } : n,
        ),
      })
    else {
      const r = ref.current!.getBoundingClientRect()
      const left = Math.min(g.startX, e.clientX) - r.left,
        top = Math.min(g.startY, e.clientY) - r.top
      const width = Math.abs(dx),
        height = Math.abs(dy)
      setBox({ left, top, width, height })
      select([
        ...new Set([
          ...g.ids,
          ...v.nodes
            .filter(
              (n) =>
                n.x * scale + x < left + width &&
                (n.x + W) * scale + x > left &&
                n.y * scale + y < top + height &&
                (n.y + (folders.cards.some(c => c.id === n.id && c.folded) ? 80 : H)) * scale + y > top,
            )
            .map((n) => n.id),
        ]),
      ])
    }
  }
  function end(cancel = false) {
    if (!drag.current) return
    if (!cancel && draft && drag.current.action !== "box") void save(draft)
    drag.current = null
    setDraft(undefined)
    setBox(undefined)
  }
  return (
    <div className="canvas-shell">
      <div
        ref={ref}
        className={"canvas" + (hand ? " hand" : "")}
        style={{ backgroundPosition: x + "px " + y + "px" }}
        onPointerDown={(e) => down(e)}
        onPointerMove={move}
        onPointerUp={() => end()}
        onPointerCancel={() => end(true)}
        onDragOver={e => {
          if (!e.dataTransfer.types.includes(fileDrag)) return
          e.preventDefault()
          e.dataTransfer.dropEffect = "copy"
        }}
        onDrop={e => {
          if (!e.dataTransfer.types.includes(fileDrag)) return
          e.preventDefault()
          const r = e.currentTarget.getBoundingClientRect()
          void folders.drop(e.dataTransfer.getData(fileDrag), {
            x: (e.clientX - r.left - x) / scale - W / 2,
            y: (e.clientY - r.top - y) / scale - H / 2,
          })
        }}
        onWheel={(e) => {
          if (!drag.current) zoom(Math.exp(-Math.sign(e.deltaY) * 0.105), e)
        }}
      >
        <div
          ref={surface}
          className="surface"
          style={{ transform: "translate(" + x + "px," + y + "px) scale(" + scale + ")" }}
        >
          <FolderLinks scene={v} cards={folders.cards}/>
          {v.nodes.map((n) => {
            if (n.id < 0) return <FolderTile key={n.id} controller={folders} board={p.board.id} node={n}
              selected={folders.chosen.includes(n.id)} assetIds={p.selected} onDown={e => down(e,n.id)}/>
            const a = p.assets.find((a) => a.id === n.id)
            if (
              !a ||
              n.x * scale + x > dims[0] + 350 ||
              (n.x + W) * scale + x < -350 ||
              n.y * scale + y > dims[1] + 300 ||
              (n.y + H) * scale + y < -300
            )
              return null
            const selected = p.selected.includes(n.id)
            return (
              <div
                key={n.id}
                className={"tile" + (selected ? " chosen" : "")}
                style={{ transform: "translate(" + n.x + "px," + n.y + "px)" }}
                role="button"
                aria-label={a.name}
                aria-pressed={selected}
                tabIndex={0}
                onKeyDown={(e) => {
                  if (e.key === "Enter") p.preview(a)
                  if (e.key === " ") select([a.id])
                }}
                onPointerDown={(e) => down(e, n.id)}
                onDoubleClick={() => p.preview(a)}
              >
                <CardFace asset={a} />
                {n.group && (
                  <i className="group-badge" title={"组合 " + n.group}>
                    <Group size={14} />
                    {n.group}
                  </i>
                )}
                {selected && (
                  <i className="tick">
                    <Check size={13} />
                  </i>
                )}
                <button
                  className="magnify"
                  title="预览资料"
                  onPointerDown={(e) => e.stopPropagation()}
                  onClick={() => p.preview(a)}
                >
                  <Expand size={15} />
                </button>
              </div>
            )
          })}
        </div>
        {box && <div className="rubber" style={box} />}
      </div>
      {p.projects?.state?.home && <ProjectionCards
        space={p.board.space ?? p.projects.state.home} open={p.projects.open} board={p.board} surface={surface}
        scale={scale} hand={hand} onCards={setCards} clear={() => select([])}
        fit={() => save(fitScene(v, cards))}
        center={{x:340-v.x/v.zoom, y:265-v.y/v.zoom}}
      />}
      {isEmpty && (
        <div className="empty floating">
          <div className="empty-icon">
            <ImageIcon size={25} />
          </div>
          <h2>这张画布还是空的</h2>
          <p>导入本地素材，或先写下一个想法。</p>
          <div className="row">
            <button className="primary" onClick={p.importFile}>
              导入资料
            </button>
            <button className="outline" onClick={p.note}>
              新建笔记
            </button>
            {p.canDeleteBoard && p.deleteBoard && (
              <button className="outline danger" onClick={p.deleteBoard}>
                移除空画布
              </button>
            )}
          </div>
        </div>
      )}
      <div className="canvas-tools">
        <button
          title="选择 · 拖动空白处框选"
          className={hand ? "" : "on"}
          onClick={() => setHand(false)}
        >
          <MousePointer2 />
        </button>
        <button
          title="平移 · 也可按住 Alt 拖动"
          className={hand ? "on" : ""}
          onClick={() => setHand(true)}
        >
          <Hand />
        </button>
        <b />
        <button title="撤销" disabled={!p.canUndo} onClick={p.undo}>
          <Undo2 />
        </button>
        <button title="重做" disabled={!p.canRedo} onClick={p.redo}>
          <Redo2 />
        </button>
        <button
          title={canUngroup ? "取消组合" : "组合"}
          disabled={!canUngroup && selectedIds.length < 2}
          onClick={toggleGroup}
        >
          {canUngroup ? <Ungroup /> : <Group />}
        </button>
        <button title="从画布移除，保留资料" disabled={!selectedIds.length} onClick={remove}>
          <Trash2 />
        </button>
        <b />
        <button title="缩小" onClick={() => zoom(0.85)}>
          <Minus />
        </button>
        <button className="percent" title="恢复原始缩放" onClick={() => zoom(1 / v.zoom)}>
          {Math.round(v.zoom * 100)}%
        </button>
        <button title="放大" onClick={() => zoom(1.18)}>
          <Plus />
        </button>
        <button title="适应画布" onClick={() => void save(fitScene(v, cards))}>
          <Maximize />
        </button>
      </div>
      {folders.panel}
    </div>
  )
}
