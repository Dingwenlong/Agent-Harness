import React, {useEffect, useRef, useState} from "react"
import {
  ArrowLeft, ArrowRight, ArrowUpDown, BriefcaseBusiness, Check, CheckCircle2,
  ChevronDown, ChevronRight, ClipboardCheck, CodeXml, Download,
  FileText, Folder, FolderPlus, LayoutDashboard, ListChecks,
  PanelsTopLeft, Paperclip, Plus, Settings, ShieldCheck, Sparkles, SquarePen, UserRound, X,
} from "lucide-react"
import {localLabels, type ProjectState, type TaskDetail, type TaskRow,
  type LocalAction, type ProjectSource} from "../projectTasks"
import type {Snapshot,WorkExit,WorkSurface} from "../shared"
import {DesktopFrame,RailSplitter} from "./shell"
import {WorkspaceSearch,type ProjectNavigation,type ProjectHit,type SearchHit} from "./workspaceEntries"
import {Mark,Sheet,taskRows,type Page} from "./centaurus"
import {SettingsPage} from "./settings"
import {useAppearance} from "./appearancePanel"
import {PlanEvidence,ProjectPlanView} from "./projectPlanView"
import "./projectDesk.css"

export type StudioEntry={page:Page;board?:number;detail?:string;assetId?:number;atomId?:number;saved?:Extract<WorkExit,{status:"closed"}>}
type Props={studio:(entry:StudioEntry,leave:(plan?:string)=>void,appearance:ReturnType<typeof useAppearance>,projects:ProjectNavigation)=>React.ReactNode}
type Draft={goal:string;sources:ProjectSource[];ticket?:string}
const api=window.harness.projects
const labels={pending:"待验收",accepted:"已验收",rejected:"未采用"}
const actions:LocalAction[]=["checklist","report","review","patch"]
const hints={
  checklist:"每行写一项待办，也可以用分号隔开。自动去重并生成 Markdown 清单。",
  report:"给报告起个标题，例如「本周会议纪要」。每份正文将摘录前 320 字。",
  review:"描述检查范围，例如「检查上线前遗留的 TODO 和合并冲突」。仅静态检查。",
  patch:"描述变更。按顺序添加原版和候选版，生成统一差异补丁，不修改原件。",
}
const sample="核对发布清单；检查安装包；复核验收记录；检查安装包"
const time=(value:number)=>new Date(value).toLocaleString("zh-CN",{month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit",hour12:false})
const refOf=(r:TaskRow)=>({space:r.space,id:r.id})
const empty:Draft={goal:"",sources:[]}
const titleOf=(r:TaskRow)=>r.goal.replace(/\s+/g," ")
const maxSources=(action:LocalAction)=>action==="patch"?2:action==="checklist"?0:8

function Delivery({task,project,back,review,save,source}:{
  source?:number
  task:TaskDetail;project:string;back:()=>void;review:(accept:boolean)=>void;save:()=>void
}){
  const selected=useRef<HTMLDetailsElement>(null)
  useEffect(()=>{
    const item=selected.current
    if(!item)return
    item.open=true
    item.querySelector("summary")?.focus()
    item.scrollIntoView({block:"nearest"})
  },[task,source])
  return <section className="ct-thread project-detail">
    <article>
      <div className="row spread">
        <button className="ct-minor" onClick={back}><ArrowLeft size={16}/>返回任务中心</button>
        <span className="project-path ct-cut">{project} · {localLabels[task.action]}</span>
      </div>
      <h1>{task.goal}</h1>
      <div className="row project-state"><CheckCircle2 size={17}/>执行完成
        <span className="grow"/><small>{time(task.created)} · 本机工具</small></div>
      <div className="ct-result">
        <div className="row project-file"><FileText size={17}/>{task.filename} · v1<span className="grow"/>
          <button className="ct-minor" onClick={save}><Download size={15}/>导出副本</button>
        </div>
        <div className="ct-result-body"><pre className={task.mode==="coding"?"project-code":""}>{task.output}</pre></div>
      </div>
      <div className="ct-decisions row">
        <strong className={"project-outcome "+task.outcome}>{labels[task.outcome]}</strong><span className="grow"/>
        {task.outcome==="pending"&&<>
          <button className="outline" onClick={()=>review(false)}>不采用</button>
          <button className="primary" onClick={()=>review(true)}><Check size={16}/>验收通过</button>
        </>}
      </div>
    </article>
    <aside className="ct-proof">
      <h2>验收依据</h2>
      <h3>验收条件</h3><p>{task.criterion}</p>
      <h3>执行证据</h3><p>{task.evidence}</p>
      <h3>输入快照 · v1</h3>
      <details><summary>任务目标</summary><pre>{task.goal}</pre></details>
      {task.plan&&<PlanEvidence plan={task.plan}/>}
      {task.sources.map((s,i)=><details key={task.id+"/"+i} ref={source===i?selected:undefined}>
        <summary>{i+1}. {s.name}</summary><code>{s.hash}</code><pre>{s.text}</pre>
      </details>)}
      <h3>成果 SHA-256</h3><code>{task.hash}</code>
    </aside>
  </section>
}

export function ProjectDesk({studio}:Props){
  const appearance=useAppearance()
  const [legacy,setLegacy]=useState<StudioEntry>()
  const [data,setData]=useState<ProjectState>()
  const [snapshot,setSnapshot]=useState<Snapshot>()
  const [sourceIndex,focusSource]=useState<number>()
  const [active,choose]=useState("")
  const [page,navigate]=useState<"home"|"tasks"|"detail"|"plan">("home")
  const [planId,viewPlan]=useState("")
  const [settings,configure]=useState<"main"|"personal">()
  const [sheet,show]=useState<"name"|"switch"|"find">()
  const [filter,filterBy]=useState<"all"|"pending"|"accepted"|"rejected">("all")
  const [name,rename]=useState("")
  const [query,search]=useState("")
  const [detail,inspect]=useState<TaskDetail>()
  const [drafts,setDrafts]=useState<Record<string,Draft>>({})
  const [types,setTypes]=useState<Record<string,LocalAction>>({})
  const [busy,wait]=useState(false)
  const [notice,tell]=useState("")
  const [problem,fail]=useState("")
  const [personal,setPersonal]=useState(false)
  const lock=useRef(false)
  const textarea=useRef<HTMLTextAreaElement>(null)
  const id=active||data?.home||""
  const project=data?.spaces.find(s=>s.id===id)
  const action=types[id]??"checklist"
  const work=action==="checklist"||action==="report"
  const draftKey=id+"/"+action
  const draft=drafts[draftKey]??empty
  const edit=(change:Partial<Draft>)=>setDrafts(prev=>({...prev,[draftKey]:{...draft,ticket:undefined,...change}}))
  const tasks=data?.tasks??[]
  const plans=data?.plans??[]
  const saved=plans.filter(p=>!p.delivered)
  const currentPlan=plans.find(p=>p.id===planId&&p.space===id)
  const here=tasks.filter(t=>t.space===id)
  const projectName=(key:string)=>data?.spaces.find(p=>p.id===key)?.name??""
  const setAction=(a:LocalAction)=>{fail("");setTypes(prev=>({...prev,[id]:a}));textarea.current?.focus()}
  const go=(dest:typeof page)=>{
    navigate(dest);configure(undefined);show(undefined);fail("");tell("")
    if(dest==="tasks")filterBy("all")
  }
  const switchTo=(key:string)=>{choose(key);go("home")}
  const find=()=>show("find")
  const close=()=>{if(!lock.current){show(undefined);fail("")}}
  const start=()=>{go("home");requestAnimationFrame(()=>textarea.current?.focus())}
  async function run(fn:()=>Promise<void>){
    if(lock.current)return
    lock.current=true
    wait(true);fail("");tell("")
    try{await fn()}catch(e){fail(String(e).split("Error: ").at(-1)||"操作失败")}
    finally{lock.current=false;wait(false)}
  }
  async function refresh(){setData(await api.list())}
  useEffect(()=>{void run(refresh)},[])
  // Never create a canvas database just to populate the workspace finder.
  useEffect(()=>{
    if(legacy||!data)return
    let active=true
    const desktop=window.harness
    desktop.hasStudio().then(exists=>exists?desktop.command({op:"state"}):undefined)
      .then(state=>{if(active)setSnapshot(state)},()=>{if(active)setSnapshot(undefined)})
    return ()=>{active=false}
  },[legacy,data?.home])
  useEffect(()=>{if(notice){const timer=setTimeout(()=>tell(""),3500);return ()=>clearTimeout(timer)}},[notice])
  useEffect(()=>{
    const hotkey=(e:KeyboardEvent)=>{
      if(legacy||busy||sheet||e.isComposing||document.querySelector("dialog[open]"))return
      if(e.altKey&&e.key.toLowerCase()==="n"){e.preventDefault();start()}
      if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==="k"){e.preventDefault();find()}
      if((e.ctrlKey||e.metaKey)&&e.key===","){e.preventDefault();configure(settings?undefined:"main")}
      if(e.key==="Escape"&&settings)configure(undefined)
    }
    window.addEventListener("keydown",hotkey)
    return ()=>window.removeEventListener("keydown",hotkey)
  })
  function delivered(task:TaskDetail,source?:number){
    focusSource(source)
    choose(task.space);inspect(task);go("detail")
  }
  async function resume(key:string){
    const state=await api.list()
    setData(state)
    const plan=state.plans.find(p=>p.id===key&&p.space===state.home)
    if(!plan)throw Error("计划不可用，请在个人项目核对记录。")
    if(plan.delivered){delivered(await api.detail({space:plan.space,id:plan.id}));return}
    choose(plan.space);viewPlan(key);go("plan")
  }
  function openProject(hit:ProjectHit){
    setLegacy(undefined)
    close()
    if(hit.kind==="space")return switchTo(hit.space)
    if(hit.kind==="plan"){void run(()=>resume(hit.id));return}
    void run(async()=>{
      const task=await api.detail(hit.ref)
      const index=hit.file?.source
      const name=index===undefined?task.filename:task.sources[index]?.name
      if(hit.file&&hit.file.name!==name)throw Error("文件已变化，请重新搜索。")
      delivered(task,index)
    })
  }
  if(legacy)return studio(legacy,key=>{
    setLegacy(undefined)
    void run(()=>key?resume(key):refresh())
  },appearance,{state:data,open:openProject})

  const enter=(page:Page)=>{configure(undefined);show(undefined);setLegacy({page})}
  const openPersonal=(surface:WorkSurface)=>run(async()=>{
    setPersonal(true)
    try{
      const result=await window.harness.openWork(surface)
      if(result.status==="setup")configure("personal")
      else if(result.status!=="closed")fail("无法打开 ChatGPT 任务，请回到当前窗口后重试。")
      else if(result.projectPlan)await resume(result.projectPlan)
      else if(result.asset!==undefined)setLegacy({page:"library",saved:result})
    }finally{setPersonal(false)}
  })
  const open=(task:TaskRow)=>run(async()=>{
    delivered(await api.detail(refOf(task)))
  })
  const create=()=>run(async()=>{
    const state=await api.create(name.trim())
    if(!state)return
    const added=state.spaces.find(p=>!data?.spaces.some(s=>s.id===p.id))
    setData(state)
    if(added)switchTo(added.id)
  })
  const max=maxSources(action)
  const missing=action==="patch"?draft.sources.length!==2:max>0&&!draft.sources.length
  const blocked=!project||!draft.goal.trim()||[...draft.goal].length>500||missing
  const add=()=>run(async()=>{
    const sources=await api.select(id,action)
    if(!sources.length)return
    if(sources.length+draft.sources.length>max)throw Error("本次最多选择 "+max+" 份文件。")
    edit({sources:[...draft.sources,...sources]})
  })
  const submit=()=>run(async()=>{
    if(blocked)return
    const ticket=draft.ticket??await api.draft()
    edit({ticket})
    const task=await api.run(ticket,{space:id,goal:draft.goal.trim(),action,sources:draft.sources})
    if(!task)return
    edit(empty);inspect(task);go("detail")
    await refresh()
  })
  const review=(accept:boolean)=>run(async()=>{
    if(!detail)return
    const task=await api.review({...refOf(detail),revision:detail.revision,hash:detail.hash,decision:accept?"accept":"reject"})
    if(task){inspect(task);await refresh()}
  })
  const save=()=>run(async()=>{if(detail&&await api.export(refOf(detail)))tell("已导出成果副本")})
  const rows=(items:TaskRow[])=>items.map(row=>
    <button className="ct-line project-row" key={row.space+":"+row.id} onClick={()=>open(row)}>
      <span className={"ct-glyph"+(row.mode==="coding"?" code":"")}>{row.mode==="coding"?<CodeXml/>:<FileText/>}</span>
      <span className="ct-cut">{titleOf(row)}</span><small className="ct-cut">{projectName(row.space)}</small>
      <span className="grow"/><span className={"ct-status "+row.outcome}>{labels[row.outcome]}</span>
      <time>{time(row.created)}</time>
    </button>)
  const filtered=tasks.filter(t=>filter==="all"||t.outcome===filter)
  const planRows=(items:typeof saved)=>items.map(p=>
    <button className="ct-line project-row project-plan-row" key={p.id} onClick={()=>run(()=>resume(p.id))}>
      <span className="ct-glyph"><Sparkles/></span>
      <span className="ct-cut">{p.title}</span><small className="ct-cut">{localLabels[p.action]} · 个人项目</small>
      <span className="grow"/><span className="ct-status pending">{p.blocked?"执行受阻":"待执行"}</span><ChevronRight size={15}/>
    </button>)
  const pending=tasks.filter(t=>t.outcome==="pending").length
  const alert=problem&&<p className="project-error" role="alert">{problem}</p>
  const matches=(value:string)=>value.toLowerCase().includes(query.trim().toLowerCase())
  const boardRows=snapshot?taskRows(snapshot):[]
  const latest=(snapshot?.assets??[]).filter((a,i,all)=>all.findIndex(s=>s.series===a.series)===i)
  function openHit(hit:SearchHit){
    close()
    if(hit.type==="project")openProject(hit.hit)
    else if(hit.type==="task")setLegacy({page:"detail",detail:hit.key,board:boardRows.find(r=>r.key===hit.key)?.board})
    else if(hit.type==="board")setLegacy({page:"board",board:hit.id})
    else if(hit.type==="atom")setLegacy({page:"knowledge",board:snapshot?.atoms.find(a=>a.id===hit.id)?.board,atomId:hit.id})
    else if(hit.type==="asset")setLegacy({page:"library",assetId:hit.id})
  }
  const spaces=data?.spaces.filter(s=>matches(s.name))??[]
  const pageTitle=settings?"设置":page==="home"?"新建任务":page==="tasks"?"任务中心":page==="plan"?"已保存的计划":"任务详情"
  return <DesktopFrame find={find} blocked={busy||!!sheet}>
    <div className="shell project-shell" inert={personal}>
      <nav id="left-navigation" data-left-rail="" inert={busy} aria-label="主菜单">
        <div className="menu">
          <button onClick={start} className={pageTitle==="新建任务"?"active":""} aria-keyshortcuts="Alt+N" aria-label="新建任务"><SquarePen/>新建任务</button>
          <button onClick={()=>go("tasks")} className={pageTitle==="任务中心"?"active":""} aria-label="任务中心"><ListChecks/>任务中心{!!pending&&<em>{pending}</em>}</button>
          <button onClick={()=>enter("home")}><PanelsTopLeft/>画布工作台</button>
          <button onClick={()=>enter("board")}><LayoutDashboard/>无限画布</button>
        </div>
        <div className="nav-label">项目<button title="新建项目" aria-label="新建项目" disabled={!data} onClick={()=>{rename("");show("name")}}><FolderPlus size={17}/></button></div>
        <div className="boards">
          {data?.spaces.map(s=><div className="ct-board" key={s.id}>
            <button className={id===s.id?"current":""} onClick={()=>switchTo(s.id)} title={s.name}>
              <Folder/><span className="ct-cut">{s.name}</span>
            </button>
            {id===s.id&&here.length>0&&<div className="ct-branch">
              {here.slice(0,6).map(t=><button key={t.id} onClick={()=>open(t)}
                className={page==="detail"&&detail?.space===s.id&&detail.id===t.id?"here":""}>
                <FileText/><span className="ct-cut">{titleOf(t)}</span>
              </button>)}
            </div>}
          </div>)}
        </div>
        <footer><UserRound/><div><b>个人空间</b><small>仅在本机</small></div>
          <button className="settings-entry" aria-label="设置" onClick={()=>configure("main")}><Settings/><span>设置</span></button>
        </footer>
      </nav>
      <RailSplitter/>
      <main aria-label={pageTitle} className={settings?"show-settings":undefined}>
        {!sheet&&alert}
        {settings?<SettingsPage appearance={appearance} back={()=>configure(undefined)} personal={settings==="personal"}
          busy={busy} openStudio={()=>enter("home")}/>:
          !project?<div className="start"><Mark/>{!problem?"正在打开本机项目…":<button onClick={()=>location.reload()}>重新载入</button>}</div>:
          <div className="workspace" inert={busy&&page!=="plan"}>
            {page==="home"&&<section className="ct-start">
              <div className="ct-home">
                <div className="ct-hero"><Mark/><h1>今天想完成什么？</h1></div>
                {id===data?.home&&<button className="project-planner" aria-label="ChatGPT 规划" onClick={()=>openPersonal("project")}>
                  <Sparkles size={19}/><strong>ChatGPT 规划</strong>
                  <span>单独输入目标，保存计划后可授权 AI 多步执行</span>
                  <ArrowRight size={17}/>
                </button>}
                <div className="ct-composer">
                  <div className="row">
                    <div className="ct-switch">{["Work","Coding"].map((m,i)=><button key={m} aria-pressed={work===(i===0)}
                      onClick={()=>setAction(i?"review":"checklist")}>{i?<CodeXml/>:<BriefcaseBusiness/>}{m}</button>)}</div>
                    <span className="grow"/>
                    <div className="project-actions">{actions.slice(work?0:2,work?2:4).map(a=>
                      <button key={a} aria-pressed={a===action} onClick={()=>setAction(a)}>{localLabels[a]}</button>
                    )}</div>
                  </div>
                  <textarea ref={textarea} aria-label="任务目标" value={draft.goal} placeholder={hints[action]}
                    onChange={e=>edit({goal:e.target.value})} onKeyDown={e=>{
                      if(e.key==="Enter"&&(e.ctrlKey||e.metaKey)&&!e.nativeEvent.isComposing){e.preventDefault();void submit()}
                    }}/>
                  {!!draft.sources.length&&<div className="ct-attachments">
                    {draft.sources.map((s,i)=><button key={i} title={"移除 "+s.name} onClick={()=>edit({sources:draft.sources.filter((_,j)=>j!==i)})}>
                      <span className="ct-cut">{action==="patch"?(i?"候选版 · ":"原版 · "):""}{s.name}</span><X size={14}/></button>)}
                    {action==="patch"&&draft.sources.length===2&&<button onClick={()=>edit({sources:[...draft.sources].reverse()})}><ArrowUpDown size={14}/>交换顺序</button>}
                  </div>}
                  <div className="ct-tools row">
                    <button title={project.name} aria-label="选择项目" onClick={()=>{search("");show("switch")}}>
                      <Folder size={16}/><span className="ct-cut">{project.name}</span><ChevronDown size={14}/>
                    </button>
                    {max>0&&<button aria-label="添加文件" disabled={draft.sources.length>=max} onClick={add}><Paperclip size={15}/>添加文件</button>}
                    <span className="grow"/>
                    {work&&id===data?.home&&<button className="ct-chat" aria-label="ChatGPT" title="独立文本任务，不带入本机项目内容" onClick={()=>openPersonal("work")}>ChatGPT 文本<ChevronRight size={14}/></button>}
                    <button className="primary project-send" title="Ctrl + Enter" disabled={blocked} onClick={submit}>预览并执行<ArrowRight size={16}/></button>
                  </div>
                </div>
                <div className="row project-help"><ShieldCheck size={15}/>本机工具 · 不联网
                  {max>0&&<span>UTF-8 文本 · 每份不超过 128 KiB{action==="patch"?" · 需要两个版本":" · 最多 8 份"}</span>}
                  <span className="grow"/>
                  {action==="checklist"&&!draft.goal&&<button className="link" onClick={()=>{edit({goal:sample});textarea.current?.focus()}}>填入示例</button>}
                  {!!draft.goal&&<span role={Array.from(draft.goal).length>500?"alert":undefined}>{[...draft.goal].length} / 500</span>}
                </div>
                <div className="ct-resume">
                  {id===data?.home&&!!saved.length&&<div className="project-waiting">
                    <h3>已保存的计划</h3>{planRows(saved.slice(0,3))}
                  </div>}
                  <div className="row spread"><h3 className="ct-cut">{project.name} · 最近任务</h3>
                    <button className="ct-minor" onClick={()=>go("tasks")}>全部任务<ChevronRight size={14}/></button></div>
                  {rows(here.slice(0,5))}
                  {!here.length&&<p className="project-empty">这个项目还没有任务。执行后，可在这里查看成果和验收记录。</p>}
                </div>
              </div>
            </section>}
            {page==="tasks"&&<section className="ct-start"><div className="project-tasks">
              <div className="row spread"><h1>任务中心</h1><button className="ct-minor" onClick={()=>openPersonal("history")}>ChatGPT 任务记录<ChevronRight size={14}/></button></div>
              <div className="filters">{(["all","pending","accepted","rejected"] as const).map(f=>
                <button key={f} className={filter===f?"active":""} onClick={()=>filterBy(f)}>{f==="all"?"全部项目":labels[f]}</button>
              )}</div>
              {filter==="all"&&planRows(saved)}
              {rows(filtered)}
              {!filtered.length&&(filter!=="all"||!saved.length)&&<div className="project-empty"><ClipboardCheck size={20}/>暂无符合条件的任务</div>}
            </div></section>}
            {page==="plan"&&currentPlan&&<ProjectPlanView key={currentPlan.id} plan={currentPlan} busy={busy}
              back={()=>go("tasks")} run={run} refresh={refresh} delivered={delivered}/>}
            {page==="detail"&&detail&&<Delivery task={detail} source={sourceIndex} project={projectName(detail.space)} review={review} save={save} back={()=>go("tasks")}/>}
          </div>}
      </main>
    </div>
    {notice&&<div className="toast" role="status">{notice}</div>}
    {sheet==="name"&&<Sheet title="新建项目" close={close}>
      <form onSubmit={e=>{e.preventDefault();void create()}}>
        <input className="field" aria-label="项目名称" autoFocus maxLength={64} value={name} placeholder="项目名称" onChange={e=>rename(e.target.value)}/>
        {alert}<div className="row spread"><small>独立保存任务与输入版本</small>
          <button className="primary" disabled={!name.trim()||busy}><Plus size={15}/>创建项目</button></div>
      </form>
    </Sheet>}
    {sheet==="find"&&<WorkspaceSearch rows={boardRows} projects={data} boards={snapshot?.boards??[]} assets={latest} atoms={snapshot?.atoms??[]} open={openHit} close={close}/>}
    {sheet==="switch"&&<Sheet title="选择项目" close={close}>
      <input className="field" aria-label="搜索目标" autoFocus value={query} placeholder="搜索项目"
        onChange={e=>search(e.target.value)} onKeyDown={e=>{
          if(e.key==="Enter"&&!e.nativeEvent.isComposing){
            if(spaces.length)switchTo(spaces[0].id)
          }
        }}/>
      {alert}
      {spaces.map(s=><button className="ct-option" key={s.id} onClick={()=>switchTo(s.id)}>
        <Folder size={16}/><span className="ct-cut">{s.name}</span><span className="grow"/>{id===s.id&&<Check size={16}/>}</button>)}
      {!spaces.length&&<p>没有匹配的结果</p>}
    </Sheet>}
  </DesktopFrame>
}
