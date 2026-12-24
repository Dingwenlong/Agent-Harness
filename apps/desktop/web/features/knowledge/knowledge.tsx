import React, { useState, useEffect } from "react"
import { BookOpen, Check, FileText, Link2, Plus, Search, X } from "lucide-react"
import type { Asset, Atom, AtomKind, Board, Command, Snapshot } from "../../../shared/desktop"
import { clean } from "../canvas/board"
import "./knowledge.css"

export const types: Record<AtomKind, string> = {
  rule: "规则",
  term: "术语",
  metric: "指标",
  process: "流程",
  faq: "常见问题",
  action: "行动",
  capability: "能力",
}
export const states = {
  candidate: "待确认",
  active: "已生效",
  retired: "已停用",
  rejected: "未采用",
  superseded: "已替换",
}
const status = (a: Atom) => (a.state === "active" && !a.fresh ? "需复核" : states[a.state])
const available = (a: Atom) => a.state === "active" && a.fresh === 1
const label = (a: Atom) => a.name + " · v" + a.version
export type Editor = { source: number; previous?: Pick<Atom,"name"|"kind"|"id"|"source"|"body"|"aliases"|"quote"> & {requires?:number|null} }
type Save = (c: Command) => Promise<boolean>

export function AtomEditor({
  board,
  sources,
  atoms,
  editor,
  scope,
  message,
  save,
  close,
  busy,
}: {
  board?: Board
  sources: Asset[]
  atoms: Atom[]
  editor: Editor
  scope?:string
  message?:string
  save: Save
  close: () => void
  busy: boolean
}) {
  const old = editor.previous
  const [source, setSource] = useState(editor.source)
  const [name, setName] = useState(old?.name || "")
  const [kind, setKind] = useState<AtomKind>(old?.kind || "rule")
  const [aliases, setAliases] = useState(old?.aliases.join("，") || "")
  const [content, setContent] = useState(old?.body || "")
  const [text, setText] = useState("")
  const [quote, setQuote] = useState("")
  const [error, setError] = useState("")
  const parents = atoms.filter((a) => available(a) && !a.requires && a.id !== old?.id)
  const lostRule = old?.requires && !parents.some((a) => a.id === old.requires)
  const [parent, setParent] = useState(lostRule ? -1 : (old?.requires ?? 0))
  useEffect(() => {
    let active = true
    setText("")
    setQuote("")
    setError("")
    window.harness
      .read(source)
      .then((b) => {
        if (!active) return
        const raw = new TextDecoder()
          .decode(Uint8Array.from(atob(b), (c) => c.charCodeAt(0)))
          .replaceAll("\r\n", "\n")
        setText(raw)
        setQuote(
          old?.source === source && raw.includes(old.quote)
            ? old.quote
            : raw.length <= 2400
              ? raw.trim()
              : "",
        )
      })
      .catch(() => {
        if (active) setError("无法读取来源，请选择其他版本。")
      })
    return () => {
      active = false
    }
  }, [source])
  const aliasList = aliases
    .split(/[,，、\n]/)
    .map((a) => a.trim())
    .filter(Boolean)
  const valid =
    parent >= 0 &&
    !!name.trim() &&
    !!content.trim() &&
    !!quote &&
    quote.length <= 2400 &&
    !!sources.find((s) => s.id === source) &&
    aliasList.length <= 12
  return (
    <div className="overlay">
      <form
        className="modal k-editor"
        role="dialog"
        aria-label="提炼知识"
        onSubmit={async (e) => {
          e.preventDefault()
          if (!valid || busy) return
          if (
            await save({
              op: "propose",
              board: board?.id??0,
              draft: {
                name: name.trim(),
                kind,
                aliases: aliasList,
                source,
                quote,
                body: content.trim(),
                previous: old?.id ?? null,
                requires: parent || null,
              },
            })
          )
            close()
        }}
      >
        <div className="row spread">
          <h2>{old ? "修订知识" : "从资料提炼知识"}</h2>
          <button type="button" aria-label="关闭编辑" onClick={close}>
            <X />
          </button>
        </div>
        <p className="k-desc">适用于「{scope??board?.name}」。一条知识回答一个问题，写清适用条件和例外。</p>
        <div className="k-columns">
          <div>
            <label>
              来源版本
              <select
                aria-label="来源版本"
                className="field"
                value={source}
                onChange={(e) => setSource(+e.target.value)}
              >
                {sources.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.name} · v{s.version}
                  </option>
                ))}
              </select>
            </label>
            <label>
              来源正文
              <textarea
                className="field k-text"
                aria-label="来源正文"
                readOnly
                value={text}
                onSelect={(e) => {
                  const el = e.currentTarget
                  const selection = el.value.slice(el.selectionStart, el.selectionEnd).trim()
                  if (selection) setQuote(selection)
                }}
              />
            </label>
            <p className="k-desc">{error || "在正文中选中一段作为出处。短文默认引用全文。"}</p>
            <div className="row spread">
              <b>原文依据 · {quote.length} 字</b>
              <button
                className="link"
                type="button"
                disabled={!quote || quote.length > 2400}
                onClick={() => setContent(quote)}
              >
                填入知识正文
              </button>
            </div>
            <blockquote>
              {quote.length > 2400 ? "请选择 2400 字以内的连续原文。" : quote || "请在上方选择一段原文"}
            </blockquote>
          </div>
          <div>
            <div className="k-title">
              <label>
                知识名称
                <input
                  aria-label="知识名称"
                  className="field"
                  placeholder="例如，旧接口参数兼容规则"
                  autoFocus={!old}
                  value={name}
                  disabled={!!old && !scope}
                  maxLength={80}
                  onChange={(e) => setName(e.target.value)}
                />
              </label>
              <label>
                类型
                <select
                  className="field"
                  aria-label="知识类型"
                  value={kind}
                  onChange={(e) => setKind(e.target.value as AtomKind)}
                >
                  {(Object.keys(types) as AtomKind[]).map((k) => (
                    <option value={k} key={k}>
                      {types[k]}
                    </option>
                  ))}
                </select>
              </label>
            </div>
            <label>
              别名
              <input
                aria-label="别名"
                placeholder="用逗号分隔，最多 12 个"
                className="field"
                value={aliases}
                maxLength={420}
                onChange={(e) => setAliases(e.target.value)}
              />
            </label>
            <label>
              知识正文
              <textarea
                className="field k-body"
                aria-label="知识正文"
                maxLength={2400}
                value={content}
                placeholder="写出可独立理解的结论。保留必要的条件与例外。"
                onChange={(e) => setContent(e.target.value)}
              />
            </label>
            {!scope&&<label>
              必须同时引用的知识
              <select
                aria-label="关联约束"
                className="field"
                value={parent}
                onChange={(e) => setParent(+e.target.value)}
              >
                {lostRule && (
                  <option value={-1} disabled>
                    请重新核对关联约束
                  </option>
                )}
                <option value={0}>无关联约束</option>
                {parents.map((a) => (
                  <option key={a.id} value={a.id}>
                    {label(a)}
                  </option>
                ))}
              </select>
            </label>}
            {lostRule && <p className="k-warning">旧约束已失效，请核对是否需要选择替代版本。</p>}
          </div>
        </div>
        {message&&<p className="k-warning" role="alert">{message}</p>}
        <div className="row bottom">
          <small>候选经你确认后才可用于{scope?"本机任务":"简报"}</small>
          <div className="grow" />
          <button type="button" className="outline" onClick={close}>
            取消
          </button>
          <button className="primary" disabled={busy || !valid}>
            保存候选
          </button>
        </div>
      </form>
    </div>
  )
}

export function Knowledge({
  target,
  board,
  state,
  sources,
  edit,
  open,
  save,
  use,
  busy,
}: {
  board: Board
  state: Snapshot
  sources: Asset[]
  target?: { id:number }
  edit: (e: Editor) => void
  open: (a: Asset) => void
  save: Save
  use: (a: Atom) => void
  busy: boolean
}) {
  const [filter, setFilter] = useState("当前")
  const [query, setQuery] = useState("")
  const atoms = state.atoms.filter((a) => a.board === board.id)
  useEffect(()=>{
    if (!target) return
    const chosen=atoms.find(a=>a.id===target.id)
    if (!chosen) return
    setFilter(["active","candidate"].includes(chosen.state) ? "当前" : "历史")
    setQuery("")
    const frame=requestAnimationFrame(()=>{
      const card=document.getElementById("knowledge-"+target.id)
      card?.focus({preventScroll:true})
      card?.scrollIntoView({block:"center"})
    })
    return ()=>cancelAnimationFrame(frame)
  },[target])
  const tabs = ["当前", "待确认", "已生效", "需复核", "历史"]
  const shown = atoms.filter((a) => {
    const live = ["active", "candidate"].includes(a.state)
    return (
      (filter === "当前" ? live : filter === "历史" ? !live : filter === status(a)) &&
      [a.name, ...a.aliases, a.body, types[a.kind]].some((s) =>
        s.toLowerCase().includes(query.trim().toLowerCase()),
      )
    )
  })
  function start(source: number, previous?: Atom) {
    setFilter("当前")
    setQuery("")
    edit({ source, previous })
  }
  return (
    <section className="k-page">
      <div className="row spread">
        <div>
          <h2>{board.name}</h2>
          <p className="k-desc">
            当前画布有 {atoms.filter(available).length} 条可引用知识，
            {atoms.filter((a) => a.state === "candidate").length} 条待确认。
          </p>
        </div>
        <button className="primary" disabled={!sources.length} onClick={() => start(sources[0].id)}>
          <Plus size={16} />
          提炼知识
        </button>
      </div>
      <div className="row spread k-filters">
        <div className="filters">
          {tabs.map((t) => (
            <button key={t} className={t === filter ? "active" : ""} onClick={() => setFilter(t)}>
              {t}
            </button>
          ))}
        </div>
        <label className="search">
          <Search size={16} />
          <input
            placeholder="搜索名称、别名和正文"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </label>
      </div>
      {!shown.length && (
        <div className="empty">
          <BookOpen size={30} />
          <h2>{atoms.length ? "没有符合条件的知识" : "让项目规则可以重复使用"}</h2>
          <p>
            {atoms.length
              ? "更换筛选条件或搜索词。"
              : "从笔记、文本资料或已验收的简报中提炼一条规则，确认后可在此画布复用。"}
          </p>
          {!atoms.length && !!sources.length && (
            <button className="outline" onClick={() => start(sources[0].id)}>
              选择来源资料
            </button>
          )}
        </div>
      )}
      {shown.map((a) => {
        const source = state.assets.find((s) => s.id === a.source)!
        const latest = sources.find((s) => s.series === source.series)
        const parent = atoms.find((p) => p.id === a.requires)
        const prior = atoms.find((p) => p.id === a.previous)
        const rejected = state.jobs.filter(
          (j) => j.state === "rejected" && j.atoms.includes(a.id),
        ).length
        const review = (decision: "approve" | "reject" | "retire") =>
          save({ op: "review_atom", id: a.id, board: board.id, decision })
        return (
          <article className="k-card" tabIndex={-1} id={"knowledge-"+a.id} key={a.id}>
            <div className="row">
              <span className="k-kind">{types[a.kind]}</span>
              <h3>{a.name}</h3>
              <small>v{a.version}</small>
              <div className="grow" />
              <span
                className={
                  "k-state " +
                  (available(a)
                    ? "green"
                    : a.state === "candidate" || a.state === "active"
                      ? "amber"
                      : "")
                }
              >
                {status(a)}
              </span>
            </div>
            {a.aliases.length > 0 && <p className="k-desc">别名 · {a.aliases.join("、")}</p>}
            <p className="k-copy">{a.body}</p>
            {parent && (
              <p className="k-parent">
                <Link2 size={14} />
                需同时引用「{label(parent)}」
              </p>
            )}
            {!a.fresh && (a.state === "active" || a.state === "candidate") && (
              <p className="k-warning">
                来源或约束已变化。
                {a.state === "active" ? "请修订后重新确认。" : "请放弃此候选，按新版本重新提炼。"}
              </p>
            )}
            {prior && a.state === "candidate" && (
              <details>
                <summary>查看修订前的 v{prior.version}</summary>
                <blockquote>{prior.body}</blockquote>
              </details>
            )}
            {a.state === "candidate" ? (
              <blockquote>{a.quote}</blockquote>
            ) : (
              <details>
                <summary>查看原文依据</summary>
                <blockquote>{a.quote}</blockquote>
              </details>
            )}
            {rejected > 0 && (
              <p className="k-desc">
                有 {rejected} 份引用此版本的简报未被采用。请结合任务判断是否需要修订。
              </p>
            )}
            <div className="row k-footer">
              <button className="link k-source" onClick={() => open(source)}>
                <FileText size={14} />
                <span>
                  {clean(source)} · v{source.version}
                </span>
              </button>
              <small>被引用 {a.uses} 次</small>
              <div className="grow" />
              {a.state === "candidate" && (
                <>
                  <button className="link" disabled={busy} onClick={() => review("reject")}>
                    放弃候选
                  </button>
                  <button
                    className="primary"
                    disabled={busy || !a.fresh}
                    onClick={() => review("approve")}
                  >
                    <Check size={15} />
                    确认生效
                  </button>
                </>
              )}
              {a.state === "active" && (
                <>
                  <button className="link" disabled={busy} onClick={() => review("retire")}>
                    停用
                  </button>
                  <button
                    className="outline"
                    disabled={
                      !latest ||
                      atoms.some((other) => other.previous === a.id && other.state === "candidate")
                    }
                    onClick={() => latest && start(latest.id, a)}
                  >
                    修订
                  </button>
                  {available(a) && (
                    <button className="primary" onClick={() => use(a)}>
                      用于简报
                    </button>
                  )}
                </>
              )}
            </div>
          </article>
        )
      })}
    </section>
  )
}

export function KnowledgePicker({
  atoms,
  ids,
  setIds,
  title,
  selected,
}: {
  atoms: Atom[]
  ids: number[]
  setIds: (ids: number[]) => void
  title: string
  selected: Asset[]
}) {
  const current = atoms.filter(available)
  if (!current.length) return null
  const matches = (a: Atom) =>
    selected.some((s) => s.id === a.source) ||
    [a.name, ...a.aliases].some((t) => title.toLowerCase().includes(t.toLowerCase()))
  const score = (a: Atom) => (ids.includes(a.id) ? 2 : matches(a) ? 1 : 0)
  const ordered = current.sort((a, b) => score(b) - score(a))
  return (
    <details className="k-chooser" open={!!ids.length || ordered.some(matches)}>
      <summary>
        引用已确认知识 · {ids.length} / {current.length}
      </summary>
      <div>
        {ordered.map((a) => {
          const parent = atoms.find((p) => p.id === a.requires)
          return (
            <label key={a.id} title={a.body}>
              <input
                type="checkbox"
                checked={ids.includes(a.id)}
                onChange={(e) =>
                  setIds(e.target.checked ? [...ids, a.id] : ids.filter((id) => id !== a.id))
                }
              />
              <span>
                {label(a)}
                {matches(a) && <small> 推荐</small>}
                {parent && <small>需同时引用「{label(parent)}」</small>}
              </span>
            </label>
          )
        })}
      </div>
    </details>
  )
}

export function Citations({
  job,
  atoms,
  open,
}: {
  job: Snapshot["jobs"][number]
  atoms: Atom[]
  open: (id: number) => void
}) {
  if (!job.atoms.length) return null
  return (
    <div className="chips">
      知识依据{" "}
      {job.atoms.map((id) => {
        const atom = atoms.find((a) => a.id === id)!
        return (
          <button key={id} title={"查看原文 · " + atom.body} onClick={() => open(atom.source)}>
            {label(atom)}
            {!available(atom) && " · 历史依据"}
          </button>
        )
      })}
    </div>
  )
}
