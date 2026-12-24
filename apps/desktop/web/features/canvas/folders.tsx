import { useEffect, useMemo, useRef, useState } from "react"
import { FileText, FolderOpen, FolderPlus, RefreshCw, Sparkles } from "lucide-react"
import type { InboxEntry, InboxState, Snapshot } from "../../../shared/desktop"
import "./folders.css"

const api = window.harness
export type FolderAction = "library" | "canvas" | "knowledge" | "task"
export type FolderImport = (snapshot: Snapshot, ids: number[], action: FolderAction,
  at?: { x: number; y: number }) => void
export const watchText = { manual: "手动刷新", watching: "监听中", retrying: "重连中", stopped: "已停止重连" }
export const folderError = (e: unknown) =>
  e instanceof Error ? e.message.split("Error: ").at(-1)! : "操作未完成，请重新核对文件夹。"

export function useInbox(board?: number) {
  const [info, setInfo] = useState<InboxState[]>([])
  useEffect(() => {
    let received = false
    const off = api.onInbox(next => { received = true; setInfo(next) })
    api.inboxList().then(next => { if (!received) setInfo(next) }).catch(() => {})
    return () => { received = true; off() }
  }, [])
  useEffect(() => () => {
    if (board) void api.inboxDisconnect(board).catch(() => {})
  }, [board])
  return useMemo(() => info.filter(folder => folder.board === board), [info, board])
}

export function ConnectFolder({board, disabled, card, label}: {
  board: number; disabled?: boolean; card?: string; label?: string
}) {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState("")
  async function connect() {
    setBusy(true)
    setError("")
    try {
      await api.inboxOpen(board, card)
    } catch (e) {
      setError(folderError(e))
    } finally {
      setBusy(false)
    }
  }
  return <span className="folder-connect">
    <button type="button" disabled={disabled || busy} className={label || card ? "primary" : "outline"}
      onClick={() => void connect()}>
      <FolderPlus size={15}/>{busy ? "连接中…" : label ?? (card ? "重新连接" : "连接文件夹")}
    </button>
    {error && <button type="button" className="folder-error" onClick={() => setError("")} title="关闭提示">
      <span role="alert">{error}</span> ×
    </button>}
  </span>
}

type Props = {
  board: number
  inbox: InboxState[]
  onImport: FolderImport
  affected?: (asset: number) => number
}

export function FolderPane({ board, inbox, onImport, affected }: Props) {
  return <div className="bundle-pane folder-inbox">
    <div className="extension-heading">
      <h2 className="grow">本地资料收件箱</h2>
      {inbox.length > 0 && <ConnectFolder board={board} label="连接其他文件夹" />}
    </div>
    <p>每个连接对应当前画布上的一张卡片。只列出所选目录第一层的文档，导入前逐份确认。</p>
    {inbox.length ? inbox.map(folder =>
      <FolderFiles key={folder.session} folder={folder} onImport={onImport} affected={affected}/>
    ) : (
      <div className="extension-card zero-bundles">
        <FolderOpen size={32}/>
        <h3>尚未连接文件夹</h3>
        <p>支持 Word、Excel、PDF、TXT、Markdown 和 CSV。监听只提醒变化，不会自动导入或执行任务。</p>
        <ConnectFolder board={board} label="连接本机文件夹"/>
      </div>
    )}
    <p>切换画布或退出后需要重新授权。断开不会删除已导入的资料。</p>
  </div>
}

// Each file has a separate native confirmation. Never hand a partial selection
// to a task or extraction if the user cancelled or a later file changed.
export async function importSelection(folder: InboxState, files: InboxEntry[], action: FolderAction,
  deliver: FolderImport, current: () => boolean, at?: { x: number; y: number }) {
  const ids: number[] = []
  let state: Snapshot | undefined
  try {
    for (const file of files) {
      if (!current()) return ""
      const snapshot = await api.inboxImport(folder.session, folder.revision, file.id)
      if (!snapshot) throw Error("已取消导入。")
      if (!snapshot.result) throw Error("未找到导入的资料版本。")
      ids.push(snapshot.result)
      state = snapshot
    }
  } catch (e) {
    if (state && current()) {
      deliver(state, ids, "library")
      throw Error("已保留前 " + ids.length + " 份资料，后续操作已停止。" + folderError(e))
    }
    throw e
  }
  if (!state || !current()) return ""
  deliver(state, ids, action, at)
  if (files.length === 1 && files[0].previous === ids[0])
    return "内容未变，已复用 " + files[0].name + " 的现有版本。"
  return "已导入 " + (files.length === 1 ? files[0].name : ids.length + " 份资料")
}

export function FolderFiles({folder: s, onImport, affected}: Pick<Props, "onImport" | "affected"> & {
  folder: InboxState
}) {
  const [busy, wait] = useState(false)
  const [note, notify] = useState("")
  const [error, warn] = useState("")
  const [selected, select] = useState<string[]>([])
  const alive = useRef(true)
  useEffect(() => {
    alive.current = true
    return () => { alive.current = false }
  }, [])
  const picks = s.entries.filter(file => selected.includes(file.id))
  const listening = s.watch === "watching" || s.watch === "retrying"
  async function run(fn: () => Promise<void>) {
    if (busy) return
    wait(true)
    notify("")
    warn("")
    try { await fn() }
    catch (e) { warn(folderError(e)) }
    finally { wait(false) }
  }
  function copy(action: FolderAction, files = picks) {
    void run(async () => {
      notify(await importSelection(s, files, action, onImport, () => alive.current))
      select([])
    })
  }
  return <section className="extension-card folder-files" aria-label={s.name}>
    <div className="extension-heading">
      <div className="grow">
        <h3><FolderOpen size={16}/>{s.name}</h3>
        <p>{watchText[s.watch]} · {s.entries.length} 份可用文档</p>
      </div>
      <button className="outline" disabled={busy} onClick={() => run(async () => {
        await api.inboxAction(s.session, "refresh")
        select([])
      })}><RefreshCw size={14}/>刷新列表</button>
      <button className="outline" disabled={busy} onClick={() => run(async () => {
        await api.inboxAction(s.session, listening ? "pause" : "watch")
      })}>{listening ? "停止监听" : "开启监听"}</button>
      <button className="outline" disabled={busy} onClick={() => run(async () => {
        await api.inboxAction(s.session, "close")
      })}>断开连接</button>
    </div>
    {s.changed && <p className="transfer-note">文件夹有变化，刷新后查看最新版本。</p>}
    {!!s.skipped && <p>已跳过 {s.skipped} 个空文件、超限文件或不可用的条目。</p>}
    {!!s.deleted.length && <p>已移除或不可用 · {s.deleted.join("、")}。已保存的副本不受影响。</p>}
    {!s.entries.length && <p>没有可用文档。支持 Word、Excel、PDF、TXT、Markdown、CSV。</p>}
    {!!s.entries.length && <div className="folder-actions">
      <span className="grow">已选 {picks.length} / 8</span>
      <button className="outline" disabled={busy || !picks.length || s.changed}
        onClick={() => copy("canvas")}>加入画布</button>
      <button className="outline" disabled={busy || !picks.length || s.changed}
        onClick={() => copy("task")}>发起任务</button>
      <button className="primary" disabled={busy || !picks.length || s.changed}
        onClick={() => copy("knowledge")}><Sparkles size={15}/>摘录知识</button>
    </div>}
    {error && <p role="alert" className="transfer-error">{error}</p>}
    {note && <p className="transfer-note" role="status">{note}</p>}
    {s.entries.map(file => {
      const checked = selected.includes(file.id)
      const count = file.previous ? affected?.(file.previous) ?? 0 : 0
      return <div key={file.id} className="inbox-row" data-file={file.id} tabIndex={-1}>
        <label className="grow">
          <input type="checkbox" checked={checked} aria-label={"选择 " + file.name}
            disabled={busy || s.changed || (!checked && picks.length >= 8)}
            onChange={() => select(checked ? selected.filter(id => id !== file.id) : [...selected, file.id])}/>
          <FileText size={16}/>
          <span>{file.name}
            {file.change && <b>{file.change === "added" ? "新增" : "已更新"}</b>}
            {!!file.previous && <small>{count ? "关联 " + count + " 条知识，更新后需复核" : "已导入"}</small>}
          </span>
        </label>
        <small>{Math.ceil(file.size / 1024)} KiB</small>
        <button disabled={busy || s.changed} className="outline"
          onClick={() => copy("library", [file])}>导入资料库</button>
      </div>
    })}
  </section>
}
