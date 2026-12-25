import {text as tr,uiLocale,uiStatus} from "../../shared/uiLocale"
import React, { useEffect, useRef, useState } from "react"
import {
  ChevronRight,
  SquarePen, ListChecks, FolderOpen, Blocks, Activity, Gauge,
  PanelsTopLeft, UserRound, Settings,
  CodeXml, FileText, Plus, X,
} from "lucide-react"
import type { Asset, Board, ChiefRun, Job, ModeTask, Snapshot, TaskMode } from "../../shared/desktop"
import { clean, isImage, Picture } from "../features/canvas/board"
import { ModeDecisions, ModeEvidence, PatchViewer, type ModeDecision } from "../features/tasks/taskModes"
import { invalidRoundJobs, roundSource, parentSource, findFollowup, roundTitle } from "../../shared/rounds"
import { RunCard, RunDetails, stage } from "../features/tasks/writing"
import { Citations } from "../features/knowledge/knowledge"
import {GoalBubble} from "../features/chat/conversation"
import mark from "../assets/centaurus.svg"
import "./centaurus.css"

export const labels = {
  get home(){return tr("nav.home")}, get tasks(){return tr("nav.tasks")}, get console(){return tr("nav.console")}, get library(){return tr("nav.library")},
  get knowledge(){return tr("nav.knowledge")}, get learning(){return tr("nav.learning")}, get board(){return tr("nav.board")}, get apps(){return tr("nav.apps")}, get inbox(){return tr("nav.inbox")},
  get detail(){return tr("nav.detail")}, get settings(){return tr("nav.settings")}, get profile(){return tr("nav.profile")},
}
export type Page = keyof typeof labels
export type Row = {
  key: string
  board: number
  title: string
  status: string
  pending: boolean
  mode: TaskMode
  created: number
  run?: ChiefRun
  job?: Job
  task?: ModeTask
}
const outcomes = {
  pending: "待确认", accepted: "已完成", rejected: "未采用", revoked: "已撤回",
  partial: "部分完成", blocked: "等待验证", stale: "前置失效",
}

// A delivered run and its job are one decision. The run key survives the handoff.
export function taskRows(state: Snapshot) {
  const rows: Row[] = []
  const invalid=invalidRoundJobs(state)
  const jobs = new Map(state.runs.filter(r => r.job).map(r => [r.job, r]))
  const modes = new Map(state.runs.filter(r => r.mode_task).map(r => [r.mode_task, r]))
  for (const job of state.jobs) {
    const run = jobs.get(job.id)
    const pending = !invalid.has(job.id) && job.state === "pending"
    rows.push({
      key: run?.task.key ?? "job:" + job.id, mode: "work", board: job.board,
      title: run ? roundTitle(run) : job.title, job, run, created: job.created, pending,
      status: invalid.has(job.id) ? "来源失效" : pending ? job.output ? "待确认" : "待处理" : job.state === "accepted" ? "已完成" : "已关闭",
    })
  }
  for (const task of state.mode_tasks ?? []) {
    const run = modes.get(task.id)
    rows.push({
      key: run?.task.key ?? "mode:" + task.id, mode: task.task_mode, board: task.board,
      title: run?.task.goal ?? task.title, task, run, created: task.created,
      pending: task.outcome === "pending", status: outcomes[task.outcome],
    })
  }
  for (const run of state.runs) {
    if (run.job || run.mode_task) continue
    rows.push({
      key: run.task.key, mode: run.coding ? "coding" : "work", board: run.task.board,
      title: roundTitle(run), run, created: run.created, pending: false, status: stage(run),
    })
  }
  return rows.sort((a, b) => b.created - a.created)
}

export function Mark() {
  return <img className="centaurus-mark" src={mark} alt="" />
}

type Navigation = { rows: Row[]; boards: Board[]; go: (page: Page) => void; open: (key: string) => void }
type RailProps = Navigation & {
  view: Page; board?: Board; detail?: string; busy: boolean
  pending: number; candidates: number; create: () => void
  sessions?: React.ReactNode
  center?:boolean
  observe?:()=>void
  switchBoard: (id: number) => void
}
export function Rail({ rows, boards, view, board, pending, detail, busy, candidates, go, open, create, switchBoard, sessions, observe,center }: RailProps) {
  return <>
    <div className="menu">
      <button onClick={() => go("home")} className={view === "home" ? "active" : ""} aria-label={tr("nav.home")} aria-keyshortcuts="Alt+N" title={tr("nav.newTip")}>
        <SquarePen/>{tr("nav.home")}
      </button>
      {(["tasks", "library", "apps"] as const).map(k => (
        <React.Fragment key={k}>
        <button aria-label={center&&k==="tasks"?tr("center.title"):labels[k]} title={{tasks:tr(center?"center.tip":"nav.tasksTip"),library:tr("nav.libraryTip"),apps:tr("nav.extensionsTip")}[k]} className={view===k||(view==="knowledge"&&k==="library")?"active":""} onClick={() => go(k)}>
          {React.createElement({tasks:center?Gauge:ListChecks, library:FolderOpen, apps:Blocks}[k])}
          {center&&k==="tasks"?tr("center.title"):labels[k]}
          {k === "library" && !!candidates && <em>{candidates}</em>}
          {k === "tasks" && !!pending && <em>{pending}</em>}
        </button>
        {k==="tasks"&&!center&&observe&&<button aria-label={labels.console} title={tr("nav.consoleTip")}
          className={view==="console"?"active":""} onClick={observe}><Activity/>{labels.console}</button>}
        </React.Fragment>
      ))}
    </div>
    <div className="boards">
      {sessions ?? <>
        <div className="nav-label">{tr("nav.myBoards")}<button disabled={busy} aria-label={tr("nav.newBoard")} title={tr("nav.newBoard")} onClick={create}><Plus/></button></div>
        {boards.map(b => {
          const lines = rows.filter(r => r.board === b.id).slice(0, 4)
          return <div className="ct-board" key={b.id}>
            <button className={b.id === board?.id && view === "board" ? "current" : ""}
              disabled={busy} onClick={() => switchBoard(b.id)}>
              <PanelsTopLeft/><span>{b.name}</span>
            </button>
            {!!lines.length && <div className="ct-branch">
              {lines.map(r => <button key={r.key} title={r.title}
                aria-label={tr("workspace.openTask")+" · " + r.title}
                className={view === "detail" && r.key === detail ? "here" : ""}
                onClick={() => open(r.key)}>{r.mode === "coding" ? <CodeXml/> : <FileText/>}<span>{r.title}</span></button>)}
            </div>}
          </div>
        })}
      </>}
    </div>
    <footer>
      <button className="personal-space-entry" aria-label={tr("nav.profile")} title={tr("nav.profileTip")}
        aria-current={view==="profile"?"page":undefined} disabled={busy} onClick={()=>go("profile")}>
        <span className="personal-avatar" aria-hidden="true"><UserRound/></span>
      </button>
      <button className="settings-entry" aria-label={tr("nav.settings")} title={tr("nav.settingsTip")}
        aria-current={view==="settings"?"page":undefined} onClick={()=>go("settings")}><Settings aria-hidden="true"/></button>
    </footer>
  </>
}

// No custom key handling can turn a search result or a picker into an approval.
export function Sheet({ title, close, variant = "modal", children }: {
  title: string; close: () => void; variant?: "modal" | "drawer"; children: React.ReactNode
}) {
  const ref = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const dialog = ref.current!
    dialog.showModal()
    return () => dialog.close()
  }, [])
  return <dialog className={variant === "drawer" ? "ct-sheet ct-drawer" : "ct-sheet"} aria-label={title} ref={ref}
    onCancel={e => { e.preventDefault(); close() }}
    onClick={e => { if (e.target === e.currentTarget) close() }}>
    <div className="ct-sheet-body">
      <div className="row spread ct-sheet-head"><h2>{title}</h2><button aria-label={tr("common.close")} onClick={close}><X size={18}/></button></div>
      <div className="ct-sheet-content">{children}</div>
    </div>
  </dialog>
}

export function Line({ row, boards, open }: { row: Row; boards: Board[]; open: (k: string) => void }) {
  const coding = row.mode === "coding"
  return <button className="ct-line" onClick={() => open(row.key)}>
    <span className={coding ? "ct-glyph code" : "ct-glyph"}>{coding ? <CodeXml/> : <FileText/>}</span>
    <span className="ct-cut">{row.title}</span>
    <small className="ct-cut">{boards.find(b => b.id === row.board)?.name}</small>
    <span className="grow" />
    <span className={row.pending ? "ct-status pending" : "ct-status"}>{uiStatus(row.status)}</span>
    <time>{new Date(row.created).toLocaleString(uiLocale(),{ month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit",hour12:false })}</time>
  </button>
}

export function TaskDetail({ row, state, show, busy, decide, decideMode, stop, back,
  openRound }: {
  openRound:(key:string)=>void
  row: Row; state: Snapshot; show:(a:Asset)=>void; busy:boolean
  decide:(j:Job, accept:boolean)=>void; decideMode:ModeDecision; stop:(run:ChiefRun)=>void; back:()=>void
}) {
  const { job, task, run } = row
  const source=run?undefined:task?roundSource(state,"report",task.id):job?roundSource(state,"inspect",job.id):undefined
  const followup=source&&findFollowup(state,source)
  const parent=run&&parentSource(state,run)
  const unavailable=!!run?.task.key.startsWith("wp2-")&&!parent?.accepted
  const asset = state.assets.find(a=>a.id===(job?.output??task?.output))
  const [body, setBody]=useState<string>()
  const [failed, setFailed]=useState(false)
  const [expanded, setExpanded]=useState(()=>window.innerWidth>=1180)
  const files=(task?.inputs??job?.inputs??run?.task.inputs??[]).map(id=>state.assets.find(a=>a.id===id)).filter((a):a is Asset=>!!a)
  const blocked=!!job?.after && (state.jobs.find(j=>j.id===job.after)?.state!=="accepted"||invalidRoundJobs(state).has(job.after))
  const text=asset?.mime.startsWith("text/") || asset?.mime==="application/json"
  useEffect(()=>{
    let active=true
    setBody(undefined)
    setFailed(false)
    if (asset && text) window.harness.read(asset.id)
      .then(b=>{if(active)setBody(new TextDecoder().decode(Uint8Array.from(atob(b), c=>c.charCodeAt(0))))})
      .catch(()=>{if(active)setFailed(true)})
    return ()=>{active=false}
  },[asset?.id,text])
  const checks=run?.progress.history?.at(-1)?.verification
  const detail=<>
    <h3>本次输入 · {files.length} 份</h3>
    {files.map(a=><button key={a.id} className="ct-option" onClick={()=>show(a)}>
      <span className="ct-cut">{clean(a)}</span><small>v{a.version}</small>
      {run?.targets?.length?<small>{run.targets.some(t=>t.id===a.id)?"补丁范围":"只读"}</small>:null}
    </button>)}
    {job?.plugin&&<p className="ct-note">插件 · {job.plugin.tool}</p>}
    {job&&<Citations job={job} atoms={state.atoms} open={id=>{const file=state.assets.find(a=>a.id===id);if(file)show(file)}}/>}
    {job?.after&&<p className="ct-note">前置任务 · {state.jobs.find(j=>j.id===job.after)?.title} · {blocked?"未完成":"已完成"}</p>}
    {task&&<ModeEvidence task={task} state={state} run={run} show={show}/>}
    {run&&<RunDetails run={run} files={state.assets}/>}
  </>
  return <div className="ct-thread">
    <article>
      <div className="row"><button className="ct-minor" onClick={back}>全部任务</button>
        <small>{row.mode==="work"?"Work":"Coding"} · {state.boards.find(b=>b.id===row.board)?.name}</small>
        <span className="grow"/>
        <button className="link" onClick={()=>setExpanded(!expanded)}>{expanded?"收起详情":"任务详情"}</button>
      </div>
      <GoalBubble text={run?.task.goal??row.title} busy={busy}/>
      <div className="row ct-sender"><Mark/><b>Centaurus</b><small>{uiStatus(row.status)}</small></div>
      {parent&&<button className="link" disabled={busy} onClick={()=>openRound((parent.kind==="report"?"mode:":"job:")+parent.id)}>
        查看来源任务 · {parent.title}
      </button>}
      {unavailable&&<p className="k-warning">来源验收已失效，当前记录仅供查阅，不能继续验收。</p>}
      {run&&!job&&!task&&<RunCard run={run} sources={files} stop={()=>stop(run)}/>}
      {asset&&<div className="ct-result">
        <button className="ct-option" onClick={()=>show(asset)}>
          <FileText size={18}/><span className="ct-cut">{asset.name}</span><small>v{asset.version}</small><span className="grow"/>查看成果<ChevronRight size={15}/>
        </button>
        <div className="ct-result-body">
          {isImage(asset)?<Picture asset={asset}/>:failed?<p role="alert">成果暂时无法读取，请重新打开核对。</p>
           :text?body===undefined?"正在读取…":asset.mime==="text/x-diff"?<PatchViewer text={body}/>:<pre>{body}</pre>
           :<button onClick={()=>show(asset)}>查看文件</button>}
        </div>
      </div>}
      {row.mode==="coding"&&<div className="ct-note">
        {checks?`末轮函数用例通过 ${checks.results.filter(x=>x.passed).length} / ${checks.results.length}`:"无函数验证记录"}
        {" · 工程未运行 · 未写回"}
      </div>}
      {task&&<ModeEvidenceSummary task={task}/>}
      {blocked&&<p className="ct-note">需要先完成前置任务。</p>}
      <div className="row ct-decisions">
        <span className="ct-status">{uiStatus(row.status)}</span><span className="grow"/>
        {task&&<ModeDecisions task={task} busy={busy||failed||(text&&body===undefined)} decide={decideMode}/>}
        {job&&job.state==="pending"&&!unavailable&&<>
          <button className="outline" disabled={busy} onClick={()=>decide(job,false)}>{asset?"不采用":"关闭待办"}</button>
          <button className="primary" disabled={busy||blocked||failed||(text&&body===undefined)}
            onClick={()=>decide(job,true)}>{asset?"验收通过":"完成待办"}</button>
        </>}
      </div>
      {followup&&<button className="link" disabled={busy} onClick={()=>openRound(followup.task.key)}>查看历史后续任务</button>}
    </article>
    {expanded&&<aside aria-label={tr("nav.detail")} className="ct-proof">
      <h2>{tr("nav.detail")}</h2>{detail}
    </aside>}
  </div>
}

function ModeEvidenceSummary({task}:{task:ModeTask}) {
  if(task.action==="report")return <p className="ct-note">正文覆盖 {task.covered} / {task.total}</p>
  if(task.outcome==="blocked")return <p className="ct-note">要求的测试证据尚未取得，暂不能验收。</p>
  return null
}
