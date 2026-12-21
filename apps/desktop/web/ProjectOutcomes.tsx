import { useEffect, useMemo, useState } from "react"
import {
  ArrowUpRight, CheckCircle2, ChevronDown, Download, FileText, Files, Image as ImageIcon,
  MessageSquareText, PanelsTopLeft, PencilLine, Plus, RefreshCw, Search, Star, Upload,
} from "lucide-react"
import type { OutcomeDetail, OutcomeEntry, OutcomeKey, ReuseTarget } from "../outcomes"
import type { TaskDetail, TaskRef } from "../projectTasks"
import type { Asset, Snapshot } from "../shared"
import { clean, format, isImage, Picture, size } from "./board"
import { Sheet } from "./centaurus"
import { useListPage } from "./ListPage"
import "./projectOutcomes.css"

const api = window.harness.projects
const desktop = window.harness
const labels = { pending: "待确认", accepted: "已完成", rejected: "未采用", withdrawn: "已撤回", superseded: "历史版本" }
const statusOf = (item: OutcomeEntry) => item.invalidated && item.status !== "withdrawn"
  ? item.status === "accepted" ? "引用失效（原已完成）" : "引用失效"
  : labels[item.status]
const address = ({ space, artifact, version, hash, decision }: OutcomeKey) => ({ space, artifact, version, hash, decision })
const versionKey = (e: OutcomeEntry) => [e.space, e.artifact, e.version].join("/")
const identity = (e: OutcomeEntry) => [e.space, e.artifact, e.version, e.decision, e.hash].join("/")
const title = (e: OutcomeEntry) => e.filename || "文字成果"
const textAsset = (a: Asset) => a.mime.startsWith("text/") || a.mime === "application/json"
type Reuse = (target: ReuseTarget) => Promise<void> | void
type Change = () => Promise<void> | void

function Status({ item }: { item: OutcomeEntry }) {
  if (item.invalidated && item.status !== "withdrawn") return <span className="ao-status">{statusOf(item)}</span>
  return <span className={"ao-status " + item.status}>
    {item.status === "accepted" && <CheckCircle2 aria-hidden size={13} />}{labels[item.status]}
  </span>
}

function Preview({ item, open, reuse, changed, latest, compact = false }: {
  item: OutcomeEntry; open?: (ref: TaskRef) => void; reuse?: Reuse; changed: Change; latest?: number; compact?: boolean
}) {
  const [detail, setDetail] = useState<OutcomeDetail>()
  const [problem, warn] = useState("")
  const [busy, lock] = useState(false)
  const [moreReuse, setMoreReuse] = useState(false)
  useEffect(() => {
    let live = true
    setDetail(undefined)
    warn("")
    void api.outcome({ action: "read", ...address(item) }).then(result => {
      if (!live) return
      if (result && "output" in result && identity(result) === identity(item)) setDetail(result)
      else warn("这个版本已更新或无权读取，请刷新后核对。")
    }).catch(() => { if (live) warn("暂时无法读取这个版本，请刷新后核对权限和验收状态。") })
    return () => { live = false }
  }, [item])
  async function run(action: Change) {
    if (busy) return
    lock(true)
    warn("")
    try { await action() }
    catch { warn("操作未完成。请先刷新并核对这个版本的状态。") }
    finally { lock(false) }
  }
  const withdraw = () => run(async () => {
    const result = await api.outcome({ ...address(item), action: "withdraw" })
    if (!result) return
    if (!("output" in result) || result.status !== "withdrawn") throw Error()
    setDetail(result)
    await changed()
  })
  const start = (target: "input" | "revise", action: ReuseTarget["action"] = "report") => run(() => {
    setMoreReuse(false)
    return reuse?.({ ...address(item), purpose: target, action: target === "revise" ? "report" : action })
  })
  const canRevise = latest === item.version && ["changes-report.md", "report.md"].includes(item.filename)
  if (!detail) return <p role="status">{problem || "正在读取版本…"}</p>
  return <div className={"ao-preview" + (compact ? " compact" : "")} aria-busy={busy}>
    <div className="row ao-wrap">
      <Status item={detail} /><small>第 {detail.attempt} 次交付 · 仅在本机</small><span className="grow" />
      {open && <button className="ct-minor" onClick={() => open({ space: item.space, id: item.task })}>
        查看任务<ArrowUpRight size={14} />
      </button>}
    </div>
    <pre aria-label="成果正文" tabIndex={0}>{detail.output}</pre>
    <details className="ao-proof">
      <summary>来源与验收依据</summary>
      <b>验收条件</b><p>{detail.criterion}</p>
      <b>执行证据</b><p>{detail.evidence}</p>
      {detail.sources.map((s, i) => <div key={i}><b>{s.name}</b><code>{s.hash}</code></div>)}
      <b>成果 SHA-256</b><code>{detail.hash}</code>
      {detail.run && <><b>执行记录</b><code>{detail.run}</code></>}
      <b>学习依据</b>
      <p>{detail.learningEligible ? "已登记为本机候选证据，尚未修改记忆或技能。" : "该版本当前不参与学习。"}</p>
    </details>
    {!detail.complete ? <p>旧记录缺少完整执行证据，保留查阅。</p> :
      detail.status === "withdrawn" ? <p>此次验收已撤回，后续任务无法再使用该版本。</p> :
        detail.invalidated || detail.status === "accepted" && !detail.usable ? <p>上游成果已失效，当前版本暂不可复用。</p> : null}
    {detail.usable && reuse && <div className="row ao-wrap ao-reuse">
      <button className="primary" disabled={busy} onClick={() => start("input", "report")}>用于新对话</button>
      {canRevise && <button className="outline" disabled={busy} onClick={() => start("revise", "report")}>修订报告</button>}
      <div className="ao-reuse-more">
        <button type="button" className="ct-minor" disabled={busy} aria-expanded={moreReuse} onClick={() => setMoreReuse(v => !v)}>
          其他用途<ChevronDown size={13} />
        </button>
        {moreReuse && <div className="ao-reuse-menu">
          <button type="button" disabled={busy} onClick={() => start("input", "review")}>用于检查代码问题</button>
          <button type="button" disabled={busy} onClick={() => start("input", "patch")}>用于对比两版改动</button>
        </div>}
      </div>
    </div>}
    {detail.complete && detail.status === "accepted" && <div className="ao-withdraw">
      <button className="ct-minor" disabled={busy} onClick={withdraw}>撤回验收</button>
    </div>}
    {problem && <p role="alert">{problem}</p>}
  </div>
}

function AssetPreview({
  asset, versions, onPickVersion, onFavorite, onPlace, onExport, onNewVersion, onEditNote, busy,
}: {
  asset: Asset
  versions: Asset[]
  onPickVersion: (id: number) => void
  onFavorite: (a: Asset) => void
  onPlace: (a: Asset) => void
  onExport: (a: Asset) => void
  onNewVersion: (a: Asset) => void
  onEditNote: (a: Asset, body: string) => void
  busy: boolean
}) {
  const [body, setBody] = useState("")
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState("")
  const isLatest = versions[0]?.id === asset.id

  useEffect(() => {
    let active = true
    setBody("")
    setError("")
    if (!textAsset(asset)) return
    setLoading(true)
    desktop.read(asset.id).then(b => {
      if (!active) return
      setBody(new TextDecoder().decode(Uint8Array.from(atob(b), c => c.charCodeAt(0))))
    }).catch(() => {
      if (active) setError("暂时无法读取正文内容。")
    }).finally(() => {
      if (active) setLoading(false)
    })
    return () => { active = false }
  }, [asset.id])

  const originLabel = asset.origin === "note" ? "笔记" : asset.origin === "output" ? "历史成果" : asset.origin === "sample" ? "示例" : "导入文件"
  return <div className="ao-current">
    <div className="row ao-wrap">
      <h2 className="ct-cut">{clean(asset)}</h2>
      <span className="grow" />
      {versions.length > 1 && <select aria-label="切换版本" value={asset.id} onChange={e => onPickVersion(Number(e.target.value))}>
        {versions.map(v => <option key={v.id} value={v.id}>版本 v{v.version}</option>)}
      </select>}
    </div>
    <div className="row ao-wrap ao-asset-meta">
      <small>{originLabel} · {format(asset)} · {size(asset.size)} · v{asset.version}</small>
      <span className="grow" />
      <button type="button" className={"ct-minor" + (asset.favorite ? " fav-on" : "")} disabled={busy}
        title={asset.favorite ? "取消收藏" : "收藏"} onClick={() => onFavorite(asset)}>
        <Star size={14} />{asset.favorite ? "已收藏" : "收藏"}
      </button>
      <button type="button" className="ct-minor" disabled={busy} onClick={() => onExport(asset)}>
        <Download size={14} />导出
      </button>
      <button type="button" className="outline" disabled={busy} onClick={() => onPlace(asset)}>
        <PanelsTopLeft size={14} />加入画布
      </button>
    </div>
    <div className="ao-preview">
      {isImage(asset) ? <div className="ao-image-frame"><Picture asset={asset} /></div> :
        textAsset(asset) ? (loading ? <p role="status">正在读取正文…</p> : error ? <p role="alert">{error}</p> :
          <pre aria-label="资料正文" tabIndex={0}>{body}</pre>) :
          <div className="ao-binary-note">
            <FileText size={20} />
            <p>该文件为 {format(asset)} 格式，可点击右上角「导出」保存到本地查看，或「加入画布」参与整理。</p>
          </div>}
      {isLatest && asset.origin === "note" && <div className="row ao-wrap ao-reuse">
        <button type="button" className="outline" disabled={busy || loading} onClick={() => onEditNote(asset, body)}>
          <PencilLine size={14} />编辑为新版本
        </button>
      </div>}
      {isLatest && asset.origin === "import" && <div className="row ao-wrap ao-reuse">
        <button type="button" className="outline" disabled={busy} onClick={() => onNewVersion(asset)}>
          <Upload size={14} />导入新版本
        </button>
      </div>}
    </div>
  </div>
}

type TaskProps = {
  task: TaskDetail; changed: (task: TaskDetail) => Promise<void> | void; reuse?: Reuse
}
export function TaskOutcomes(props: TaskProps) {
  const { space, id, revision } = props.task
  return <Bundle key={[space, id, revision].join("/")} {...props} />
}

function Bundle({ task, changed, reuse }: TaskProps) {
  const [selected, select] = useState("")
  const [history, setHistory] = useState<OutcomeEntry[]>([])
  const [error, warn] = useState("")
  const items = task.artifacts ?? []
  if (!items.length || (items.length === 1 && !items.some(item => item.version > 1))) return null
  const reload = async () => {
    setHistory([])
    await changed(await api.detail({ space: task.space, id: task.id }))
  }
  const versions = async () => {
    warn("")
    if (history.length) { setHistory([]); return }
    try {
      const result = await api.outcome({ action: "list", space: task.space })
      if (!result || !("entries" in result)) throw Error()
      const previous = result.entries.filter(prior => items.some(i => i.artifact === prior.artifact && i.version > prior.version))
      setHistory(previous)
      if (!previous.length) warn("没有可以查看的历史版本。")
    } catch { warn("暂时无法读取历史版本。") }
  }
  return <div className="ao-group" role="group" aria-label="本次交付">
    <div className="row spread"><h3>本次交付 · {items.length} 项</h3>
      {items.some(item => item.version > 1) && <button className="ct-minor" aria-expanded={!!history.length}
        onClick={versions}>{history.length ? "收起历史" : "历史版本"}</button>}
    </div>
    {error && <p role="alert">{error}</p>}
    {[...items, ...history].map((item, index) => {
      const id = identity(item)
      const Icon = item.kind === "message" ? MessageSquareText : FileText
      return <div key={id}>
        {index === items.length && <p>历史版本 · 仅本次交付参与当前验收</p>}
        <button className="ao-delivery" aria-expanded={selected === id} onClick={() => select(selected === id ? "" : id)}>
          <Icon size={16} /><span className="ct-cut">{title(item)}</span><small>v{item.version}</small>
          <span className="grow" /><Status item={item} />
        </button>
        {selected === id && <Preview item={item} changed={reload} reuse={reuse} compact />}
      </div>
    })}
  </div>
}

type Props = {
  space: string
  home: string
  project: string
  snapshot?: Snapshot
  onSnapshot?: (s: Snapshot) => void
  ensureStudio?: () => Promise<Snapshot>
  openBoard?: (boardId: number) => void
  activeBoard?: number
  initialAssetId?: number
  open: (ref: TaskRef) => void
  reuse: Reuse
  changed?: Change
}

type Filter = "全部" | "成果" | "文档" | "图片" | "收藏" | "全部版本"
type CatalogItem =
  | { kind: "outcome"; key: string; artifact: string; head: OutcomeEntry; versions: OutcomeEntry[] }
  | { kind: "asset"; key: string; id: number; head: Asset; versions: Asset[] }

export function ProjectOutcomes(props: Props) {
  return <section className="ct-start"><Library key={props.space} {...props} /></section>
}

function Library({
  space, home, project, snapshot, onSnapshot, ensureStudio, openBoard, activeBoard, initialAssetId, open, reuse, changed,
}: Props) {
  const [entries, setEntries] = useState<OutcomeEntry[]>()
  const [problem, warn] = useState("")
  const [notice, tell] = useState("")
  const [revision, refresh] = useState(0)
  const [query, search] = useState("")
  const [assetHits, setAssetHits] = useState<number[] | null>(null)
  const [filter, filterBy] = useState<Filter>("全部")
  const [selected, select] = useState(initialAssetId ? "asset:" + initialAssetId : "")
  const [busy, setBusy] = useState(false)
  const [noteModal, setNoteModal] = useState<{ previous?: number; name: string; text: string }>()
  const spaceTag = space && space !== home ? space : undefined

  useEffect(() => {
    if (initialAssetId) select("asset:" + initialAssetId)
  }, [initialAssetId])

  useEffect(() => {
    if (!notice) return
    const t = setTimeout(() => tell(""), 3200)
    return () => clearTimeout(t)
  }, [notice])

  useEffect(() => {
    let live = true
    setEntries(undefined)
    warn("")
    void api.outcome({ action: "list", space }).then(result => {
      if (!live) return
      if (result && "entries" in result) setEntries(result.entries)
      else warn("当前项目的成果暂不可用。")
    }).catch(() => { if (live) warn("无法读取成果，请确认仍有权访问这个项目。") })
    return () => { live = false }
  }, [space, revision])

  useEffect(() => {
    const term = query.trim()
    if (!term || !snapshot) { setAssetHits(null); return }
    let live = true
    const t = setTimeout(() => {
      desktop.find(term).then(ids => { if (live) setAssetHits(ids) }).catch(() => { if (live) setAssetHits(null) })
    }, 120)
    return () => { live = false; clearTimeout(t) }
  }, [query, snapshot?.assets.length])

  const reload = async () => { refresh(n => n + 1); await changed?.() }

  const scopedAssets = useMemo(
    () => (snapshot?.assets ?? []).filter(a => (a.space ?? home) === space),
    [snapshot?.assets, space, home],
  )

  const assetSeriesMap = useMemo(() => {
    const map = new Map<number, Asset[]>()
    for (const a of scopedAssets) {
      const list = map.get(a.series) ?? []
      list.push(a)
      map.set(a.series, list)
    }
    for (const list of map.values()) list.sort((a, b) => b.version - a.version)
    return map
  }, [scopedAssets])

  const items = useMemo<CatalogItem[]>(() => {
    const term = query.trim().toLowerCase()
    const out: CatalogItem[] = []

    if (filter === "全部" || filter === "成果" || filter === "全部版本") {
      const grouped = new Map<string, OutcomeEntry[]>()
      for (const item of entries ?? []) {
        const list = grouped.get(item.artifact) ?? []
        list.push(item)
        grouped.set(item.artifact, list)
      }
      for (const list of grouped.values()) {
        list.sort((a, b) => b.version - a.version)
        const head = list[0]
        if (term && !list.some(i => [title(i), i.goal, statusOf(i)].some(s => s.toLowerCase().includes(term)))) continue
        out.push({ kind: "outcome", key: "out:" + versionKey(head), artifact: head.artifact, head, versions: list })
      }
    }

    const visibleAssets = (filter === "全部版本" || filter === "收藏")
      ? scopedAssets
      : Array.from(assetSeriesMap.values()).map(list => list[0])

    for (const a of visibleAssets) {
      const matchFilter =
        filter === "全部" ||
        filter === "全部版本" ||
        (filter === "成果" && a.origin === "output") ||
        (filter === "图片" && isImage(a)) ||
        (filter === "文档" && !isImage(a) && a.origin !== "output") ||
        (filter === "收藏" && !!a.favorite)
      if (!matchFilter) continue
      if (term) {
        const hitText = a.name.toLowerCase().includes(term) || (a.excerpt ?? "").toLowerCase().includes(term)
        const hitIndex = assetHits ? assetHits.includes(a.id) : false
        if (!hitText && !hitIndex) continue
      }
      const versions = assetSeriesMap.get(a.series) ?? [a]
      out.push({ kind: "asset", key: "asset:" + a.id, id: a.id, head: a, versions })
    }

    return out
  }, [entries, scopedAssets, assetSeriesMap, filter, query, assetHits])

  const catalog = useListPage(items, space + ":" + filter + ":" + query, 16)

  const activeItem = useMemo(() => {
    if (selected.startsWith("out:")) {
      const vKey = selected.slice(4)
      const hit = items.find(i => i.kind === "outcome" && i.versions.some(v => versionKey(v) === vKey))
      if (hit) return hit
    }
    if (selected.startsWith("asset:")) {
      const id = Number(selected.slice(6))
      const hit = items.find(i => i.kind === "asset" && (i.id === id || i.versions.some(v => v.id === id)))
      if (hit) return hit
    }
    return catalog.visible[0]
  }, [selected, items, catalog.visible])

  const activeOutcomeVersion = activeItem?.kind === "outcome"
    ? (selected.startsWith("out:") ? activeItem.versions.find(v => versionKey(v) === selected.slice(4)) : undefined) ?? activeItem.head
    : undefined

  const activeAssetVersion = activeItem?.kind === "asset"
    ? (selected.startsWith("asset:") ? activeItem.versions.find(v => v.id === Number(selected.slice(6))) : undefined) ?? activeItem.head
    : undefined

  async function safely(fn: () => Promise<void>) {
    if (busy) return
    setBusy(true); warn("")
    try { await fn() }
    catch (e) { warn(String(e).split("Error: ").at(-1) || "操作失败") }
    finally { setBusy(false) }
  }

  const importFiles = (previous?: number) => void safely(async () => {
    const res = await desktop.importFiles(previous, previous ? undefined : spaceTag)
    if (!res) return
    onSnapshot?.(res.snapshot)
    if (res.ids[0]) select("asset:" + res.ids[0])
    tell(previous ? "已保存新版本，画布原引用保持不变。" : `已导入 ${res.ids.length} 份资料到「${project}」。`)
  })

  const saveNote = () => void safely(async () => {
    if (!noteModal || !noteModal.name.trim() || !noteModal.text.trim()) return
    const next = await desktop.command({
      op: "note",
      name: noteModal.name.trim(),
      text: noteModal.text,
      previous: noteModal.previous,
      ...(noteModal.previous ? {} : spaceTag ? { space: spaceTag } : {}),
    })
    onSnapshot?.(next)
    setNoteModal(undefined)
    if (next.result) select("asset:" + next.result)
    tell(noteModal.previous ? "已保存笔记新版本。" : "笔记已保存到我的文件。")
  })

  const toggleFavorite = (a: Asset) => void safely(async () => {
    const next = await desktop.command({ op: "favorite", id: a.id, value: !a.favorite })
    onSnapshot?.(next)
  })

  const exportAsset = (a: Asset) => void safely(async () => {
    if (await desktop.exportFile(a.id)) tell("已导出新文件。")
  })

  const placeOnBoard = (a: Asset) => void safely(async () => {
    let snap = snapshot ?? (ensureStudio ? await ensureStudio() : await desktop.command({ op: "state" }))
    let targetBoard = snap.boards.find(b => b.id === activeBoard && (b.space ?? home) === space)
      ?? snap.boards.find(b => (b.space ?? home) === space)
    if (!targetBoard) {
      snap = await desktop.command({ op: "board", name: project + " · 画布", ...(spaceTag ? { space: spaceTag } : {}) })
      onSnapshot?.(snap)
      targetBoard = snap.boards.find(b => b.id === snap.result) ?? snap.boards.find(b => (b.space ?? home) === space)
    }
    if (!targetBoard) throw Error("未找到可用画布。")
    if (!targetBoard.scene.nodes.some(n => n.id === a.id)) {
      const right = targetBoard.scene.nodes.reduce((m, n) => Math.max(m, n.x), 0)
      const nextScene = {
        ...targetBoard.scene,
        nodes: [...targetBoard.scene.nodes, { id: a.id, x: targetBoard.scene.nodes.length ? right + 355 : 40, y: 40 }],
      }
      snap = await desktop.command({ op: "save", board: targetBoard.id, revision: targetBoard.revision, scene: nextScene })
      onSnapshot?.(snap)
    }
    openBoard?.(targetBoard.id)
  })

  const filters: Filter[] = ["全部", "成果", "文档", "图片", "收藏", "全部版本"]

  return <div className="ao-library">
    <div className="row ao-wrap ao-header">
      <h1>我的文件</h1><span className="ct-cut ao-project">{project}</span><span className="grow" />
      <button type="button" className="ct-minor" disabled={busy} onClick={() => void reload()}><RefreshCw size={14} />刷新</button>
      <button type="button" className="outline" disabled={busy} onClick={() => setNoteModal({ name: "", text: "" })}>
        <Plus size={14} />新建笔记
      </button>
      <button type="button" className="primary" disabled={busy} onClick={() => importFiles()}>
        <Upload size={14} />导入资料
      </button>
    </div>

    <div className="row ao-wrap ao-toolbar">
      <div className="ao-filters" role="group" aria-label="资料筛选">
        {filters.map(f => <button key={f} type="button" className={filter === f ? "active" : ""} onClick={() => filterBy(f)}>{f}</button>)}
      </div>
      <label className="ao-search"><Search size={15} />
        <input placeholder="搜索文件名、任务或正文" aria-label="搜索成果或任务" value={query} onChange={e => search(e.target.value)} />
      </label>
    </div>

    {notice && <p className="ao-notice" role="status">{notice}</p>}
    {problem ? <p role="alert">{problem}</p> : entries === undefined ? <p role="status">正在读取资料与成果…</p> :
      !items.length ? <div className="ao-empty">
        <Files size={26} />
        <h2>{query.trim() || filter !== "全部" ? "没有匹配的资料或成果" : "这里还是空的"}</h2>
        <p>{query.trim() || filter !== "全部" ? "换个筛选条件或关键词试试。" : "完成任务后成果会自动归档到这里，也可以直接点击右上角「导入资料」或「新建笔记」。"}</p>
      </div> :
      <div className="ao-layout">
        <div className="ao-catalog">
          {catalog.controls}
          <div role="group" aria-label="项目成果">
            {catalog.visible.map(entry => {
              if (entry.kind === "outcome") {
                const head = entry.head
                const Icon = head.kind === "message" ? MessageSquareText : FileText
                const isSelected = activeItem?.kind === "outcome" && activeItem.artifact === entry.artifact
                return <button key={entry.key} aria-pressed={isSelected}
                  onClick={() => select("out:" + versionKey(head))}>
                  <span className="row"><Icon size={16} /><b className="ct-cut">{title(head)}</b><small>v{head.version}</small></span>
                  <span className="ct-cut" title={head.goal}>{head.goal}</span>
                  <Status item={head} />
                </button>
              }
              const a = entry.head
              const Icon = isImage(a) ? ImageIcon : FileText
              const isSelected = activeItem?.kind === "asset" && activeItem.id === entry.id
              return <button key={entry.key} aria-pressed={isSelected}
                onClick={() => select("asset:" + a.id)}>
                <span className="row"><Icon size={16} /><b className="ct-cut">{clean(a)}</b><small>v{a.version}</small></span>
                <span className="row ao-asset-sub">
                  <span>{a.origin === "note" ? "笔记" : a.origin === "sample" ? "示例" : format(a)} · {size(a.size)}</span>
                  {!!a.favorite && <Star size={12} className="ao-star" />}
                </span>
              </button>
            })}
          </div>
        </div>

        {activeItem?.kind === "outcome" && activeOutcomeVersion && <div className="ao-current">
          <div className="row ao-wrap">
            <h2 className="ct-cut">{title(activeOutcomeVersion)}</h2><span className="grow" />
            <select aria-label="成果版本" value={versionKey(activeOutcomeVersion)} onChange={e => select("out:" + e.target.value)}>
              {activeItem.versions.map(v => <option key={v.version} value={versionKey(v)}>v{v.version} · {statusOf(v)}</option>)}
            </select>
          </div>
          <p className="ao-goal">{activeOutcomeVersion.goal}</p>
          <Preview key={identity(activeOutcomeVersion)} item={activeOutcomeVersion} changed={reload} reuse={reuse} open={open} latest={activeItem.versions[0].version} />
        </div>}

        {activeItem?.kind === "asset" && activeAssetVersion && <AssetPreview
          key={activeAssetVersion.id}
          asset={activeAssetVersion}
          versions={activeItem.versions}
          onPickVersion={id => select("asset:" + id)}
          onFavorite={toggleFavorite}
          onPlace={placeOnBoard}
          onExport={exportAsset}
          onNewVersion={a => importFiles(a.id)}
          onEditNote={(a, body) => setNoteModal({ previous: a.id, name: clean(a), text: body })}
          busy={busy}
        />}
      </div>}

    {noteModal && <Sheet title={noteModal.previous ? "保存为新版本" : "新建笔记"} close={() => { if (!busy) setNoteModal(undefined) }}>
      <form onSubmit={e => { e.preventDefault(); saveNote() }}>
        <input className="field" placeholder="笔记标题" aria-label="笔记标题" autoFocus value={noteModal.name}
          onChange={e => setNoteModal({ ...noteModal, name: e.target.value })} />
        <textarea className="field ao-note-editor" placeholder="输入笔记内容，支持 Markdown" aria-label="笔记内容"
          value={noteModal.text} onChange={e => setNoteModal({ ...noteModal, text: e.target.value })} />
        <div className="row spread">
          <small>保存到「{project}」我的文件</small>
          <div className="row">
            <button type="button" className="outline" disabled={busy} onClick={() => setNoteModal(undefined)}>取消</button>
            <button className="primary" disabled={busy || !noteModal.name.trim() || !noteModal.text.trim()}>
              {noteModal.previous ? "保存新版本" : "保存"}
            </button>
          </div>
        </div>
      </form>
    </Sheet>}
  </div>
}
