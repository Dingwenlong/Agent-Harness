import React, { useCallback, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState } from "react"
import { createRoot } from "react-dom/client"
import {
  BookOpen,
  ChevronDown,
  Layers3,
  FolderOpen,
  FolderPlus,
  Plus,
  PencilLine,
  X,
  Star,
  Search,
  Check,
  Download,
  FileText,
  Sparkles,
  Trash2,
} from "lucide-react"
import { Canvas, CardFace, Picture, isImage, format, size, fitScene, clean } from "./board"
import type {
  Command,
  Scene,
  Job,
  Asset,
  Snapshot,
  IndexInfo,
  WorkExit,
} from "../shared"
import { RunDetails, isActive, stage } from "./writing"
import "./style.css"
import { SettingsPage } from "./settings"
import { useAppearance } from "./appearancePanel"
import { ProjectDesk, type StudioBridge, type StudioEntry, type StudioShellState } from "./projectDesk"
import { PluginCenter } from "./plugins"
import { FolderPane, useInbox, type FolderImport } from "./portable"
import { folderPositions } from "./folderCards"
import { KnowledgeHub } from "./knowledgeHub"
import type { LibraryAtom } from "../library"
import { mergeProgress } from "./progress"
import { ProjectIndex } from "./projectIndex"
import {
  ModeEvidence,
  ModeDecisions,
  PatchViewer,
  type ModeDecision,
} from "./taskModes"
import { AtomEditor, Knowledge, Citations, type Editor } from "./knowledge"

const api = window.harness
import { invalidRoundJobs } from "../rounds"
import { TaskDetail, labels, Mark, taskRows, type Page } from "./centaurus"
import { WorkspaceSearch, type ProjectNavigation, type SearchHit } from "./workspaceEntries"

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
function CanvasTask({selected,busy,clear,swap,initial,submit,projectName}:{
  selected:Asset[];busy:boolean;clear:()=>void;swap:()=>void;initial:string;projectName:string
  submit:(goal:string)=>void
}){
  const [goal,edit]=useState(initial)
  const input=useRef<HTMLTextAreaElement>(null)
  useEffect(()=>{edit(initial);if(initial)input.current?.focus()},[initial])
  return <aside className="chief">
    <div className="chief-heading"><i><Sparkles size={19}/></i><h2>用资料提问</h2><small>{projectName}</small></div>
    <div className="chief-body">
      <form onSubmit={e=>{e.preventDefault();if(!busy&&goal.trim())submit(goal.trim())}}>
        <textarea ref={input} className="field board-goal" aria-label="画布任务目标" placeholder="说出你想基于这些资料做什么…" maxLength={500}
          value={goal} onChange={e=>edit(e.target.value)}/>
        <div className="row spread"><h3>已选资料 · {selected.length}</h3>
          {selected.length===2&&<button type="button" className="link" onClick={swap}>交换顺序</button>}
          {!!selected.length&&<button type="button" className="link" onClick={clear}>清空</button>}
        </div>
        {selected.length?<div className="picked">{selected.map((a,i)=><p className="ct-cut" key={a.id}>{i+1} · {clean(a)} · v{a.version}</p>)}</div>:
          <p className="ct-note">① 先在左边画布点选资料卡 → ② 在上方输入想做的事，或点下方快捷按钮。</p>}
        <button className="primary" disabled={busy||!goal.trim()||selected.length>8}>预览任务</button>
      </form>
      <div className="board-shortcuts">
        {([
          ["总结所选资料","生成资料覆盖报告"],
          ["查找重复内容","资料查重"],
          ["检查代码问题","检查源码"],
          ["对比两个版本","对比两个版本"],
          ["整理待办清单","整理待办清单"],
        ] as const).map(([label,value])=>
          <button key={label} className="ct-minor" onClick={()=>{edit(value);input.current?.focus()}}>{label}</button>)}
      </div>
    </div>
  </aside>
}

function Studio({entry,leave,appearance,projects,onShell,bridge,preparePersonal,canvasAllowed,navigating}:{
  projects:ProjectNavigation
  entry:StudioEntry;leave:(page:"home"|"tasks"|"library"|"learning"|"profile",goal?:string,board?:number,ids?:number[])=>void;appearance:ReturnType<typeof useAppearance>
  onShell:(shell:StudioShellState)=>void
  bridge:React.RefObject<StudioBridge|null>
  preparePersonal:()=>Promise<void>
  canvasAllowed:boolean
  navigating:boolean
}) {
  const [data, update] = useState<Snapshot>()
  const [view, setView] = useState<Page>(entry.page)
  const [knowledgeTarget, focusKnowledge] = useState<{ id:number }>()
  const [legacyKnowledge,setLegacyKnowledge] = useState(!!entry.atomId)
  const [targetId,setTargetId]=useState(entry.libraryId)
  const [extractIds,chooseSources] = useState(entry.knowledgeIds??[])
  const [scope,setScope] = useState(entry.space || projects.state?.home || "personal")
  const [library,setLibrary] = useState<LibraryAtom[]>([])
  const [refresh,refreshLibrary] = useState(0)
  const [settings, setSettings] = useState<"main" | "personal">()
  const currentPage = settings ? "settings" : view
  const [savedCopy, setSavedCopy] = useState<number>()
  const [initialGoal,setInitialGoal]=useState("")
  const [searching, setSearching] = useState(false)
  const [detailKey, setDetailKey] = useState(entry.detail??"")
  const [active, setActive] = useState(() => entry.board??Number(localStorage.getItem("board")))
  const [selected, select] = useState<number[]>([])
  const [preview, show] = useState<Asset>()
  const [body, setBody] = useState("")
  const [filter, filterBy] = useState("全部")
  const [editor, setEditor] = useState<Editor>()
  const [project, setProject] = useState<IndexInfo>()
  const indexSessionRef = useRef<string | undefined>(undefined)
  useLayoutEffect(() => { indexSessionRef.current = project?.session }, [project?.session])
  useEffect(() => () => {
    const session = indexSessionRef.current
    if (session) void api.indexClose(session).catch(() => {})
  }, [])
  const [loadFailed, setLoadFailed] = useState(false)
  const [showProject, setShowProject] = useState(!!entry.indexGoal)
  const [revealCode,setRevealCode]=useState<Extract<SearchHit,{type:"code"}>>()
  const [revealInbox,setRevealInbox]=useState<Extract<SearchHit,{type:"inbox"}>>()
  useEffect(()=>api.onIndexClosed(session=>{
    if(indexSessionRef.current===session)indexSessionRef.current=undefined
    setProject(current=>current?.session===session?undefined:current)
    setRevealCode(current=>current?.session===session?undefined:current)
  }),[])
  const [toast, notify] = useState("")
  const [busy, setBusy] = useState(false)
  const [focusTask,setFocusTask]=useState(false)
  useEffect(()=>{
    if(focusTask && view==="board" && !busy) {
      document.querySelector<HTMLTextAreaElement>(".board-goal")?.focus()
      setFocusTask(false)
    }
  },[focusTask,view,busy])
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
  function revealSaved(snapshot:Snapshot,result:Extract<WorkExit,{status:"closed"}>){
    const asset=snapshot.assets.find(a=>a.id===result.asset&&a.origin==="import"&&a.mime==="text/plain")
    if(!asset){notify("请到资料空间核对已保存的副本。");return}
    setSavedCopy(asset.id)
    show(asset)
  }
  const loadInitial = useCallback(() => {
    setLoadFailed(false)
    commit({ op: "state" }).then(snapshot=>{
      if(entry.create)openDialog("new")
      if(entry.atomId)focusKnowledge({id:entry.atomId})
      if(entry.assetId)show(snapshot.assets.find(a=>a.id===entry.assetId))
      if(entry.saved?.asset!==undefined)revealSaved(snapshot,entry.saved)
    }).catch(e => { setLoadFailed(true); msg(e) })
  }, [])
  useEffect(() => { loadInitial() }, [loadInitial])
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
  const homeSpace = projects.state?.home ?? ""
  const activeSpace = entry.space || homeSpace
  const ownerOf = (b?: { space?: string | null }) => b?.space ?? homeSpace
  const board = data?.boards.find((b) => b.id === active) ?? data?.boards.find((b) => ownerOf(b) === activeSpace) ?? data?.boards[0]
  const boardOwner = board ? ownerOf(board) : activeSpace
  const boardSpaceTag = boardOwner && boardOwner !== homeSpace ? boardOwner : undefined
  const createSpaceTag = entry.space && entry.space !== homeSpace ? entry.space : boardSpaceTag
  const boardProjectName = projects.state?.spaces.find((s) => s.id === boardOwner)?.name ?? "个人项目"
  const locking = useRef(false)
  const [canvasEmpty, setCanvasEmpty] = useState(true)
  const [boardMore, setBoardMore] = useState(false)
  const boardMoreRef = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!boardMore) return
    const outside = (e: PointerEvent) => { if (!boardMoreRef.current?.contains(e.target as Node)) setBoardMore(false) }
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape") setBoardMore(false) }
    document.addEventListener("pointerdown", outside)
    document.addEventListener("keydown", esc)
    return () => { document.removeEventListener("pointerdown", outside); document.removeEventListener("keydown", esc) }
  }, [boardMore])
  const inbox = useInbox(board?.id)
  useEffect(()=>{
    if(!data) return
    let current=true
    const scopes=Array.from(new Set(["personal",scope]))
    Promise.all(scopes.map(s=>api.library.list(s))).then(items=>{
      if(current) setLibrary(items.flat())
    }).catch(msg)
    return ()=>{current=false}
  },[scope,refresh,data?.assets.length])
  useEffect(()=>{
    if(!revealInbox)return
    if(inbox.some(s=>s.session===revealInbox.session&&s.revision===revealInbox.revision&&!s.changed)){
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
      if (!state || !board || navigating || searching || showProject || document.querySelector("dialog[open]") || e.isComposing || e.defaultPrevented) return
      if (!editor && !dialog && !preview && !busy) {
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
          go("home")
          requestAnimationFrame(() => document.querySelector<HTMLTextAreaElement>(".ct-composer textarea")?.focus())
          return
        }
      }
      if (settings) {
        if (e.key === "Escape" && !busy) setSettings(undefined)
        return
      }
      if (e.key === "Escape") {
        if (editor) setEditor(undefined)
        else if (dialog) edit(undefined)
        else if (preview) show(undefined)
        else select([])
        return
      }
    }
    window.addEventListener("keydown", keys)
    return () => window.removeEventListener("keydown", keys)
  })
  const rows = useMemo(() => (state ? taskRows(state) : []), [state])
  const invalidRounds = useMemo(() => (state ? invalidRoundJobs(state) : new Set<number>()), [state])
  const pending = useMemo(
    () =>
      state
        ? state.jobs.filter((j) => j.state === "pending" && !invalidRounds.has(j.id)).length +
          (state.mode_tasks ?? []).filter((t) => t.outcome === "pending").length
        : 0,
    [state, invalidRounds],
  )
  const candidates = useMemo(() => {
    if (!state || !board) return 0
    const boardAtoms = state.atoms.filter((a) => a.board === board.id)
    return [...boardAtoms, ...library].filter((a) => a.state === "candidate" && a.fresh).length
  }, [state, board?.id, library])
  const canDeleteTarget = useCallback((target?: { id: number; scene: Scene }) => {
    if (!state || !target || state.boards.length <= 1 || target.scene.nodes.length > 0) return false
    if (rows.some((r) => r.board === target.id)) return false
    if (inbox.some((s) => s.board === target.id)) return false
    if (state.atoms.some((a) => a.board === target.id)) return false
    if (projects.state?.tasks.some((t) => t.boards?.includes(target.id))) return false
    if (board && target.id === board.id && view === "board" && !canvasEmpty) return false
    return true
  }, [state, rows, inbox, projects.state?.tasks, board, view, canvasEmpty])
  const canDeleteCurrentBoard = Boolean(board && canDeleteTarget(board))
  const removableBoards = useMemo(
    () => (state ? state.boards.filter((b) => canDeleteTarget(b)).map((b) => b.id) : []),
    [state, canDeleteTarget],
  )
  async function deleteBoard(targetId?: number) {
    const target = state?.boards.find((b) => b.id === (targetId ?? board?.id))
    if (!state || !target) return
    if (state.boards.length <= 1) {
      notify("至少需要保留一张画布")
      return
    }
    if (!canDeleteTarget(target)) {
      notify("画布内仍有资料或关联记录，清空后可移除")
      return
    }
    let shouldLeave = false
    const ok = await safely(async () => {
      if (project && project.board === target.id) {
        setShowProject(false)
        setProject(undefined)
        indexSessionRef.current = undefined
        await api.indexClose(project.session).catch(() => {})
      }
      if (inbox.some((s) => s.board === target.id)) {
        await api.inboxDisconnect(target.id).catch(() => {})
      }
      const res = await commit({ op: "delete_board", board: target.id, revision: target.revision })
      if (board && target.id === board.id) {
        const sameProject = res.boards.filter((b) => ownerOf(b) === ownerOf(target))
        if (sameProject.length > 0) {
          localStorage.setItem("board", String(sameProject[0].id))
          setActive(sameProject[0].id)
          setInitialGoal("")
          select([])
          setUndo([])
          setRedo([])
        } else {
          shouldLeave = true
        }
      }
      notify("已移除空画布「" + target.name + "」")
    })
    if (ok && shouldLeave) leave("home")
  }
  const modalOpen = searching || showProject || !!editor || !!dialog || !!preview
  // Publish actions only from a committed render, in sync with the shell state.
  useImperativeHandle(bridge, () => ({
    go,
    switchBoard: changeBoard,
    createBoard: () => openDialog("new"),
    deleteBoard: (id: number) => void deleteBoard(id),
    openRow,
    openSearch: () => setSearching(true),
    openInbox: () => go("inbox"),
    disconnect: disconnectFolders,
  }))
  useLayoutEffect(() => {
    onShell({
      ready: Boolean(state && board),
      view: currentPage,
      board,
      boards: state?.boards ?? [],
      rows,
      detail: detailKey,
      inbox,
      busy,
      modalOpen,
      settings: Boolean(settings),
      pending,
      candidates,
      canDeleteCurrentBoard,
      removableBoards,
    })
  }, [onShell, state, board, currentPage, rows, detailKey, inbox, busy, modalOpen, settings, pending, candidates, canDeleteCurrentBoard, removableBoards])
  if (!state || !board) {
    return (
      <main aria-label={labels[currentPage]}><div className="start">
        <Mark />
        <h2>{toast || (loadFailed ? "无法打开本机工作空间" : "正在打开本机工作空间…")}</h2>
        <div className="row">
          {loadFailed && <button className="primary" onClick={loadInitial}>重试</button>}
          <button className="outline" onClick={() => leave("home")}>返回首页</button>
          <button className="outline" onClick={() => location.reload()}>重新载入</button>
        </div>
      </div></main>
    )
  }
  const { jobs, boards, assets: allAssets, mode_tasks: modeTasks = [] } = state
  const assets = allAssets.filter((a) => (a.space ?? homeSpace) === boardOwner)
  const detail = rows.find(r => r.key === detailKey)
  function openRow(key: string) {
    setDetailKey(key)
    setSearching(false)
    go("detail")
  }
  const writingJobs = new Map(state.runs.filter((r) => r.job).map((r) => [r.job, r]))
  const codingJobs = new Map(state.runs.filter((r) => r.mode_task).map((r) => [r.mode_task, r]))
  const lookup = (id: number) => assets.find((a) => a.id === id)!
  const selectedAssets = selected.map(lookup).filter(Boolean)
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
    if(v==="home"||v==="tasks"||v==="learning"||v==="library"||v==="profile"){
      leave(v)
      return
    }
    if (v === "settings") {
      if (!busy) setSettings("main")
      return
    }
    setSettings(undefined)
    focusKnowledge(undefined)
    setTargetId(undefined)
    setView(v)
    show(undefined)
  }
  function changeBoard(id: number, destination: Page = "board") {
    if (id === board?.id) return go(destination)
    if (project && project.board !== id) {
      setShowProject(false)
      setProject(undefined)
      api.indexClose(project.session).catch(msg)
    }
    localStorage.setItem("board", String(id))
    setActive(id)
    setInitialGoal("")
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
  async function place(ids: number[], b = board!, at?:{x:number;y:number}) {
    const adding = ids.filter((i) => !b.scene.nodes.some((n) => n.id === i))
    if (b.scene.nodes.length + adding.length > 250)
      throw Error("资料已保留。画布最多容纳 250 个节点，请改用其他画布。")
    const folders = folderPositions(b.id)
    const positions = [...b.scene.nodes,...folders]
    const x = at?.x ?? (positions.length ? Math.max(...positions.map(n=>n.x)) + 355 : 0)
    const nodes = [
      ...b.scene.nodes,
      ...adding.map((id, i) => ({ id, x: x + 355 * Math.floor(i / 2), y: (at?.y??0) + (i % 2) * 270 })),
    ]
    const fit = at ? { ...b.scene, nodes } : fitScene({ ...b.scene, nodes },folders)
    const next =
      fit.zoom <= 0.15
        ? { ...fitScene({ ...b.scene, nodes: nodes.filter((n) => ids.includes(n.id)) }), nodes }
        : fit
    await commit({ op: "save", board: b.id, revision: b.revision, scene: next })
    setUndo((s) => [...s.slice(-39), b.scene])
    setRedo([])
    select(ids)
    go("board")
  }
  function extract(ids:number[]){
    chooseSources(ids)
    setLegacyKnowledge(false)
    go("knowledge")
  }
  const affected=(id:number)=>[...atoms,...library].filter(a=>a.source===id&&
    (a.state==="active"||a.state==="candidate")).length
  const handleFolderImport:FolderImport=(snapshot,ids,action,at)=>{
    update(snapshot)
    if(action==="library"){ notify("已复制 "+ids.length+" 份资料到本机"); return }
    if(action==="knowledge"){extract(ids);return}
    void safely(async()=>{
      const current=snapshot.boards.find(b=>b.id===board.id)
      if(!current)throw Error("请重新打开画布。")
      await place(ids,current,at)
      if(action==="task") {
        notify("已选择资料，请输入任务目标。")
        setFocusTask(true)
      }
    })
  }
  const importFiles = (prev?: number) =>
    safely(async () => {
      const result = await api.importFiles(prev, prev ? undefined : boardSpaceTag)
      if (!result) return
      update(result.snapshot)
      show(undefined)
      if (view === "board" && !prev) await place(result.ids)
      notify(
        prev ? "已保存新版本，画布上的原引用保持不变" : "已导入 " + result.ids.length + " 份资料",
      )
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
          ? { op: "board", name: name.trim(), ...(createSpaceTag ? { space: createSpaceTag } : {}) }
          : dialog === "rename"
            ? { op: "rename", name: name.trim(), board: board!.id }
            : { op: "note", name: name.trim(), text: note, previous, ...(previous ? {} : boardSpaceTag ? { space: boardSpaceTag } : {}) },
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
  async function disconnectFolders(){
    if (locking.current) throw Error("请等待当前操作完成后再切换。")
    const session = indexSessionRef.current
    if (session) {
      try { await api.indexClose(session) }
      catch (e) { if(indexSessionRef.current===session)throw e }
      indexSessionRef.current = undefined
      setProject(undefined)
    }
    if (board && inbox.length) await api.inboxDisconnect(board.id)
  }
  async function openPersonal(mode:"work"|"history"|"custom"){
    let savedPlan:string|undefined
    await safely(async()=>{
      await preparePersonal()
      const result=await api.openWork(mode)
      if(mode==="custom"&&result.status!=="closed"){notify("请在 Windows 个人试用包中打开自定义模型。");return}
      if(result.status==="setup")return
      if(result.status!=="closed"){notify("暂时无法打开 ChatGPT 任务，请重试。");return}
      if(result.projectPlan){
        if(working){notify("计划已保存，本机任务结束后可在任务中心查看。");return}
        savedPlan=result.projectPlan
      }else if(result.asset!==undefined){
        const fresh=await commit({op:"state"})
        search("");filterBy("全部")
        go("library")
        revealSaved(fresh,result)
      }
    })
    // Navigation owns the disconnect and must run after the child lock releases.
    if(savedPlan)projects.open({kind:"plan",id:savedPlan})
  }
  function openHit(hit:SearchHit) {
    if (busy) return
    setSearching(false)
    if(hit.type==="project"){
      projects.open(hit.hit)
      return
    }
    if(hit.type==="code"&&project?.session===hit.session&&project.board===board?.id){
      setSettings(undefined)
      setRevealCode(hit)
      setShowProject(true)
      return
    }
    if(hit.type==="inbox"&&inbox.some(s=>s.session===hit.session&&s.revision===hit.revision&&
        !s.changed&&s.entries.some(f=>f.id===hit.id))){
      go("inbox")
      setRevealInbox(hit)
      return
    }
    if (hit.type==="task" && rows.some(row=>row.key===hit.key)) return openRow(hit.key)
    if (hit.type==="board" && boards.some(b=>b.id===hit.id))
      return changeBoard(hit.id)
    if (hit.type==="asset") {
      const asset = latest.find(a=>a.id===hit.id)
      if (asset) { go("library"); show(asset); return }
    }
    if (hit.type==="library") {
      extract([])
      setScope(hit.scope)
      setTargetId(hit.id)
      return
    }
    if (hit.type==="atom") {
      const atom = data?.atoms.find(a=>a.id===hit.id)
      if (atom && boards.some(b=>b.id===atom.board)) {
        changeBoard(atom.board,"knowledge")
        setLegacyKnowledge(true)
        focusKnowledge({id:atom.id})
        return
      }
    }
    notify("内容已变化，请重新搜索")
  }
  const canvasActive = view === "board" && !settings && !modalOpen && !busy && !navigating
  return (
    <>
      <main aria-label={labels[currentPage]} className={settings ? "show-settings" : undefined} inert={modalOpen || navigating}>
        {settings && <SettingsPage appearance={appearance} openTasks={openPersonal} personal={settings==="personal"}
          projects={projects.state?.spaces} currentSpace={activeSpace} transition={api.projects.transition}
          busy={busy} back={()=>setSettings(undefined)}
        />}
        {(view==="board" || view==="library") && <header className="page-actions">
          {view==="board" && <>
            <strong className="board-title ct-cut">{board.name}</strong>
            <span className="saved">{busy?"保存中…":"已保存"}</span>
          </>}
          {view==="library" && <div className="library-tabs" role="tablist" aria-label="我的文件视图">
            <button type="button" role="tab" aria-selected="false" onClick={()=>leave("library")}>全部文件与成果</button>
            <button type="button" role="tab" aria-selected="true" className="active">画布资料</button>
          </div>}
          <div className="grow"/>
          <button className="outline" onClick={()=>openDialog("note")}>新建笔记</button>
          <button className="primary" onClick={()=>importFiles()} disabled={busy}>导入资料</button>
          {view==="board"&&<div className="board-more" ref={boardMoreRef}>
            <button type="button" className="outline" disabled={busy} aria-expanded={boardMore} onClick={()=>setBoardMore(v=>!v)}>
              更多<ChevronDown size={14}/>
            </button>
            {boardMore&&<div className="board-more-menu">
              <button type="button" onClick={()=>{setBoardMore(false);openDialog("rename")}}>
                <PencilLine size={15}/><span>重命名画布</span>
              </button>
              <button type="button" onClick={()=>{setBoardMore(false);void safely(async()=>{await api.inboxOpen(board.id)})}}>
                <FolderPlus size={15}/><span>连接本机文件夹</span>
              </button>
              <button type="button" onClick={()=>{setBoardMore(false);setShowProject(true)}}>
                <FolderOpen size={15}/><span>浏览项目源码目录</span>
              </button>
              <hr className="board-more-sep"/>
              <button type="button" className="danger" disabled={!canDeleteCurrentBoard}
                title={canDeleteCurrentBoard?"移除当前空画布":boards.length<=1?"至少保留一张画布":"清空画布内的资料和关联记录后可移除"}
                onClick={()=>{setBoardMore(false);void deleteBoard(board.id)}}>
                <Trash2 size={15}/><span>移除空画布</span>
              </button>
            </div>}
          </div>}
        </header>}
        <div className="workspace">
          {view==="detail" && (detail?
            <TaskDetail key={detailKey} row={detail} state={state} show={show} decide={decide}
              decideMode={decideMode} busy={busy} back={()=>go("tasks")}
              openRound={openRow}
              stop={r=>safely(()=>commit({op:"chief_cancel",key:r.task.key}))}/>
            :<button onClick={()=>go("tasks")}>任务记录已变化，返回任务中心</button>)}

          {view === "board" && (
            <>
              <Canvas
                inbox={inbox} onFolderImport={handleFolderImport} affected={affected}
                projects={projects}
                active={canvasActive}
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
                canDeleteBoard={canDeleteCurrentBoard}
                deleteBoard={() => void deleteBoard(board.id)}
                onEmptyChange={setCanvasEmpty}
              />
              <CanvasTask key={"task:"+board.id} selected={selectedAssets} busy={busy} initial={initialGoal}
                projectName={boardProjectName}
                submit={goal=>{
                  if(!canvasAllowed||boardOwner!==activeSpace){notify("请先切换到该画布所属项目，再从画布发起任务。");return}
                  leave("home",goal,board.id,selected)
                }}
                swap={()=>select(ids=>[...ids].reverse())} clear={()=>select([])}/>
            </>
          )}
          {view==="knowledge"&&!legacyKnowledge&&<KnowledgeHub
            scope={scope} changeScope={setScope} projects={projects.state?.spaces??[]} target={targetId}
            state={state} sources={sources} key={scope} ids={extractIds} choose={chooseSources}
            update={update} open={show} changed={()=>refreshLibrary(n=>n+1)}
            settings={()=>setSettings("main")} legacy={atoms.length?()=>setLegacyKnowledge(true):undefined}
          />}
          {view === "knowledge" && legacyKnowledge && <section>
            <div className="knowledge-return"><button className="link" onClick={()=>extract([])}>返回项目知识库</button></div>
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
                const inputs=[...new Set([a.source,...atoms.filter(k=>k.id===a.requires).map(k=>k.source)])]
                void safely(async()=>{
                  await place(inputs)
                  setInitialGoal("生成资料覆盖报告")
                  notify("已选中知识的原始资料。请核对版本，知识规则需在项目中独立确认。")
                })
              }}
            />
          </section>}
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
          {view === "inbox" && (
            <section className="apps plugin-center">
              <FolderPane key={board.id} board={board.id} inbox={inbox} onImport={handleFolderImport} affected={affected}/>
            </section>
          )}
          {view === "apps" && (
            <PluginCenter
              key={board.id}
              boardName={board.name}
              registry={state.plugins}
              board={board.id}
              boardRevision={board.revision}
              busy={busy}
              configure={(id, enabled) =>
                safely(async () => {
                  await commit({ op: "plugin_configure", id, enabled, expected_revision: state.plugins.revision })
                })
              }
              open={(kind) => {
                setInitialGoal(kind==="poster"?"海报：":"资料查重")
                go("board")
              }}
            />
          )}
        </div>
      </main>
      {searching&&<WorkspaceSearch rows={rows} boards={boards} assets={latest} atoms={state.atoms}
        projects={projects.state} library={library} inbox={inbox} project={project?.board===board.id?project:undefined}
        open={openHit} close={()=>setSearching(false)}/>}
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
              {sources.some(a=>a.id===preview.id)&&<button className="link" disabled={busy}
                onClick={()=>extract([preview.id])}><Sparkles size={14}/>本机摘录</button>}
              {sources.some((a) => a.id === preview.id) && (
                <button
                  title="手动添加到旧画布知识"
                  className="link"
                  disabled={busy}
                  onClick={() => {
                    go("knowledge")
                    setLegacyKnowledge(true)
                    setEditor({ source: preview.id })
                  }}
                >
                  <BookOpen size={14} />
                  手动添加到旧画布
                </button>
              )}
              {preview.id === versions[0].id && preview.origin !== "output" && (
                <>
                  {textFile(preview) && preview.mime === "text/markdown" && !preview.folder_key ? (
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
            {savedCopy===preview.id&&<p className="ct-copy-next">原始副本可保留在资料空间，执行前请重新选择来源。</p>}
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
              {savedCopy===preview.id&&<button className="primary" disabled={busy} onClick={()=>safely(async()=>{
                await place([preview.id])
                setInitialGoal("生成资料覆盖报告")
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
          initialGoal={entry.indexGoal??""}
          close={() => {setRevealCode(undefined);setShowProject(false)}}
          busy={busy || !!working}
          review={({ snapshot, ids }, seed) => {
            update(snapshot)
            setUndo((s) => [...s.slice(-39), board.scene])
            setRedo([])
            select(ids)
            setRevealCode(undefined)
            setShowProject(false)
            setInitialGoal(seed.goal)
            notify("已选中源码快照。请核对目标和范围，目录权限不会转入任务。")
          }}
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
    </>
  )
}
createRoot(document.getElementById("root")!).render(
  <ProjectDesk studio={(entry,leave,appearance,projects,onShell,bridge,preparePersonal,canvasAllowed,navigating)=><Studio {...{entry,leave,appearance,projects,onShell,bridge,preparePersonal,canvasAllowed,navigating}}/>}/>
)
