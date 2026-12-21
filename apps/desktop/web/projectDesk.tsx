import React, {useEffect,useRef,useState} from "react"
import {ArrowLeft,Check,CheckCircle2,ChevronDown,ChevronRight,ClipboardCheck,CodeXml,Download,FileText,Folder,ListChecks,Plus,Settings2,Sparkles,ArrowUpDown} from "lucide-react"
import {localLabels,taskStatus,type ProjectState,type TaskDetail,type TaskRow,type LocalAction,type Executor} from "../projectTasks"
import type {Board,InboxState,Snapshot,WorkExit,WorkSurface} from "../shared"
import {DesktopFrame,RailSplitter} from "./shell"
import {WorkspaceSearch,type ProjectNavigation,type ProjectHit,type SearchHit} from "./workspaceEntries"
import {Mark,Sheet,Rail,Line,taskRows,type Page,type Row} from "./centaurus"
import {Composer,GoalBubble,fresh,inferGoal,type RequestDraft} from "./conversation"
import {clean} from "./board"
import {ProjectTransition} from "./ProjectTransition"
import {ProjectOutcomes,TaskOutcomes} from "./ProjectOutcomes"
import {ProjectRules,UnitResults} from "./projectRules"
import {DiscoveryBanner,LearningEntry,LearningPage,LearningSheet,canLearn,useLearningPreview,type LearningScope} from "./projectLearning"
import {PersonalSpace} from "./personalSpace"
import type {ReuseTarget} from "../outcomes"
import {isActive} from "./writing"
import {SettingsPage} from "./settings"
import {useAppearance} from "./appearancePanel"
import {PlanEvidence,ProjectPlanView} from "./projectPlanView"
import {History,SessionRail,useProjectSessions} from "./projectSessions"
import {Attempts,TaskActions,TaskGoal} from "./taskLifecycle"
import {useListPage} from "./ListPage"
import {MarkdownView} from "./markdown"
import "./projectDesk.css"

export type StudioEntry={page:Page;create?:boolean;board?:number;detail?:string;indexGoal?:string;assetId?:number;atomId?:number;space?:string;knowledgeIds?:number[];libraryId?:number;saved?:Extract<WorkExit,{status:"closed"}>}
export type StudioShellState={
  ready:boolean;view:Page;board?:Board;boards:Board[];rows:Row[];detail?:string
  inbox:InboxState[];busy:boolean;modalOpen:boolean;settings:boolean;pending:number;candidates:number
}
export type StudioBridge={
  go:(page:Page)=>void;switchBoard:(id:number)=>void;createBoard:()=>void
  openRow:(key:string)=>void;openSearch:()=>void;openInbox:()=>void;disconnect:()=>Promise<void>
}
type Leave=(page:"home"|"tasks"|"library"|"learning"|"profile",goal?:string,board?:number,ids?:number[])=>void
type Props={studio:(entry:StudioEntry,leave:Leave,appearance:ReturnType<typeof useAppearance>,projects:ProjectNavigation,
  onShell:(shell:StudioShellState)=>void,bridge:React.RefObject<StudioBridge|null>,
  preparePersonal:()=>Promise<void>,canvasAllowed:boolean,navigating:boolean)=>React.ReactNode}
const api=window.harness.projects
const desktop=window.harness
const maxSources=(action:LocalAction)=>action==="patch"?2:action==="checklist"?0:8
const time=(value:number)=>new Date(value).toLocaleString("zh-CN",{month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit",hour12:false})
const refOf=(r:TaskRow)=>({space:r.space,id:r.id})
const titleOf=(r:TaskRow)=>r.goal.replace(/\s+/g," ")
const starters=[
  {icon:ListChecks,title:"整理待办清单",hint:"把零散事项理清先后步骤",text:"待办：筹备下周产品体验会；确认场地；发送邀请"},
  {icon:FileText,title:"总结几份文档",hint:"挑选文件，快速提炼重点",text:"帮我核对资料并生成覆盖报告"},
  {icon:ArrowUpDown,title:"对比两版改动",hint:"找出原版和修改版的区别",text:"对比两个版本的改动并生成补丁"},
  {icon:CodeXml,title:"检查代码问题",hint:"查找源码里的待办和冲突",text:"检查源码中的遗留事项和合并冲突"},
]
function knowledgeGoal(text:string) {
  const goal=text.replace(/\s/g,"")
  return !/(?:不要|别|不用|无需|禁止|不想).{0,8}(?:存|提|整|入|加|抽|梳)/.test(goal)&&
    /(?:提炼|提取|抽取|梳理|整理|拆分|拆成|归纳|总结|生成|沉淀).{0,40}知识(?:点|原子|卡片)?(?!库)|(?:加入|添加|导入|存入|收录|放入|放到|保存|写入|沉淀|归入|存到).{0,15}知识库|知识(?:点|原子)?(?:提炼|提取|入库)/.test(goal)
}

function Delivery({task,project,back,review,save,revise,source,changed,run,resume,open,reuse,learn}:{
  learn:(tab:LearningScope["tab"])=>void
  changed:(task:TaskDetail)=>Promise<void>;run:(fn:()=>Promise<void>)=>Promise<void>;resume:()=>void;open:(task:TaskRow)=>void
  source?:number;reuse:(target:ReuseTarget)=>Promise<void>
  task:TaskDetail;project:string;back:()=>void;review:(accept:boolean)=>void;save:()=>void;revise:(text:string,separate?:boolean)=>Promise<void>
}){
  const selected=useRef<HTMLDetailsElement>(null)
  const markdownable=task.mode==="work"&&(!task.filename||/\.md$/i.test(task.filename))
  const version=[task.space,task.id,task.revision,task.hash].join("/")
  const [formattedFor,format]=useState<string>()
  const rich=markdownable&&formattedFor===version
  const [proofOpen,setProofOpen]=useState(source!==undefined)
  // Searching the same source twice fetches a new detail with the same ID and hash.
  useEffect(()=>{
    if(source!==undefined)setProofOpen(true)
  },[task,source])
  useEffect(()=>{
    if(!proofOpen||source===undefined)return
    const item=selected.current
    if(!item)return
    item.open=true
    item.querySelector("summary")?.focus()
    item.scrollIntoView({block:"nearest"})
  },[task,source,proofOpen])
  return <section className="ct-thread project-detail">
    <article>
      <div className="row spread">
        <button className="ct-minor" onClick={back}><ArrowLeft size={16}/>返回任务记录</button>
        <div className="row project-detail-meta">
          <span className="project-path ct-cut">{project} · {localLabels[task.action]}{task.related?" · 关联任务":""}</span>
          <button type="button" className="link" onClick={()=>setProofOpen(v=>!v)}>{proofOpen?"收起核对依据":"核对依据"}</button>
        </div>
      </div>
      <TaskGoal key={task.id} task={task} fallback={revise} changed={changed} disabled={!!task.parent||!!task.planTask&&task.state!=="completed"}/>
      <div className="row project-state">{task.state==="completed"?<><CheckCircle2 size={17}/>执行完成</>:taskStatus(task)}
        <span className="project-meta-pill">{task.mode==="coding"?"代码检查":"文档与整理"}</span>
        {!!task.sources.length&&<span className="project-meta-pill">{task.sources.length} 份参考文件</span>}
        {!!task.routing?.knowledge?.length&&<span className="project-meta-pill">参考了 {task.routing.knowledge.length} 条知识</span>}
        <span className="grow"/><small>{time(task.created)} · 本机完成</small></div>
      {task.state==="completed"&&task.hash&&<div className="ct-result">
        <div className="row project-file"><FileText size={17}/><span className="ct-cut">{task.filename||"文字回复"} · v{task.artifacts?.[0]?.version??task.attempt??1}</span><span className="grow"/>
          {markdownable&&<div className="project-view-toggle" role="group" aria-label="成果阅读视图">
            <button type="button" aria-pressed={!rich} onClick={()=>format(undefined)}>原文</button>
            <button type="button" aria-pressed={rich} title="切换为更易读的排版格式" onClick={()=>format(version)}>排版</button>
          </div>}
          {task.filename&&<button className="ct-minor" onClick={save}><Download size={15}/>导出副本</button>}
        </div>
        <div className="ct-result-body">
          {rich?<MarkdownView text={task.output}/>:<pre className={task.mode==="coding"?"project-code":""}>{task.output}</pre>}
        </div>
      </div>}
      <TaskOutcomes task={task} changed={changed} reuse={reuse}/>
      {task.invalidated?<p className="ct-ref-warning" role="alert">上游成果已撤回或引用失效。保留执行记录，不能继续验收通过或复用，请重新选择有效版本。</p>:
        task.withdrawn?<p className="ct-ref-warning">本次验收已撤回，全部交付项停止复用。</p>:
        task.state==="completed"&&task.outcome==="pending"&&!!task.hash&&<p className="ct-review-note">
          结果已准备好，请检查上方内容后确认是否收下。{(task.artifacts?.length??0)>1?"本次共 "+task.artifacts!.length+" 项成果会一并确认。":!task.filename?"本次结果为文字回复。":""}
        </p>}
      {task.state==="completed"&&<div className="ct-decisions row">
        <strong className={"project-outcome "+(task.invalidated?"invalidated":task.outcome)}>{taskStatus(task)}</strong><span className="grow"/>
        {task.outcome==="pending"&&!!task.hash&&!task.paused&&<>
          <button className="outline" onClick={()=>review(false)}>不满意</button>
          <button className="primary" disabled={task.invalidated} onClick={()=>review(true)}><Check size={16}/>满意，收下结果</button>
        </>}
      </div>}
      {canLearn(task)&&<div className="row project-learn-bar">
        <span className="project-learn-icon"><Sparkles size={17}/></span>
        <div className="grow"><strong>下次还想沿用这套做法？</strong>
          <small>把步骤存成常用模板，以后做同类任务时一键套用。</small></div>
        <button className="ct-minor" onClick={()=>learn("memory")}>告诉 AI 怎么改进</button>
        <button className="outline" onClick={()=>learn("learn")}>存为常用模板</button>
      </div>}
      <TaskActions key={task.id} task={task} changed={changed} run={run} resume={resume}/>
    </article>
    {proofOpen&&<aside className="ct-proof">
      <h2>验收依据</h2>
      <h3>验收条件</h3><p>{task.criterion}</p>
      {task.evidence&&<><h3>执行证据</h3><p>{task.evidence}</p></>}
      <UnitResults task={task}/>
      {!!task.routing?.knowledge?.length&&<><h3>引用知识 · 执行时快照</h3>
        {task.routing.knowledge.map(k=><details key={k.id}>
          <summary>{k.name} · v{k.version}</summary><p>{k.scope==="personal"?"个人通用":project} · {k.body}</p>
          <p>{k.filename} · v{k.sourceVersion} · {k.location}</p><pre>{k.quote}</pre><code>{k.sourceHash}</code>
        </details>)}</>}
      <Attempts task={task} open={open}/>
      <h3>输入快照 · v{task.attempt??1}</h3>
      <details><summary>任务目标</summary><pre>{task.goal}</pre></details>
      {task.plan&&<PlanEvidence plan={task.plan}/>}
      {task.sources.map((s,i)=><details key={task.id+"/"+i} ref={source===i?selected:undefined}>
        <summary>{i+1}. {s.name}</summary><code>{s.hash}</code><pre>{s.text}</pre>
      </details>)}
      {task.hash&&<><h3>成果 SHA-256</h3><code>{task.hash}</code></>}
    </aside>}
  </section>
}

export function ProjectDesk({studio}:Props){
  const appearance=useAppearance()
  const [entry,setEntry]=useState<StudioEntry>()
  const [studioShell,setStudioShell]=useState<StudioShellState>()
  const studioBridge=useRef<StudioBridge>(null)
  const [data,setData]=useState<ProjectState>()
  const [snapshot,setSnapshot]=useState<Snapshot>()
  const [active,choose]=useState("")
  const [canvas,selectCanvas]=useState<number>()
  const [page,navigate]=useState<"home"|"tasks"|"detail"|"plan"|"library"|"learning"|"profile">("home")
  const [planId,viewPlan]=useState("")
  const [settings,configure]=useState<"main"|"personal">()
  const [sheet,show]=useState<"name"|"switch"|"find"|"inputs">()
  const [filter,filterBy]=useState("全部")
  const [modeFilter,filterMode]=useState<"all"|"work"|"coding">("all")
  const [scope,byScope]=useState("all")
  const [name,rename]=useState("")
  const [query,search]=useState("")
  const [detail,inspect]=useState<TaskDetail>()
  const [sourceIndex,focusSource]=useState<number>()
  const [busy,wait]=useState(false)
  const [notice,tell]=useState("")
  const [problem,fail]=useState("")
  const [personal,setPersonal]=useState(false)
  const [backfill,setBackfill]=useState(true)
  const [messageOnly,asMessage]=useState(false)
  const [moreOpen,setMoreOpen]=useState(false)
  const [moreFilters,setMoreFilters]=useState(false)
  const [cloudOpen,setCloudOpen]=useState(false)
  const [projectDialog,setProjectDialog]=useState<"rules"|"reconcile">()
  const [libraryAssetId,setLibraryAssetId]=useState<number>()
  const moreRef=useRef<HTMLDivElement>(null)
  const cloudRef=useRef<HTMLDivElement>(null)
  useEffect(()=>{
    if(!moreOpen&&!cloudOpen)return
    const outside=(e:PointerEvent)=>{
      if(moreOpen&&!moreRef.current?.contains(e.target as Node))setMoreOpen(false)
      if(cloudOpen&&!cloudRef.current?.contains(e.target as Node))setCloudOpen(false)
    }
    const esc=(e:KeyboardEvent)=>{if(e.key==="Escape"){setMoreOpen(false);setCloudOpen(false)}}
    document.addEventListener("pointerdown",outside)
    document.addEventListener("keydown",esc)
    return ()=>{document.removeEventListener("pointerdown",outside);document.removeEventListener("keydown",esc)}
  },[moreOpen,cloudOpen])
  const lock=useRef(false)
  const sessions=useProjectSessions(fail)
  const thread=sessions.thread
  const scroll=useRef<HTMLDivElement>(null)
  const id=active||data?.home||""
  const [library,setLibrary]=useState<import("../library").LibraryAtom[]>([])
  useEffect(()=>{
    let current=true
    if(id&&snapshot&&!entry)Promise.all([desktop.library.list(id),desktop.library.list("personal")])
      .then(rows=>{if(current)setLibrary(rows.flat())}).catch(()=>{if(current)setLibrary([])})
    return ()=>{current=false}
  },[snapshot,id,entry])
  const availableKnowledge=library.filter(a=>a.scope===id||a.scope==="personal")
  const project=data?.spaces.find(s=>s.id===id)
  const tasks=data?.tasks??[]
  const plans=data?.plans??[]
  const saved=plans.filter(p=>!p.delivered&&(!p.blocked||p.background))
  const background=saved.find(p=>p.background)
  const currentPlan=plans.find(p=>p.id===planId&&p.space===id)
  const projectName=(key:string)=>data?.spaces.find(p=>p.id===key)?.name??""
  const homeId=data?.home??""
  const boardOwner=(b:Board)=>b.space??homeId
  const boards=snapshot?.boards??[]
  const projectBoards=boards.filter(b=>boardOwner(b)===id)
  const canvasAllowed=!!id
  const board=projectBoards.find(b=>b.id===canvas)
  const draftKey=id+":"+thread.id
  const draft=thread.space&&thread.space!==id?fresh():thread.draft
  const last=thread.space===id?thread.turns.at(-1):undefined
  const lastTask=last?.task?tasks.find(t=>t.space===id&&t.id===last.task):undefined
  useEffect(()=>{
    if(scroll.current)scroll.current.scrollTop=scroll.current.scrollHeight
  },[draftKey,draft.sent,last?.position,page])
  const change=(next:RequestDraft)=>{
    if(draft.invalidated&&next.invalidated){fail("请先核对已失效的成果引用。");return}
    fail("")
    if(draft.ids!==next.ids||draft.model!==next.model||draft.sources!==next.sources)next={...next,ticket:undefined}
    sessions.change(id,next)
  }
  const item=(key:number)=>snapshot?.assets.find(a=>a.id===key)
  const files=board?draft.ids.map(key=>item(key)?.name??"版本已失效"):draft.sources.map(f=>f.name)
  const rows=snapshot?taskRows(snapshot):[]
  const working=snapshot?.runs.find(isActive)
  const [learning,setLearning]=useState<LearningScope>()
  const [learningPage,setLearningPage]=useState<LearningScope>()
  const learningBound=thread.space===id&&!!thread.generation
  const preview=useLearningPreview(id,thread.id,learningBound&&page==="home"&&!entry&&!settings&&!learning)
  const modal=!!sheet||!!learning
  function enter(next:StudioEntry|undefined){
    setStudioShell(undefined)
    setEntry(next)
  }
  const go=(dest:typeof page)=>{
    // Commit the destination and Studio unmount together. An intermediate
    // remount of My Files would race its outcome read against session changes.
    if(entry)enter(undefined)
    navigate(dest);configure(undefined);show(undefined);setMoreOpen(false);setCloudOpen(false);setProjectDialog(undefined);fail("");tell("")
    if(dest==="tasks"&&page!=="detail"){filterBy("全部");filterMode("all");byScope("all");setMoreFilters(false)}
  }
  const switchTo=async(space:string)=>{
    await sessions.start(space)
    choose(space);selectCanvas(undefined);go("home")
  }
  async function prepareStudioExit(reload=true){
    if(!entry)return
    const current=studioBridge.current
    if(!current)throw Error("工作空间尚未就绪，请稍后重试。")
    await current.disconnect()
    if(reload)await existing()
  }
  const resumeSession=(space:string,sessionId:string)=>run(async()=>{
    await prepareStudioExit()
    await refresh()
    await sessions.open({space,id:sessionId})
    choose(space);selectCanvas(undefined);go("home")
  })
  const close=()=>{if(!lock.current)show(undefined)}
  const start=()=>run(async()=>{
    await switchTo(id)
    requestAnimationFrame(()=>document.querySelector<HTMLTextAreaElement>(".ct-composer textarea")?.focus())
  })
  async function run(fn:()=>Promise<void>){
    if(lock.current)return
    lock.current=true
    wait(true);fail("");tell("")
    try{await sessions.flush();await fn()}catch(e){fail(String(e).split("Error: ").at(-1)||"操作失败")}
    finally{lock.current=false;wait(false)}
  }
  async function refresh(){setData(await api.list());sessions.refresh()}
  async function loadBoard(){
    const state=await desktop.command({op:"state"})
    setSnapshot(state)
    return state
  }
  async function existing(){
    if(await desktop.hasStudio())await loadBoard()
  }
  // Poll only while this view has a live local task. Reads never dispatch.
  // Do not let an old response replace a newer revision or a different task.
  const running=tasks.some(t=>t.managed&&t.state==="running"&&!t.paused)
  const watch=page==="detail"&&detail?.managed&&detail.state==="running"&&!detail.paused?detail:undefined
  useEffect(()=>{
    if(entry||busy||(!watch&&!running))return
    let current=true
    let timer:ReturnType<typeof setTimeout>
    async function poll(){
      try{
        const update=watch?await api.detail(refOf(watch)):undefined
        if(!current)return
        if(update)inspect(prev=>prev&&prev.id===update.id&&prev.space===update.space&&prev.revision<=update.revision?update:prev)
        if(update?.state==="running"&&!update.paused){
          timer=setTimeout(poll,750)
          return
        }
        const state=await api.list()
        if(!current)return
        setData(state)
        if(!state.tasks.some(t=>t.managed&&t.state==="running"&&!t.paused)){
          sessions.refresh()
          return
        }
      }catch{
        if(current)fail("无法读取任务进度，请刷新核对。")
      }
      if(current)timer=setTimeout(poll,750)
    }
    timer=setTimeout(poll,300)
    return ()=>{current=false;clearTimeout(timer)}
  },[entry,busy,running,watch?.space,watch?.id,watch?.revision])
  const find=()=>show("find")
  useEffect(()=>{void run(async()=>{await refresh();await existing()})},[])
  useEffect(()=>{if(notice){const timer=setTimeout(()=>tell(""),3500);return ()=>clearTimeout(timer)}},[notice])
  useEffect(()=>{
    if(!working||entry)return
    let live=true,timer:ReturnType<typeof setTimeout>
    const key=working.task.key
    async function poll(){
      try{
        const delta=await desktop.progress(key)
        if(live&&delta.run&&!isActive(delta.run)){await loadBoard();return}
      }catch{if(live)fail("进度暂时不可用，请在任务中心核对。")}
      if(live)timer=setTimeout(poll,1200)
    }
    timer=setTimeout(poll,900)
    return ()=>{live=false;clearTimeout(timer)}
  },[entry,working?.task.key])
  useEffect(()=>{
    const hotkey=(e:KeyboardEvent)=>{
      if(entry||busy||modal||e.isComposing||document.querySelector("dialog[open]"))return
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
    choose(task.space);selectCanvas(undefined);inspect(task);go("detail")
  }
  async function resume(key:string){
    const state=await api.list()
    setData(state)
    const plan=state.plans.find(p=>p.id===key)
    if(!plan)throw Error("计划不可用，请在任务中心核对记录。")
    if(plan.delivered){delivered(await api.detail({space:plan.space,id:plan.id}));return}
    const selected=sessions.latest()
    if(selected.space!==plan.space||selected.id!==plan.session)
      await sessions.open({space:plan.space,id:plan.session})
    choose(plan.space);selectCanvas(undefined);viewPlan(key);go("plan")
  }
  async function ensureSessionBound(){
    await sessions.flush()
    const current=sessions.latest()
    const target=page==="detail"?detail:page==="plan"?currentPlan:undefined
    if(!id||(current.space||data?.home)!==id||
       (target&&(target.space!==current.space||target.session!==current.id)))
      throw Error("请先从左栏打开目标项目的会话。")
    if(current.space&&!current.generation){
      // An explicitly created session must be bound before opening a model.
      // Never inherit the default project's authority for a new project.
      sessions.change(current.space,current.draft)
      await sessions.flush()
    }
    const bound=sessions.latest()
    if(bound.space!==current.space||bound.id!==current.id||(bound.space&&!bound.generation))
      throw Error("会话已变化，请重新打开目标会话。")
  }
  const openPersonal=(surface:WorkSurface)=>run(async()=>{
    await ensureSessionBound()
    setPersonal(true)
    try{
      const result=await desktop.openWork(surface)
      if(surface==="custom"&&result.status!=="closed")fail("请在 Windows 个人试用包中打开自定义模型。")
      else if(result.status==="setup")fail("需要先在设置中连接 ChatGPT 并确认套餐模型。草稿已保留。")
      else if(result.status!=="closed")fail("无法打开 ChatGPT 任务，请回到当前窗口后重试。")
      else if(result.projectPlan)await resume(result.projectPlan)
      else if(result.asset!==undefined){
        await loadBoard()
        setLibraryAssetId(result.asset)
        go("library")
      }
    }finally{setPersonal(false)}
  })
  const open=(task:TaskRow)=>run(async()=>delivered(await api.detail(refOf(task))))
  const create=()=>run(async()=>{
    const state=await api.create(name.trim())
    if(!state)return
    const added=state.spaces.find(p=>!data?.spaces.some(s=>s.id===p.id))
    setData(state)
    if(added){
      await prepareStudioExit()
      await switchTo(added.id)
    }
  })
  const openRow=(key:string,boardId=rows.find(r=>r.key===key)?.board)=>{
    show(undefined);enter({page:"detail",detail:key,board:boardId})
  }
  const renderPage=(p:Page)=>{
    if(busy)return
    if(p==="home")start()
    else if(p==="tasks"){go("tasks");void run(async()=>{await refresh();await existing()})}
    else if(p==="library")void run(async()=>{setLibraryAssetId(undefined);await existing();go("library")})
    else if(p==="profile")void run(async()=>go("profile"))
    else if(p==="learning")void run(()=>openLearningPage("memory"))
    else if(p==="settings")configure("main")
    else enter({page:p,board:canvas})
  }
  const add=()=>run(async()=>{
    if(canvas!=null&&!canvasAllowed)throw Error("该画布没有绑定到当前项目。")
    if(board){show("inputs");return}
    if(canvas!=null)throw Error("原画布不可用，请重新选择。")
    const goal=draft.goal||draft.sent||""
    const intent=knowledgeGoal(goal)?"report":inferGoal(goal,files,draft.model)
    const kind=intent==="code"?"review":intent==="review"||intent==="patch"?intent:"report"
    if(draft.sources.length&&draft.sourceKind!==kind)throw Error("文件用途已变化，请移除旧选择并重新选取。")
    if(draft.sources.length>=maxSources(kind))throw Error("本次附件已选齐，如需更换请先移除。")
    const sources=await api.select(id,kind,thread.id)
    if(!sources.length)return
    if(sources.length+draft.sources.length>maxSources(kind))throw Error("本次最多选择 "+maxSources(kind)+" 份文件。")
    change({...draft,sources:[...draft.sources,...sources],sourceKind:kind,ticket:undefined})
  })
  const toggle=(key:number)=>change({...draft,ids:draft.ids.includes(key)?draft.ids.filter(i=>i!==key):[...draft.ids,key]})
  const importFiles=()=>run(async()=>{
    if(!board||sessions.latest().id!==thread.id)throw Error("请重新选择当前项目的画布。")
    const result=await desktop.importFiles(undefined,id&&id!==homeId?id:undefined)
    if(!result)return
    setSnapshot(result.snapshot)
    const current=result.snapshot.boards.find(b=>b.id===board.id)
    if(!current||board.revision!==current.revision)throw Error("画布已变化，请重新选择。")
    const nodes=[...current.scene.nodes]
    for(const id of result.ids)if(!nodes.some(n=>n.id===id))
      nodes.push({id,x:Math.max(0,...nodes.map(n=>n.x+355)),y:0})
    if(nodes.length>250)throw Error("画布已满，资料已存入资料空间。")
    const state=await desktop.command({op:"save",board:board.id,revision:board.revision,scene:{...board.scene,nodes}})
    setSnapshot(state)
    change({...draft,ids:[...new Set([...draft.ids,...result.ids])]})
    show(undefined)
  })
  function route(d:RequestDraft,boardId?:number,state=snapshot) {
    const selected=state?.boards.find(b=>b.id===boardId)
    if(boardId!=null&&!selected)return {note:"原画布不可用，请重新选择。"}
    const asset=(key:number)=>state?.assets.find(a=>a.id===key)
    const text=d.sent??""
    const names=boardId!=null?d.ids.map(k=>asset(k)?.name??""):d.sources.map(f=>f.name)
    const intent=inferGoal(text,names,d.model)
    if(knowledgeGoal(text)){
      if(!names.length)return {knowledge:true,note:"请点加号添加要提炼的资料，支持文本、Word、Excel、CSV 和 PDF。只在本机处理。"}
      if(boardId!=null&&((selected&&boardOwner(selected)!==id)||d.ids.some(k=>!selected?.scene.nodes.some(n=>n.id===k)||!asset(k))))
        return {note:"画布资料不可用，请重新选择。"}
      if(d.sources.length&&d.sourceKind!=="report")return {note:"请移除其他用途的附件，重新添加要提炼的文档。"}
      return {knowledge:true,note:"前往当前项目的知识库，核对来源后开始本机提炼。你确认的知识才会生效，附件不会发送给 ChatGPT。"}
    }
    if(d.model==="chatgpt"){
      if(names.length)return {note:"所选资料仅供本机使用。请切回本机处理，或移除附件后在 ChatGPT 任务页核对文字。"}
      if(boardId!=null)return {note:"请先移除画布，再在当前会话中打开 ChatGPT。画布资料留在本机。"}
      return {note:"在主窗口打开 ChatGPT 后，请输入要发送的文字。当前草稿不会自动带入，发送前可核对模型和套餐用量。",remote:true}
    }
    if(!text)return {note:"请先输入目标。"}
    if([...text].length>500)return {note:"目标超过 500 字，请点消息下方的笔缩短后再提交。"}
    if(intent==="clarify")return {note:"你希望得到什么结果？可以补充一句，例如「把这些事项整理成待办清单」。"}
    if(intent==="index")return boardId==null?{note:"需要在画布中选择项目目录。可新建任务并选择画布，不会自动授权目录。"}:{intent,note:"请选择要检查的项目目录。"}
    if(boardId!=null&&selected&&boardOwner(selected)!==id)return {note:"当前画布不属于这个项目，请切换项目或移除画布。"}
    if(d.ids.some(k=>!selected?.scene.nodes.some(n=>n.id===k)||!asset(k)||state?.mode_tasks?.some(t=>t.output===k)))
      return {note:"所选版本已变化或需要单独引用。请重新选择输入。"}
    const repair=intent==="code"
    const specific=intent==="report"&&/查重|重复分组|资料检查|检查重复|摘要技能|逐份摘要/.test(text)
    const writing=!specific&&!repair&&intent==="write"
    if((repair||writing)&&!/^(制作|排版|生成)?海报/.test(text))return {note:"可选择 ChatGPT 协作任务，逐次核对发送内容。本机资料不会带入。"}
    const action:LocalAction=repair?"review":writing?names.length?"report":"checklist":intent==="brief"?"report":intent
    const executor:Executor=/^(制作|排版|生成)?海报/.test(text)?"poster":repair?"repair":writing?"write":
      action==="report"&&/查重|重复分组|资料检查|检查重复/.test(text)?"inspect":
      action==="report"&&/摘要技能|逐份摘要/.test(text)?"skill":
      "tool"
    if(d.sources.length&&d.sourceKind!==action)return {note:"文件授权用途与目标不一致，请按新用途重新选择。"}
    if(action==="patch"&&names.length!==2)return {note:"需要两个版本。请用加号依次添加原版和候选版。"}
    if(repair&&names.length!==1)return {note:"请用加号选择一份源码快照，并在项目规则中填写新旧行为用例。"}
    if(!names.length&&action!=="checklist")return {note:"请用加号选择本次用于「"+localLabels[action]+"」的文件。"}
    return {intent:action,executor,note:"仅使用当前项目获准的输入，执行前会展示验收条件。"}
  }
  async function dispatch(next:RequestDraft,space=id,boardId=canvas,source=snapshot){
    if(next.invalidated)throw Error("请先核对已失效的成果引用。")
    const targetBoard=source?.boards.find(x=>x.id===boardId)
    if(boardId!=null&&((targetBoard&&boardOwner(targetBoard)!==space)||next.sources.length))throw Error("请核对画布所属项目和附件。")
    if(boardId==null&&next.ids.length)throw Error("请重新选择画布资料。")
    const text=next.sent!
    const {intent,executor,knowledge}=route(next,boardId,source)
    if(knowledge){
      if(!next.sources.length&&!next.ids.length)return
      const current=sessions.latest()
      if(current.space!==space||!current.generation)throw Error("请重新打开当前会话。")
      const ids=boardId!=null?next.ids:await api.knowledgeSources(space,current.id,next.sources)
      if(!ids){tell("已取消导入，附件仍保留在会话中。");return}
      enter({page:"knowledge",space,knowledgeIds:ids,board:boardId})
      return
    }
    if(!intent)return
    const b=source?.boards.find(b=>b.id===boardId)
    if(intent==="index"){
      if(b)enter({page:"board",board:b.id,indexGoal:text})
      return
    }
    if(boardId!=null&&!b)throw Error("画布不可用，请重新选择。")
    const active=sessions.latest()
    if(active.space!==space||!active.generation)throw Error("请先重新打开当前会话。")
    const ticket=next.ticket??await api.draft()
    sessions.ticket(ticket)
    const task=await api.run(ticket,{space,session:active.id,generation:active.generation,goal:text,action:intent,
      sources:next.sources,executor,...(messageOnly&&!b?{delivery:"message" as const}:{}),
      ...(b?{canvas:{board:b.id,revision:b.revision,items:next.ids.map(id=>{
        const version=source?.assets.find(a=>a.id===id)?.version
        if(!version)throw Error("画布资料已失效。")
        return {id,version}
      }),backfill}}:{})})
    if(!task){tell("已取消执行，原目标和选择已保留。");return}
    await sessions.open({space,id:task.session})
    delivered(task)
    await refresh()
  }
  function chooseCanvas(next?:number){
    if(next===canvas)return
    if(next!=null){
      const picked=boards.find(b=>b.id===next)
      if(picked&&boardOwner(picked)!==id){fail("该画布不属于当前项目。");return}
    }
    if(next!=null&&draft.sources.length){fail("请先移除本机附件，再选择画布。");return}
    if(draft.ids.length)change({...draft,ids:[]})
    selectCanvas(next)
    go("home")
  }
  async function bindLearningScope(tab:LearningScope["tab"],task?:TaskDetail,title?:string):Promise<LearningScope>{
    const space=task?.space??id
    const current=sessions.latest()
    if(task&&(current.space!==space||current.id!==task.session)){
      await sessions.open({space,id:task.session})
    }else if(!current.generation||title!==undefined){
      sessions.change(space,title===undefined?current.draft:{...current.draft,goal:"",ticket:undefined})
      await sessions.flush()
    }
    const selected=sessions.latest()
    if(!selected.generation||selected.space!==space||selected.id!==(task?.session??thread.id))
      throw Error("请先重新打开目标会话。")
    return {space,session:selected.id,project:projectName(space),tab,title,
      task:task?{id:task.id,title:task.goal.slice(0,72)}:undefined}
  }
  async function ensureLearningSession(){
    const scope=await bindLearningScope("memory")
    return scope.session
  }
  async function openLearningPage(tab:LearningScope["tab"]){
    if(page==="learning"&&learningPage?.session===thread.id&&!settings&&!entry)return
    // A detail opened from search or the task centre can belong to another session.
    const target=page==="detail"?detail:undefined
    const scope=await bindLearningScope(tab,target)
    setLearningPage({...scope,task:undefined})
    go("learning")
  }
  async function openLearning(tab:LearningScope["tab"],task?:TaskDetail,title?:string){
    const scope=await bindLearningScope(tab,task,title)
    setLearning(scope)
  }
  const send=(text:string,replace=false,separate=false)=>run(async()=>{
    // Local slash commands never enter the goal, model routing or task history.
    if(!replace&&/^\/learn(?:\s|$)/i.test(text.trim()))return openLearning("learn",undefined,text.trim().slice(6).trim())
    if(canvas!=null&&!board)throw Error("原画布暂不可用，请重新选择。")
    const next={...draft,sent:text.trim(),goal:replace?draft.goal:"",ticket:undefined}
    await sessions.record(id,next,route(next,canvas).note,replace,separate)
    await dispatch(next)
  })
  const revisePlan=async(text:string)=>{
    await switchTo(id)
    const next:RequestDraft={...fresh(),model:"chatgpt",sent:text}
    await sessions.record(id,next,route(next).note,false)
  }
  const reviseProject=(text:string,separate=false)=>run(async()=>{
    if(!detail)return
    if(detail.plan){await revisePlan(text);return}
    const saved=await sessions.open({space:detail.space,id:detail.session})
    if(saved.turns.at(-1)?.task!==detail.id)throw Error("只有会话中的最后一条消息可以修改。")
    const next={...saved.draft,sent:text,ticket:undefined}
    await sessions.record(detail.space,next,route(next).note,true,separate)
    go("home")
    await dispatch(next,detail.space)
  })
  const leave:Leave=(destination,text,boardId,ids)=>{
    void run(async()=>{
      if(text&&boardId){
        const state=await loadBoard()
        const origin=state.boards.find(b=>b.id===boardId)
        if(!origin||boardOwner(origin)!==id||ids?.some(key=>!origin.scene.nodes.some(n=>n.id===key)))
          throw Error("原画布或所选资料已变化，请重新选择。")
        // Keep the editor mounted until the target thread owns the draft.
        await sessions.start(id)
        const next={...fresh(),sent:text,ids:ids??[]}
        await sessions.record(id,next,route(next,boardId,state).note,false)
        await prepareStudioExit(false)
        selectCanvas(boardId)
        go("home")
        await refresh()
        await dispatch(next,id,boardId,state)
        return
      }
      await prepareStudioExit(false)
      if(destination==="home")await switchTo(id)
      else if(destination==="learning")await openLearningPage("memory")
      else go(destination)
      await refresh()
      await existing()
    })
  }
  async function taskChanged(task:TaskDetail){
    if(page==="detail")inspect(task)
    if(page==="home"&&thread.id===task.session&&id===task.space&&task.goal!==last?.goal){
      await sessions.flush()
      await sessions.open({space:id,id:thread.id})
    }
    await refresh()
  }
  const review=(accept:boolean)=>run(async()=>{
    if(!detail)return
    const task=await api.review({...refOf(detail),revision:detail.revision,hash:detail.hash,decision:accept?"accept":"reject"})
    if(task){inspect(task);await refresh()}
  })
  const save=()=>run(async()=>{if(detail&&await api.export(refOf(detail)))tell("已导出成果副本")})
  function openProject(hit:ProjectHit){
    close()
    if(hit.kind==="session"){void resumeSession(hit.ref.space,hit.ref.id);return}
    if(hit.kind==="space"){void run(async()=>{await prepareStudioExit();await switchTo(hit.space)});return}
    if(hit.kind==="plan"){void run(async()=>{await prepareStudioExit();await resume(hit.id)});return}
    void run(async()=>{
      await prepareStudioExit()
      const task=await api.detail(hit.ref)
      const index=hit.file?.source
      const name=index===undefined?task.filename:task.sources[index]?.name
      if(hit.file&&hit.file.name!==name)throw Error("文件已变化，请重新搜索。")
      delivered(task,index)
    })
  }
  const reuse=(target:ReuseTarget)=>run(async()=>{
    await switchTo(target.space)
    const session=sessions.latest().id
    const file=await api.reuse({...target,session})
    if(file){
      sessions.change(target.space,{...fresh(),sources:[file],sourceKind:target.action,
        goal:target.purpose==="revise"?"生成新版资料覆盖报告":target.action==="patch"?"对比两个版本":target.action==="review"?"检查源码":""})
      requestAnimationFrame(()=>document.querySelector<HTMLTextAreaElement>(".ct-composer textarea")?.focus())
    }
  })

  const projectPending=tasks.filter(t=>!t.invalidated&&t.outcome==="pending"&&t.state==="completed").length
  const pending=projectPending+(entry&&studioShell?.ready?studioShell.pending:rows.filter(t=>t.pending).length)
  const spaces=data?.spaces.filter(s=>s.name.toLowerCase().includes(query.trim().toLowerCase()))??[]
  const alert=problem&&<p className="project-error" role="alert">{problem}</p>
  const pageTitle=settings?"设置":page==="profile"?"个人空间":page==="library"?"我的文件":page==="learning"?"会话记忆与技能":page==="home"?(draft.sent?"任务对话":"新对话"):page==="tasks"?"任务记录":page==="plan"?"已保存的计划":"任务详情"
  const action=route(draft,canvas)
  const openSwitch=()=>{search("");show("switch")}
  const composer=draft.invalidated?<div className="ct-ref-warning" role="alert">
    <b>草稿中的成果引用已失效</b>
    <p>失效版本已停止引用。请确认移除后再选择有效版本。目标和其余有效附件会保留。</p>
    <button className="outline" disabled={busy} onClick={()=>change({...draft,invalidated:false,ticket:undefined})}>确认移除失效引用</button>
  </div>:<>
    <DiscoveryBanner key={"disc:"+draftKey} space={id} session={thread.id} preview={preview}/>
    <Composer key={draftKey} draft={draft} change={change} send={send} board={board} boards={projectBoards}
    canvasAllowed={canvasAllowed} choose={chooseCanvas} initialize={()=>void run(async()=>{
      if(draft.sources.length)throw Error("请先移除本机附件，再启用画布。")
      const s=snapshot??await loadBoard()
      let owned=s.boards.filter(b=>boardOwner(b)===id)
      if(!owned.length){
        const created=await desktop.command({
          op:"board",
          name:(project?.name||"项目")+" · 画布",
          ...(id&&id!==homeId?{space:id}:{}),
        })
        setSnapshot(created)
        owned=created.boards.filter(b=>boardOwner(b)===id)
        if(created.result){chooseCanvas(created.result);return}
      }
      if(owned[0])chooseCanvas(owned[0].id)
    })} load={async()=>{try{await existing()}catch{fail("画布暂不可用。")}}}
    busy={busy} add={add} files={files} custom={()=>openPersonal("custom")}/>
    {project&&<div className="project-tools">
      <button className="ct-minor project-current" aria-label="切换当前项目" title={"任务将保存到「"+project.name+"」（点击切换项目）"} onClick={openSwitch}>
        <span className="project-current-label">项目</span><span className="ct-cut">{project.name}</span><ChevronDown size={12}/></button>
      <LearningEntry key={draftKey} space={id} session={thread.id} bound={learningBound} preview={preview}
        ensureSession={ensureLearningSession} openManager={tab=>void run(()=>openLearningPage(tab))}/>
      <span className="grow"/>
      {!board&&messageOnly&&<span className="project-flag">仅发文字</span>}
      {board&&!backfill&&<span className="project-flag">不回填画布</span>}
      <div className="project-more" ref={moreRef}>
        <button className="ct-minor" aria-label="更多设置" aria-expanded={moreOpen} onClick={()=>setMoreOpen(v=>!v)}>
          <Settings2 size={14}/>更多设置<ChevronDown size={13}/></button>
        {moreOpen&&<div className="project-more-menu">
          <button type="button" aria-label="项目规则" onClick={()=>{setMoreOpen(false);setProjectDialog("rules")}}>
            <Settings2 size={15}/><span><b>项目规则</b><small>必含文字、小工具与联网开关</small></span></button>
          <button type="button" aria-label="项目核对" onClick={()=>{setMoreOpen(false);setProjectDialog("reconcile")}}>
            <ClipboardCheck size={15}/><span><b>项目核对</b><small>本机任务与旧版记录账本</small></span></button>
          <div className="project-more-sep"/>
          {board&&<label className="project-toggle"><input type="checkbox" checked={backfill} onChange={e=>setBackfill(e.target.checked)}/>交付后回填画布</label>}
          {!board&&<label className="project-toggle"><input type="checkbox" checked={messageOnly} onChange={e=>asMessage(e.target.checked)}/>仅交付消息</label>}
        </div>}
      </div>
      <ProjectRules key={"rules:"+id} project={project} open={projectDialog==="rules"} onClose={()=>setProjectDialog(undefined)}/>
      <ProjectTransition key={"reconcile:"+id} project={project} command={api.transition} open={projectDialog==="reconcile"} onClose={()=>setProjectDialog(undefined)}/>
    </div>}
  </>
  function openHit(hit:SearchHit){
    close()
    if(hit.type==="project")openProject(hit.hit)
    else if(hit.type==="task")openRow(hit.key)
    else if(hit.type==="board"){
      const target=boards.find(b=>b.id===hit.id)
      const owner=target?boardOwner(target):id
      if(owner&&owner!==id)choose(owner)
      enter({page:"board",board:hit.id,space:owner})
    }
    else if(hit.type==="atom")enter({page:"knowledge",board:snapshot?.atoms.find(a=>a.id===hit.id)?.board,atomId:hit.id})
    else if(hit.type==="library")enter({page:"knowledge",space:hit.scope,libraryId:hit.id})
    else if(hit.type==="asset"){setLibraryAssetId(hit.id);go("library")}
  }
  const linked=(t:TaskRow)=>(t.boards??[]).flatMap(id=>boards.filter(b=>b.id===id).map(b=>b.name))
  const locationOf=(t:TaskRow)=>[projectName(t.space),...linked(t),...(t.detached?["原画布不可用"]:[])].join(" · ")
  const items=[
    ...tasks.filter(t=>background?.id!==t.id||background.space!==t.space).map(t=>({boards:t.boards??[],detached:!!t.detached,scope:"p/"+t.space,status:taskStatus(t),mode:t.mode,created:t.created,element:
      <button key={"p/"+t.space+"/"+t.id} className="ct-line project-row" onClick={()=>open(t)}>
        <span className="ct-glyph">{t.mode==="coding"?<CodeXml/>:<FileText/>}</span><span className="ct-cut">{titleOf(t)}</span>
        <small className="ct-cut" title={locationOf(t)}>{locationOf(t)}</small><span className="grow"/>
        <span className={"ct-status "+(t.invalidated?"invalidated":t.outcome)}>{taskStatus(t)}</span><time>{time(t.created)}</time></button>})),
    ...saved.map(p=>({boards:[] as number[],detached:false,scope:"p/"+p.space,status:p.background?"后台任务":"待执行",mode:p.action==="patch"||p.action==="review"?"coding":"work",created:Infinity,element:
      <button key={"plan/"+p.id} className="ct-line project-row project-plan-row" onClick={()=>run(()=>resume(p.id))}>
        <span className="ct-glyph"><Sparkles/></span><span className="ct-cut">{p.title}</span>
        <small>{projectName(p.space)} · {localLabels[p.action]}</small><span className="grow"/>{p.background?"后台任务":"待执行"}<ChevronRight size={15}/></button>})),
    ...rows.map(r=>({boards:[r.board],detached:false,scope:"p/"+data?.home,status:r.status,mode:r.mode,created:r.created,element:<Line key={"b/"+r.key} row={r} boards={boards} open={openRow}/>}))
  ]
  const statusChoices=[...new Set(["全部","待确认","已完成",...items.map(i=>i.status)])]
  const filtered=items.filter(t=>(filter==="全部"||filter===t.status)&&
    (modeFilter==="all"||modeFilter===t.mode)&&
    (scope==="all"||scope===t.scope||scope==="projects"&&!t.boards.length&&!t.detached||
     scope==="detached"&&t.detached||t.boards.some(b=>scope==="b/"+b))).sort((a,b)=>b.created-a.created)
  const taskPage=useListPage(filtered,scope+":"+filter+":"+modeFilter)
  const latest=(snapshot?.assets??[]).filter((a,i,all)=>all.findIndex(s=>s.series===a.series)===i)
  const studioReady=!!entry&&!!studioShell?.ready
  const frameBlocked=entry?(!studioReady||studioShell!.modalOpen||studioShell!.busy||busy||modal):(busy||modal)
  const railView:Page=entry?(studioShell?.view??entry.page):(settings?"settings":page==="profile"||page==="library"||page==="learning"?page:page==="home"?(draft.sent?"detail":"home"):"tasks")
  const railCandidates=studioReady?studioShell!.candidates:((snapshot?.atoms.filter(a=>a.state==="candidate").length??0)+availableKnowledge.filter(a=>a.state==="candidate"&&a.fresh).length)
  return <DesktopFrame
    inbox={studioReady?studioShell!.inbox:[]}
    find={()=>{if(entry){if(studioReady)studioBridge.current?.openSearch()}else find()}}
    openFolder={()=>{if(entry){if(studioReady)studioBridge.current?.openInbox()}else enter({page:"inbox",board:canvas})}}
    blocked={frameBlocked}>
    <div className="shell project-shell" inert={personal}>
      <nav id="left-navigation" data-left-rail="" inert={frameBlocked} aria-label="主菜单">
        <Rail sessions={data&&<SessionRail projects={data.spaces} home={homeId} selected={id} revision={sessions.revision}
          boards={studioReady?studioShell!.boards:boards}
          board={studioReady?studioShell!.board:board}
          rows={studioReady?studioShell!.rows:rows}
          view={railView} detail={studioReady?studioShell!.detail:undefined}
          busy={entry?(!studioReady||studioShell!.busy||busy):busy}
          session={!entry&&!settings&&page==="home"?thread.id:undefined}
          create={space=>void run(async()=>{await prepareStudioExit();await switchTo(space)})}
          add={()=>{rename("");show("name")}} open={row=>void resumeSession(row.space,row.id)}
          archive={(row,archived)=>void run(async()=>{
            const active=await sessions.archive(row,archived)
            if(active){selectCanvas(undefined);setLearningPage(undefined);if(!entry&&(page==="home"||page==="learning"))go("home")}
            tell(archived?"会话已归档，关联任务保留在任务中心。":"会话已恢复。")
          })}
          openRow={k=>{if(entry){if(studioReady)studioBridge.current?.openRow(k)}else openRow(k)}}
          switchBoard={(b,space)=>{
            if(entry&&space===id){if(studioReady)studioBridge.current?.switchBoard(b);return}
            void run(async()=>{
              if(entry)await prepareStudioExit(false)
              if(space!==id){await sessions.start(space);choose(space);selectCanvas(undefined)}
              enter({page:"board",board:b,space})
            })
          }}
          createBoard={space=>{
            if(entry&&space===id){if(studioReady)studioBridge.current?.createBoard();return}
            void run(async()=>{
              if(entry)await prepareStudioExit(false)
              if(space!==id){await sessions.start(space);choose(space);selectCanvas(undefined)}
              enter({page:"board",create:true,space})
            })
          }}/>}
          view={railView} rows={studioReady?studioShell!.rows:rows} boards={studioReady?studioShell!.boards:boards}
          board={studioReady?studioShell!.board:board} detail={studioReady?studioShell!.detail:undefined}
          busy={entry?(!studioReady||studioShell!.busy||busy):busy} pending={pending} candidates={railCandidates}
          go={p=>{if(entry){if(studioReady)studioBridge.current?.go(p)}else renderPage(p)}}
          open={k=>{if(entry){if(studioReady)studioBridge.current?.openRow(k)}else openRow(k)}}
          switchBoard={b=>{if(entry){if(studioReady)studioBridge.current?.switchBoard(b)}else enter({page:"board",board:b,space:id})}}
          create={()=>{if(entry){if(studioReady)studioBridge.current?.createBoard()}else enter({page:"board",create:true,space:id})}}/>
      </nav>
      <RailSplitter/>
      {entry?<React.Fragment key={id}>
        {studio({space:id,...entry},leave,appearance,{state:data,open:openProject},setStudioShell,studioBridge,ensureSessionBound,canvasAllowed,busy)}
      </React.Fragment>:
      <main aria-label={pageTitle} className={settings?"show-settings":undefined}>
        {!sheet&&alert}
        {settings?<SettingsPage appearance={appearance} openTasks={openPersonal} back={()=>configure(undefined)} personal={settings==="personal"}
          busy={busy}/>:
          !project?<div className="start"><Mark/>{!problem?"正在打开本机项目…":<button onClick={()=>location.reload()}>重新载入</button>}</div>:
          <div className="workspace" inert={busy&&page!=="plan"||modal}>
            {page==="home"&&(!draft.sent?<section className="ct-start">
              <div className="ct-home single-home">
                <div className="ct-hero"><h1>今天想完成什么？</h1></div>
                {composer}
                <div className="ct-starters" aria-label="快速开始示例">
                  {starters.map(item=>{
                    const Icon=item.icon
                    return <button key={item.title} type="button" className="ct-starter" disabled={busy||draft.invalidated}
                      onClick={()=>{
                        change({...draft,goal:item.text,ticket:undefined})
                        requestAnimationFrame(()=>document.querySelector<HTMLTextAreaElement>(".ct-composer textarea")?.focus())
                      }}>
                      <span className="ct-starter-icon"><Icon size={16}/></span>
                      <span className="ct-starter-copy"><b>{item.title}</b><small>{item.hint}</small></span>
                    </button>
                  })}
                </div>
              </div>
            </section>:<section className="turn-page">
              <div className="turn-scroll" ref={scroll}>
                  <div className="session-context">{project.name}</div>
                  <History turns={thread.turns} more={!!thread.before} older={()=>void run(sessions.older)}
                    detail={key=>void run(async()=>delivered(await api.detail({space:id,id:key})))}/>
                {lastTask?<TaskGoal key={draftKey+lastTask.id} task={lastTask} disabled={!!last?.linked||busy||draft.invalidated}
                  changed={taskChanged} fallback={(text,separate)=>send(text,true,separate)}/>:
                  <GoalBubble key={draftKey} text={draft.sent} busy={busy} apply={last?.task||last?.restricted||draft.invalidated?undefined:text=>send(text,true)}/>}

                <div className="row ct-sender"><Mark/><b>Centaurus</b></div>
                {last?.task?<button className="ct-task-card" onClick={()=>void run(async()=>delivered(await api.detail({space:id,id:last.task!})))}>
                  <span className={lastTask?.mode==="coding"?"ct-glyph code":"ct-glyph"}>{lastTask?.mode==="coding"?<CodeXml size={16}/>:<FileText size={16}/>}</span>
                  <span className="ct-task-card-label">查看任务{lastTask?" · "+taskStatus(lastTask):""}</span>
                  <span className="grow"/>
                  <ChevronRight size={15}/>
                </button>:
                  <p>{last?.restricted?last.response:canvas==null&&action.intent&&!busy?"目标已保存，继续执行前会再次确认。":action.note}</p>}
                <div className="row">
                  {!last?.task&&!last?.restricted&&!draft.invalidated&&action.remote&&<>
                    <button className="outline" onClick={()=>openPersonal("work")}>打开 ChatGPT</button>
                    <button className="outline" onClick={()=>openPersonal("project")}>ChatGPT 规划</button>
                  </>}
                  {!last?.task&&!last?.restricted&&!draft.invalidated&&action.intent&&!busy&&<button className="outline" onClick={()=>run(()=>dispatch(draft))}>继续执行</button>}
                  {!last?.task&&!last?.restricted&&!draft.invalidated&&action.knowledge&&!busy&&<button className="outline" onClick={files.length?()=>run(()=>dispatch(draft)):add}>
                    {files.length?"前往知识库提炼":"添加提炼资料"}</button>}
                  {draft.sources.length===2&&draft.sourceKind==="patch"&&<button onClick={()=>change({...draft,ticket:undefined,sources:[...draft.sources].reverse()})}><ArrowUpDown size={14}/>交换顺序</button>}
                  {problem&&draft.model==="chatgpt"&&<button onClick={()=>configure("personal")}>连接或配置模型</button>}
                </div>
              </div>{composer}
            </section>)}
            {page==="library"&&<ProjectOutcomes space={id} home={homeId} project={project.name}
              snapshot={snapshot} onSnapshot={setSnapshot} ensureStudio={loadBoard}
              activeBoard={board?.id??projectBoards[0]?.id} initialAssetId={libraryAssetId}
              openBoard={bId=>enter({page:"board",board:bId,space:id})}
              open={ref=>void run(async()=>delivered(await api.detail(ref)))} reuse={reuse} changed={refresh}/>}
            {page==="tasks"&&<section className="ct-start"><div className="project-tasks unified-center">
              <div className="row spread"><h1>任务记录</h1>
                <div className="project-cloud-menu" ref={cloudRef}>
                  <button type="button" className="ct-minor" aria-expanded={cloudOpen} onClick={()=>setCloudOpen(v=>!v)}>
                    <Sparkles size={14}/>云端模型记录<ChevronDown size={13}/>
                  </button>
                  {cloudOpen&&<div className="project-cloud-pop">
                    <button type="button" onClick={()=>{setCloudOpen(false);openPersonal("history")}}>
                      <b>ChatGPT 任务记录</b><small>查看本机保存的规划与问答记录</small>
                    </button>
                    <button type="button" onClick={()=>{setCloudOpen(false);openPersonal("custom")}}>
                      <b>自定义 API 模型记录</b><small>Claude · Gemini · DeepSeek 记录</small>
                    </button>
                  </div>}
                </div>
              </div>
              <div className="filters">
                <div className="filter-pills" role="group" aria-label="任务状态筛选">
                  {statusChoices.map(f=><button className={filter===f?"active":""} key={f} onClick={()=>filterBy(f)}>{f}</button>)}
                </div>
                <span className="grow"/>
                <button type="button" className={"ct-minor"+(scope!=="all"||modeFilter!=="all"?" active-filter":"")}
                  aria-expanded={moreFilters||scope!=="all"||modeFilter!=="all"}
                  onClick={()=>setMoreFilters(v=>!v)}>
                  更多筛选{(scope!=="all"||modeFilter!=="all")?" · 已选":""}<ChevronDown size={13}/>
                </button>
              </div>
              {(moreFilters||scope!=="all"||modeFilter!=="all")&&<div className="filters secondary-filters">
                <select aria-label="任务归属" value={scope} onChange={e=>byScope(e.target.value)}>
                  <option value="all">全部项目与画布</option><option value="projects">仅对话任务</option>
                  {(items.some(t=>t.detached)||scope==="detached")&&<option value="detached">原画布已移除</option>}
                  {data?.spaces.map(s=><option key={s.id} value={"p/"+s.id}>项目 · {s.name}</option>)}
                  {boards.map(b=><option key={b.id} value={"b/"+b.id}>画布 · {b.name}</option>)}
                </select>
                <select aria-label="任务模式" value={modeFilter} onChange={e=>filterMode(e.target.value as "all"|"work"|"coding")}>
                  <option value="all">全部类型</option><option value="work">文档与整理</option><option value="coding">代码检查</option>
                </select>
                {(scope!=="all"||modeFilter!=="all")&&<button type="button" className="link" onClick={()=>{byScope("all");filterMode("all")}}>清除筛选</button>}
              </div>}
              {taskPage.controls}
              {taskPage.visible.map(i=>i.element)}
              {!filtered.length&&<div className="project-empty"><ClipboardCheck size={20}/>还没有符合条件的任务，去「新对话」挑一张示例卡试试看</div>}
            </div></section>}
            {page==="profile"&&<PersonalSpace onBusy={wait}
              session={learningBound?{project:projectName(id),manage:()=>void run(()=>openLearningPage("memory")),
                useNote:text=>void run(async()=>{
                  const scope=await bindLearningScope("memory")
                  setLearning({...scope,personalNote:text})
                })}:undefined}/>}
            {page==="learning"&&learningPage?.session===thread.id&&learningPage.space===id&&<LearningPage key={learningPage.space+":"+learningPage.session+":"+learningPage.tab}
              scope={learningPage} back={()=>go("home")} onBusy={wait}/>}
            {page==="plan"&&currentPlan&&<ProjectPlanView key={currentPlan.id} plan={currentPlan} project={projectName(currentPlan.space)} busy={busy}
              back={()=>go("tasks")} run={run} refresh={refresh} delivered={delivered}
              revise={text=>void revisePlan(text).catch(()=>fail("修改未保存，请重新打开会话。"))}/>}
            {page==="detail"&&detail&&<Delivery key={detail.space+"/"+detail.id} task={detail} source={sourceIndex} project={projectName(detail.space)} review={review} save={save}
              learn={tab=>void run(()=>openLearning(tab,detail))}
              changed={taskChanged} run={run} open={open} resume={()=>void resumeSession(detail.space,detail.session)}
              reuse={reuse} revise={reviseProject} back={()=>go("tasks")}/>}
          </div>}
      </main>}
    </div>
    {notice&&<div className="toast" role="status">{notice}</div>}
    {entry&&!sheet&&problem&&<div className="toast" role="alert">{problem}</div>}
    {learning&&<LearningSheet scope={learning} close={()=>setLearning(undefined)}/>}
    {sheet==="name"&&<Sheet title="新建项目" close={close}>
      <form onSubmit={e=>{e.preventDefault();void create()}}>
        <input className="field" aria-label="项目名称" autoFocus maxLength={64} value={name} placeholder="项目名称" onChange={e=>rename(e.target.value)}/>
        {alert}<div className="row spread"><small>独立保存任务与输入版本</small>
          <button className="primary" disabled={!name.trim()||busy}><Plus size={15}/>创建项目</button></div>
      </form>
    </Sheet>}
    {sheet==="switch"&&<Sheet title="选择项目" close={close}>
      <input className="field" aria-label="搜索项目" autoFocus value={query} placeholder="搜索项目" onChange={e=>search(e.target.value)}/>
      {spaces.map(s=><button className="ct-option" key={s.id} onClick={()=>void run(()=>switchTo(s.id))}>
        <Folder size={16}/><span className="ct-cut">{s.name}</span><span className="grow"/>{id===s.id&&<Check size={16}/>}</button>)}
      <button className="link" onClick={()=>{rename("");show("name")}}><Plus size={15}/>新建项目</button>
    </Sheet>}
    {sheet==="find"&&<WorkspaceSearch rows={rows} projects={data} boards={boards} assets={latest} library={availableKnowledge} atoms={snapshot?.atoms??[]} open={openHit} close={close}/>}
    {sheet==="inputs"&&board&&<Sheet title="本次输入" close={close}>
      <p className="ct-note">只使用本次勾选的画布快照。导入文件会将副本加入当前画布。</p>
      {board.scene.nodes.map(n=>{
        const f=item(n.id)
        if(!f)return null
        return <button key={n.id} className="ct-option" aria-pressed={draft.ids.includes(n.id)}
          disabled={busy||!draft.ids.includes(n.id)&&snapshot?.mode_tasks?.some(t=>t.output===n.id)}
          onClick={()=>toggle(n.id)}>{clean(f)} · v{f.version}<span className="grow"/>{draft.ids.includes(n.id)&&<Check size={15}/>}</button>
      })}
      {alert}
      <div className="row"><button onClick={()=>change({...draft,ids:[]})}>清空</button>
        <button onClick={importFiles} disabled={busy}>导入资料</button><span className="grow"/><button className="primary" onClick={close}>完成</button></div>
    </Sheet>}
  </DesktopFrame>
}
