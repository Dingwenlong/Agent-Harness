import { useEffect, useRef, useState } from "react"
import { ChevronDown, ChevronUp, FileText, FolderOpen, Group, Link2, X } from "lucide-react"
import type { Board, InboxState, NodeRef, Scene } from "../../../shared/desktop"
import { Sheet } from "../../shell/centaurus"
import { ConnectFolder, FolderFiles, folderError, importSelection, watchText, type FolderImport } from "./folders"

// Only layout and a display label survive restart. Session/file handles,
// filesystem paths and lists of filenames are never written to the scene.
type FolderNode = NodeRef & { card: string; name: string; folded: boolean; links: number[] }
const nodeId = (card: string) => -1 - parseInt(card.slice(0, 12), 16)
const storageKey = (board: number) => "centaurus.folder-cards.v1." + board
const coord = (n: number) => Number.isFinite(n) && Math.abs(n) <= 1_000_000
const positive = (n: number) => Number.isSafeInteger(n) && n > 0

function load(board: number): FolderNode[] {
  try {
    const stored = JSON.parse(localStorage.getItem(storageKey(board)) ?? "[]")
    if (!Array.isArray(stored)) return []
    const seen = new Set<number>()
    const result: FolderNode[] = []
    for (const f of stored) {
      if (!f || typeof f.card !== "string" || !/^[0-9a-f]{64}$/.test(f.card) ||
          typeof f.name !== "string" || !coord(f.x) || !coord(f.y)) continue
      const id = nodeId(f.card)
      if (seen.has(id)) continue
      seen.add(id)
      result.push({ id, card: f.card, name: f.name, x: f.x, y: f.y,
        group: positive(f.group) && f.group <= 0xffffffff ? f.group : undefined,
        folded: f.folded === true, links: Array.isArray(f.links) ? f.links.filter(positive).slice(0, 250) : [] })
    }
    return result
  } catch { return [] }
}

type Point = {x: number; y: number}
export const folderPositions = (board: number): Point[] => load(board)

// Pick the nearest free cell around the viewport center. Repeatedly placing
// folders in a single row quickly makes the fit-to-canvas view unreadable.
function freeCell(board: Board, existing: Point[]) {
  const cx = 340 - board.scene.x / board.scene.zoom - 155
  const cy = 265 - board.scene.y / board.scene.zoom - 115
  const available = (x: number, y: number) => coord(x) && coord(y) &&
    !existing.some(n => Math.abs(n.x - x) < 330 && Math.abs(n.y - y) < 251)
  if (available(cx, cy)) return {x: cx, y: cy}
  const xs = existing.map(p => p.x), ys = existing.map(p => p.y)
  const left = Math.min(...xs), right = Math.max(...xs)
  const top = Math.min(...ys), bottom = Math.max(...ys)
  const fit = ({ x, y }: Point) => Math.max(
    (Math.max(right, x) - Math.min(left, x) + 310) / 690,
    (Math.max(bottom, y) - Math.min(top, y) + 231) / 540,
  )
  const distance = ({ x, y }: Point) => Math.hypot(x - cx, y - cy)
  return existing.flatMap(({x,y}) => [
    {x: x + 355, y}, {x, y: y + 270}, {x: x - 355, y}, {x, y: y - 270},
  ]).filter(p => available(p.x, p.y))
    .sort((a, b) => fit(a) - fit(b) || distance(a) - distance(b))[0] ?? { x: 0, y: 0 }
}

export const fileDrag = "application/x-centaurus-inbox-file"
export function useFolderCards(board: Board, inbox: InboxState[], references: Point[],
  fit: (cards: Point[]) => void, onImport: FolderImport, affected?: (asset: number) => number) {
  const [cards, set] = useState(() => load(board.id))
  const [chosen, choose] = useState<number[]>([])
  const [open, show] = useState<string>()
  const [warning, warn] = useState("")
  const mounted = useRef(true)
  useEffect(() => {
    mounted.current = true
    return () => { mounted.current = false }
  }, [])
  const active = (card: string) => inbox.find(s => s.card === card)
  const session = open && active(open)
  useEffect(() => {
    try { localStorage.setItem(storageKey(board.id), JSON.stringify(cards)) }
    catch { warn("文件夹卡片位置暂未保存，请检查本机可用空间。") }
  }, [cards, board.id])
  useEffect(() => {
    const missing = inbox.filter(s => !cards.some(c => s.card === c.card))
    if (!missing.length) return
    const next = [...cards]
    for (const s of missing) {
      const existing = [...board.scene.nodes, ...references, ...next]
      const { x, y } = freeCell(board, existing)
      next.push({ id: nodeId(s.card), card: s.card, name: s.name, x, y, folded: false, links: [] })
    }
    set(next)
    fit([...references, ...next])
  }, [inbox, cards, board, references])
  useEffect(() => {
    if (open && !session) show(undefined)
  }, [open, session])
  function edit(id: number, change: Partial<FolderNode>) {
    set(prev => prev.map(c => c.id === id ? {...c, ...change} : c))
  }
  async function remove(ids: number[]) {
    try {
      for (const card of cards.filter(c => ids.includes(c.id))) {
        const connected = active(card.card)
        if (connected) await window.harness.inboxAction(connected.session, "close")
      }
      set(prev => prev.filter(c => !ids.includes(c.id)))
      choose(prev => prev.filter(id => !ids.includes(id)))
    } catch (e) { warn(folderError(e)) }
  }
  function position(scene: Scene) {
    set(prev => prev.map(c => {
      const n = scene.nodes.find(n => n.id === c.id)
      return !n || !coord(n.x) || !coord(n.y) || (n.x === c.x && n.y === c.y && c.group === n.group)
        ? c : {...c, x: n.x, y: n.y, group: n.group}
    }))
  }
  async function drop(id: string, at: Point) {
    const folder = inbox.find(s => s.entries.some(f => f.id === id))
    const file = folder?.entries.find(f => f.id === id)
    if (!folder || !file || folder.changed) {
      warn("文档状态已变化，请刷新文件夹。")
      return
    }
    try {
      warn("")
      await importSelection(folder, [file], "canvas", (...args) => {
        choose([])
        onImport(...args)
      }, () => mounted.current, at)
    } catch (e) { warn(folderError(e)) }
  }
  const panel = <>
    {warning && <button className="folder-card-warning" onClick={() => warn("")}>
      <span role="alert">{warning}</span><X size={14}/>
    </button>}
    {session && <Sheet title="文件夹资料" close={() => show(undefined)}>
      <div className="bundle-pane folder-sheet">
        <p>先选择文档，再选择操作。每份文件都需确认，已导入的同一版本会直接复用。</p>
        <FolderFiles key={session.session} folder={session} affected={affected}
          onImport={(snapshot, ids, action) => {
            if (action !== "library") {
              show(undefined)
              choose([])
            }
            onImport(snapshot, ids, action)
          }}/>
      </div>
    </Sheet>}
  </>
  return {cards, chosen, choose, active, show, edit, position, remove, drop, panel}
}

type Controller = ReturnType<typeof useFolderCards>
export function FolderTile({controller, node, selected, board, onDown, assetIds}: {
  controller: Controller; node: NodeRef; selected: boolean; board: number
  onDown: (e: React.PointerEvent) => void; assetIds: number[]
}) {
  const card = controller.cards.find(c => c.id === node.id)
  if (!card) return null
  const folder = controller.active(card.card)
  const open = () => { if (folder) controller.show(card.card) }
  const title = card.name || "本机文件夹"
  const {group} = node
  const changeLinks = () => controller.edit(card.id, {
    links: assetIds.length ? [...new Set([...card.links, ...assetIds])] : [],
  })
  return <div className={"tile folder-tile" + (selected ? " chosen" : "") + (card.folded ? " folded" : "")}
    style={{transform: "translate(" + node.x + "px," + node.y + "px)"}}
    tabIndex={0} role="group" aria-label={"文件夹 · " + title} onDoubleClick={open}
    onPointerDown={onDown} onKeyDown={e => {
      if (e.currentTarget !== e.target) return
      if (e.key === "Enter") open()
      if (e.key === "Delete") {
        e.stopPropagation()
        void controller.remove([card.id])
      }
    }}>
    <div className="folder-title">
      <FolderOpen size={20}/><b title={title}>{title}</b>
      {group && <small className="folder-group"><Group size={14}/> {group}</small>}
      <span className="folder-controls" onPointerDown={e=>e.stopPropagation()} onDoubleClick={e=>e.stopPropagation()}>
        <button aria-label={card.folded ? "展开文件夹" : "折叠文件夹"}
          onClick={()=>controller.edit(card.id,{folded:!card.folded})}>
          {card.folded ? <ChevronDown size={16}/> : <ChevronUp size={16}/>}
        </button>
        <button aria-label="移除文件夹" title="断开连接并移除卡片，保留已导入资料"
          onClick={()=>void controller.remove([card.id])}><X size={16}/></button>
      </span>
    </div>
    {folder ? <>
      <div className="folder-state">
        <i data-alert={folder.changed}/>{folder.changed ? "有变化，请刷新" : watchText[folder.watch]}
        <span> · {folder.entries.length} 份文档</span>
      </div>
      {!card.folded && <>
        <div className="folder-preview" onWheel={e => {
          if (!e.ctrlKey && folder.entries.length > 3) e.stopPropagation()
        }}>
          {folder.entries.map(file =>
            <div key={file.id} draggable={!folder.changed} title={(folder.changed ? "刷新后可拖入 · " : "拖到画布 · ") + file.name}
              onPointerDown={e=>e.stopPropagation()}
              onDragStart={e=>{e.dataTransfer.setData(fileDrag,file.id);e.dataTransfer.effectAllowed="copy"}}>
              <FileText size={15}/><span>{file.name}</span>
              {file.change && <b>{file.change === "added" ? "新增" : "已更新"}</b>}
            </div>
          )}
          {!folder.entries.length && <small>没有可用文档</small>}
        </div>
        <div className="folder-tools" onPointerDown={e=>e.stopPropagation()} onDoubleClick={e=>e.stopPropagation()}>
          <button disabled={!assetIds.length && !card.links.length}
            title="选中资料后建立关联，不会把文件夹内容加入任务" onClick={changeLinks}>
            <Link2 size={14}/>{assetIds.length ? "关联所选" : card.links.length ? "解除关联" : "关联资料"}
          </button>
          <button onClick={open} title="导入资料、加入画布、发起任务或从原文摘录知识">查看全部</button>
        </div>
      </>}
    </> : <div className="folder-paused" onPointerDown={e=>e.stopPropagation()}>
      <span>已断开</span>
      {!card.folded && <><p>选择原文件夹，恢复本次访问。</p><ConnectFolder board={board} card={card.card}/></>}
    </div>}
  </div>
}

export function FolderLinks({scene,cards}:{scene: Scene;cards: FolderNode[]}) {
  return <svg className="folder-links" width="1" height="1" aria-hidden="true">
    {cards.map(c => {
      const node = scene.nodes.find(n => n.id === c.id)
      return node && c.links.map(id => {
        const target = scene.nodes.find(n => n.id === id)
        return target && <line key={c.id + "/" + id}
          x1={node.x+155} y1={node.y+(c.folded ? 40 : 115)}
          x2={target.x+155} y2={target.y+115}/>
      })
    })}
  </svg>
}
