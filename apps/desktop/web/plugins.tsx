import { useEffect, useState } from "react"
import { ChevronDown, ImagePlus, Power, ScanSearch, Search } from "lucide-react"
import type { PluginRegistry, TaskMode, ToolDetails, ToolHit } from "../shared"
import "./plugins.css"
import { PortablePane } from "./portable"

const tabs = ["插件", "Skill", "迷你应用"] as const
type Props = {
  registry: PluginRegistry
  board: number
  boardName: string
  boardRevision: number
  busy: boolean
  configure: (id: string, enabled: boolean) => void
  open: (kind: "inspect" | "poster") => void
}

function ToolInfo({ hit }: { hit: ToolHit }) {
  const [details, setDetails] = useState<ToolDetails>()
  const [error, setError] = useState(false)
  const [loading, setLoading] = useState(false)
  async function toggle() {
    if (details) {
      setDetails(undefined)
      return
    }
    setError(false)
    setLoading(true)
    try {
      setDetails(await window.harness.toolDescribe(hit.binding))
    } catch {
      setError(true)
    } finally {
      setLoading(false)
    }
  }
  return (
    <div className="plugin-tool">
      <button onClick={toggle} disabled={loading} aria-expanded={!!details}>
        <strong>{hit.name}</strong>
        <div className="grow" />
        {details ? "收起说明" : "查看能力"}
        <ChevronDown size={15} />
      </button>
      {error && <p role="alert">工具状态已变化，请重新查找。</p>}
      {details && (
        <div className="plugin-doc">
          <p>{details.guide.split("\n").slice(2).join("\n").trim()}</p>
          <details>
            <summary>开发者信息（工具标识、参数格式与校验摘要）</summary>
            <code>{hit.binding.tool}</code>
            <div className="plugin-scopes">
              {details.permissions.map((scope) => (
                <code key={scope}>{scope}</code>
              ))}
            </div>
            <code>SHA-256 · {details.binding.package}</code>
            <pre>{JSON.stringify({ input: details.input, output: details.output }, null, 2)}</pre>
          </details>
        </div>
      )}
    </div>
  )
}

export function PluginCenter({
  registry,
  board,
  boardName,
  boardRevision,
  busy,
  configure,
  open,
}: Props) {
  const [tab, setTab] = useState(0)
  const [mode, setMode] = useState<TaskMode>("work")
  const [query, setQuery] = useState("")
  const [results, setResults] = useState<ToolHit[]>()
  const [error, setError] = useState(false)
  useEffect(() => {
    if (tab !== 2) return
    let current = true
    setResults(undefined)
    setError(false)
    const id = setTimeout(
      () => {
        window.harness
          .toolSearch(board, mode, query.trim())
          .then((hits) => {
            if (current) setResults(hits)
          })
          .catch(() => {
            if (current) setError(true)
          })
      },
      query.trim() ? 140 : 0,
    )
    return () => {
      current = false
      clearTimeout(id)
    }
  }, [board, boardRevision, query, mode, registry.revision, tab])
  return (
    <section className="apps plugin-center">
      <div className="extension-nav" role="tablist" aria-label="扩展分类">
        {tabs.map((label, index) => (
          <button key={label} id={"extension-tab-" + index} role="tab"
            aria-controls={"extension-panel-" + index} aria-selected={tab === index}
            tabIndex={tab === index ? 0 : -1} onClick={() => setTab(index)}
            onKeyDown={(event) => {
              const next = { ArrowLeft: (index + tabs.length - 1) % tabs.length, ArrowRight: (index + 1) % tabs.length, Home: 0, End: tabs.length - 1 }[event.key]
              if (next === undefined) return
              event.preventDefault()
              setTab(next)
              document.getElementById("extension-tab-" + next)?.focus()
            }}>
            {label}
          </button>
        ))}
      </div>
      <div role="tabpanel" id="extension-panel-0" aria-labelledby="extension-tab-0" hidden={tab !== 0}>
        {tab === 0 && <PortablePane board={board} boardName={boardName} section="plugins" />}
      </div>
      <div role="tabpanel" id="extension-panel-1" aria-labelledby="extension-tab-1" hidden={tab !== 1}>
        {tab === 1 && <PortablePane board={board} boardName={boardName} section="skills" />}
      </div>
      <div role="tabpanel" id="extension-panel-2" aria-labelledby="extension-tab-2" hidden={tab !== 2}>
        {tab === 2 && (
        <>
          <h2>迷你应用</h2>
          <p>开箱即用的本机迷你应用，可随时开启或关闭。关闭后，以前生成的文件仍保留在「我的文件」。</p>
          {registry.items.map(({ card, enabled }) => (
            <article key={card.id}>
              <div className="app-icon">
                {card.view.view === "poster" ? <ImagePlus size={26} /> : <ScanSearch size={26} />}
              </div>
              <div className="plugin-summary">
                <h3>
                  {card.name}
                  <small data-on={enabled}>{enabled ? "已启用" : "已停用"}</small>
                </h3>
                <p>{card.description}</p>
                <span>
                  {card.view.scope} · 本机安全运行 · v{card.version}
                </span>
              </div>
              <div className="plugin-actions">
                <button
                  className="outline"
                  aria-label={
                    card.view.view === "poster" ? (enabled ? "停用排版海报" : "启用排版海报") : undefined
                  }
                  disabled={busy}
                  onClick={() => configure(card.id, !enabled)}
                >
                  <Power size={15} />
                  {enabled ? "停用" : "启用"}
                </button>
                <button
                  className="primary"
                  disabled={busy || !enabled}
                  onClick={() => open(card.view.view === "poster" ? "poster" : "inspect")}
                >
                  {card.view.action}
                </button>
              </div>
            </article>
          ))}
          <div className="tool-filter">
            <h3>查找可用能力</h3>
            <div className="grow" />
            <div role="group" aria-label="迷你应用适用模式">
              {(["work", "coding"] as const).map((value) => (
                <button key={value} aria-pressed={mode === value} onClick={() => setMode(value)}>
                  {value === "work" ? "文档与整理" : "代码检查"}
                </button>
              ))}
            </div>
          </div>
          <div className="plugin-browser">
            <label>
              <Search size={17} />
              <input
                value={query}
                aria-label="查找工具"
                placeholder="输入用途，例如「查重」"
                maxLength={60}
                onChange={(e) => setQuery(e.target.value)}
              />
            </label>
            {error ? (
              <p role="alert">无法读取目录，请重新打开迷你应用。</p>
            ) : results?.length ? (
              results.map((hit) => <ToolInfo key={hit.binding.tool} hit={hit} />)
            ) : (
              <p role="status">
                {!results
                  ? "正在查找…"
                  : query.trim()
                    ? "没有匹配的已启用迷你应用"
                    : mode === "coding"
                      ? "代码检查暂无可用的迷你应用。"
                      : "当前没有已启用的迷你应用。"}
              </p>
            )}
          </div>
        </>
        )}
      </div>
    </section>
  )
}
