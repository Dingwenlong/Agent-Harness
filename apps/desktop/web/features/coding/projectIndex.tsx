import React, { useEffect, useMemo, useRef, useState } from "react"
import {
  ArrowRight, FileCode2, FolderOpen, RefreshCw, Search, ShieldCheck, Unplug, X,
} from "lucide-react"
import type { Board, IndexDetail, IndexHit, IndexInfo, Snapshot } from "../../../shared/desktop"
import { SourceLines, type ProjectSeed } from "./codeSource"
import "./projectIndex.css"

type Location = Pick<IndexHit, "id" | "line" | "end">
type Role = IndexHit["role"]
type Picked = Location & { path: string; role: Role }
const labels = { edit: "修改", reference: "只读参考", other: "不加入" }
const api = window.harness

function errorText(e: unknown) {
  const text = String(e).split("Error: ").at(-1)
  return text && !/[\\]|:\//.test(text) ? text : "操作失败，请重新索引或选择项目目录。"
}

export function ProjectIndex({
  board, visible, initialGoal, info, reveal, setInfo, close, busy, review,
}: {
  board: Board
  visible: boolean
  initialGoal: string
  info?: IndexInfo
  reveal?: { session: string; id: number }
  setInfo: (info?: IndexInfo) => void
  close: () => void
  busy: boolean
  review: (imported: { ids: number[]; snapshot: Snapshot }, seed: ProjectSeed) => void
}) {
  const [query, setQuery] = useState("")
  const [searched, setSearched] = useState("")
  const [hits, setHits] = useState<IndexHit[]>([])
  const [picked, setPicked] = useState<Picked[]>([])
  const [focus, setFocus] = useState<Location>()
  const [detail, setDetail] = useState<IndexDetail>()
  const [pending, setPending] = useState("")
  const [error, setError] = useState("")
  const input = useRef<HTMLInputElement>(null)
  const revealed = useRef<string | undefined>(undefined)
  const currentId = focus?.id
  const session = info?.session
  useEffect(() => {
    if (!visible) return
    const onKey = (e: KeyboardEvent) => {
      if (!pending && e.key === "Escape") close()
    }
    window.addEventListener("keydown", onKey)
    return () => window.removeEventListener("keydown", onKey)
  }, [visible, pending, close])
  useEffect(() => {
    if (visible && !pending) input.current?.focus()
  }, [visible, session, pending])
  useEffect(() => {
    setDetail(undefined)
    // A workspace hit only moves the preview. Never rerun goal search,
    // which would replace the user's selections with suggested edit targets.
    const target = visible && reveal ? reveal.session + ":" + reveal.id : undefined
    const changed = revealed.current !== target
    revealed.current = target
    if (changed && target && reveal) {
      if (reveal.session !== session || info?.board !== board.id) {
        setFocus(undefined)
        setError("项目授权已变化，请重新搜索。")
        return
      }
      setError("")
      setFocus({ id: reveal.id, line: 1, end: 1 })
      if (currentId !== reveal.id) return
    }
    if (!visible || !session || !currentId) return
    let active = true
    api.indexDetail(session, currentId).then((d) => {
      if (active) setDetail(d)
    }).catch((e) => {
      if (active) setError(errorText(e))
    })
    return () => { active = false }
  }, [visible, session, currentId, board.id, info?.board, reveal?.session, reveal?.id])

  useEffect(() => {
    if (visible && initialGoal) setQuery(initialGoal)
  }, [visible, initialGoal])
  if (!visible) return null
  const edits = picked.filter((p) => p.role === "edit").length
  const selected = picked.find((p) => p.id === currentId)
  const changed = query.trim() !== searched
  async function run(label: string, operation: () => Promise<void>) {
    if (pending) return
    setError("")
    setPending(label)
    try {
      await operation()
    } catch (e) {
      setError(errorText(e))
    } finally {
      setPending("")
    }
  }

  function reset(next?: IndexInfo) {
    setInfo(next)
    setHits([])
    setDetail(undefined)
    setFocus(undefined)
    setPicked([])
    setSearched("")
    setQuery("")
  }

  async function search(project: IndexInfo, goal: string) {
    const next = await api.indexSearch(project.session, goal)
    setHits(next)
    setFocus(next[0])
    setPicked(next.filter((h) => h.role !== "other").slice(0, 4))
    setSearched(goal)
  }

  function open(refresh: boolean) {
    run("正在读取项目目录…", async () => {
      let next: IndexInfo | null
      try {
        next = refresh && info ? await api.indexRefresh(info.session) : await api.indexOpen(board.id)
      } catch (e) {
        // Replacing a grant invalidates it even when the new scan fails.
        if (info) await api.indexClose(info.session).catch(() => {})
        reset()
        throw e
      }
      if (!next) return // Canceled the picker. Keep the existing grant and selections.
      reset(next)
      const goal = refresh ? query.trim() : initialGoal
      setQuery(goal)
      await search(next, goal)
    })
  }

  function move(to: Location) {
    setError("")
    setFocus(to)
  }

  function useRole(file: Location & { path: string }, role: Role) {
    const rest = picked.filter((p) => p.id !== file.id)
    if (role === "other") setPicked(rest)
    else if (rest.length < picked.length)
      setPicked(picked.map((p) => p.id === file.id ? { ...file, role } : p))
    else if (picked.length < 4) setPicked([...picked, { ...file, role }])
  }

  function submit() {
    if (!info || !edits || changed || busy) return
    run("正在保存本地快照…", async () => {
      const imported = await api.indexImport(info.session, board.revision, picked.map((p) => p.id))
      review(imported, {
        goal: searched,
        ranges: picked.map((p, i) => ({
          id: imported.ids[i], editable: p.role === "edit", start: p.line, end: p.end,
        })),
      })
    })
  }

  const status = busy ? "请等当前任务结束后再带入。"
    : changed ? "目标已变化，查找后将重新建议文件和用途。"
    : !edits ? "请至少选一份源码用于修改。"
    : "确认带入后，所选文件的完整快照将保存在本机资料库。"
  return (
    <div className="overlay">
      <div className={"modal index-modal" + (info ? " connected" : "")}
        role="dialog" aria-modal="true" aria-label="项目工作区">
        <div className="row index-heading">
          <FolderOpen />
          <h2>项目工作区</h2>
          {info && <b title={info.name}>{info.name}</b>}
          <div className="grow" />
          {info && (
            <>
              <button className="outline" onClick={() => open(false)} disabled={!!pending}>更换目录</button>
              <button className="outline" onClick={() => open(true)} disabled={!!pending}>
                <RefreshCw />重新索引
              </button>
              <button onClick={() => run("正在断开授权…", async () => {
                try {
                  await api.indexClose(info.session)
                } finally {
                  reset()
                }
              })} disabled={!!pending}><Unplug />断开授权</button>
            </>
          )}
          <button aria-label="关闭项目工作区" onClick={close} disabled={!!pending}><X /></button>
        </div>
        {info ? (
          <>
            <div className="row index-meta">
              <ShieldCheck />只读 · 内存索引 · 当前画布
              <span>已索引 {info.count} 份 · 跳过 {info.skipped} 项{info.limited && " · 已达上限"}</span>
              <span>文件变更后请重新索引</span>
            </div>
            <form className="row index-query" onSubmit={(e) => {
              e.preventDefault()
              run("正在查找…", () => search(info, query.trim()))
            }}>
              <Search />
              <input className="field" aria-label="查找项目源码" ref={input}
                type="search" placeholder="描述修改目标，或输入文件名、函数名和关键词"
                maxLength={500} value={query} disabled={!!pending}
                onChange={(e) => setQuery(e.target.value)} />
              <button className="primary" disabled={!!pending}>查找</button>
            </form>
            <div className="index-browser" inert={!!pending}>
              <div className="index-results">
                <div className="row spread">
                  <b>{searched ? "匹配结果" : "项目文件"}</b>
                  <small>{hits.length === 50 ? "前 50 份" : hits.length + " 份"}</small>
                </div>
                <div className="index-list" key={searched}>
                  {!hits.length && !pending && (
                    <p>{info.count ? "未匹配到文件，试试函数名或更短的关键词。" : "未找到可索引的源码，请更换目录。"}</p>
                  )}
                  {hits.map((h) => {
                    const choice = picked.find((p) => p.id === h.id)
                    return (
                      <button key={h.id} data-hit={h.path} aria-current={h.id === currentId}
                        onClick={() => move(choice ?? h)} title={h.path}>
                        <span className="row">
                          <b>{h.path}</b>
                          {choice && <em data-role={choice.role}>{labels[choice.role]}</em>}
                        </span>
                        <small>L{h.line} · {h.reason}</small>
                        <code>{h.excerpt}</code>
                      </button>
                    )
                  })}
                </div>
              </div>
              {detail && focus && detail.id === focus.id ? (
                <FileDetail
                  detail={detail}
                  focus={focus}
                  role={selected?.role ?? "other"}
                  full={!selected && picked.length >= 4}
                  change={(role) => useRole({ ...focus, path: detail.path }, role)}
                  locate={(position) => {
                    move(position)
                    if (selected) useRole({ ...position, path: detail.path }, selected.role)
                  }}
                  jump={(id, line) => move(line ? { id, line, end: line }
                    : picked.find((p) => p.id === id) ?? hits.find((h) => h.id === id) ?? { id, line: 1, end: 1 })}
                />
              ) : (
                <div className="index-placeholder">
                  <FileCode2 />{focus && !error ? "正在读取源码…" : "选择左侧文件查看源码和依赖"}
                </div>
              )}
            </div>
            <div className="row index-chosen">
              <b>已选 {picked.length} / 4</b>
              {!picked.length && <small>查找后自动建议修改和只读文件，也可在预览中指定用途。</small>}
              {picked.map((p) => (
                <div className="row" data-role={p.role} key={p.id}>
                  <button onClick={() => move(p)} title={p.path + " · L" + p.line}>
                    {labels[p.role]}<span>{p.path}</span>
                  </button>
                  <button onClick={() => useRole(p, "other")} aria-label={"移除 " + p.path}><X /></button>
                </div>
              ))}
            </div>
            <div className="row spread index-bottom">
              <p role="status" className={error ? "k-warning" : ""}>{pending || error || status}</p>
              <button className="primary" disabled={!!pending || !edits || changed || busy} onClick={submit}>
                带入 AI 改代码<ArrowRight />
              </button>
            </div>
          </>
        ) : (
          <div className="index-welcome">
            <h3>从项目目录查找相关源码</h3>
            <p>输入修改目标，查看匹配片段、函数和引用关系。核对后可带入最多 4 份源码，生成补丁供你审查。</p>
            <div>
              <b className="row"><ShieldCheck />只读目录，仅在内存建立索引</b>
              <p>授权仅限当前画布和本次应用。切换画布或退出即断开。确认带入后，所选文件的完整快照会保存在本机资料库。</p>
              <p>最多索引 600 份源码、共 8 MiB。建议选择具体的源码目录。</p>
            </div>
            <div className="row spread">
              <p role="status" className={error ? "k-warning" : ""}>{pending || error}</p>
              <button className="primary" autoFocus disabled={!!pending} onClick={() => open(false)}>
                <FolderOpen />选择项目目录
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  )
}

function FileDetail({
  detail, focus, role, full, change, locate, jump,
}: {
  detail: IndexDetail
  focus: Location
  role: Role
  full: boolean
  change: (role: Role) => void
  locate: (location: Location) => void
  jump: (id: number, line?: number) => void
}) {
  const lines = useMemo(() => detail.text.replace(/\r?\n$/, "").split(/\r?\n/), [detail])
  const symbol = detail.symbols.findIndex((s) => s.line === focus.line)
  return (
    <div className="index-preview">
      <div className="row">
        <FileCode2 />
        <b title={detail.path}>{detail.path}</b>
        <small>{full ? "已选满 4 份" : "文件用途"}</small>
        <select aria-label="文件用途" disabled={full} value={role} onChange={(e) => change(e.target.value as Role)}>
          <option value="other">不加入</option>
          <option value="edit">修改</option>
          <option value="reference">只读参考</option>
        </select>
      </div>
      <div className="row">
        <small>{detail.language} · {lines.length} 行</small>
        <select aria-label="定位函数或符号" value={symbol} disabled={!detail.symbols.length}
          onChange={(e) => {
            const s = detail.symbols[Number(e.target.value)]
            locate({ id: detail.id, line: s.line, end: Math.min(s.line + 11, s.end) })
          }}>
          <option value={-1} disabled>{detail.symbols.length ? "定位函数或符号" : "未识别到符号"}</option>
          {detail.symbols.map((s, i) => (
            <option key={i} value={i}>L{s.line} · {s.kind} {s.name}</option>
          ))}
        </select>
      </div>
      <SourceLines label={detail.path + " 源码预览"} lines={lines}
        className="index-source" start={focus.line} end={focus.end} highlight />
      <div className="index-links">
        <div>
          <b>直接依赖 · {detail.imports.length}</b>
          {detail.imports.map((d, i) => d.id ? (
            <button key={i} data-dependency={d.path} title={d.specifier + " · L" + d.line}
              onClick={() => jump(d.id!)}>{d.path}</button>
          ) : <span key={i} title="未在索引中解析">{d.specifier}</span>)}
        </div>
        <div>
          <b>被引用 · {detail.usedBy.length}</b>
          {detail.usedBy.map((d, i) => (
            <button key={i} data-used-by={d.path}
              onClick={() => jump(d.id, d.line)}>{d.path} · L{d.line}</button>
          ))}
        </div>
      </div>
    </div>
  )
}
