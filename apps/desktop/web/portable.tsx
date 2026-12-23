import { useState, useRef, useEffect } from "react"
import {
  ShieldCheck,
  FileText,
  Upload,
  PackageOpen,
} from "lucide-react"
import type { Bundle, BundleRow, ImportReview } from "../shared"
import "./portable.css"

const api = window.harness
const origin = {
  codex: "根清单",
  legacy: "Codex 兼容清单",
  native: "Harness 清单",
  dsh: "DSH 静态内容",
  skill: "独立 Skill",
}
const title = (row: BundleRow) => row.slug + " · " + row.version
function useAction() {
  const [busy, setBusy] = useState(false),
    [error, show] = useState("")
  const run = async (fn: () => Promise<void>) => {
    if (busy) return
    setBusy(true)
    show("")
    try {
      await fn()
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e)
      show(message.replace(/^Error invoking remote method .*?: (?:Error: )?/, ""))
    } finally {
      setBusy(false)
    }
  }
  return {
    busy,
    run,
    warning: error && (
      <p role="alert" className="transfer-error">
        {error}
      </p>
    ),
  }
}
function Contents({ bundle: b, skillsOnly = false }: { bundle: Bundle; skillsOnly?: boolean }) {
  return (
    <div className="bundle-content">
      {!skillsOnly && <p>
        {origin[b.origin]} · {b.files.length} 份静态内容
      </p>}
      {b.files.filter(f => !skillsOnly || f.kind === "skill").map((f) => (
        <details key={f.path}>
          <summary>{f.path}</summary>
          {f.kind === "image" ? (
            <img
              alt={f.path}
              src={"data:image/" + (/\.png$/i.test(f.path) ? "png" : "jpeg") + ";base64," + f.body}
            />
          ) : (
            <pre>{f.body}</pre>
          )}
        </details>
      ))}
      {!skillsOnly && b.connections.length > 0 && <p>外部 MCP · 待配置，未连接</p>}
      <details>
        <summary>来源摘要</summary>
        <code>{b.source_hash}</code>
      </details>
    </div>
  )
}
export function PortablePane({ board, boardName, section, imported }: { board: number; boardName: string; section?: "plugins" | "skills"; imported?:()=>void }) {
  const { run, busy, warning } = useAction()
  const [rows, setRows] = useState<BundleRow[]>([])
  const [review, preview] = useState<ImportReview>()
  const [detail, show] = useState<{ id: number; bundle: Bundle; skills: boolean }>()
  const [notice, setNotice] = useState("")
  const plugins = rows.filter(r => r.origin !== "skill")
  const skills = rows.filter(r => r.skills > 0)
  const skillCount = skills.reduce((total, r) => total + r.skills, 0)
  const reviewCard = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (review) reviewCard.current?.scrollIntoView({ block: "start" })
  }, [review])
  useEffect(() => {
    void run(async () => setRows(await api.listBundles(board)))
  }, [board])
  useEffect(
    () => () => {
      if (review) void api.discardBundle(review.token)
    },
    [review],
  )
  function select(kind: "file" | "folder") {
    void run(async () => {
      setNotice("")
      show(undefined)
      preview(undefined)
      const item = await api.previewBundle(board, kind)
      if (item) preview(item)
    })
  }
  // List metadata only. Load a package's contents when the user expands its row.
  function row(r: BundleRow, section: "plugins" | "skills") {
    const isSkill = section === "skills"
    const expanded = detail?.id === r.id && detail.skills === isSkill
    const Icon = isSkill ? FileText : PackageOpen
    return (
      <li className="extension-card" key={r.id}>
        <div className="extension-heading">
          <span className="bundle-icon"><Icon size={20}/></span>
          <div className="grow">
            <h3>{title(r)}</h3>
            <p>
              {isSkill ? (
                <>{r.origin === "skill" ? "独立导入" : "插件附带"} · {r.skills} 个技能 · {r.enabled ? "已启用" : "已停用"}</>
              ) : (
                <>{r.files} 份文件 · {r.skills} 份说明{r.connections ? " · 含外部连接（暂未连接）" : ""}</>
              )}
            </p>
          </div>
          <button
            disabled={busy}
            className="outline"
            aria-expanded={expanded}
            onClick={() =>
              run(async () => {
                if (expanded) show(undefined)
                else show({ id: r.id, skills: isSkill, bundle: await api.readBundle(board, r.id, r.revision) })
              })
            }
          >
            {expanded ? "收起" : isSkill ? "查看技能" : "查看内容"}
          </button>
          {isSkill && (
            <button
              disabled={busy}
              className={r.enabled ? "outline" : "primary"}
              onClick={() =>
                run(async () => {
                  const result = await api.switchBundle(board, r.id, r.revision, !r.enabled)
                  if (result) {
                    setRows(result)
                    setNotice(r.enabled
                      ? "当前画布已停用。已复制到任务的文字保持不变。"
                      : "当前画布已启用。可在写作或编程任务中手动引用。")
                  }
                })
              }
            >
              {r.enabled ? "停用技能" : "启用技能"}
            </button>
          )}
        </div>
        {expanded && <Contents bundle={detail.bundle} skillsOnly={isSkill && r.origin !== "skill"} />}
      </li>
    )
  }
  return (
    <div className="bundle-pane">
      {warning}
      {notice && (
        <p className="transfer-note" role="status">
          {notice}
        </p>
      )}
      {review && (
        <div ref={reviewCard} className="extension-card review-card">
          <h3>
            <ShieldCheck size={18} />
            导入预览 · {review.bundle.slug} · {review.bundle.version}
          </h3>
          <Contents bundle={review.bundle} />
          <ul>
            {review.notes.map((n) => (
              <li key={n}>{n}</li>
            ))}
          </ul>
          <p>请检查正文和图片中的敏感信息。不会导入脚本、登录态或外部权限。</p>
          <div className="extension-actions">
            <button className="outline" disabled={busy} onClick={() => preview(undefined)}>
              取消预览
            </button>
            <button
              className="primary"
              disabled={busy || review.blocked}
              onClick={() =>
                run(async () => {
                  const result = await api.saveBundle(review.token)
                  if (result) {
                    preview(undefined)
                    setRows(result)
                    setNotice("导入成功。新版本默认停用，重复导入保留各画布原有设置。")
                    imported?.()
                  }
                })
              }
            >
              确认导入
            </button>
          </div>
        </div>
      )}
      {(!section || section === "plugins") && (
      <section className="bundle-group" aria-labelledby="plugin-list">
        <div className="extension-heading">
          <h2 id="plugin-list">个人导入库 · 插件</h2>
          <span className="bundle-count">{plugins.length}</span>
          <div className="grow" />
          <button className="outline" disabled={busy} onClick={() => select("folder")}>
            <Upload size={16} />导入插件目录
          </button>
        </div>
        <p>导入静态说明和素材供各画布查看。导入后仍需单独确认项目授权。</p>
        {plugins.length ? (
          <ul>{plugins.map(r => row(r, "plugins"))}</ul>
        ) : !busy && !warning && (
          <div className="extension-card bundle-empty">
            <span className="bundle-icon"><PackageOpen size={22}/></span>
            <div><h3>尚未导入插件</h3><p>可从本机文件夹导入插件包并预览内容。</p></div>
          </div>
        )}
      </section>
      )}
      {(!section || section === "skills") && (
      <section className="bundle-group" aria-labelledby="skill-list">
        <div className="extension-heading">
          <h2 id="skill-list">个人导入库 · Skill</h2>
          <span className="bundle-count">{skillCount}</span>
          <div className="grow" />
          <button className="outline" disabled={busy} onClick={() => select("file")}>
            <Upload size={16} />导入 Skill
          </button>
        </div>
        <p>此处启停只影响画布「{boardName}」，不改变项目授权。</p>
        {skills.length ? (
          <ul>{skills.map(r => row(r, "skills"))}</ul>
        ) : !busy && !warning && (
          <div className="extension-card bundle-empty">
            <span className="bundle-icon"><FileText size={22}/></span>
            <div><h3>尚未导入 Skill</h3><p>可导入独立的 Skill 文件，或在「插件」中导入附带 Skill 的插件包。</p></div>
          </div>
        )}
      </section>
      )}
    </div>
  )
}

export function SkillInsert({
  board,
  goal,
  insert,
}: {
  board: number
  goal: string
  insert: (s: string) => void
}) {
  const [rows, setRows] = useState<BundleRow[]>([])
  const [choice, select] = useState<{ row: BundleRow; bundle: Bundle }>()
  const [item, pick] = useState(0)
  const excerpt = useRef<HTMLTextAreaElement>(null)
  const [problem, alert] = useState("")
  const { busy, run, warning } = useAction()
  useEffect(() => {
    let live = true
    api
      .listBundles(board)
      .then((list) => {
        if (live) setRows(list.filter((r) => r.enabled))
      })
      .catch(() => {})
    return () => {
      live = false
    }
  }, [board])
  if (!rows.length) return null
  return (
    <details className="skill-insert">
      <summary>引用个人技能</summary>
      <select
        aria-label="选择技能包"
        disabled={busy}
        value={choice?.row.id ?? ""}
        onChange={(e) => {
          const row = rows.find((r) => r.id === Number(e.target.value))
          select(undefined)
          alert("")
          if (row)
            void run(async () => {
              const bundle = await api.readBundle(board, row.id, row.revision)
              select({ row, bundle })
              pick(bundle.files.findIndex((f) => f.kind === "skill"))
            })
        }}
      >
        <option value="">选择已启用的版本</option>
        {rows.map((r) => (
          <option key={r.id} value={r.id}>
            {title(r)}
          </option>
        ))}
      </select>
      {warning}
      {choice && (
        <>
          <select aria-label="选择技能说明" value={item} onChange={(e) => pick(Number(e.target.value))}>
            {choice.bundle.files.map(
              (f, i) =>
                f.kind === "skill" && (
                  <option key={i} value={i}>
                    {f.path}
                  </option>
                ),
            )}
          </select>
          <textarea
            readOnly
            aria-label="技能原文"
            className="field"
            ref={excerpt}
            value={choice.bundle.files[item].body}
          />
          <p>选中一段或插入全文。文字可编辑，提交时将作为任务目标的一部分。</p>
          {problem && <p className="transfer-error">{problem}</p>}
          <button
            type="button"
            className="outline"
            disabled={busy}
            onClick={() =>
              run(async () => {
                const { row } = choice
                const field = excerpt.current!
                const [from, to] = [field.selectionStart, field.selectionEnd]
                const verified = await api.useSkill(board, row.id, row.revision, item)
                if (verified.digest !== row.digest) throw Error("版本已变化，请重新打开任务。")
                const copy = (from !== to ? verified.text.slice(from, to) : verified.text).trim()
                const next = [goal.trim(), copy].filter(Boolean).join("\n")
                if (!copy || next.length > 500) {
                  alert("目标和说明合计最多 500 个字符，请在原文中选择更短的内容。")
                  return
                }
                insert(next)
                alert("")
                select(undefined)
              })
            }
          >
            插入到目标
          </button>
        </>
      )}
    </details>
  )
}

export { useInbox, watchText, ConnectFolder, FolderPane, type FolderImport } from "./folders"
