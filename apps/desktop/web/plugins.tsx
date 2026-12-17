import { useEffect, useState } from "react"
import { ChevronDown, HardDrive, ImagePlus, Power, ScanSearch, Search } from "lucide-react"
import type { ModelSource, ModelPack, PluginRegistry, TaskMode, ToolDetails, ToolHit } from "../shared"
import "./plugins.css"
import { PortablePane, FolderPane } from "./portable"
import type { Snapshot, InboxState } from "../shared"

type Props = {
  inbox: InboxState | null
  onImport: (snapshot: Snapshot) => void
  registry: PluginRegistry
  board: number
  boardName: string
  boardRevision: number
  modelsReady: boolean
  busy: boolean
  configure: (id: string, enabled: boolean) => void
  open: (kind: "inspect" | "poster") => void
  models: ModelPack
  modelBusy: boolean
  onModel: (action: ModelSource | "import") => Promise<boolean>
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
        <code>{hit.binding.tool}</code>
        <div className="grow" />
        {details ? "收起说明" : "查看能力"}
        <ChevronDown size={15} />
      </button>
      {error && <p role="alert">工具状态已变化，请重新查找。</p>}
      {details && (
        <div className="plugin-doc">
          <p>{details.guide.split("\n").slice(2).join("\n").trim()}</p>
          <div className="plugin-scopes">
            {details.permissions.map((scope) => (
              <code key={scope}>{scope}</code>
            ))}
          </div>
          <details>
            <summary>输入输出约束与包摘要</summary>
            <code>SHA-256 · {details.binding.package}</code>
            <pre>{JSON.stringify({ input: details.input, output: details.output }, null, 2)}</pre>
          </details>
        </div>
      )}
    </div>
  )
}

export function PluginCenter({
  inbox,
  onImport,
  registry,
  board,
  boardName,
  boardRevision,
  modelsReady,
  models,
  modelBusy,
  onModel,
  busy,
  configure,
  open,
}: Props) {
  const [action, setAction] = useState<ModelSource | "import">()
  const choose = async (value: ModelSource | "import") => {
    setAction(value)
    try {
      await onModel(value)
    } finally {
      setAction(undefined)
    }
  }
  const [tab, setTab] = useState<"tools" | "skills" | "folder">("tools")
  const [mode, setMode] = useState<TaskMode>("work")
  const [query, setQuery] = useState("")
  const [results, setResults] = useState<ToolHit[]>()
  const [error, setError] = useState(false)
  useEffect(() => {
    if (tab !== "tools") return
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
      <div className="extension-nav" role="group" aria-label="小应用分类">
        <button aria-pressed={tab === "tools"} onClick={() => setTab("tools")}>
          本机工具
        </button>
        <button aria-pressed={tab === "skills"} onClick={() => setTab("skills")}>
          个人技能库
        </button>
        <button aria-pressed={tab === "folder"} onClick={() => setTab("folder")}>
          文件夹连接
        </button>
      </div>
      {tab === "skills" ? (
        <PortablePane board={board} boardName={boardName} />
      ) : tab === "folder" ? (
        <FolderPane board={board} inbox={inbox} onImport={onImport} />
      ) : (
        <>
          <h2>本机小应用</h2>
          <p>按工作区管理插件。停用后，已经生成的报告仍可在资料空间查看。</p>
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
                  {card.view.scope} · {card.runtime === "wasm" ? "Wasm" : "声明式"} v{card.version}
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
            <h3>查找可用工具</h3>
            <div className="grow" />
            <div role="group" aria-label="工具适用模式">
              {(["work", "coding"] as const).map((value) => (
                <button key={value} aria-pressed={mode === value} onClick={() => setMode(value)}>
                  {value === "work" ? "Work" : "Coding"}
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
              <p role="alert">无法读取目录，请重新打开小应用。</p>
            ) : results?.length ? (
              results.map((hit) => <ToolInfo key={hit.binding.tool} hit={hit} />)
            ) : (
              <p role="status">
                {!results
                  ? "正在查找…"
                  : query.trim()
                    ? "没有匹配的已启用工具"
                    : mode === "coding"
                      ? "Coding 暂无已启用的插件工具。"
                      : "当前没有已启用的插件工具。"}
              </p>
            )}
          </div>
          <div className="tool-filter">
            <h3>离线模型</h3>
          </div>
          <article className="local-pack">
            <div className="app-icon">
              <HardDrive size={24} />
            </div>
            <div className="plugin-summary">
              <h3>
                Qwen 2.5 · 1.5B + 0.5B
                <small data-on={modelsReady}>
                  {models.blocked
                    ? "校验失败"
                    : modelsReady
                      ? models.source === "installed"
                        ? "使用导入包"
                        : "使用随附包"
                      : models.source === "off"
                        ? "已停用"
                        : "未安装"}
                </small>
              </h3>
              <p role="status">
                {action === "import"
                  ? "正在导入并校验文件，请稍候…"
                  : action
                    ? "正在更新模型配置…"
                    : modelBusy
                      ? "任务运行中，结束后可以切换模型包。"
                      : models.blocked
                        ? "文件未通过校验，已阻止本机推理。"
                        : modelsReady
                          ? "任务开始前校验组件，任务结束后释放进程。"
                          : "可从完整离线包的 resources/models 文件夹导入。"}
              </p>
              <span>仅本机推理 · 导入需约 1.65 GB 空间 · 停用保留文件</span>
            </div>
            <div className="plugin-actions">
              {action === "import" ? (
                <button className="outline" onClick={() => window.harness.cancelModelImport()}>
                  取消导入
                </button>
              ) : (
                <>
                  {modelsReady && (
                    <button
                      className="outline"
                      disabled={busy || modelBusy}
                      onClick={() => choose("off")}
                    >
                      停用模型
                    </button>
                  )}
                  {models.bundled && (!modelsReady || models.source !== "bundled") && (
                    <button
                      className="outline"
                      disabled={busy || modelBusy}
                      onClick={() => choose("bundled")}
                    >
                      启用随附包
                    </button>
                  )}
                  {models.installed
                    ? (!modelsReady || models.source !== "installed") && (
                        <button
                          className="primary"
                          disabled={busy || modelBusy}
                          onClick={() => choose("installed")}
                        >
                          启用导入包
                        </button>
                      )
                    : !models.bundled && (
                        <button
                          className="primary"
                          disabled={busy || modelBusy}
                          onClick={() => choose("import")}
                        >
                          导入模型包
                        </button>
                      )}
                </>
              )}
            </div>
          </article>
        </>
      )}
    </section>
  )
}
