import React, { useCallback, useEffect, useRef, useState } from "react"
import { createRoot } from "react-dom/client"
import {
  BookOpen,
  Layers3,
  FolderOpen,
  ClipboardCheck,
  Plus,
  ArrowUpRight,
  PencilLine,
  X,
  Star,
  Search,
  Check,
  Download,
  FileText,
  ListChecks,
  Files,
  ScanSearch,
  ImagePlus,
  Sparkles,
  ChevronRight,
  Clock3,
  CheckCircle2,
} from "lucide-react"
import { Canvas, CardFace, Picture, isImage, format, size, fitScene, clean } from "./board"
import type {
  Command,
  Scene,
  Job,
  Kind,
  Asset,
  Snapshot,
  Atom,
  ChiefRun,
  Board,
  TaskMode,
  WorkSurface,
  ModeDraft,
  IndexInfo,
} from "../shared"
import { ModelDialog, RunCard, RunDetails, isActive, stage } from "./writing"
import "./style.css"
import { SettingsPage } from "./settings"
import { useAppearance } from "./appearancePanel"
import { ProjectDesk, type StudioEntry } from "./projectDesk"
import { PlanDialog } from "./planDialog"
import type { PlanOffer, PlanSelection } from "../workPlan"
import { PluginCenter, type PluginTab } from "./plugins"
import { useInbox } from "./portable"
import { mergeProgress } from "./progress"
import { ProjectIndex } from "./projectIndex"
import type { ProjectSeed } from "./codeSource"
import {
  ModeSwitch,
  ModeComposer,
  ModeJob,
  ModeEvidence,
  ModeDecisions,
  PatchViewer,
  TaskPreview,
  modeStatus,
  type ModeDecision,
  type Prepared,
} from "./taskModes"
import { AtomEditor, Knowledge, KnowledgePicker, Citations, type Editor } from "./knowledge"

const api = window.harness
import { invalidRoundJobs, roundTitle, type RoundRequest } from "../rounds"
import { Home, Rail, TaskDetail, Sheet, blank, labels, Mark, taskRows, type Intent, type Draft, type Page } from "./centaurus"

import { DesktopFrame, RailSplitter } from "./shell"
import { WorkspaceSearch, type ProjectNavigation, type SearchHit } from "./workspaceEntries"

const modes: Record<Kind, string> = {
  brief: "资料简报",
  poster: "排版海报",
  todo: "新建待办",
  inspect: "资料检查",
}
const icons = { brief: FileText, poster: ImagePlus, todo: ListChecks, inspect: ScanSearch }
const displayDate = (ms: number) =>
  new Date(ms).toLocaleString("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  })
const textFile = (a: Asset) => a.mime.startsWith("text/") || a.mime === "application/json"
const isRaster = (a: Asset) => ["image/png", "image/jpeg", "image/webp"].includes(a.mime)
const errText = (e: unknown) => String(e).split("Error: ").at(-1) || "操作失败"
function Chief({
  state,
  board,
  taskMode,
  setTaskMode,
  setDefault,
  swap,
  preview,
  launch,
  project,
  openProject,
  available,
  working,
  atoms,
  ids,
  setIds,
  selected,
  items,
  inspect,
  pending,
  run,
  mode,
  setMode,
  openTasks,
  clear,
  busy,
}: {
  state: Snapshot
  board: Board
  taskMode: TaskMode
  setTaskMode: (mode: TaskMode) => void
  setDefault: () => void
  swap: () => void
  preview: (draft: ModeDraft) => void
  launch: () => void
  project?: IndexInfo
  openProject: () => void
  available: boolean
  working?: ChiefRun
  atoms: Atom[]
  ids: number[]
  setIds: (ids: number[]) => void
  selected: Asset[]
  items: Job[]
  inspect: boolean
  pending: number
  run: (k: Kind, t: string, after?: number) => Promise<boolean>
  mode: Kind
  setMode: (k: Kind) => void
  openTasks: () => void
  clear: () => void
  busy: boolean
}) {
  const [title, setTitle] = useState("")
  const [after, setAfter] = useState(0)
  const [covering, setCovering] = useState(false)
  const supported =
    Array.isArray(state.mode_tasks) && ["work", "coding"].includes(board.default_task_mode)
  const work = !supported || taskMode === "work"
  const launchLabel = working
    ? working.coding ? "查看编程任务" : "查看写作任务"
    : work ? "多模型写作" : "AI 改代码"
  const selectedModeOutput = selected.some((a) => state.mode_tasks?.some((t) => t.output === a.id))
  const cover = selected.find(isRaster)
  const poster = state.plugins.items.some(({ card, enabled }) => card.id === "poster" && enabled)
  const tooLarge = mode === "poster" && cover && cover.size > 5 * 1024 * 1024
  const hint = {
    brief: "按选中版本提取文本摘录，附上图片和文件清单。",
    poster: tooLarge
      ? "封面超过 5 MB，请换一张较小的图片。"
      : cover
        ? "使用选区内首张照片作为封面。SVG 将包含原图、元数据和素材名称。"
        : "生成 800 × 500 的潮汐主题海报。选入 PNG、JPG 或 WebP 可使用照片作封面。",
    todo: "创建一条待办，可关联前置任务和选中的资料。",
    inspect: "检查所选资料的版本、大小和重复内容。只读取元数据。",
  }
  const missing =
    mode === "brief" &&
    ids.some((id) => {
      const a = atoms.find((k) => k.id === id)
      return !a || !a.fresh || a.state !== "active" || (a.requires && !ids.includes(a.requires))
    })
  const disabled =
    busy ||
    selectedModeOutput ||
    tooLarge ||
    missing ||
    (mode === "brief" && ids.length > 16) ||
    (!selected.length && mode !== "todo" && !(mode === "brief" && ids.length)) ||
    selected.length > 32 ||
    (mode === "todo" && !title.trim()) ||
    (mode === "inspect" && !inspect) ||
    (mode === "poster" && !poster)
  const defaultTitle =
    mode === "poster"
      ? cover
        ? Array.from(clean(cover)).slice(0, 12).join("") || "照片海报"
        : "海岸系列"
      : mode === "todo"
        ? "输入待办事项"
        : modes[mode]
  return (
    <aside className="chief">
      <div className="chief-heading">
        <i>
          <Sparkles size={19} />
        </i>
        <h2>AI 管家</h2>
        <small>{available ? "本机双模型" : "本机工具"}</small>
      </div>
      {supported && (
        <ModeSwitch
          mode={taskMode}
          board={board}
          busy={busy}
          pin={setDefault}
          change={(m) => {
            if (m !== taskMode) {
              setTaskMode(m)
              setAfter(0)
              setIds([])
            }
          }}
        />
      )}
      <div className="chief-body">
        {!work && (
          <button className="index-launch" aria-label="项目工作区" onClick={openProject} disabled={busy}>
            <FolderOpen size={18} />
            <span>
              <b>项目工作区</b>
              <small>{project ? project.name + " · " + project.count + " 份源码" : "查找源码、函数和依赖"}</small>
            </span>
            <ChevronRight size={16} />
          </button>
        )}
        <div className="row spread">
          <h3>
            本次选区 <em>{selected.length}</em>
          </h3>
          {selected.length > 0 && (
            <button className="link" onClick={clear}>
              清空
            </button>
          )}
        </div>
        <div className="picked">
          {!selected.length ? (
            <span>
              点选或框选画布上的资料
              <br />
              按住 Shift 可多选
            </span>
          ) : (
            selected.map((a) => (
              <div className="pick" key={a.id}>
                <div>{isImage(a) ? <Picture asset={a} /> : <FileText size={16} />}</div>
                <span>{clean(a)}</span>
                <small>v{a.version}</small>
              </div>
            ))
          )}
        </div>
        <button
          className="ai-launch"
          aria-label={launchLabel}
          onClick={launch}
          disabled={busy || (!working && (!available || (work && selectedModeOutput)))}
        >
          <Sparkles size={17} />
          {working ? (working.coding ? "编程中 · " : "写作中 · ") + stage(working) : launchLabel}
          <div className="grow" />
          <small>
            {working ? "查看任务" : !available ? "未安装模型" : work ? "本机运行" : "单行 / 多文件"}
          </small>
        </button>
        {work && (
          <>
            <h3>交给管家</h3>
            <div className="actions">
              {(Object.keys(modes) as Kind[])
                .filter((k) => (inspect || k !== "inspect") && (poster || k !== "poster"))
                .map((k) => {
                  const Icon = icons[k]
                  return (
                    <button
                      className={!covering && mode === k ? "active" : ""}
                      key={k}
                      onClick={() => {
                        setCovering(false)
                        setMode(k)
                        setTitle("")
                        setAfter(0)
                      }}
                    >
                      <Icon size={17} />
                      {modes[k]}
                    </button>
                  )
                })}
              {supported && (
                <button className={covering ? "active" : ""} onClick={() => setCovering(true)}>
                  <Files size={17} />
                  覆盖报告
                </button>
              )}
            </div>
          </>
        )}
        {supported && (!work || covering) ? (
          <ModeComposer
            key={taskMode}
            taskMode={taskMode}
            board={board}
            title={title}
            setTitle={setTitle}
            selected={selected}
            swap={swap}
            tasks={state.mode_tasks}
            assets={state.assets}
            atoms={atoms}
            ids={ids}
            setIds={setIds}
            busy={busy}
            preview={preview}
          />
        ) : (
          <>
            <p className="hint">
              {selectedModeOutput
                ? "请先清空选区，再从覆盖报告或开发任务中引用已验收的前置成果。"
                : selected.length > 32
                  ? "每次最多处理 32 份资料，请缩小选区。"
                  : mode === "brief" && atoms.some((a) => a.state === "active" && a.fresh)
                    ? "可引用知识，也可同时摘录选中资料。"
                    : hint[mode]}
            </p>
            <form
              onSubmit={async (e) => {
                e.preventDefault()
                if (
                  !disabled &&
                  (await run(
                    mode,
                    title.trim() || defaultTitle,
                    mode === "todo" && after ? after : undefined,
                  ))
                ) {
                  setTitle("")
                  setAfter(0)
                }
              }}
            >
              <input
                className="field"
                placeholder={defaultTitle}
                aria-label="任务标题"
                value={title}
                maxLength={mode === "poster" ? 12 : 90}
                onChange={(e) => setTitle(e.target.value)}
              />
              {mode === "brief" && (
                <KnowledgePicker
                  atoms={atoms}
                  ids={ids}
                  setIds={setIds}
                  title={title}
                  selected={selected}
                />
              )}
              {mode === "brief" && (missing || ids.length > 16) && (
                <p className="k-warning">
                  {missing ? "请同时勾选所需约束，或取消该项。" : "最多引用 16 条知识。"}
                </p>
              )}
              {mode === "todo" && (
                <select
                  aria-label="前置任务"
                  className="field"
                  value={after}
                  onChange={(e) => setAfter(+e.target.value)}
                >
                  <option value={0}>无前置任务</option>
                  {items
                    .filter((t) => t.state === "pending")
                    .map((t) => (
                      <option key={t.id} value={t.id}>
                        {t.title}
                      </option>
                    ))}
                </select>
              )}
              <button className="primary wide" disabled={disabled}>
                {mode === "todo"
                  ? "创建待办"
                  : mode === "inspect"
                    ? "开始检查"
                    : "生成" + modes[mode]}{" "}
                <ArrowUpRight size={17} />
              </button>
            </form>
          </>
        )}
        <p className="local-tip">仅在本机处理，不调用云端模型。</p>
      </div>
      <button onClick={openTasks} className="task-link">
        <ClipboardCheck size={17} />
        等我处理 <strong>{pending}</strong>
        <ChevronRight size={16} />
      </button>
    </aside>
  )
}

function Studio({entry,leave,appearance,projects}:{
  projects:ProjectNavigation
  entry:StudioEntry;leave:(plan?:string)=>void;appearance:ReturnType<typeof useAppearance>
}) {
  const [data, update] = useState<Snapshot>()
  const [view, setView] = useState<Page>(entry.page)
  const [pluginTab, setPluginTab] = useState<PluginTab>("tools")
  const [knowledgeTarget, focusKnowledge] = useState<{ id:number }>()
  const [settings, setSettings] = useState<"main" | "personal">()
  const currentPage = settings ? "settings" : view
  const [personalView, setPersonalView] = useState<WorkSurface>()
  const [savedCopy, setSavedCopy] = useState<number>()
  const [proposal, setProposal] = useState<PlanOffer>()
  const [reviewPlan, setReviewPlan] = useState(false)
  const [planNote, setPlanNote] = useState("")
  const [stepHint,setStepHint]=useState<{key:string;text:string}>()
  const [roundNote,setRoundNote]=useState<{key:string;text:string}>()
  const [searching, setSearching] = useState(false)
  const [detailKey, setDetailKey] = useState(entry.detail??"")
  const [drafts, setDrafts] = useState<Record<string, Draft>>({})
  const [confirmation, confirm] = useState<"todo" | "brief">()
  const [active, setActive] = useState(() => entry.board??Number(localStorage.getItem("board")))
  const [selected, select] = useState<number[]>([])
  const [preview, show] = useState<Asset>()
  const [body, setBody] = useState("")
  const [filter, filterBy] = useState("全部")
  const [status, filterJobs] = useState("全部")
  const [mode, setMode] = useState<Kind>("brief")
  const [modeOverride, setModeOverride] = useState<TaskMode>()
  const [taskFilter, setTaskFilter] = useState("all")
  const [prepared, prepare] = useState<Prepared>()
  const [editor, setEditor] = useState<Editor>()
  const [modelDialog, setModelDialog] = useState<{ mode: TaskMode; seed?: ProjectSeed; goal?: string; inputs?: number[] }>()
  const [project, setProject] = useState<IndexInfo>()
  const [showProject, setShowProject] = useState(false)
  const [revealCode,setRevealCode]=useState<Extract<SearchHit,{type:"code"}>>()
  const [revealInbox,setRevealInbox]=useState<Extract<SearchHit,{type:"inbox"}>>()
  useEffect(()=>api.onIndexClosed(session=>{
    setProject(current=>current?.session===session?undefined:current)
    setRevealCode(current=>current?.session===session?undefined:current)
  }),[])
  const [cited, setCited] = useState<number[]>([])
  useEffect(() => {
    if (
      data &&
      cited.some((id) => !data.atoms.some((a) => a.id === id && a.fresh && a.state === "active"))
    ) {
      setCited([])
      notify("知识版本已变化，请重新选择依据。")
    }
  }, [cited, data])
  const [toast, notify] = useState("")
  const [busy, setBusy] = useState(false)
  const [query, search] = useState("")
  const [hits, setHits] = useState<number[]>([])
  const [undoStack, setUndo] = useState<Scene[]>([])
  const [redoStack, setRedo] = useState<Scene[]>([])
  const [dialog, edit] = useState<"new" | "rename" | "note" | "version">()
  const [name, setName] = useState("")
  const [note, setNote] = useState("")
  const [previous, setPrevious] = useState<number>()
  const commit = async (cmd: Command) => {
    const res = await api.command(cmd)
    update(res)
    return res
  }
  const msg = useCallback((e: unknown) => notify(errText(e)), [])
  useEffect(() => {
    commit({ op: "state" }).then(snapshot=>{
      if(entry.atomId)focusKnowledge({id:entry.atomId})
      if(entry.assetId)show(snapshot.assets.find(a=>a.id===entry.assetId))
      if(!entry.saved?.asset)return
      const asset=snapshot.assets.find(a=>a.id===entry.saved!.asset&&a.origin==="import"&&a.mime==="text/plain")
      if(!asset)return
      setSavedCopy(asset.id)
      if(entry.saved.offer?.asset===asset.id){
        setProposal(entry.saved.offer)
        setReviewPlan(true)
      }else show(asset)
    }).catch(msg)
  }, [])
  useEffect(() => {
    if (!toast) return
    const t = setTimeout(() => notify(""), 3600)
    return () => clearTimeout(t)
  }, [toast])
  useEffect(() => {
    let valid = true
    setBody("")
    if (preview && textFile(preview))
      api
        .read(preview.id)
        .then((b) => {
          if (valid)
            setBody(new TextDecoder().decode(Uint8Array.from(atob(b), (c) => c.charCodeAt(0))))
        })
        .catch(msg)
    return () => {
      valid = false
    }
  }, [preview])
  useEffect(() => {
    if (!query.trim()) return
    let valid = true
    const t = setTimeout(
      () =>
        api
          .find(query.trim())
          .then((r) => {
            if (valid) setHits(r)
          })
          .catch(msg),
      125,
    )
    return () => {
      valid = false
      clearTimeout(t)
    }
  }, [query, data?.assets.length])
  const state = data
  const board = data?.boards.find((b) => b.id === active) ?? data?.boards[0]
  const locking = useRef(false)
  const inbox = useInbox(board?.id)
  useEffect(()=>{
    if(!revealInbox)return
    if(inbox?.session===revealInbox.session&&inbox.revision===revealInbox.revision&&!inbox.changed){
      const target=Array.from(document.querySelectorAll<HTMLElement>(".inbox-row"))
        .find(row=>row.dataset.file===revealInbox.id)
      target?.focus()
      target?.scrollIntoView({block:"nearest"})
    }
    setRevealInbox(undefined)
  },[inbox,revealInbox])
  const working = data?.runs.find(isActive)
  const latestDelivery = useRef<string | undefined>(undefined)
  useEffect(() => {
    if (!working) return
    let active = true,
      pending = false
    let known: string | undefined
    const timer = setInterval(async () => {
      if (locking.current || pending) return
      pending = true
      try {
        const delta = await api.progress(working.task.key, known)
        if (!active || locking.current) return
        if (delta.run && delta.run.task.key !== working.task.key) throw Error("任务进度不匹配")
        known = delta.revision
        if (delta.run) update((previous) => mergeProgress(previous, working, delta))
      } catch (e) {
        if (!active || locking.current) return
        // A missing task or broken cursor invalidates the local projection.
        known = undefined
        try {
          const fresh = await api.command({ op: "state" })
          if (active && !locking.current) update(fresh)
        } catch {
          if (active) msg(e)
        }
      } finally {
        pending = false
      }
    }, 900)
    return () => {
      active = false
      clearInterval(timer)
    }
  }, [working?.task.key, working?.state, msg])
  useEffect(() => {
    if (!data) return
    if (latestDelivery.current) {
      const done = data.runs.find((r) => r.task.key === latestDelivery.current)
      if (done && !isActive(done)) {
        if (done.placed && done.task.board === board?.id) {
          setUndo([])
          setRedo([])
        }
        notify(
          done.mode_task
            ? "补丁已生成，请在任务中心查看差异并验收"
            : done.job
              ? done.placed
                ? "文稿已回填画布，等待你验收"
                : "文稿已保存到资料空间，等待你验收"
              : stage(done),
        )
      }
    }
    latestDelivery.current = working?.task.key
  }, [data])
  const safely = async (fn: () => Promise<unknown>) => {
    if (locking.current) return false
    try {
      locking.current = true
      setBusy(true)
      await fn()
      return true
    } catch (e) {
      msg(e)
      await commit({ op: "state" }).catch(() => {})
      return false
    } finally {
      locking.current = false
      setBusy(false)
    }
  }
  const save = async (next: Scene, action: "undo" | "redo" | "edit" = "edit") => {
    if (!board) return
    return safely(async () => {
      await commit({ op: "save", board: board.id, revision: board.revision, scene: next })
      const prev = board.scene
      if (action === "undo") {
        setUndo((s) => s.slice(0, -1))
        setRedo((s) => [...s, prev])
      } else {
        setUndo((s) => [...s.slice(-39), prev])
        setRedo((s) => (action === "redo" ? s.slice(0, -1) : []))
      }
      select((s) => s.filter((i) => next.nodes.some((n) => n.id === i)))
    })
  }
  const undo = () => {
    if (undoStack.length) save(undoStack.at(-1)!, "undo")
  }
  const redo = () => {
    if (redoStack.length) save(redoStack.at(-1)!, "redo")
  }
  const remove = () => {
    if (board && selected.length)
      save({ ...board.scene, nodes: board.scene.nodes.filter((n) => !selected.includes(n.id)) })
  }
  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if (personalView || showProject || document.querySelector("dialog[open]") || e.isComposing) return
      if (!prepared && !modelDialog && !editor && !dialog && !preview && !busy) {
        if ((e.ctrlKey || e.metaKey) && e.key === ",") {
          e.preventDefault()
          setSettings(settings ? undefined : "main")
          return
        }
        if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
          e.preventDefault()
          setSearching(true)
          return
        }
        if (e.altKey && e.key.toLowerCase() === "n") {
          e.preventDefault()
          setSettings(undefined)
          setView("home")
          setCited([])
          requestAnimationFrame(() => document.querySelector<HTMLTextAreaElement>(".ct-composer textarea")?.focus())
          return
        }
      }
      if (settings) {
        if (e.key === "Escape" && !busy) setSettings(undefined)
        return
      }
      if (e.key === "Escape") {
        if (prepared) {
          if (!locking.current) prepare(undefined)
        } else if (modelDialog) setModelDialog(undefined)
        else if (editor) setEditor(undefined)
        else if (dialog) edit(undefined)
        else if (preview) show(undefined)
        else select([])
        return
      }
      if (
        view !== "board" ||
        prepared ||
        e.target instanceof HTMLSelectElement ||
        modelDialog ||
        editor ||
        dialog ||
        preview ||
        e.target instanceof HTMLInputElement ||
        e.target instanceof HTMLTextAreaElement
      )
        return
      if (e.key === "Delete") remove()
      if (e.ctrlKey && e.key.toLowerCase() === "z") {
        e.preventDefault()
        e.shiftKey ? redo() : undo()
      }
    }
    window.addEventListener("keydown", keys)
    return () => window.removeEventListener("keydown", keys)
  })
  if (!state || !board)
    return (
      <DesktopFrame><div className="start">
        <Mark />
        <h2>{toast || "正在打开本机工作空间…"}</h2>
        <button className="outline" onClick={() => location.reload()}>
          重新载入
        </button>
      </div></DesktopFrame>
    )
  const { jobs, boards, assets, mode_tasks: modeTasks = [] } = state
  const currentMode = modeOverride ?? board.default_task_mode ?? "work"
  const legacy = taskFilter === "all" || taskFilter === "legacy" || taskFilter === "work"
  const rows = taskRows(state)
  const invalidRounds = invalidRoundJobs(state)
  const detail = rows.find(r => r.key === detailKey)
  const draftKey = board.id + ":" + currentMode
  const draft = drafts[draftKey] ?? blank()
  const changeDraft = (value: Draft) => setDrafts(prev => ({...prev, [draftKey]: value}))
  const openRow = (key: string) => {
    setDetailKey(key)
    setSearching(false)
    go("detail")
  }
  const visibleModeTasks = modeTasks.filter(
    (t) =>
      (taskFilter === "all" || taskFilter === t.task_mode) &&
      (status === "全部" || status === modeStatus(t.outcome)),
  )
  const visibleJobs = legacy
    ? jobs.filter(
        (j) =>
          status === "全部" ||
          status === (invalidRounds.has(j.id) ? "已关闭" : { accepted: "已验收", pending: "待处理", rejected: "已关闭" }[j.state]),
      )
    : []
  const writingJobs = new Map(state.runs.filter((r) => r.job).map((r) => [r.job, r]))
  const codingJobs = new Map(state.runs.filter((r) => r.mode_task).map((r) => [r.mode_task, r]))
  const standalone = state.runs.filter((r) => !r.job && !r.mode_task)
  const visibleRuns = standalone.filter(
    (r) =>
      (r.coding ? taskFilter === "all" || taskFilter === "coding" : legacy) &&
      (status === "全部" || (status === "已关闭" && !isActive(r))),
  )
  const lookup = (id: number) => assets.find((a) => a.id === id)!
  const selectedAssets = selected.map(lookup).filter(Boolean)
  const pending =
    jobs.filter((j) => j.state === "pending" && !invalidRounds.has(j.id)).length +
    modeTasks.filter((t) => t.outcome === "pending").length
  const accepted =
    jobs.filter((j) => j.state === "accepted" && !invalidRounds.has(j.id)).length +
    modeTasks.filter((t) => t.outcome === "accepted").length
  const series = new Set<number>()
  const latest = assets.filter((a) => {
    if (series.has(a.series)) return false
    series.add(a.series)
    return true
  })
  const versions = preview ? assets.filter((a) => a.series === preview.series) : []
  const atoms = state.atoms.filter((a) => a.board === board.id)
  const sources = latest.filter(
    (a) =>
      textFile(a) &&
      (a.origin !== "output" || jobs.some((j) => j.output === a.id && j.state === "accepted" && !invalidRounds.has(j.id))),
  )
  const saveKnowledge = (cmd: Command) =>
    safely(async () => {
      await commit(cmd)
      notify(cmd.op === "propose" ? "已保存候选，请核对原文并确认。" : "知识状态已更新")
    })
  function go(v: Page) {
    if (v === "settings") {
      if (!busy) setSettings("main")
      return
    }
    setSettings(undefined)
    setCited([])
    focusKnowledge(undefined)
    if (v !== "apps" || view !== "apps") setPluginTab("tools")
    setView(v)
    show(undefined)
    filterJobs("全部")
    setTaskFilter("all")
  }
  function changeBoard(id: number, destination: Page = "board") {
    if (project && project.board !== id) {
      setShowProject(false)
      setProject(undefined)
      api.indexClose(project.session).catch(msg)
    }
    localStorage.setItem("board", String(id))
    setActive(id)
    setModeOverride(undefined)
    select([])
    go(destination)
    setUndo([])
    setRedo([])
  }
  function openDialog(d: typeof dialog) {
    edit(d)
    setName(d === "rename" ? board!.name : d === "version" ? preview!.name : "")
    setNote(d === "version" ? body : "")
    setPrevious(d === "version" ? preview!.id : undefined)
  }
  async function place(ids: number[], b = board!, forHome = false) {
    const adding = ids.filter((i) => !b.scene.nodes.some((n) => n.id === i))
    if (b.scene.nodes.length + adding.length > 250)
      throw Error("资料已保留。画布最多容纳 250 个节点，请改用其他画布。")
    const x = b.scene.nodes.length ? Math.max(...b.scene.nodes.map((n) => n.x)) + 355 : 0
    const nodes = [
      ...b.scene.nodes,
      ...adding.map((id, i) => ({ id, x: x + 355 * Math.floor(i / 2), y: (i % 2) * 270 })),
    ]
    const fit = fitScene({ ...b.scene, nodes })
    const next =
      fit.zoom <= 0.15
        ? { ...fitScene({ ...b.scene, nodes: nodes.filter((n) => ids.includes(n.id)) }), nodes }
        : fit
    await commit({ op: "save", board: b.id, revision: b.revision, scene: next })
    setUndo((s) => [...s.slice(-39), b.scene])
    setRedo([])
    if (forHome) {
      changeDraft({ ...draft, ids: Array.from(new Set([...draft.ids, ...ids])),
        intent: currentMode==="coding" && (!draft.intent || draft.intent==="index") ? "review" : draft.intent })
    } else {
      select(ids)
      go("board")
    }
  }
  const importFiles = (prev?: number) =>
    safely(async () => {
      const result = await api.importFiles(prev)
      if (!result) return
      update(result.snapshot)
      show(undefined)
      if (view === "board" && !prev) await place(result.ids)
      if (view === "home" && !prev) await place(result.ids, board, true)
      notify(
        prev ? "已保存新版本，画布上的原引用保持不变" : "已导入 " + result.ids.length + " 份资料",
      )
    })
  function run(k: Kind, t: string, after?: number, homeInputs?: number[]) {
    return safely(async () => {
      const task = { key: crypto.randomUUID(), title: t, inputs: homeInputs ?? selected }
      let r: Snapshot
      if (k === "inspect" || k === "poster") {
        const tool = k === "inspect" ? "harness.asset-inspector.inspect" : "harness.poster.compose"
        const [hit] = await api.toolSearch(board!.id, currentMode, tool)
        if (!hit || hit.binding.board_revision !== board!.revision || hit.binding.revision !== state!.plugins.revision)
          throw Error("画布或插件授权已变化，请重新选择资料。")
        await api.toolDescribe(hit.binding)
        r = await commit({ op: k === "poster" ? "poster_selection" : "inspect_selection", ...task, binding: hit.binding })
      } else {
        r = await commit({
          op: "run",
          ...task,
          kind: k,
          after,
          atoms: k === "brief" && !homeInputs ? cited : [],
          board: board!.id,
          revision: board!.revision,
        })
      }
      const job = r.jobs.find((j) => j.id === r.result)!
      setCited([])
      if (homeInputs) {
        if (job.output) { setUndo([]); setRedo([]) }
        changeDraft(blank())
        confirm(undefined)
        openRow("job:" + job.id)
      } else if (job.output) {
        const updated = r.boards.find((b) => b.id === board!.id)!
        const node = updated.scene.nodes.find((n) => n.id === job.output)
        if (node) {
          setUndo((s) => [...s.slice(-39), board!.scene])
          setRedo([])
          select([job.output])
        } else notify("画布已满，成果已存入资料空间")
        show(r.assets.find((a) => a.id === job.output))
      } else {
        notify("待办已创建")
        go("tasks")
      }
    })
  }
  const pinMode = () =>
    safely(async () => {
      await commit({
        op: "mode_default",
        board: board.id,
        revision: board.revision,
        task_mode: currentMode,
      })
      notify((currentMode === "work" ? "Work" : "Coding") + " 已设为此画布默认")
    })
  const previewTask = (draft: ModeDraft) =>
    safely(async () => {
      const { mode_preview } = await commit({ op: "mode_preview", draft })
      if (!mode_preview) throw Error("预览失败，请重新选择输入。")
      prepare({ draft, preview: mode_preview })
    })
  const submitTask = () =>
    safely(async () => {
      if (!prepared) return
      const { draft, preview } = prepared
      const r = await commit({ op: "mode_submit", draft, digest: preview.digest })
      const task = r.mode_tasks.find((t) => t.key === draft.key)
      const asset = r.assets.find((a) => a.id === task?.output)
      if (!asset) throw Error("请在任务中心核对本次交付。")
      prepare(undefined)
      setCited([])
      if (view === "home" && task) {
        changeDraft(blank())
        openRow("mode:" + task.id)
      } else show(asset)
    })
  const decideMode: ModeDecision = (task, decision) =>
    safely(async () => {
      await commit({ op: "mode_decide", id: task.id, revision: task.revision, decision })
      show(undefined)
      notify(
        { accept: "任务已验收", reject: "已拒绝本次交付", revoke: "已撤回验收，请核对关联任务" }[
          decision
        ],
      )
    })
  function submitDialog() {
    safely(async () => {
      const r = await commit(
        dialog === "new"
          ? { op: "board", name: name.trim() }
          : dialog === "rename"
            ? { op: "rename", name: name.trim(), board: board!.id }
            : { op: "note", name: name.trim(), text: note, previous },
      )
      if (dialog === "new") changeBoard(r.result!)
      if (dialog === "note" && view === "board") await place([r.result!])
      if (dialog === "version") {
        show(undefined)
        notify("已保存新版本，旧版本仍可使用")
      }
      edit(undefined)
    })
  }
  function openTasks() {
    go("tasks")
    filterJobs("待处理")
  }
  const visible = (filter === "全部版本" || filter === "收藏" ? assets : latest).filter(
    (a) =>
      (filter === "全部" ||
        filter === "全部版本" ||
        (filter === "收藏" && a.favorite) ||
        (filter === "成果" && a.origin === "output") ||
        (filter === "图片" && isImage(a)) ||
        (filter === "文档" && !isImage(a))) &&
      (!query.trim() || hits.includes(a.id)),
  )
  const viewTask = modeTasks.find((t) => t.output === preview?.id)
  const viewJob = jobs.find((j) => j.output === preview?.id)
  const blocked = (j: Job) =>
    j.after !== null && (invalidRounds.has(j.after) || jobs.find((t) => t.id === j.after)?.state !== "accepted")
  const decide = (j: Job, accept: boolean) =>
    safely(async () => {
      await commit({ op: "decide", id: j.id, accept })
      show(undefined)
      notify(accept ? "任务已验收" : "任务已关闭，资料将保留")
    })
  const submitHome = (intent: Intent) => {
    if (busy) return
    const goal=draft.goal.trim()
    if (intent === "index") {
      setShowProject(true)
      return
    }
    if (!goal) return
    if (draft.ids.some(id => !board.scene.nodes.some(n => n.id === id))) {
      notify("画布已变化，请重新选择输入")
      return
    }
    if (intent === "write" || intent === "code") {
      if (working) return openRow(working.task.key)
      setCited([])
      setModelDialog({mode:currentMode,goal,inputs:draft.ids})
    } else if (intent === "todo" || intent === "brief") {
      confirm(intent)
    } else {
      previewTask({ key:crypto.randomUUID(), board:board.id, revision:board.revision,
        task_mode:currentMode, action:intent, title:goal, inputs:draft.ids, atoms:[], after:null })
    }
  }
  // Opening a personal surface carries no draft, selection or knowledge.
  // A locally saved proposal is untrusted until separate native approval.
  async function disconnectFolders(){
    if(project)await api.indexClose(project.session)
    if(inbox)await api.inboxAction(inbox.session,"close")
  }
  const leaveStudio = async (plan?:string)=>{
    await disconnectFolders()
    leave(plan)
  }
  const openWork = (surface:WorkSurface) => safely(async()=>{
    setPersonalView(surface)
    try{
      const result=await api.openWork(surface)
      if(result.status==="setup"){setSettings("personal");return}
      if(result.status!=="closed"){notify("无法打开 ChatGPT 任务，请回到当前窗口后重试。");return}
      if(result.projectPlan){
        if(working)notify("计划已保存。本机任务结束后，返回项目任务即可查看。")
        else await leaveStudio(result.projectPlan)
        return
      }
      if(result.asset!==undefined){
        const fresh=await commit({op:"state"})
        const asset=fresh.assets.find(a=>a.id===result.asset&&a.mime==="text/plain"&&a.origin==="import")
        if(!asset){notify("请到资料空间核对已保存的副本。");return}
        setSavedCopy(asset.id)
        search("");filterBy("全部")
        go("library")
        setProposal(result.offer)
        if(result.offer&&result.offer.asset===asset.id){
          setPlanNote("")
          setReviewPlan(true)
        }else show(asset)
      }
    }finally{setPersonalView(undefined)}
  })
  const submitPlan=(selection:PlanSelection)=>safely(async()=>{
    setPlanNote("")
    const result=await api.runWorkPlan(selection).catch(()=>({status:"unknown" as const}))
    if("row" in result){
      const fresh=await commit({op:"state"})
      const task=taskRows(fresh).find(t=>t.board===result.board&&t.key===result.row)
      if(!task){setPlanNote("请到任务中心核对交付记录。");return}
      setReviewPlan(false)
      setStepHint(proposal?.plan.draft?{key:task.key,text:proposal.plan.draft}:undefined)
      if(result.status==="created"&&result.row.startsWith("job:")){setUndo([]);setRedo([])}
      openRow(task.key)
      notify(result.status==="existing"?"这份计划已有任务，已打开原记录。":"本机工具已执行，请核对结果。")
      return
    }
    setPlanNote({
      elsewhere:"这份计划已在另一个画布执行。请到任务中心查看原记录。",
      expired:"计划已失效。请在 ChatGPT 任务记录中重新确认保存该计划。",
      changed:"画布、选择或权限已变化。请重新核对。",
      disabled:"资料检查插件不可用。请到 Mini App 检查插件及权限。",
      incomplete:"请缩小选择范围，并确保每份资料都有可读取的正文。",
      busy:"另一项操作正在进行，请稍后核对。",
      cancelled:"已取消授权，未执行工具。",
      unknown:"无法确认本次结果。请先查看任务中心，系统未自动重试。",
    }[result.status])
    if(result.status==="unknown"||result.status==="changed")await commit({op:"state"})
  })
  const startRounds=(request:RoundRequest)=>safely(async()=>{
    const key=(request.kind==="report"?"mode:":"job:")+request.id
    setRoundNote(undefined)
    const result=await api.startRounds(request).catch(()=>({status:"unknown" as const}))
    if("key" in result){
      const fresh=await commit({op:"state"})
      if(!fresh.runs.some(r=>r.task.key===result.key&&r.task.board===request.board)){
        setRoundNote({key,text:"请在任务中心核对记录，系统未自动重试。"})
        return
      }
      openRow(result.key)
      notify(result.status==="existing"?"已打开原迭代记录。":"已启动本机迭代，可随时停止。")
      return
    }
    setRoundNote({key,text:{
      changed:"工具结果、资料或画布已变化，请核对来源任务。",
      expired:"本次授权已过期，请回到当前窗口重新核对。",
      unavailable:"请先在设置中启用本机模型包。",
      busy:"已有任务正在启动或执行，请稍后核对。",
      cancelled:"已取消授权，本机迭代未启动。",
      oversize:"本机上下文超限。请精简资料与知识后重新生成报告，输入合计限 6000 字节（含格式）。",
      unknown:"无法确认启动结果，请到任务中心核对。系统未自动重试。",
      invalid:"请检查目标、必含词及返工设置。",
    }[result.status]})
    if(result.status==="unknown"||result.status==="changed")await commit({op:"state"})
  })
  function openHit(hit:SearchHit) {
    if (busy) return
    setSearching(false)
    if(hit.type==="project"){
      void safely(async()=>{await disconnectFolders();projects.open(hit.hit)})
      return
    }
    if(hit.type==="code"&&project?.session===hit.session&&project.board===board?.id){
      setSettings(undefined)
      setRevealCode(hit)
      setShowProject(true)
      return
    }
    if(hit.type==="inbox"&&inbox?.session===hit.session&&inbox.revision===hit.revision&&
        !inbox.changed&&inbox.entries.some(f=>f.id===hit.id)){
      go("apps")
      setPluginTab("folder")
      setRevealInbox(hit)
      return
    }
    if (hit.type==="task" && rows.some(row=>row.key===hit.key)) return openRow(hit.key)
    if (hit.type==="board" && boards.some(b=>b.id===hit.id))
      return hit.id===board!.id ? go("board") : changeBoard(hit.id)
    if (hit.type==="asset") {
      const asset = latest.find(a=>a.id===hit.id)
      if (asset) { go("library"); show(asset); return }
    }
    if (hit.type==="atom") {
      const atom = data?.atoms.find(a=>a.id===hit.id)
      if (atom && boards.some(b=>b.id===atom.board)) {
        if (atom.board!==board!.id) changeBoard(atom.board,"knowledge")
        else go("knowledge")
        focusKnowledge({id:atom.id})
        return
      }
    }
    notify("内容已变化，请重新搜索")
  }
  const modalOpen = reviewPlan || !!prepared || !!modelDialog || showProject || !!editor || !!dialog || !!preview
  return (
    <DesktopFrame
      openFolder={()=>{go("apps");setPluginTab("folder")}}
      inbox={inbox} find={()=>setSearching(true)} blocked={modalOpen || busy}>
    <div className="shell" inert={!!personalView}>
      <nav id="left-navigation" data-left-rail="" inert={modalOpen || (!!settings && busy)} aria-label="主菜单">
        <button className="project-return" disabled={busy||!!working||!!personalView}
          onClick={()=>safely(()=>leaveStudio())}><ChevronRight size={15}/>返回项目任务</button>
        <Rail view={currentPage} rows={rows} boards={boards} board={board} busy={busy}
          detail={detailKey} pending={pending} candidates={atoms.filter(a=>a.state==="candidate").length}
          go={go} open={openRow} create={()=>openDialog("new")} switchBoard={changeBoard}/>
      </nav>
      <RailSplitter/>
      <main aria-label={labels[currentPage]} className={settings ? "show-settings" : undefined} inert={modalOpen}>
        {settings && <SettingsPage appearance={appearance} personal={settings==="personal"}
          busy={busy} back={()=>setSettings(undefined)}
          modelsReady={state.modelsReady}
          models={state.modelPack}
          modelBusy={!!working}
          onModel={(action) => safely(async () => {
            const next = await api.modelPack(action)
            if (next) {
              update(next)
              notify(action === "off" ? "已停用本机模型" : "模型包校验通过，已启用")
            } else notify("已取消导入")
          })}
        />}
        {(view==="board" || view==="library") && <header className="page-actions">
          {view==="board" && <>
            <button title="重命名画布" onClick={()=>openDialog("rename")}>重命名</button>
            <span className="saved">{busy?"保存中…":"已保存"}</span>
          </>}
          <div className="grow"/>
          <button className="outline" onClick={()=>openDialog("note")}>新建笔记</button>
          <button className="primary" onClick={()=>importFiles()} disabled={busy}>导入资料</button>
        </header>}
        <div className="workspace">
          {view==="home" && <Home key={draftKey} state={state} board={board} boards={boards}
            mode={currentMode} busy={busy} running={working} draft={draft} rows={rows}
            open={openRow} go={go} change={changeDraft} submit={submitHome}
            switchMode={m=>{setModeOverride(m);setCited([])}} chooseBoard={id=>changeBoard(id,"home")}
            personal={()=>void openWork("work")} upload={()=>importFiles()}/>}
          {view==="detail" && (detail?
            <TaskDetail key={detailKey} row={detail} state={state} show={show} decide={decide}
              decideMode={decideMode} busy={busy} back={()=>go("tasks")}
              startRounds={startRounds} openRound={openRow} refresh={()=>safely(()=>commit({op:"state"}))}
              roundMessage={roundNote?.key===detail.key?roundNote.text:""}
              suggestion={stepHint?.key===detail.key?stepHint.text:undefined}
              stop={r=>safely(()=>commit({op:"chief_cancel",key:r.task.key}))}/>
            :<button onClick={()=>go("tasks")}>任务记录已变化，返回任务中心</button>)}

          {view === "board" && (
            <>
              <Canvas
                key={board.id}
                board={board}
                assets={assets}
                selected={selected}
                select={select}
                preview={show}
                save={save}
                undo={undo}
                redo={redo}
                canUndo={!!undoStack.length}
                canRedo={!!redoStack.length}
                remove={remove}
                importFile={() => importFiles()}
                note={() => openDialog("note")}
              />
              <Chief
                state={state}
                board={board}
                taskMode={currentMode}
                setTaskMode={setModeOverride}
                setDefault={pinMode}
                swap={() => select((ids) => [...ids].reverse())}
                preview={previewTask}
                available={state.modelsReady}
                working={working}
                launch={() => (working ? go("tasks") : setModelDialog({ mode: currentMode }))}
                project={project}
                openProject={() => setShowProject(true)}
                atoms={atoms}
                ids={cited}
                setIds={setCited}
                selected={selectedAssets}
                key={"chief-" + board.id}
                items={jobs}
                inspect={state.inspect}
                pending={pending}
                run={run}
                openTasks={openTasks}
                clear={() => select([])}
                mode={mode}
                setMode={setMode}
                busy={busy}
              />
            </>
          )}
          {view === "knowledge" && (
            <Knowledge target={knowledgeTarget}
              board={board}
              state={state}
              sources={sources}
              edit={setEditor}
              open={show}
              save={saveKnowledge}
              busy={busy}
              use={(a) => {
                go("board")
                select([])
                setModeOverride("work")
                setMode("brief")
                setCited(a.requires ? [a.id, a.requires] : [a.id])
              }}
            />
          )}
          {view === "library" && (
            <section>
              <div className="row spread library-head">
                <div className="filters">
                  {["全部", "文档", "图片", "成果", "收藏", "全部版本"].map((f) => (
                    <button
                      key={f}
                      className={filter === f ? "active" : ""}
                      onClick={() => filterBy(f)}
                    >
                      {f}
                    </button>
                  ))}
                </div>
                <label className="search">
                  <Search size={16} />
                  <input
                    placeholder="搜索文件名和正文"
                    value={query}
                    onChange={(e) => search(e.target.value)}
                  />
                </label>
              </div>
              <div className="asset-grid">
                {visible.map((a) => (
                  <article key={a.id} className="resource">
                    <button className="open" onClick={() => show(a)}>
                      <CardFace asset={a} />
                    </button>
                    <div className="row spread meta">
                      <span>
                        {a.origin === "output"
                          ? "任务成果"
                          : a.origin === "sample"
                            ? "示例"
                            : format(a)}{" "}
                        · {size(a.size)}
                      </span>
                      <button
                        className={"icon" + (a.favorite ? " fav" : "")}
                        title={a.favorite ? "取消收藏" : "收藏"}
                        onClick={() =>
                          safely(() => commit({ op: "favorite", id: a.id, value: !a.favorite }))
                        }
                      >
                        <Star size={16} />
                      </button>
                      <button className="link" onClick={() => safely(() => place([a.id]))}>
                        <Plus size={14} />
                        加入画布
                      </button>
                    </div>
                  </article>
                ))}
              </div>
              {!visible.length && (
                <div className="empty">
                  <FolderOpen />
                  <h2>没有匹配的资料</h2>
                  <p>更换筛选条件或导入本机资料。</p>
                </div>
              )}
            </section>
          )}
          {view === "tasks" && (
            <section className="tasks">
              <div className="row spread">
                <div>
                  <h2>工作简报</h2>
                  <p>
                    共 {jobs.length + standalone.length + modeTasks.length} 项任务，
                    {working ? "1 项进行中，" : ""}
                    {pending} 项待处理，
                    {accepted} 项已验收。
                  </p>
                </div>
                <div className="ct-task-actions">
                <button className="outline" disabled={busy} onClick={()=>void openWork("history")}
                  title="在隔离的工作台查看最近 8 项个人文本任务">ChatGPT 任务记录</button>
                <button
                  className="outline"
                  onClick={() => {
                    go("board")
                    select([])
                    setModeOverride("work")
                    setMode("todo")
                  }}
                >
                  <Plus size={16} />
                  新建待办
                </button>
                </div>
              </div>
              <div className="filters">
                {["全部", "待处理", "已验收", "有缺口", "已关闭"].map((s) => (
                  <button
                    key={s}
                    className={status === s ? "active" : ""}
                    onClick={() => filterJobs(s)}
                  >
                    {s}
                  </button>
                ))}
                {Array.isArray(state.mode_tasks) && (
                  <select
                    className="mode-filter"
                    aria-label="工作方式筛选"
                    value={taskFilter}
                    onChange={(e) => setTaskFilter(e.target.value)}
                  >
                    <option value="all">全部工作方式</option>
                    <option value="work">Work</option>
                    <option value="coding">Coding</option>
                    <option value="legacy">常规操作与写作</option>
                  </select>
                )}
              </div>
              {visibleRuns.map((r) => (
                <RunCard
                  key={r.task.key}
                  run={r}
                  sources={r.coding ? r.task.inputs.map(lookup) : []}
                  stop={() => safely(() => commit({ op: "chief_cancel", key: r.task.key }))}
                />
              ))}
              <div className="job-list">
                {visibleModeTasks.map((t) => (
                  <ModeJob
                    key={"mode-" + t.id}
                    state={state}
                    task={t}
                    run={codingJobs.get(t.id)}
                    date={displayDate(t.created)}
                    show={show}
                  />
                ))}
                {visibleJobs.map((j) => (
                  <article key={j.id} className="job">
                    <div className={"job-icon " + (invalidRounds.has(j.id)?"rejected":j.state)}>
                      {invalidRounds.has(j.id)?<X/>:j.state === "accepted" ? (
                        <CheckCircle2 />
                      ) : j.state === "rejected" ? (
                        <X />
                      ) : (
                        <Clock3 />
                      )}
                    </div>
                    <div className="job-info">
                      <h3>{writingJobs.has(j.id)?roundTitle(writingJobs.get(j.id)!):j.title}</h3>
                      <p>
                        {writingJobs.has(j.id) ? "多模型写作" : modes[j.kind]} ·{" "}
                        {displayDate(j.created)} · {boards.find((b) => b.id === j.board)?.name}
                      </p>
                      {j.plugin && (
                        <span title={j.plugin.package}>插件来源 · {j.plugin.tool} · {j.plugin.package.slice(0, 12)}</span>
                      )}
                      {j.after && (
                        <span>
                          前置任务 · {jobs.find((p) => p.id === j.after)?.title}{" "}
                          {blocked(j) ? "（未完成）" : "（已完成）"}
                        </span>
                      )}
                      <div className="chips">
                        {j.inputs.map((i) => (
                          <button key={i} onClick={() => show(lookup(i))}>
                            {clean(lookup(i))} · v{lookup(i).version}
                          </button>
                        ))}
                      </div>
                      <Citations job={j} atoms={state.atoms} open={(id) => show(lookup(id))} />
                      {writingJobs.has(j.id) && <RunDetails run={writingJobs.get(j.id)!} />}
                    </div>
                    <div className="row">
                      {j.output && (
                        <button className="outline" onClick={() => show(lookup(j.output!))}>
                          查看成果
                        </button>
                      )}
                      {invalidRounds.has(j.id)?<small>来源失效</small>:j.state === "pending" ? (
                        <>
                          <button
                            className="primary"
                            disabled={blocked(j)}
                            onClick={() => (j.output ? show(lookup(j.output)) : decide(j, true))}
                          >
                            {blocked(j) ? "等待前置任务" : j.output ? "验收" : "完成"}
                          </button>
                          <button className="link" onClick={() => decide(j, false)}>
                            关闭
                          </button>
                        </>
                      ) : (
                        <small>{j.state === "accepted" ? "已验收" : "已关闭"}</small>
                      )}
                    </div>
                  </article>
                ))}
              </div>
              {!visibleRuns.length && !visibleJobs.length && !visibleModeTasks.length && (
                <div className="empty">
                  <ListChecks />
                  <h2>暂无任务</h2>
                  <p>在画布上选中资料，使用管家创建任务。</p>
                  <button className="primary" onClick={() => go("board")}>
                    打开画布
                  </button>
                </div>
              )}
            </section>
          )}
          {view === "apps" && (
            <PluginCenter
              tab={pluginTab}
              setTab={setPluginTab}
              key={board.id}
              boardName={board.name}
              inbox={inbox}
              onImport={(snapshot) => {
                update(snapshot)
                notify("已复制到资料空间")
              }}
              registry={state.plugins}
              board={board.id}
              boardRevision={board.revision}
              busy={busy}
              configure={(id, enabled) =>
                safely(async () => {
                  await commit({ op: "plugin_configure", id, enabled, expected_revision: state.plugins.revision })
                  setMode("brief")
                })
              }
              open={(kind) => {
                setModeOverride("work")
                setMode(kind)
                go("board")
              }}
            />
          )}
        </div>
      </main>
      {personalView&&<div className="ct-work-wait" role="status">正在打开 ChatGPT 工作台…</div>}
      {searching&&<WorkspaceSearch rows={rows} boards={boards} assets={latest} atoms={state.atoms}
        projects={projects.state} inbox={inbox} project={project?.board===board.id?project:undefined}
        open={openHit} close={()=>setSearching(false)}/>}
      {reviewPlan&&proposal&&<PlanDialog offer={proposal} state={state} board={board} busy={busy}
        message={planNote} submit={submitPlan} close={()=>{
          setReviewPlan(false)
          show(state.assets.find(a=>a.id===proposal.asset))
        }}/>}
      {confirmation&&<Sheet title={confirmation==="todo"?"创建待办":"生成资料简报"} close={()=>{if(!busy)confirm(undefined)}}>
        <p className="ct-target">{draft.goal}</p>
        <p>{board.name} · 本机处理 · {draft.ids.length} 份输入</p>
        {draft.ids.map(id=><p key={id}>{lookup(id)?.name} · v{lookup(id)?.version}</p>)}
        <div className="row">
          <button className="outline" disabled={busy} onClick={()=>confirm(undefined)}>返回编辑</button>
          <button className="primary" disabled={busy}
            onClick={()=>run(confirmation,draft.goal.trim(),undefined,draft.ids)}>确认提交</button>
        </div>
      </Sheet>}
      {prepared && (
        <TaskPreview
          prepared={prepared}
          state={state}
          busy={busy}
          close={() => prepare(undefined)}
          submit={submitTask}
        />
      )}
      {preview && !dialog && (
        <div className="overlay" onMouseDown={() => show(undefined)}>
          <div
            className="modal preview"
            role="dialog"
            aria-label="资料预览"
            onMouseDown={(e) => e.stopPropagation()}
          >
            <div className="row spread">
              <h2>{preview.name}</h2>
              <button title="关闭" onClick={() => show(undefined)}>
                <X />
              </button>
            </div>
            <div className="row preview-meta">
              {format(preview)} · {size(preview.size)} · {displayDate(preview.created)}
              <select
                aria-label="切换版本"
                value={preview.id}
                onChange={(e) => show(lookup(+e.target.value))}
              >
                {versions.map((a) => (
                  <option key={a.id} value={a.id}>
                    版本 v{a.version}
                  </option>
                ))}
              </select>
              <span className="grow" />
              {sources.some((a) => a.id === preview.id) && (
                <button
                  className="link"
                  disabled={busy}
                  onClick={() => {
                    go("knowledge")
                    setEditor({ source: preview.id })
                  }}
                >
                  <BookOpen size={14} />
                  提炼知识
                </button>
              )}
              {preview.id === versions[0].id && preview.origin !== "output" && (
                <>
                  {textFile(preview) && preview.mime === "text/markdown" ? (
                    <button className="link" disabled={!body} onClick={() => openDialog("version")}>
                      <PencilLine size={14} />
                      编辑为新版本
                    </button>
                  ) : (
                    preview.mime !== "image/svg+xml" && (
                      <button className="link" onClick={() => importFiles(preview.id)}>
                        导入新版本
                      </button>
                    )
                  )}
                </>
              )}
            </div>
            {proposal?.asset===preview.id?<p className="ct-copy-next">
              这是已保存的计划。核对「{board.name}」的资料后，仍需单独授权工具。
            </p>:savedCopy===preview.id&&<p className="ct-copy-next">
              已保存回答正文。可提炼知识，或将这份副本加入「{board.name}」并在本机选取知识、制作简报。
            </p>}
            <div className="viewer">
              {isImage(preview) ? (
                <Picture asset={preview} />
              ) : preview.mime === "text/x-diff" ? (
                <PatchViewer text={body} />
              ) : textFile(preview) ? (
                <pre>{body}</pre>
              ) : (
                <div className="empty">
                  <FileText />
                  <p>PDF 已保存，可导出后在本地阅读。</p>
                </div>
              )}
            </div>
            {viewTask && (
              <ModeEvidence
                task={viewTask}
                state={state}
                show={show}
                run={codingJobs.get(viewTask.id)}
              />
            )}
            {viewTask && codingJobs.has(viewTask.id) && (
              <RunDetails run={codingJobs.get(viewTask.id)!} files={state.assets} />
            )}
            {viewJob?.kind === "poster" && viewJob.inputs.some((id) => isRaster(lookup(id))) && (
              <p className="hint">导出的 SVG 包含完整原图及原有元数据。分享前请核对照片隐私。</p>
            )}
            {viewJob && (
              <Citations job={viewJob} atoms={state.atoms} open={(id) => show(lookup(id))} />
            )}
            {viewJob && writingJobs.has(viewJob.id) && (
              <RunDetails run={writingJobs.get(viewJob.id)!} />
            )}
            {viewJob && viewJob.inputs.length > 0 && (
              <div className="chips">
                来源{" "}
                {viewJob.inputs.map((id) => (
                  <button key={id} onClick={() => show(lookup(id))}>
                    {clean(lookup(id))} · v{lookup(id).version}
                  </button>
                ))}
              </div>
            )}
            <div className="row bottom">
              <button
                className="outline"
                onClick={() =>
                  safely(async () => {
                    if (await api.exportFile(preview.id)) notify("已导出新文件")
                  })
                }
              >
                <Download size={16} />
                导出
              </button>
              <button className="outline" onClick={() => safely(() => place([preview.id]))}>
                <Layers3 size={15} />
                {board.scene.nodes.some((n) => n.id === preview.id) ? "定位到画布" : "加入当前画布"}
              </button>
              <div className="grow" />
              {proposal?.asset===preview.id?<button className="primary" disabled={busy} onClick={()=>{
                show(undefined);setPlanNote("");setReviewPlan(true)
              }}>核对工作计划</button>:savedCopy===preview.id&&<button className="primary" disabled={busy} onClick={()=>safely(async()=>{
                await place([preview.id])
                setModeOverride("work")
                setMode("brief")
                notify("已选中这份副本。核对引用的知识后，在本机生成简报。")
              })}>准备本机简报</button>}
              {viewTask && <ModeDecisions task={viewTask} busy={busy} decide={decideMode} />}
              {viewJob&&invalidRounds.has(viewJob.id)&&<small>来源验收已失效，仅供查阅。</small>}
              {viewJob?.state === "pending" && !invalidRounds.has(viewJob.id) && (
                <>
                  <button className="link" onClick={() => decide(viewJob, false)}>
                    不采用
                  </button>
                  <button className="primary" disabled={blocked(viewJob)} onClick={() => decide(viewJob, true)}>
                    <Check size={16} />
                    验收通过
                  </button>
                </>
              )}
            </div>
          </div>
        </div>
      )}
      {dialog && (
        <div className="overlay">
          <form
            className="modal"
            role="dialog"
            onSubmit={(e) => {
              e.preventDefault()
              submitDialog()
            }}
          >
            <div className="row spread">
              <h2>
                {
                  {
                    new: "新建画布",
                    rename: "重命名画布",
                    note: "新建笔记",
                    version: "编辑为新版本",
                  }[dialog]
                }
              </h2>
              <button type="button" onClick={() => edit(undefined)}>
                <X />
              </button>
            </div>
            <input
              className="field"
              autoFocus
              placeholder={dialog === "new" || dialog === "rename" ? "画布名称" : "笔记标题"}
              value={name}
              maxLength={110}
              onChange={(e) => setName(e.target.value)}
            />
            {(dialog === "note" || dialog === "version") && (
              <textarea
                className="field"
                placeholder="输入笔记内容，支持 Markdown"
                value={note}
                onChange={(e) => setNote(e.target.value)}
              />
            )}
            <div className="row bottom">
              <div className="grow" />
              <button className="outline" type="button" onClick={() => edit(undefined)}>
                取消
              </button>
              <button
                className="primary"
                disabled={
                  busy ||
                  !name.trim() ||
                  ((dialog === "note" || dialog === "version") && !note.trim())
                }
              >
                {dialog === "version" ? "保存新版本" : "保存"}
              </button>
            </div>
          </form>
        </div>
      )}
      {(showProject || project) && (
        <ProjectIndex
          key={board.id}
          board={board}
          info={project}
          reveal={revealCode}
          setInfo={setProject}
          visible={showProject}
          initialGoal={view==="home"?draft.goal.trim():""}
          close={() => {setRevealCode(undefined);setShowProject(false)}}
          busy={busy || !!working}
          review={({ snapshot, ids }, seed) => {
            update(snapshot)
            setUndo((s) => [...s.slice(-39), board.scene])
            setRedo([])
            select(ids)
            setRevealCode(undefined)
            setShowProject(false)
            setModelDialog({ mode: "coding", seed, inputs: ids })
          }}
        />
      )}
      {modelDialog && (
        <ModelDialog
          boardId={board.id}
          coding={modelDialog.mode === "coding"}
          seed={modelDialog.seed}
          initialGoal={modelDialog.goal}
          available={state.modelsReady}
          selected={modelDialog.inputs ? modelDialog.inputs.map(lookup) : selectedAssets}
          atoms={atoms}
          ids={cited}
          setIds={setCited}
          busy={busy || !!working}
          close={() => setModelDialog(undefined)}
          start={(draft, targets) =>
            safely(async () => {
              const selection = {
                key: crypto.randomUUID(),
                board: board.id,
                revision: board.revision,
                inputs: modelDialog.inputs ?? selected,
                atoms: cited,
              }
              await commit(
                "max_chars" in draft
                  ? { op: "chief_start", task: { ...selection, ...draft } }
                  : targets
                    ? { op: "project_start", task: { ...selection, ...draft }, targets }
                    : { op: "code_start", task: { ...selection, ...draft } },
              )
              if (view==="home") {
                changeDraft(blank())
                openRow(selection.key)
              } else go("tasks")
            })
          }
        />
      )}
      {editor && (
        <AtomEditor
          board={board}
          sources={sources}
          atoms={atoms}
          editor={editor}
          save={saveKnowledge}
          busy={busy}
          close={() => setEditor(undefined)}
        />
      )}
      {toast && (
        <div className="toast" role="status">
          {toast}
        </div>
      )}
    </div>
    </DesktopFrame>
  )
}
createRoot(document.getElementById("root")!).render(
  <ProjectDesk studio={(entry,leave,appearance,projects)=><Studio {...{entry,leave,appearance,projects}}/>}/>
)
