import React, { useEffect, useLayoutEffect, useRef, useState } from "react"
import {
  ArrowUp, BriefcaseBusiness, Check, ChevronDown, ChevronRight,
  CodeXml, FileSearch, FileText, Folder, Grid2x2Plus,
  Monitor, Paperclip, PenLine, Plus, ShieldCheck, X,
} from "lucide-react"
import type { Asset, Board, ChiefRun, Job, ModeTask, Snapshot, TaskMode } from "../shared"
import { clean, isImage, Picture } from "./board"
import { ModeDecisions, ModeEvidence, PatchViewer, type ModeDecision } from "./taskModes"
import { RunCard, RunDetails, isActive, stage } from "./writing"
import { Citations } from "./knowledge"
import mark from "./centaurus.svg"
import "./centaurus.css"
import { PersonalSettings } from "./personal"

export const labels = {
  home: "新建任务", tasks: "任务中心", library: "资料空间",
  knowledge: "知识库", board: "无限画布", apps: "Mini App",
  detail: "任务详情",
}
export type Page = keyof typeof labels
type Row = {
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
  pending: "待验收", accepted: "已验收", rejected: "已拒绝", revoked: "已撤回",
  partial: "部分完成", blocked: "等待验证", stale: "前置失效",
}

// A delivered run and its job are one decision. The run key survives the handoff.
export function taskRows(state: Snapshot) {
  const rows: Row[] = []
  const jobs = new Map(state.runs.filter(r => r.job).map(r => [r.job, r]))
  const modes = new Map(state.runs.filter(r => r.mode_task).map(r => [r.mode_task, r]))
  for (const job of state.jobs) {
    const run = jobs.get(job.id)
    const pending = job.state === "pending"
    rows.push({
      key: run?.task.key ?? "job:" + job.id, mode: "work", board: job.board,
      title: run?.task.goal ?? job.title, job, run, created: job.created, pending,
      status: pending ? job.output ? "待验收" : "待处理" : job.state === "accepted" ? "已验收" : "已关闭",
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
      title: run.task.goal, run, created: run.created, pending: false, status: stage(run),
    })
  }
  return rows.sort((a, b) => b.created - a.created)
}

export function Mark() {
  return <img className="centaurus-mark" src={mark} alt="" />
}

type Navigation = { rows: Row[]; boards: Board[]; go: (page: Page) => void; open: (key: string) => void }
type RailProps = Navigation & {
  view: Page; board: Board; detail?: string; busy: boolean
  pending: number; candidates: number; create: () => void
  switchBoard: (id: number) => void; fold: () => void; find: () => void
}
export function Rail({ rows, boards, view, board, pending, detail, busy, candidates, go, open, create, switchBoard, fold, find }: RailProps) {
  return <>
    <div className="brand">Centaurus<button onClick={fold} aria-label="收起侧栏">收起</button></div>
    <div className="menu">
      <button onClick={() => go("home")} className={view === "home" ? "active" : ""} aria-label="新建任务">
        新建任务<kbd>Alt N</kbd>
      </button>
      <button onClick={find} aria-label="搜索任务">搜索<kbd>Ctrl K</kbd></button>
      {(["tasks", "library", "knowledge", "apps", "board"] as const).map(k => (
        <button key={k} aria-label={labels[k]} className={view === k ? "active" : ""} onClick={() => go(k)}>
          {labels[k]}
          {k === "knowledge" && !!candidates && <em>{candidates}</em>}
          {k === "tasks" && !!pending && <em>{pending}</em>}
          {k === "apps" && <small>技能与插件</small>}
        </button>
      ))}
    </div>
    <div className="nav-label">我的画布<button disabled={busy} aria-label="新建画布" onClick={create}>新建</button></div>
    <div className="boards">
      {boards.map(b => {
        const lines = rows.filter(r => r.board === b.id).slice(0, 4)
        return <div className="ct-board" key={b.id}>
          <button className={b.id === board.id && view === "board" ? "current" : ""}
            disabled={busy} onClick={() => switchBoard(b.id)}>
            <span>{b.name}</span>
          </button>
          {!!lines.length && <div className="ct-branch">
            {lines.map(r => <button key={r.key} title={r.title}
              aria-label={"打开任务 · " + r.title}
              className={view === "detail" && r.key === detail ? "here" : ""}
              onClick={() => open(r.key)}><span>{r.title}</span></button>)}
          </div>}
        </div>
      })}
    </div>
    <PersonalSettings />
    <footer>
      <div><b>个人空间</b><small>仅在本机</small></div>
      <ReadingSettings />
    </footer>
  </>
}

const readingOptions = [
  ["compact", "紧凑", 14, 13, 12],
  ["standard", "标准", 16, 14, 13],
  ["large", "大号", 18, 16, 15],
] as const
const readingKey = "centaurus.readingSize"

function ReadingSettings() {
  const [open, setOpen] = useState(false)
  const [saved, setSaved] = useState(true)
  const [size, setSize] = useState(() => {
    try {
      const stored = localStorage.getItem(readingKey)
      return readingOptions.find(([id]) => id === stored) ?? readingOptions[1]
    } catch {
      return readingOptions[1]
    }
  })
  useLayoutEffect(() => {
    document.documentElement.dataset.reading = size[0]
  }, [size])

  function selectSize(option: typeof readingOptions[number]) {
    setSize(option)
    try {
      localStorage.setItem(readingKey, option[0])
      setSaved(true)
    } catch {
      setSaved(false)
    }
  }

  return <>
    <button className="ct-type-button" aria-haspopup="dialog" onClick={() => setOpen(true)}>字号设置</button>
    {open && <Sheet title="字号设置" close={() => setOpen(false)}>
      <fieldset className="type-options">
        <legend>阅读字号</legend>
        <div className="type-choices">
          {readingOptions.map(option => (
            <label key={option[0]}>
              <input type="radio" name="reading" value={option[0]} checked={size === option}
                onChange={() => selectSize(option)} />
              {option[1]}
            </label>
          ))}
        </div>
        <div className="type-preview">
          示例正文与代码
          <code>return price * count</code>
          <small aria-live="polite">正文 {size[2]} · 步骤与代码 {size[3]} · 辅助文字 {size[4]} px</small>
        </div>
      </fieldset>
      <small role="status">{saved ? "默认为标准字号，更改后自动保存在本机。" : "无法保存字号，本次更改仅在当前窗口生效。"}</small>
    </Sheet>}
  </>
}

// No custom key handling can turn a search result or a picker into an approval.
export function Sheet({ title, close, children }: {
  title: string; close: () => void; children: React.ReactNode
}) {
  const ref = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const dialog = ref.current!
    dialog.showModal()
    return () => dialog.close()
  }, [])
  return <dialog className="ct-sheet" aria-label={title} ref={ref}
    onCancel={e => { e.preventDefault(); close() }}
    onClick={e => { if (e.target === e.currentTarget) close() }}>
    <div className="ct-sheet-body">
      <div className="row spread"><h2>{title}</h2><button aria-label="关闭" onClick={close}><X size={18}/></button></div>
      {children}
    </div>
  </dialog>
}

function Line({ row, boards, open }: { row: Row; boards: Board[]; open: (k: string) => void }) {
  const coding = row.mode === "coding"
  return <button className="ct-line" onClick={() => open(row.key)}>
    <span className={coding ? "ct-glyph code" : "ct-glyph"}>{coding ? <CodeXml/> : <FileText/>}</span>
    <span className="ct-cut">{row.title}</span>
    <small className="ct-cut">{boards.find(b => b.id === row.board)?.name}</small>
    <span className="grow" />
    <span className={row.pending ? "ct-status pending" : "ct-status"}>{row.status}</span>
    <time>{new Date(row.created).toLocaleString("zh-CN",{ month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit",hour12:false })}</time>
  </button>
}

export function SearchTasks({ rows, boards, open, close }: Omit<Navigation,"go"> & {close:()=>void}) {
  const [query, set] = useState("")
  const found = rows.filter(r =>
    [r.title, boards.find(b=>b.id===r.board)?.name, r.status].join(" ").toLowerCase().includes(query.trim().toLowerCase()))
  return <Sheet title="搜索任务" close={close}>
    <input className="field" autoFocus placeholder="搜索目标、画布或状态" aria-label="搜索目标" value={query}
      onChange={e=>set(e.target.value)}
      onKeyDown={e=>{ if (!e.nativeEvent.isComposing && e.key==="Enter" && found[0]) open(found[0].key) }}/>
    {found.map(r=><Line row={r} boards={boards} key={r.key} open={open}/>)}
    {!found.length && <p className="ct-note">{rows.length ? "没有匹配的任务" : "还没有任务"}</p>}
  </Sheet>
}

const intents = {
  write: "本机写作", brief: "资料简报", todo: "新建待办", report: "覆盖报告",
  index: "项目工作区", code: "AI 改代码", review: "源码检查", patch: "生成补丁",
}
export type Intent = keyof typeof intents
export type Draft = { goal:string; ids:number[]; intent?: Intent }
export const blank = ():Draft=>({ goal:"", ids:[] })
type HomeProps = Navigation & {
  state:Snapshot; board:Board; mode:TaskMode; draft:Draft; busy:boolean; running?:ChiefRun
  switchMode:(m:TaskMode)=>void; chooseBoard:(id:number)=>void; change:(d:Draft)=>void
  submit:(intent:Intent)=>void; upload:()=>void
}
export function Home({ state, board, boards, mode, draft, busy, rows, running, open, go,
  switchMode, chooseBoard, change, submit, upload }:HomeProps) {
  const work = mode === "work"
  const [sheet,setSheet]=useState<"sources"|"board"|"action"|"scope"|"models">()
  const ref=useRef<HTMLTextAreaElement>(null)
  const options:Intent[]=work?["write","brief","report","todo"]:["index","code","review","patch"]
  const intent=draft.intent ?? (work ? state.modelsReady ? "write":"todo" : "index")
  const items=board.scene.nodes.map(n=>state.assets.find(a=>a.id===n.id)).filter((a):a is Asset=>!!a)
  const model=intent==="write"||intent==="code"
  const selected=draft.ids.map(i=>items.find(a=>a.id===i)).filter((a):a is Asset=>!!a)
  const unsuited=selected.length!==draft.ids.length || selected.some(a=>state.mode_tasks?.some(t=>t.output===a.id))
  const pending=rows.filter(r=>r.pending)
  const visible=rows.filter(r=>r.pending||r.run&&isActive(r.run))
  const close=()=>setSheet(undefined)
  const choose=(action:Intent)=>{
    change({...draft,intent:action})
    close()
    ref.current?.focus()
  }
  const toggle=(id:number)=>change({...draft,ids:draft.ids.includes(id)?draft.ids.filter(i=>i!==id):[...draft.ids,id]})
  const hasGoal=!!draft.goal.trim()
  const max=intent==="todo"||intent==="brief"?90:500
  const blocked=busy||(!hasGoal && intent!=="index")||draft.goal.trim().length>max
  const send=()=>{
    if (blocked) return
    if (intent!=="index" && unsuited) return setSheet("sources")
    if (model && !state.modelsReady) return setSheet("models")
    if (intent!=="index" && !["todo","write"].includes(intent) && !selected.length) return setSheet("sources")
    submit(intent)
  }
  return <section className="ct-start">
    <div className="ct-home">
      <div className="ct-hero"><Mark/><h1>今天想完成什么？</h1></div>
      <div className="ct-composer">
        <div className="row">
          <div className="ct-switch">
            {(["work","coding"] as const).map(m=><button key={m} aria-pressed={mode===m} disabled={busy}
              onClick={()=>{switchMode(m);requestAnimationFrame(()=>document.querySelector<HTMLTextAreaElement>(".ct-composer textarea")?.focus())}}>
              {m==="work"?<BriefcaseBusiness/>:<CodeXml/>}{m==="work"?"Work":"Coding"}
            </button>)}
          </div>
          <span className="grow"/>
          <button onClick={()=>setSheet("action")} className="ct-action" aria-label="选择任务类型">
            {intents[intent]}<ChevronDown size={14}/>
          </button>
        </div>
        <textarea ref={ref} rows={2} aria-label="任务目标" value={draft.goal}
          placeholder={work?"描述你要完成的任务，或输入 / 选择操作":"描述需要检查或修改的代码，或输入 / 选择操作"}
          onChange={e=>{
            if(e.target.value==="/")setSheet("action")
            else change({...draft,goal:e.target.value})
          }}
          onKeyDown={e=>{if(e.key==="Enter"&&!e.shiftKey&&!e.nativeEvent.isComposing){e.preventDefault();send()}}}/>
        {!!selected.length && intent!=="index" && <div className="ct-attachments">
          {selected.map(a=><button key={a.id} onClick={()=>toggle(a.id)} title="移除资料">
            <span className="ct-cut">{clean(a)} · v{a.version}</span><X size={13}/>
          </button>)}
        </div>}
        <div className="ct-tools row">
          <button aria-label="添加资料" title="添加资料" onClick={()=>setSheet("sources")}><Plus size={19}/></button>
          <button aria-label="选择画布" onClick={()=>setSheet("board")} title={board.name}>
            <Folder size={16}/><span className="ct-cut">{board.name}</span><ChevronDown size={12}/>
          </button>
          <button onClick={()=>setSheet("scope")}><ShieldCheck size={16}/>权限范围</button>
          <span className="grow"/>
          {work&&<button onClick={()=>window.dispatchEvent(new Event("centaurus-personal"))} title="另开个人文本任务，不带入画布内容">ChatGPT</button>}
          <button onClick={()=>setSheet("models")} aria-label="本机能力"><Monitor size={16}/>
            {model&&state.modelsReady?work?"Qwen2.5":"Qwen2.5 Coder":"本机工具"}<ChevronDown size={12}/>
          </button>
          <button className="ct-send" aria-label="继续任务" disabled={blocked}
            title={intent==="index"?"打开只读项目工作区":"预览任务"} onClick={send}><ArrowUp size={20}/></button>
        </div>
      </div>
      {draft.goal.trim().length>max && <p role="alert" className="ct-note">请将本次目标缩短至 {max} 字以内。</p>}
      {unsuited && intent!=="index" && <p className="ct-note">输入已变化或包含需单独引用的前置成果，请重新选取。</p>}
      {model && !!running && <button className="ct-note" onClick={()=>open(running.task.key)}>本机正在执行任务，查看进度</button>}
      <div className="ct-quick">
        {options.slice(0,3).map((id,i)=>{
          const Icon=[work?PenLine:Folder,work?FileText:CodeXml,FileSearch][i]
          return <button key={id} onClick={()=>id==="index"?submit(id):choose(id)} disabled={busy||(id==="index"&&draft.goal.trim().length>500)}>
            <Icon size={16}/>{intents[id]}
          </button>
        })}
        <button onClick={()=>setSheet("action")}><Grid2x2Plus size={15}/>更多</button>
      </div>
      <div className="ct-resume">
        <div className="row spread"><h3>{pending.length?"待你处理":visible.length?"进行中":rows.length?"最近任务":"从当前画布开始"}</h3>
          <button className="ct-minor" onClick={()=>go(rows.length?"tasks":"board")}>{rows.length?"全部任务":"打开画布"}<ChevronRight size={14}/></button>
        </div>
        {(visible.length?visible:rows).slice(0,4).map(r=><Line key={r.key} row={r} boards={boards} open={open}/>)}
        {!rows.length && <>
          <button className="ct-line" onClick={()=>setSheet("sources")}><span className="ct-glyph"><Paperclip/></span>选择资料
            <small className="ct-cut">{board.name} · {items.length} 份资料</small><span className="grow"/><ChevronRight size={15}/></button>
          <button className="ct-line" onClick={()=>go("apps")}><span className="ct-glyph code"><Grid2x2Plus/></span>管理技能与插件
            <small>查看本机能力</small><span className="grow"/><ChevronRight size={15}/></button>
        </>}
      </div>
    </div>
    {sheet==="action"&&<Sheet title="选择任务类型" close={close}>
      {options.map(id=><button className="ct-option" key={id} onClick={()=>choose(id)}>
        {intents[id]}<span className="grow"/>{intent===id&&<Check size={16}/>}
      </button>)}
      <button className="ct-option" onClick={()=>go("apps")}>技能与插件</button>
    </Sheet>}
    {sheet==="board"&&<Sheet title="选择画布" close={close}>
      <p className="ct-note">每个画布独立保留本次会话的草稿和选区。选择画布不会授予目录访问权。</p>
      {boards.map(b=><button className="ct-option" key={b.id} onClick={()=>{chooseBoard(b.id);close()}}>
        {b.name}<span className="grow"/>{board.id===b.id&&<Check size={16}/>}
      </button>)}
    </Sheet>}
    {sheet==="sources"&&<Sheet title="本次输入" close={close}>
      <p className="ct-note">{intent==="index"?"项目工作区另行选择目录。带入画布快照时将切换到源码检查。":"仅使用本画布所选快照。可在资料空间将其他版本加入画布。"}</p>
      {items.map(a=><button key={a.id} aria-pressed={draft.ids.includes(a.id)} className="ct-option"
        disabled={!draft.ids.includes(a.id)&&state.mode_tasks?.some(t=>t.output===a.id)}
        onClick={()=>toggle(a.id)}>
        <span className="ct-cut">{clean(a)}</span><small>v{a.version}</small><span className="grow"/>
        {draft.ids.includes(a.id)&&<Check size={16}/>}
      </button>)}
      <div className="row">
        <button className="link" onClick={()=>change({...draft,ids:[]})}>清空</button>
        <button onClick={()=>{close();upload()}} disabled={busy}>导入资料</button>
        <span className="grow"/><button className="primary" onClick={()=>{
          if(intent==="index"&&draft.ids.length)choose("review")
          else close()
        }}>完成</button>
      </div>
    </Sheet>}
    {sheet==="scope"&&<Sheet title="权限范围" close={close}>
      <p>处理范围限于选中的本机资料。项目目录须通过系统窗口单独选择，只读索引不会修改项目。</p>
      <p>函数验证只运行选定的 JS / TS 快照。工程执行、原目录写回和自动发布均未开放。</p>
    </Sheet>}
    {sheet==="models"&&<Sheet title="本机能力" close={close}>
      <p>{state.modelsReady?"已启用 Qwen2.5 本机写作与编程模型。":"当前可使用资料简报、待办、源码检查等本机工具。使用模型前需在 Mini App 导入或启用本机模型包。"}</p>
      <button className="outline" onClick={()=>go("apps")}>管理本机能力</button>
    </Sheet>}
  </section>
}

export function TaskDetail({ row, state, show, busy, decide, decideMode, stop, back }: {
  row: Row; state: Snapshot; show:(a:Asset)=>void; busy:boolean
  decide:(j:Job, accept:boolean)=>void; decideMode:ModeDecision; stop:(run:ChiefRun)=>void; back:()=>void
}) {
  const { job, task, run } = row
  const asset = state.assets.find(a=>a.id===(job?.output??task?.output))
  const [body, setBody]=useState<string>()
  const [failed, setFailed]=useState(false)
  const [expanded, setExpanded]=useState(()=>window.innerWidth>=1180)
  const files=(task?.inputs??job?.inputs??run?.task.inputs??[]).map(id=>state.assets.find(a=>a.id===id)).filter((a):a is Asset=>!!a)
  const blocked=!!job?.after && state.jobs.find(j=>j.id===job.after)?.state!=="accepted"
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
      <h1>{row.title}</h1>
      <div className="row ct-sender"><Mark/><b>Centaurus</b><small>{row.status}</small></div>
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
        <span className="ct-status">{row.status}</span><span className="grow"/>
        {task&&<ModeDecisions task={task} busy={busy||failed||(text&&body===undefined)} decide={decideMode}/>}
        {job&&job.state==="pending"&&<>
          <button className="outline" disabled={busy} onClick={()=>decide(job,false)}>{asset?"不采用":"关闭待办"}</button>
          <button className="primary" disabled={busy||blocked||failed||(text&&body===undefined)}
            onClick={()=>decide(job,true)}>{asset?"验收通过":"完成待办"}</button>
        </>}
      </div>
    </article>
    {expanded&&<aside aria-label="任务详情" className="ct-proof">
      <h2>任务详情</h2>{detail}
    </aside>}
  </div>
}

function ModeEvidenceSummary({task}:{task:ModeTask}) {
  if(task.action==="report")return <p className="ct-note">正文覆盖 {task.covered} / {task.total}</p>
  if(task.outcome==="blocked")return <p className="ct-note">要求的测试证据尚未取得，暂不能验收。</p>
  return null
}
