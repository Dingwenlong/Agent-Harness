import {text as tr,uiLocale,uiStatus} from "../../shared/uiLocale"
import {knowledgeNotes} from "../../shared/knowledgePolicy"
import {isLearnCommand} from "../../shared/learning"
import React, {useEffect,useRef,useState} from "react"
import {ArrowLeft,Check,ChevronDown,ChevronRight,ClipboardCheck,CodeXml,Download,FileText,Folder,Sparkles,ArrowUpDown,PanelRight,Clock3} from "lucide-react"
import {localLabels,matchesRuntimeReview,sessionContextLocked,taskStatus,type ProjectState,type RuntimeReview,type TaskDetail,type TaskRow,type LocalAction,type Executor} from "../../shared/projectTasks"
import type {Board,ConfiguredModels,CustomProviderId,InboxState,Snapshot,WorkSurface} from "../../shared/desktop"
import {DesktopFrame,RailSplitter,useOpenWork} from "./shell"
import {ProjectBots} from "../features/bots/projectBots"
import {BotMembers} from "../features/bots/botMembers"
import {MemberProgress} from "../features/bots/modelMember"
import {useBotChoice} from "../features/bots/useBotChoice"
import type {Preview} from "../features/bots/botStatus"
import {WorkspaceSearch,type ProjectNavigation,type ProjectHit,type SearchHit} from "../features/search/workspaceEntries"
import {labels,Mark,Sheet,Rail,Line,taskRows,type Page,type Row} from "./centaurus"
import {Composer,GoalBubble,fresh,inferGoal,type CustomSelection,type RequestDraft} from "../features/chat/conversation"
import {SessionStatus} from "../features/chat/sessionStatus"
import {HistoryPicker} from "../features/chat/historyPicker"
import {ChatHint,ChatProgress,ChatReceipt,useHomeChat} from "../features/chat/homeChat"
import {ContextPicker,ContextReceipt} from "../features/chat/messageContext"
import {clean} from "../features/canvas/board"
import {visibleKnowledge} from "../../shared/library"
import {ProjectOutcomes,TaskOutcomes,type LibraryTarget} from "../features/library/ProjectOutcomes"
import {ProjectRules,UnitResults} from "../features/projects/projectRules"
import {DiscoveryBanner,LearningEntry,LearningPage,LearningSheet,canLearn,useLearningPreview,type LearningScope} from "../features/learning/projectLearning"
import {planNotice} from "../features/models/personal"
import {PersonalSpace} from "../features/personal/personalSpace"
import type {ReuseTarget} from "../../shared/outcomes"
import {isActive} from "../features/tasks/writing"
import {SettingsPage} from "../features/settings/settings"
import {useAppearance} from "../features/settings/appearancePanel"
import {PlanEvidence,ProjectPlanView} from "../features/tasks/projectPlanView"
import {AgentConsole} from "../features/tasks/agentConsole"
import {Launch} from "./launch"
import type {CenterLink} from "./centerLink"
import {TaskCenter,type CenterPosition} from "../features/tasks/taskCenter"
import type {CenterTarget} from "../../shared/taskCenter"
import {ProposedExecution,TaskExecution} from "../features/tasks/execution"
import {quoteBlock,type Execution,type Excerpt,type FileOffer,type ImportedFiles} from "../../shared/conversation"
import {useConversationSelection} from "../features/chat/conversationSelection"
import {History,readProjectRail,SessionRail,TaskResultCard,useProjectSessions,type ProjectRailState} from "../features/projects/projectSessions"
import {Attempts,TaskActions,TaskGoal} from "../features/tasks/taskLifecycle"
import {useListPage} from "../hooks/ListPage"
import {MarkdownView} from "../components/markdown"
import "./projectDesk.css"

export type StudioEntry={page:Page;create?:boolean;board?:number;detail?:string;indexGoal?:string;briefAsset?:number;atomId?:number;space?:string;initialSnapshot?:Snapshot}
export type StudioShellState={
  ready:boolean;view:Page;board?:Board;boards:Board[];rows:Row[];detail?:string
  inbox:InboxState[];busy:boolean;modalOpen:boolean;settings:boolean;pending:number;candidates:number
  canDeleteCurrentBoard?:boolean
  removableBoards?:number[]
}
export type StudioBridge={
  go:(page:Page)=>void;switchBoard:(id:number)=>void;createBoard:()=>void;deleteBoard:(id:number)=>void
  openRow:(key:string)=>void;openSearch:()=>void;openInbox:()=>void;disconnect:()=>Promise<void>
}
export type Leave=(page:"home"|"tasks"|"library"|"learning"|"profile",goal?:string,board?:number,ids?:number[],target?:LibraryTarget)=>void
type Props={initialRoute?:CenterLink;coldStart?:boolean;runtimeReview?:RuntimeReview;studio:(entry:StudioEntry,leave:Leave,appearance:ReturnType<typeof useAppearance>,projects:ProjectNavigation,
  onShell:(shell:StudioShellState)=>void,bridge:React.RefObject<StudioBridge|null>,
  preparePersonal:()=>Promise<void>,canvasAllowed:boolean,navigating:boolean)=>React.ReactNode}
const api=window.harness.projects
const desktop=window.harness
const maxSources=(action:LocalAction)=>action==="patch"?2:action==="checklist"?0:8
const time=(value:number)=>new Date(value).toLocaleString(uiLocale(),{month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit",hour12:false})
const refOf=(r:TaskRow)=>({space:r.space,id:r.id})
const titleOf=(r:TaskRow)=>r.goal.replace(/\s+/g," ")
function knowledgeGoal(text:string) {
  const goal=text.replace(/\s/g,"")
  return !/(?:不要|别|不用|无需|禁止|不想).{0,8}(?:存|提|整|入|加|抽|梳)/.test(goal)&&
    /(?:提炼|提取|抽取|梳理|整理|拆分|拆成|归纳|总结|生成|沉淀).{0,40}知识(?:点|原子|卡片)?(?!库)|(?:加入|添加|导入|存入|收录|放入|放到|保存|写入|沉淀|归入|存到).{0,15}知识(?:库|笔记)|知识(?:点|原子)?(?:提炼|提取|入库)/.test(goal)
}

function dispatchPaused(task:TaskRow,stage?:Execution["stage"]){
  return (task.state==="queued"||task.state==="running")&&(stage==="paused"||stage==="pausing")
}

function Delivery({task,project,sessionKey,back,review,save,revise,source,changed,run,resume,open,reuse,learn,center,origin}:{
  sessionKey:string
  center?:boolean
  origin?:boolean
  learn:(tab:LearningScope["tab"],handoff?:LearningScope["handoff"])=>void
  changed:(task:TaskDetail)=>Promise<void>;run:(fn:()=>Promise<void>)=>Promise<void>;resume:()=>void;open:(task:TaskRow)=>void
  source?:number;reuse:(target:ReuseTarget)=>Promise<void>
  task:TaskDetail;project:string;back:()=>void;review:(accept:boolean)=>void;save:()=>void;revise:(text:string,separate?:boolean)=>Promise<void>
}){
  const [stage,setStage]=useState<Execution["stage"]>()
  const selected=useRef<HTMLDetailsElement>(null)
  const markdownable=task.mode==="work"&&(!task.filename||/\.md$/i.test(task.filename))
  const version=[task.space,task.id,task.revision,task.hash].join("/")
  const [handoff,eligible]=useState<{key:string;bots:boolean}>()
  const handoffKey=version+"/"+sessionKey
  useEffect(()=>{
    const api=window.harness.learning
    if(!api||!canLearn(task))return
    let current=true
    void api.available().then(async mode=>{
      if(!current||!mode.handoff)return
      const allowed=await api.eligible(task.space,task.id)
      if(current)eligible(allowed?{key:handoffKey,bots:mode.bots}:undefined)
    }).catch(()=>{if(current)eligible(undefined)})
    return ()=>{current=false}
  },[handoffKey])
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
      <div className="row spread detail-navigation">
        <button className="ct-minor" onClick={back}><ArrowLeft size={16}/>{tr(origin?"center.origin":center?"center.return":"workspace.back")}</button>
        <button type="button" className="ct-minor" aria-expanded={proofOpen} onClick={()=>setProofOpen(v=>!v)}><PanelRight size={15}/>{tr(proofOpen?"workspace.hideProof":"workspace.proof")}</button>
      </div>
      <TaskGoal heading key={task.id} task={task} fallback={revise} changed={changed}
        disabled={!!task.parent||!!task.planTask&&task.state!=="completed"||dispatchPaused(task,stage)}/>
      <div className="row project-detail-meta">
        <span className="ct-cut" title={project}><Folder size={14}/>{project}</span>
        <span>{tr("workspace.action."+task.action)}{task.related?" · "+tr("workspace.related"):""}</span>
        <span>{tr(task.mode==="coding"?"task.coding":"task.work")}</span>
        {!!task.sources.length&&<span>{tr("workspace.sources",{count:task.sources.length})}</span>}
        {!!task.routing?.knowledge?.length&&<span>{tr("workspace.knowledge",{count:task.routing.knowledge.length})}</span>}
        <time>{time(task.created)}</time>
      </div>
      <div className="project-state">
        <TaskExecution key={task.space+task.id} onStage={setStage} task={task} session={task.session}/>
      </div>
      <div className={task.state==="completed"&&task.hash?"delivery-sheet":undefined}>
        {task.state==="completed"&&task.hash&&<div className="ct-result">
          <div className="row project-file">
            <span className="delivery-icon">{task.mode==="coding"?<CodeXml size={17}/>:<FileText size={17}/>}</span>
            <strong className="ct-cut">{task.filename||"文字回复"}</strong><small>v{task.artifacts?.[0]?.version??task.attempt??1}</small><span className="grow"/>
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
          task.withdrawn&&<p className="ct-ref-warning">本次验收已撤回，全部交付项停止复用。</p>}
        {task.state==="completed"&&<div className="ct-decisions row">
          <strong className={"project-outcome "+(task.invalidated?"invalidated":task.outcome)}>
            {task.outcome==="pending"&&!task.invalidated&&<Clock3 size={15}/>}{uiStatus(taskStatus(task))}
          </strong>
          {task.outcome==="pending"&&(task.artifacts?.length??0)>1&&<small>{task.artifacts!.length} 项成果将一并确认</small>}
          <span className="grow"/>
          {task.outcome==="pending"&&!!task.hash&&!task.paused&&(!task.runtimeRun||task.reviewSeal)&&<>
            <button className="outline" onClick={()=>review(false)}>不满意</button>
            <button className="primary" disabled={task.invalidated} onClick={()=>review(true)}><Check size={16}/>满意，收下结果</button>
          </>}
        </div>}
      </div>
      {canLearn(task)&&<div className="row project-learn-bar">
        <span className="project-learn-icon"><Sparkles size={17}/></span>
        <div className="grow"><strong>下次还想沿用这套做法？</strong>
          <small>把步骤存成常用模板，以后做同类任务时一键套用。</small></div>
        <button className="ct-minor" onClick={()=>learn("memory")}>告诉 AI 怎么改进</button>
        <button className="outline" onClick={()=>learn("learn")}>存为常用模板</button>
        {handoff?.key===handoffKey&&<>
          {handoff.bots&&<button className="ct-minor" onClick={()=>learn("learn","existing")}>{tr("lh.existing")}</button>}
          <button className="ct-minor" onClick={()=>learn("learn","new_member")}>{tr("lh.new_member")}</button>
          <button className="ct-minor" onClick={()=>learn("learn","routine")}>{tr("lh.routine")}</button>
        </>}
      </div>}
      <TaskActions key={task.id} stage={stage} task={task} changed={changed} run={run} resume={resume}/>
    </article>
    {proofOpen&&<aside className="ct-proof">
      <h2>验收依据</h2>
      <h3>验收条件</h3><p>{task.criterion}</p>
      {task.evidence&&<><h3>执行证据</h3><p>{task.evidence}</p></>}
      <UnitResults task={task}/>
      {task.routing&&(task.routing.knowledgeBlocked||!!task.routing.knowledgePolicy?.length||!!task.routing.knowledge?.length)&&<>
        <h3>{tr("kp.header")}</h3>
        {knowledgeNotes(task.routing).map(line=><p key={line}>{line}</p>)}
        {!task.routing.knowledgeBlocked&&task.routing.knowledge?.map(k=><details key={k.id}>
          <summary>{k.name} · v{k.version}</summary><p>{k.scope==="personal"?tr("kp.personal"):project} · {k.body}</p>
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

export function ProjectDesk({studio,runtimeReview,coldStart,initialRoute}:Props){
  const appearance=useAppearance()
  const openWork=useOpenWork()
  const [entry,setEntry]=useState<StudioEntry>()
  const [studioShell,setStudioShell]=useState<StudioShellState>()
  const studioBridge=useRef<StudioBridge>(null)
  const [data,updateData]=useState<ProjectState>()
  const [initialRail,setInitialRail]=useState<ProjectRailState>()
  const [snapshot,setSnapshot]=useState<Snapshot>()
  const [active,choose]=useState("")
  const [canvas,selectCanvas]=useState<number>()
  const [page,navigate]=useState<"home"|"tasks"|"console"|"detail"|"plan"|"library"|"learning"|"profile">("home")
  const [canObserve,setCanObserve]=useState(false)
  const [center,setCenter]=useState(false)
  const [observingPlan,setObservingPlan]=useState(false)
  const [centerCount,setCenterCount]=useState(0)
  const [visit,revisit]=useState(0)
  const position=useRef<CenterPosition|undefined>(undefined)
  const origin=useRef<{page:"home"|"library";space:string;canvas?:number;session:string}|undefined>(undefined)
  const indexOnly=useRef(false)
  function setData(state:ProjectState){
    indexOnly.current=false
    updateData(state)
  }
  const embedded=useRef<CenterPosition|undefined>(undefined)
  const viewingCenter=center&&!entry&&(page==="tasks"||page==="plan"&&observingPlan)
  const [proposal,setProposal]=useState<Preview>()
  useEffect(()=>{
    let live=true
    void api.console?.available().then(allowed=>{if(live)setCanObserve(allowed)}).catch(()=>{})
    void api.center?.available().then(allowed=>{if(live)setCenter(allowed)}).catch(()=>{})
    return ()=>{live=false}
  },[])
  const [planId,viewPlan]=useState("")
  const [settings,configure]=useState<"main"|"personal"|"models">()
  const [models,setModels]=useState<ConfiguredModels>({custom:[]})
  const modelRead=useRef<Promise<void>|undefined>(undefined)
  const [customChoice,setCustomChoice]=useState<CustomSelection>()
  const [sheet,show]=useState<"find"|"inputs">()
  const [filter,filterBy]=useState("全部")
  const [modeFilter,filterMode]=useState<"all"|"work"|"coding">("all")
  const [scope,byScope]=useState("all")
  const [detail,inspect]=useState<TaskDetail>()
  const [sourceIndex,focusSource]=useState<number>()
  const [busy,wait]=useState(false)
  const [notice,tell]=useState("")
  const [problem,fail]=useState("")
  const [personal,setPersonal]=useState(false)
  const [moreFilters,setMoreFilters]=useState(false)
  const [rulesProjectId,setRulesProjectId]=useState<string>()
  const [libraryTarget,setLibraryTarget]=useState<LibraryTarget & {visit:number;fromBoard?:number}>({tab:"files",visit:0})
  const [libraryRevision,reloadLibrary]=useState(0)
  const [libraryError,setLibraryError]=useState(false)
  const lock=useRef(false)
  const sessions=useProjectSessions(fail)
  const thread=sessions.thread
  const scroll=useRef<HTMLDivElement>(null)
  const id=active||data?.home||""
  const [library,setLibrary]=useState<import("../../shared/library").LibraryAtom[]>([])
  useEffect(()=>{
    let current=true
    setLibraryError(false)
    setLibrary([])
    if(id&&snapshot&&!entry&&!viewingCenter)Promise.all([desktop.library.list(id),desktop.library.list("personal")])
      .then(rows=>{if(current)setLibrary(rows.flat())})
      .catch(()=>{if(current)setLibraryError(true)})
    return ()=>{current=false}
  },[snapshot,id,entry,libraryRevision,viewingCenter])
  const availableKnowledge=React.useMemo(()=>visibleKnowledge(library,snapshot,id,data?.home??""),[library,snapshot,id,data?.home])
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
  const member=useBotChoice(draftKey,!!project,fail)
  const [memberSending,sendingMember]=useState(false)
  const [memberReceipt,showMemberReceipt]=useState<string>()
  const draft=thread.space&&thread.space!==id?fresh():thread.draft
  const last=thread.space===id?thread.turns.at(-1):undefined
  const lastTask=last?.task?tasks.find(t=>t.space===id&&t.id===last.task):undefined
  const lastKey=lastTask&&last?draftKey+lastTask.id+":"+last.version:undefined
  const [progress,setProgress]=useState<{key:string;stage?:Execution["stage"]}>()
  const onLastStage=React.useCallback((stage?:Execution["stage"])=>{
    if(lastKey)setProgress({key:lastKey,stage})
  },[lastKey])
  const lastStage=progress?.key===lastKey?progress?.stage:undefined
  // A follow-up without a task may still have an earlier bound run in flight.
  // Keep the original message identity visible instead of attributing it to the reply.
  const pinned=React.useMemo(()=>{
    if(!last||lastTask||thread.space!==id)return
    const active=new Map(tasks.filter(t=>t.space===id&&t.state==="running").map(t=>[t.id,t]))
    for(let i=thread.turns.length-2;i>=0;i--){
      const turn=thread.turns[i]
      const task=turn.task&&!turn.restricted&&active.get(turn.task)
      if(task)return {turn,task}
    }
  },[id,tasks,thread.space,thread.turns,last,lastTask])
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
  const modal=!!sheet||!!learning||!!rulesProjectId||member.dialog
  function enter(next:StudioEntry|undefined){
    setStudioShell(undefined)
    setEntry(next)
  }
  const go=(dest:typeof page)=>{
    // Commit the destination and Studio unmount together. An intermediate
    // remount of the library would race its outcome read against session changes.
    if(entry)enter(undefined)
    navigate(dest);configure(undefined);show(undefined);setRulesProjectId(undefined);fail("");tell("")
    if(dest==="tasks"&&page!=="detail"){filterBy("全部");filterMode("all");byScope("all");setMoreFilters(false)}
  }
  const switchTo=async(space:string)=>{
    if(indexOnly.current)await refresh()
    await sessions.start(space)
    choose(space);selectCanvas(undefined);setCustomChoice(undefined);go("home")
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
    choose(space);selectCanvas(undefined);setCustomChoice(undefined);go("home")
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
  function openLibrary(target:LibraryTarget={tab:"files"},fromBoard?:number){
    setLibraryTarget(prev=>({...target,fromBoard,visit:prev.visit+1}))
    go("library")
  }
  const switchLibraryProject=(space:string,tab:LibraryTarget["tab"])=>run(async()=>{
    if(!data?.spaces.some(p=>p.id===space))throw Error("项目已变化，请重新选择。")
    await existing()
    await sessions.start(space)
    choose(space)
    selectCanvas(undefined)
    setCustomChoice(undefined)
    openLibrary({tab})
  })
  async function refresh(){setData(await api.list());sessions.refresh()}
  async function loadBoard(){
    const state=await desktop.command({op:"state"})
    setSnapshot(state)
    return state
  }
  async function existing(){
    if(await desktop.hasStudio())return loadBoard()
  }
  // Poll only while this view has a live local task. Reads never dispatch.
  // Do not let an old response replace a newer revision or a different task.
  const running=tasks.some(t=>t.managed&&t.state==="running"&&!t.paused)
  const watch=page==="detail"&&detail?.managed&&detail.state==="running"&&!detail.paused?detail:undefined
  useEffect(()=>{
    if(entry||page==="console"||viewingCenter||busy||(!watch&&!running))return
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
  },[entry,page,viewingCenter,busy,running,watch?.space,watch?.id,watch?.revision])
  function refreshModels(){
    // Opening the menu only reads local status. A catalog request is explicit.
    if(modelRead.current)return modelRead.current
    const read=desktop.configuredModels().then(next=>{
      if(next.busy)return
      setModels(next)
      setCustomChoice(prev=>prev&&next.custom.some(c=>c.id===prev.id&&c.model===prev.model)?prev:undefined)
    }).catch(()=>{}).finally(()=>{modelRead.current=undefined})
    modelRead.current=read
    return read
  }
  const choosePlan=(target?:{ticket?:string;slug?:string})=>run(async()=>{
    await modelRead.current
    const revision=models.plan?.config_revision
    if(!revision)throw Error("请先在设置中授权 ChatGPT 套餐。")
    const view=target?.slug
      ? await desktop.personal("activate",revision,undefined,undefined,{slug:target.slug})
      : target?.ticket
        ? await desktop.personal("select",revision,undefined,target.ticket)
        : await desktop.personal("configure",revision)
    const {config_revision,selected,models:enabled,catalog}=view
    setModels(prev=>({...prev,plan:view.auth_state==="authorized"?{config_revision,selected,models:enabled,catalog}:undefined}))
    if(view.notice&&view.notice!=="MODEL_SAVED"){
      if(view.notice!=="ERR_PLAN_CANCELLED")throw Error(planNotice(view.notice))
      return
    }
    if((target?.slug||target?.ticket)&&selected){
      setCustomChoice(undefined)
      change({...draft,ticket:undefined,model:"chatgpt"})
    }
  })
  const find=()=>show("find")
  const [animate,setAnimate]=useState(false)
  const startup=useRef({attempt:0,restored:false})
  const initialize=()=>run(async()=>{
    const boot=startup.current
    const attempt=++boot.attempt
    if(initialRoute&&!runtimeReview){
      const initial=await api.center?.initial?.()
      if(boot.attempt!==attempt)return
      if(initial?.enabled){
        const target=readProjectRail(initial.home,initial.spaces)
        setCenter(true)
        // Do not mount the old record list or load the Studio snapshot for a direct read.
        const selected=initial.spaces.find(p=>p.id===target.space)
        if(!selected)throw Error(tr("runtime.stale"))
        // An explicit filter never switches the active project or its session.
        position.current={query:initialRoute(initial.spaces,target.unavailable?undefined:selected.id),scroll:0}
        setInitialRail(target)
        indexOnly.current=true
        updateData({home:initial.home,spaces:initial.spaces,tasks:[],plans:[]})
        choose(target.space)
        go("tasks")
        return
      }
    }
    // Only an eligible cold launch needs the rail before the full list.
    // Start both reads together so the host can reuse the first page.
    async function previewRail(){
      if(!coldStart||attempt!==1||runtimeReview||initialRoute)return
      const initial=await api.center?.initial?.()
      if(!initial||boot.attempt!==attempt)return
      const rail=readProjectRail(initial.home,initial.spaces)
      setAnimate(!rail.session&&rail.board===undefined)
    }
    const [,state]=await Promise.all([previewRail(),api.list()])
    if(boot.attempt!==attempt)return
    const rail=readProjectRail(state.home,state.spaces)
    if(runtimeReview){
      // A host switch carries a read-only locator. Reopen the same task and
      // session with desktop permissions before offering a decision.
      const {space,id,session}=runtimeReview
      try{
        const original=await api.detail({space,id})
        if(!state.spaces.some(p=>p.id===space)||!matchesRuntimeReview(original,runtimeReview))throw Error()
        await sessions.open({space,id:session})
        rail.expanded.add(space)
        setInitialRail({...rail,space,session,board:undefined})
        setData(state)
        delivered(original)
      }catch{
        setInitialRail(rail)
        setData(state)
        choose(state.home)
        go("tasks")
        fail("原任务的会话、成果版本或执行依据已变化。请从任务记录重新核对。")
      }
      return
    }
    const {space,session,board}=rail
    // Resolve the saved selection through the same scoped reads as a click, before mounting the composer.
    if(!boot.restored){
      if(session){
        try{await sessions.open({space,id:session})}
        catch{await sessions.start(space)}
      }else if(space!==state.home)await sessions.start(space)
      boot.restored=true
    }
    if(board!==undefined){
      const snapshot=await existing().catch(()=>{fail("画布暂不可用。");return undefined})
      if(snapshot?.boards.some(b=>b.id===board&&(b.space??state.home)===space)){
        enter({page:"board",board,space,initialSnapshot:snapshot})
      }
    }
    choose(space)
    setInitialRail(rail)
    setData(state)
  })
  useEffect(()=>{
    void initialize()
    return ()=>{startup.current.attempt++}
  },[])
  // The optional catalog is not a readiness condition or a source of center rows.
  const catalogLoaded=useRef(false)
  useEffect(()=>{
    if(!project||entry||viewingCenter||snapshot||catalogLoaded.current)return
    let live=true
    void desktop.hasStudio().then(async exists=>{
      if(!live)return
      if(exists){
        const state=await desktop.command({op:"state"})
        if(live)setSnapshot(state)
      }
      if(live)catalogLoaded.current=true
    }).catch(()=>{if(live)fail(tr("runtime.stale"))})
    return ()=>{live=false}
  },[!!project,!!entry,viewingCenter,!!snapshot])
  useEffect(()=>{
    if(!settings&&!entry&&page==="home"&&id)void refreshModels()
  },[settings,entry,page,id,thread.id])
  useEffect(()=>{if(notice){const timer=setTimeout(()=>tell(""),3500);return ()=>clearTimeout(timer)}},[notice])
  useEffect(()=>{
    if(!working||entry||viewingCenter)return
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
  },[entry,working?.task.key,viewingCenter])
  useEffect(()=>{
    const hotkey=(e:KeyboardEvent)=>{
      if(!data||entry||busy||modal||e.isComposing||document.querySelector("dialog[open]"))return
      if(e.altKey&&e.key.toLowerCase()==="n"){e.preventDefault();start()}
      if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==="k"){e.preventDefault();find()}
      if((e.ctrlKey||e.metaKey)&&e.key===","){e.preventDefault();configure(settings?undefined:"main")}
      if(e.key==="Escape"&&settings)configure(undefined)
    }
    window.addEventListener("keydown",hotkey)
    return ()=>window.removeEventListener("keydown",hotkey)
  })
  function delivered(task:TaskDetail,source?:number){
    if(page!=="detail")origin.current=center&&!entry&&(page==="home"||page==="library")&&id?
      {page,space:id,canvas,session:thread.id}:undefined
    focusSource(source)
    choose(task.space);selectCanvas(undefined);inspect(task);go("detail")
  }
  function backFromDetail(){
    const from=origin.current
    origin.current=undefined
    if(from&&from.session===sessions.latest().id&&data?.spaces.some(p=>p.id===from.space)){
      choose(from.space);selectCanvas(from.canvas);go(from.page)
    }else go("tasks")
  }
  async function resume(key:string,space?:string){
    const state=await api.list()
    setData(state)
    const matches=state.plans.filter(p=>p.id===key&&(space===undefined||p.space===space))
    const plan=matches.length===1?matches[0]:undefined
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
      sessions.change(current.space,current.draft,"bind")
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
      const result=await openWork(surface)
      if(surface==="custom"&&result.status!=="closed")fail("请在 Windows 个人 Beta 版中打开自定义模型。")
      else if(result.status==="setup")fail("需要先在设置中连接 ChatGPT 并确认套餐模型。草稿已保留。")
      else if(result.status!=="closed")fail("无法打开 ChatGPT 任务，请回到当前窗口后重试。")
      else if(result.projectPlan)await resume(result.projectPlan)
      else if(result.asset!==undefined){
        await loadBoard()
        openLibrary({tab:"files",asset:result.asset,saved:true})
      }
    }finally{setPersonal(false);if(!settings)void refreshModels()}
  })
  const open=(task:TaskRow)=>run(async()=>delivered(await api.detail(refOf(task))))
  const create=async(projectName:string)=>{
    let created=false
    await run(async()=>{
      const state=await api.create(projectName.trim())
      if(!state)return
      const added=state.spaces.find(p=>!data?.spaces.some(s=>s.id===p.id))
      setData(state)
      created=true
      if(added){
        await prepareStudioExit()
        await switchTo(added.id)
      }
    })
    return created
  }
  const openRow=(key:string,boardId=rows.find(r=>r.key===key)?.board)=>{
    show(undefined);enter({page:"detail",detail:key,board:boardId})
  }
  const openCenter=async(target:CenterTarget)=>{
    const {kind,space,id:key,session,board}=target
    const unavailable=()=>Error(tr("runtime.stale"))
    await run(async()=>{
      if(!data?.spaces.some(s=>s.id===space))throw unavailable()
      if(kind==="task"||kind==="plan"){
        if(!session)throw unavailable()
        if(kind==="plan"||target.background||background?.id===key&&background.space===space&&background.session===session){
          const state=await api.list()
          const plan=state.plans.find(p=>p.id===key&&p.space===space&&p.session===session)
          if(!plan)throw unavailable()
          setData(state)
          if(!plan.delivered){
            const selected=sessions.latest()
            if(selected.space!==space||selected.id!==session)await sessions.open({space,id:session})
            choose(space);selectCanvas(undefined);viewPlan(key);go("plan")
            return
          }
        }
        const original=await api.detail({id:key,space})
        if(original.space!==space||original.id!==key||original.session!==session)throw unavailable()
        delivered(original)
        return
      }
      if(!await desktop.hasStudio())throw unavailable()
      const state=await desktop.command({op:"state"})
      const matches=taskRows(state).filter(r=>r.key===key)
      const row=matches[0],origin=state.boards.find(b=>b.id===row?.board)
      if(matches.length!==1||!row||board!==null&&board!==row.board||
        (origin?boardOwner(origin):homeId)!==space||
        (row.job?"job":row.task?"mode":"run")!==kind)throw unavailable()
      setSnapshot(state)
      enter({page:"detail",detail:key,board:row.board,space,initialSnapshot:state})
    })
  }
  const renderPage=(p:Page)=>{
    if(busy)return
    if(p==="home")start()
    else if(p==="tasks"&&center){
      position.current=undefined
      revisit(v=>v+1)
      go("tasks")
    }
    else if(p==="tasks"){go("tasks");void run(async()=>{await refresh();await existing()})}
    else if(p==="library")void run(async()=>{await existing();openLibrary()})
    else if(p==="profile")void run(async()=>go("profile"))
    else if(p==="learning")void run(()=>openLearningPage("memory"))
    else if(p==="settings")configure("main")
    else enter({page:p,board:canvas})
  }
  const add=(offer?:FileOffer)=>run(async()=>{
    if(canvas!=null&&!canvasAllowed)throw Error("该画布没有绑定到当前项目。")
    if(board&&!offer){show("inputs");return}
    if(canvas!=null&&!board)throw Error("原画布不可用，请重新选择。")
    const goal=draft.goal||draft.sent||""
    const intent=knowledgeGoal(goal)?"report":inferGoal(goal,files,draft.model)
    const kind=intent==="code"?"review":intent==="review"||intent==="patch"?intent:"report"
    if(draft.sources.length&&draft.sourceKind!==kind)throw Error("文件用途已变化，请移除旧选择并重新选取。")
    const existing=board?draft.ids.length:draft.sources.length
    if(existing+(offer?.count??1)>maxSources(kind))throw Error("本次最多选择 "+maxSources(kind)+" 份文件，已保留原有附件。")
    const current=sessions.latest()
    if(current.id!==thread.id||current.draft!==draft)throw Error("草稿已变化，请重新添加。")
    const sources=offer?await api.attachFiles(offer.token,{space:id,id:thread.id,generation:current.generation,
      action:kind,existing,canvas:board?{id:board.id,revision:board.revision}:null}):await api.select(id,kind,thread.id)
    if(!sources||sessions.latest()!==current)return
    if(!Array.isArray(sources))return addToBoard(sources)
    if(!sources.length)return
    if(sources.length+draft.sources.length>maxSources(kind))throw Error("本次最多选择 "+maxSources(kind)+" 份文件。")
    change({...draft,sources:[...draft.sources,...sources],sourceKind:kind,ticket:undefined})
  })
  const toggle=(key:number)=>change({...draft,ids:draft.ids.includes(key)?draft.ids.filter(i=>i!==key):[...draft.ids,key]})
  const importFiles=()=>run(async()=>{
    if(!board||sessions.latest().id!==thread.id)throw Error("请重新选择当前项目的画布。")
    const result=await desktop.importFiles(undefined,id&&id!==homeId?id:undefined)
    if(!result)return
    await addToBoard(result)
  })
  async function addToBoard(result:ImportedFiles){
    if(!board||sessions.latest().id!==thread.id||sessions.latest().draft!==draft)throw Error("请重新选择当前项目的画布。")
    setSnapshot(result.snapshot)
    const current=result.snapshot.boards.find(b=>b.id===board.id)
    if(!current||board.revision!==current.revision)throw Error("画布已变化，请重新选择。")
    const nodes=[...current.scene.nodes]
    for(const id of result.ids)if(!nodes.some(n=>n.id===id))
      nodes.push({id,x:Math.max(0,...nodes.map(n=>n.x+355)),y:0})
    if(nodes.length>250)throw Error("画布已满，资料已存入资料库。")
    const state=await desktop.command({op:"save",board:board.id,revision:board.revision,scene:{...board.scene,nodes}})
    if(sessions.latest().id!==thread.id||sessions.latest().draft!==draft)return
    setSnapshot(state)
    change({...draft,ids:[...new Set([...draft.ids,...result.ids])]})
    show(undefined)
  }
  function route(d:RequestDraft,boardId?:number,state=snapshot) {
    const selected=state?.boards.find(b=>b.id===boardId)
    if(boardId!=null&&!selected)return {note:"原画布不可用，请重新选择。"}
    const asset=(key:number)=>state?.assets.find(a=>a.id===key)
    // Quoted lines are content, never routing instructions.
    const text=(d.sent??"").split(/\n\n(?=> )/,1)[0]
    const names=boardId!=null?d.ids.map(k=>asset(k)?.name??""):d.sources.map(f=>f.name)
    const intent=inferGoal(text,names,d.model)
    if(knowledgeGoal(text)){
      if(!names.length)return {knowledge:true,note:"请点加号添加要提炼的资料，支持文本、Word、Excel、CSV 和 PDF。只在本机处理。"}
      if(boardId!=null&&((selected&&boardOwner(selected)!==id)||d.ids.some(k=>!selected?.scene.nodes.some(n=>n.id===k)||!asset(k))))
        return {note:"画布资料不可用，请重新选择。"}
      if(d.sources.length&&d.sourceKind!=="report")return {note:"请移除其他用途的附件，重新添加要提炼的文档。"}
      return {knowledge:true,note:"前往当前项目的资料库，核对来源后开始本机提炼。你确认的知识才会生效，附件不会发送给 ChatGPT。"}
    }
    if(customChoice){
      const label=customChoice.id+" · "+customChoice.model
      if(names.length)return {note:"所选资料仅供本机使用。请取消选择 "+label+"，或移除附件后再打开 "+customChoice.id+"。"}
      if(boardId!=null)return {note:"请先不关联画布，再在当前会话中打开 "+customChoice.id+"。画布资料留在本机。"}
      return {note:"打开 "+customChoice.id+"（"+customChoice.model+"）后请输入要发送的文字。当前草稿与本机文件不会自动上传，发前逐字确认。",customRemote:customChoice.id}
    }
    if(d.model==="chatgpt"){
      return {note:"请在下方输入框核对本次文字后发送。",remote:true}
    }
    if(!text)return {note:"请先输入目标。"}
    if([...(d.sent??"")].length>500)return {note:"目标超过 500 字，请点消息下方的笔缩短后再提交。"}
    if(intent==="clarify")return {note:"你希望得到什么结果？可以补充一句，例如「把这些事项整理成待办清单」。"}
    if(intent==="index")return boardId==null?{note:"需要在画布中选择项目目录。可新建任务并选择画布，不会自动授权目录。"}:{intent,note:"请选择要检查的项目目录。"}
    if(boardId!=null&&selected&&boardOwner(selected)!==id)return {note:"当前画布不属于这个项目，请切换项目或移除画布。"}
    if(d.ids.some(k=>!selected?.scene.nodes.some(n=>n.id===k)||!asset(k)||state?.mode_tasks?.some(t=>t.output===k)))
      return {note:"所选版本已变化或需要单独引用。请重新选择输入。"}
    const repair=intent==="code"
    const specific=intent==="report"&&/查重|重复分组|资料检查|检查重复|摘要技能|逐份摘要/.test(text)
    const writing=!specific&&!repair&&intent==="write"
    if((repair||writing)&&!/^(制作|排版|生成)?海报/.test(text))return {note:"如需云端生成，请在输入框选择 ChatGPT 套餐模型后发送。本机资料不会带入。"}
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
      await loadBoard()
      openLibrary({tab:"knowledge",ids})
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
    const unsubscribe=api.onPlan(plan=>{
      if(plan.space===space&&plan.session===active.id&&plan.generation===active.generation&&plan.id===ticket)
        setProposal({...plan,action:intent})
    })
    try{
      const task=await api.run(ticket,{space,session:active.id,generation:active.generation,goal:text,action:intent,
        sources:next.sources,executor,
        ...(b?{canvas:{board:b.id,revision:b.revision,items:next.ids.map(id=>{
          const version=source?.assets.find(a=>a.id===id)?.version
          if(!version)throw Error("画布资料已失效。")
          return {id,version}
        }),backfill:true}}:{})})
      if(!task){tell("已取消执行，原目标和选择已保留。");return}
      await sessions.open({space,id:task.session})
      delivered(task)
      await refresh()
    }finally{unsubscribe();setProposal(undefined)}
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
      sessions.change(space,title===undefined?current.draft:{...current.draft,goal:"",ticket:undefined},"bind")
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
  async function openLearning(tab:LearningScope["tab"],task?:TaskDetail,title?:string,handoff?:LearningScope["handoff"]){
    const scope=await bindLearningScope(tab,task,title)
    setLearning({...scope,handoff})
  }
  const selection=useConversationSelection({space:id,session:thread.id,project:project?.name??"",turns:thread.turns,
    enabled:!!last&&!!draft.sent&&page==="home"&&!entry&&!settings,busy:busy||modal,run,fail,tell,
    jump:async ref=>{
      if(ref.session!==thread.id){
        await sessions.open({space:id,id:ref.session})
        selectCanvas(undefined);setCustomChoice(undefined)
      }
      while((sessions.latest().before??0)>ref.position)await sessions.older()
    }})
  useEffect(()=>{
    // Only a new turn or navigation should follow the tail. Finishing a
    // pending source jump must not trigger a second scroll.
    if(!selection.locating&&scroll.current)scroll.current.scrollTop=scroll.current.scrollHeight
  },[draftKey,draft.sent,last?.position,page])
  const send=(text:string,replace=false,separate=false)=>run(async()=>{
    if(member.locked)throw Error(tr("bm.repick"))
    // Local slash commands never enter the goal, model routing or task history.
    if(isLearnCommand(text)){
      if(replace)throw Error(tr("ll.reserved"))
      return openLearning("learn",undefined,text.replace(/^[\s\u0085]*\/learn/i,"").trim())
    }
    if(canvas!=null&&!board)throw Error("原画布暂不可用，请重新选择。")
    const next={...draft,sent:text.trim(),goal:replace?draft.goal:"",ticket:undefined}
    const refs=replace?[]:selection.refs
    if(refs.length){
      if(customChoice||draft.model==="chatgpt")throw Error("引用仅供本机会话使用，请取消联网模型后重试。")
      const items=await api.excerpts({space:id,id:thread.id,action:"resolve",ranges:refs})
      if(items.some(item=>!item))throw Error("引用已失效，请移除后重新选择。")
      next.sent+="\n\n"+quoteBlock(items as Excerpt[])
      if([...next.sent].length>500)throw Error("目标和引用合计超过 500 字，请缩短后重试。")
    }
    await sessions.record(id,next,route(next,canvas).note,replace,separate,refs)
    if(refs.length)selection.sent()
    await dispatch(next)
  })
  const revisePlan=async(text:string)=>{
    if(isLearnCommand(text))throw Error(tr("ll.reserved"))
    await switchTo(id)
    sessions.change(id,{...fresh(),model:"chatgpt",goal:text})
    await sessions.flush()
  }
  const reviseProject=(text:string,separate=false)=>run(async()=>{
    if(isLearnCommand(text))throw Error(tr("ll.reserved"))
    if(!detail)return
    if(detail.plan){await revisePlan(text);return}
    const saved=await sessions.open({space:detail.space,id:detail.session})
    if(saved.turns.at(-1)?.task!==detail.id)throw Error("只有会话中的最后一条消息可以修改。")
    const next={...saved.draft,sent:text,ticket:undefined}
    await sessions.record(detail.space,next,route(next).note,true,separate)
    go("home")
    await dispatch(next,detail.space)
  })
  const leave:Leave=(destination,text,boardId,ids,target)=>{
    void run(async()=>{
      if(text&&boardId){
        if(isLearnCommand(text))throw Error(tr("ll.reserved"))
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
      if(destination==="tasks"&&center){
        if(entry?.page!=="detail")position.current=undefined
        go("tasks")
        return
      }
      if(destination==="home")await switchTo(id)
      else if(destination==="learning")await openLearningPage("memory")
      else if(destination==="library"){
        const from=studioShell?.board
        const owner=from?boardOwner(from):id
        if(owner!==id){
          if(!data?.spaces.some(p=>p.id===owner))throw Error("请核对画布所属项目。")
          await sessions.start(owner)
          choose(owner);selectCanvas(undefined);setCustomChoice(undefined)
        }
        openLibrary(target,from?.id)
      }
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
    const task=await api.review({...refOf(detail),revision:detail.revision,hash:detail.hash,decision:accept?"accept":"reject",
      ...(detail.reviewSeal?{reviewSeal:detail.reviewSeal}:{})}).catch(async error=>{
        // A competing reviewer can settle while the native dialog is open.
        // Never resubmit. Reopen exactly this task or retire its stale detail.
        if(center){
          const current=await api.detail(refOf(detail)).catch(()=>undefined)
          if(current?.session===detail.session)inspect(current)
          else{inspect(undefined);go("tasks")}
        }
        throw error
      })
    if(task){inspect(task);await refresh()}
  })
  const save=()=>run(async()=>{if(detail&&await api.export(refOf(detail)))tell("已导出成果副本")})
  function openProject(hit:ProjectHit){
    close()
    if(hit.kind==="session"){void resumeSession(hit.ref.space,hit.ref.id);return}
    if(hit.kind==="space"){void run(async()=>{await prepareStudioExit();await switchTo(hit.space)});return}
    if(hit.kind==="plan"){void run(async()=>{await prepareStudioExit();await resume(hit.id,hit.space)});return}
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
  const pending=center?(viewingCenter&&!settings?centerCount:0):projectPending+(entry&&studioShell?.ready?studioShell.pending:rows.filter(t=>t.pending).length)
  const spaces=data?.spaces??[]
  const alert=problem&&<p className="project-error" role="alert">{problem}</p>
  const action=route(draft,canvas)
  const usingPlan=!member.locked&&draft.model==="chatgpt"&&!customChoice&&!isLearnCommand(draft.goal)
  const hasMaterials=canvas!=null||draft.ids.length>0||draft.sources.length>0||selection.refs.length>0
  const chatBlock=hasMaterials?
    tr("home.materials"):
    !models.plan?.selected?tr("home.select"):undefined
  const chat=useHomeChat(id,thread.id,models.plan,usingPlan&&!chatBlock&&!!thread.generation&&thread.space===id&&
    page==="home"&&!entry&&!settings&&!modal&&!draft.invalidated,draft.goal,thread.generation)
  const pendingChat=chat.pending
  // Changing recipients invalidates the previous destination's selection.
  // The stored draft itself stays with its original project and session.
  useEffect(()=>{if(member.locked)chat.context.choose({})},[member.locked])
  const inConversation=!!draft.sent||!!pendingChat
  const pageTitle=settings?labels.settings:viewingCenter?tr("center.title"):page==="home"&&inConversation?tr("nav.chat"):page==="plan"?tr("nav.plan"):labels[page]
  // A saved draft can be empty again. Check its session preferences before allowing a fresh start elsewhere.
  const hasSessionContext=learningBound&&sessionContextLocked(preview.turn)
  const canSwitchProject=!member.locked&&!inConversation&&!thread.turns.length&&!draft.goal.trim()&&!draft.ticket&&!draft.invalidated&&
    !hasMaterials&&!hasSessionContext&&!chat.context.choices.manual?.length&&(!thread.space||thread.space===id)
  const switchBlankProject=(space:string)=>void run(async()=>{
    if(!canSwitchProject||sessions.latest()!==thread)return
    if(learningBound){
      // Re-read the exact bound scope, even if the open menu captured an
      // earlier empty projection. A delayed reply cannot move a new draft.
      const live=await api.learning({space:id,session:thread.id,kind:"turn",input:{}}).catch(()=>null)
      if(sessions.latest()!==thread)return
      if(sessionContextLocked(live)){
        preview.refresh()
        throw Error("请先核对当前会话的偏好与技能。要切换项目，请另建对话。")
      }
    }
    await switchTo(space)
  })
  const localDraft=member.pick?.model&&draft.model==="local"
  const memberBlocked=hasMaterials||[...draft.goal].length>500||localDraft
  const ticket=member.locked?(memberBlocked||!member.pick||member.changing?"":undefined):
    usingPlan?(chatBlock||chat.invalid?"":chat.ready?.delivery?.ticket??""):undefined
  const receipt=last&&chat.receipt?.key===draftKey+":"+last.position+":"+last.version?chat.receipt:undefined
  useEffect(()=>{
    const el=scroll.current
    if(el&&pendingChat&&(!pendingChat.partial||el.scrollHeight-el.clientHeight-el.scrollTop<200))el.scrollTop=el.scrollHeight
  },[pendingChat?.body,pendingChat?.partial])
  function submit(body:string){
    if(isLearnCommand(body)){
      if(member.locked){fail(tr("ll.command"));return}
      return send(body)
    }
    if(member.locked){
      const selected=member.pick
      if(!selected||memberBlocked||member.changing||busy||pendingChat||body!==draft.goal.trim())return
      return run(async()=>{
        const current=sessions.latest()
        if(!desktop.bots||current.id!==thread.id||current.space!==id||current.draft.goal!==draft.goal||
          current.draft.sources.length||current.draft.ids.length||!current.generation)throw Error(tr("bm.error"))
        let accepted=false
        try{
          if(selected.model){sendingMember(true);showMemberReceipt(undefined)}
          const order=await desktop.bots.apply(id,{action:"assignment.request",bot_id:selected.bot_id,
            ...selected.adopt?.length&&{adopt:selected.adopt},
            version:selected.version,expected:selected.expected,session:current.id,generation:current.generation,goal:draft.goal},
            selected.model?{session:current.id}:undefined)
          if((order as {status?:string})?.status!=="accepted")throw Error("ERR_BOT_UNKNOWN")
          accepted=true
          if(selected.model){
            // The model receipt belongs to the personal ledger. It did not
            // append a chat turn. Keep the draft and ordinary send interlock.
            member.invalidate()
            showMemberReceipt(draftKey)
            return
          }
          const saved=await sessions.open({space:id,id:current.id})
          const turn=saved.turns.at(-1)
          if(!turn?.task||turn.goal!==draft.goal)throw Error("ERR_BOT_UNKNOWN")
          await refresh()
          member.clear()
        }catch(e){
          if(!accepted&&String(e).includes("ERR_BOT_CANCELLED"))return
          member.invalidate()
          throw Error(tr(accepted||String(e).includes("ERR_BOT_UNKNOWN")?"bm.unknown":
            String(e).includes("ERR_PLAN_CONSENT_REQUIRED")?"bm.consent":selected.model?"bm.modelError":"bm.error"))
        }finally{sendingMember(false)}
      })
    }
    if(!usingPlan)return send(body)
    if(!ticket||lock.current||body!==draft.goal.trim())return
    const submit=desktop.claimChat(ticket,body,chat.fields)
    if(!submit){fail("请在当前输入框按回车或点击发送。");return}
    return run(async()=>{
      const current=sessions.latest()
      if(current.id!==thread.id||current.space!==id||current.draft!==draft||!current.generation)
        throw Error("会话已变化，请重新核对。")
      await chat.execute(ticket,body,submit,async (response,committed)=>{
        if(sessions.latest()!==current)throw Error("会话已变化，请在模型任务记录核对原回复。")
        if(committed){
          const saved=await sessions.open({space:id,id:thread.id})
          sessions.refresh(id)
          const tail=saved.turns.at(-1)
          if(tail?.position!==committed.position||tail.version!==committed.version||tail.goal!==draft.goal||tail.response!==response)
            throw Error(tr("ctx.unbound"))
        }else await sessions.record(id,{...draft,sent:body,goal:"",ticket:undefined},response,false)
        const turn=sessions.latest().turns.at(-1)!
        return draftKey+":"+turn.position+":"+turn.version
      })
    })
  }
  const decide=(action:"save"|"review",accept=false)=>run(async()=>{
    const result=await chat.decide(action,accept)
    if(result?.projectPlan)await resume(result.projectPlan)
    if(result?.asset!==undefined){await loadBoard();openLibrary({tab:"files",asset:result.asset,saved:true})}
  })
  const guidance=canvas==null&&action.intent?"目标已保存，继续执行前会再次确认。":action.note
  const preferences=project&&<>
    {usingPlan&&!chatBlock&&!pendingChat&&<ContextPicker key={"context:"+draftKey} context={chat.context}
      recovered={()=>void run(async()=>{await sessions.open({space:id,id:thread.id});sessions.refresh(id)})}/>}
    {!member.locked&&<HistoryPicker key={"history:"+draftKey} session={learningBound?thread.id:undefined}
      space={id} changed={()=>{chat.context.choose({});chat.refresh()}}
      read={query=>api.history({space:id,query})}/>}
    <LearningEntry key={draftKey} space={id} session={thread.id} bound={learningBound} preview={preview}
      ensureSession={ensureLearningSession} openManager={tab=>void run(()=>openLearningPage(tab))}/>
  </>
  const composer=draft.invalidated?<div className="ct-ref-warning" role="alert">
    <b>草稿中的成果引用已失效</b>
    <p>失效版本已停止引用。请确认移除后再选择有效版本。目标和其余有效附件会保留。</p>
    <button className="outline" disabled={busy} onClick={()=>change({...draft,invalidated:false,ticket:undefined})}>确认移除失效引用</button>
  </div>:<>
    <DiscoveryBanner key={"disc:"+draftKey} space={id} session={thread.id} preview={preview}/>
    <Composer key={draftKey} draft={draft} change={change} send={submit} chatTicket={ticket}
      recipient={member.locked?<div className="row ct-bot-choice">
        <button className="ct-chat ct-cut" disabled={!member.available||member.changing} onClick={member.open}>
          {member.pick?"@"+member.pick.label+" · v"+member.pick.version:tr("bm.repick")}</button>
        {member.pick&&<small>{tr(member.pick.model?"bm.network":"bm.localOnly")}</small>}<span className="grow"/>
        <button className="ct-minor" disabled={member.changing} onClick={member.clear}>{tr("bm.removePick")}</button>
      </div>:undefined}
      project={project} projects={spaces} switchProject={canSwitchProject?switchBlankProject:undefined}
      board={board} boards={projectBoards}
      choose={chooseCanvas} initialize={()=>void run(async()=>{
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
      busy={busy} add={add} files={files} models={models} customChoice={customChoice}
      selectCustom={setCustomChoice} manageModels={()=>configure("models")} refreshModels={refreshModels} choosePlan={choosePlan}
      trailing={preferences}/>
    {member.locked&&memberBlocked&&<p className="ct-minor" role="status">{tr(localDraft?"bm.localDraft":"bm.textOnly")}</p>}
    {memberReceipt===draftKey&&member.locked&&!member.pick&&<div className="row bm-result">
      <span role="status">{tr("bm.modelAccepted")}</span>
      <button className="ct-minor" onClick={()=>void openPersonal("history")}>{tr("bm.planBilling")}</button>
      <button className="ct-minor" onClick={()=>void openPersonal("custom")}>{tr("bm.apiBilling")}</button>
    </div>}
    {usingPlan&&<ChatHint body={draft.goal.trim()} ready={chat.ready} problem={chatBlock} options={chat.options}
      rules={()=>setRulesProjectId(id)} retry={chat.refresh}/>}
    {usingPlan&&!models.plan?.selected&&<button className="ct-minor" onClick={()=>configure("personal")}>连接或配置模型</button>}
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
    else if(hit.type==="library")openLibrary({tab:"knowledge",personal:hit.scope==="personal",note:hit.id})
    else if(hit.type==="asset"){
      const asset=snapshot?.assets.find(a=>a.id===hit.id)
      if(!asset)return
      const owner=asset.space??homeId
      if(owner===id)openLibrary({tab:"files",asset:hit.id})
      else void run(async()=>{
        if(!data?.spaces.some(p=>p.id===owner))throw Error("请核对文件所属项目。")
        await sessions.start(owner)
        choose(owner);selectCanvas(undefined);setCustomChoice(undefined)
        openLibrary({tab:"files",asset:hit.id})
      })
    }
  }
  const linked=(t:TaskRow)=>(t.boards??[]).flatMap(id=>boards.filter(b=>b.id===id).map(b=>b.name))
  const locationOf=(t:TaskRow)=>[projectName(t.space),...linked(t),...(t.detached?[tr("workspace.detached")]:[])].join(" · ")
  // Only the visible history page needs JSX and localized timestamps.
  // Constructing every task row here also stalls unrelated console updates.
  const items=center?[]:[
    ...tasks.filter(t=>background?.id!==t.id||background.space!==t.space).map(t=>({boards:t.boards??[],detached:!!t.detached,scope:"p/"+t.space,status:taskStatus(t),mode:t.mode,created:t.created,element:()=>
      <button key={"p/"+t.space+"/"+t.id} className="ct-line project-row" data-space={t.space} data-task={t.id} onClick={()=>open(t)}>
        <span className="ct-glyph">{t.mode==="coding"?<CodeXml/>:<FileText/>}</span><span className="ct-cut">{titleOf(t)}</span>
        <small className="ct-cut" title={locationOf(t)}>{locationOf(t)}</small><span className="grow"/>
        <span className={"ct-status "+(t.invalidated?"invalidated":t.outcome)}>{uiStatus(taskStatus(t))}</span><time>{time(t.created)}</time></button>})),
    ...saved.map(p=>({boards:[] as number[],detached:false,scope:"p/"+p.space,status:p.background?"后台任务":"待执行",mode:p.action==="patch"||p.action==="review"?"coding":"work",created:Infinity,element:()=>
      <button key={"plan/"+p.id} className="ct-line project-row project-plan-row" onClick={()=>run(()=>resume(p.id))}>
        <span className="ct-glyph"><Sparkles/></span><span className="ct-cut">{p.title}</span>
        <small>{projectName(p.space)} · {tr("workspace.action."+p.action)}</small><span className="grow"/>{p.background?tr("task.background"):tr("task.ready")}<ChevronRight size={15}/></button>})),
    ...rows.map(r=>({boards:[r.board],detached:false,scope:"p/"+data?.home,status:r.status,mode:r.mode,created:r.created,element:()=><Line key={"b/"+r.key} row={r} boards={boards} open={openRow}/>}))
  ]
  const statusChoices=[...new Set(["全部","待确认","已完成",...items.map(i=>i.status)])]
  const filtered=items.filter(t=>(filter==="全部"||filter===t.status)&&
    (modeFilter==="all"||modeFilter===t.mode)&&
    (scope==="all"||scope===t.scope||scope==="projects"&&!t.boards.length&&!t.detached||
     scope==="detached"&&t.detached||t.boards.some(b=>scope==="b/"+b))).sort((a,b)=>b.created-a.created)
  const taskPage=useListPage(filtered,scope+":"+filter+":"+modeFilter)
  const latest=(snapshot?.assets??[]).filter((a,i,all)=>all.findIndex(s=>s.series===a.series)===i)
  const studioReady=!!entry&&!!studioShell?.ready
  const activeBoards=studioReady?studioShell!.boards:boards
  const activeRows=studioReady?studioShell!.rows:rows
  const activeInbox=studioReady?studioShell!.inbox:[]
  const canDeleteBoard=(b:Board)=>{
    if(studioReady&&studioShell!.removableBoards)return studioShell!.removableBoards.includes(b.id)
    if(activeBoards.length<=1||b.scene.nodes.length>0)return false
    if(activeRows.some(r=>r.board===b.id))return false
    if(activeInbox.some(s=>s.board===b.id))return false
    if((snapshot?.atoms??[]).some(a=>a.board===b.id))return false
    if(tasks.some(t=>t.boards?.includes(b.id)))return false
    return true
  }
  const handleDeleteBoard=(target:Board)=>{
    if(entry){
      if(studioReady)studioBridge.current?.deleteBoard(target.id)
      return
    }
    void run(async()=>{
      const fresh=await desktop.command({op:"delete_board",board:target.id,revision:target.revision})
      setSnapshot(fresh)
      if(canvas===target.id)selectCanvas(undefined)
      tell("已移除空画布「"+target.name+"」")
    })
  }
  const frameBlocked=entry?(!studioReady||studioShell!.modalOpen||studioShell!.busy||busy||modal):(busy||modal)
  const railView:Page=entry?(studioShell?.view??entry.page):(settings?"settings":page==="profile"||page==="library"||page==="learning"||page==="console"?page:page==="home"?(draft.sent?"detail":"home"):"tasks")
  const railCandidates=studioReady?studioShell!.candidates:((snapshot?.atoms.filter(a=>a.state==="candidate"&&snapshot.boards.some(b=>b.id===a.board&&(b.space??data?.home)===id)).length??0)+availableKnowledge.filter(a=>a.state==="candidate"&&a.fresh).length)
  return <DesktopFrame
    title={entry?labels[railView]:pageTitle}
    inbox={studioReady?studioShell!.inbox:[]}
    find={()=>{if(entry){if(studioReady)studioBridge.current?.openSearch()}else find()}}
    openFolder={()=>{if(entry){if(studioReady)studioBridge.current?.openInbox()}else enter({page:"inbox",board:canvas})}}
    blocked={frameBlocked}>
    <div className="shell project-shell" inert={personal}>
      <nav id="left-navigation" data-left-rail="" inert={frameBlocked} aria-label={tr("nav.menu")}>
        <Rail center={center} sessions={data&&initialRail&&<SessionRail initial={initialRail} projects={data.spaces} home={homeId} selected={id} revision={sessions.revision}
          boards={studioReady?studioShell!.boards:boards}
          board={studioReady?studioShell!.board:board}
          rows={studioReady?studioShell!.rows:rows}
          view={railView} detail={studioReady?studioShell!.detail:undefined}
          busy={entry?(!studioReady||studioShell!.busy||busy):busy}
          session={!entry&&!settings&&page==="home"&&thread.generation&&thread.space===id?thread.id:undefined}
          create={space=>void run(async()=>{await prepareStudioExit();await switchTo(space)})}
          add={create} configureProject={setRulesProjectId} open={row=>void resumeSession(row.space,row.id)}
          archive={(row,archived)=>void run(async()=>{
            const active=await sessions.archive(row,archived)
            if(archived)selection.archived(row)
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
          }}
          canDeleteBoard={canDeleteBoard}
          deleteBoard={handleDeleteBoard}/>}
          observe={canObserve&&project?()=>void run(async()=>{
            await prepareStudioExit(false)
            inspect(undefined);focusSource(undefined);go("console")
          }):undefined}
          view={railView} rows={studioReady?studioShell!.rows:rows} boards={studioReady?studioShell!.boards:boards}
          board={studioReady?studioShell!.board:board} detail={studioReady?studioShell!.detail:undefined}
          busy={entry?(!studioReady||studioShell!.busy||busy):busy} pending={pending} candidates={railCandidates}
          go={p=>{if(entry){if(studioReady)studioBridge.current?.go(p)}else renderPage(p)}}
          open={k=>{if(entry){if(studioReady)studioBridge.current?.openRow(k)}else openRow(k)}}
          switchBoard={b=>{if(entry){if(studioReady)studioBridge.current?.switchBoard(b)}else enter({page:"board",board:b,space:id})}}
          create={()=>{if(entry){if(studioReady)studioBridge.current?.createBoard()}else enter({page:"board",create:true,space:id})}}/>
      </nav>
      <RailSplitter/>
      <ProjectBots space={id} data={data} preview={proposal} center={viewingCenter} blocked={modal||!!entry&&!!studioShell?.modalOpen}
        onMembers={member.available&&!busy&&!pendingChat&&!member.changing&&!entry&&project?member.open:undefined}
        open={frameBlocked?undefined:openProject}>
      {entry?<React.Fragment key={id}>
        {studio({space:id,...entry},leave,appearance,{state:data,open:openProject},setStudioShell,studioBridge,ensureSessionBound,canvasAllowed,busy)}
      </React.Fragment>:
      <main aria-label={pageTitle} className={settings?"show-settings":undefined}>
        {project&&!sheet&&alert}
        {settings?<SettingsPage appearance={appearance} openTasks={openPersonal}
          back={()=>{configure(undefined);void refreshModels()}} personal={settings==="personal"} focusModels={settings==="models"}
          projects={data?.spaces} currentSpace={id} transition={api.transition}
          busy={busy}/>:
          !project?<Launch animate={animate} error={problem||undefined} retry={busy?undefined:()=>void initialize()}/>:
          <div className="workspace" inert={busy&&!pendingChat&&page!=="plan"||modal}>
            {page==="home"&&(!inConversation?<section className="ct-start">
              <div className="ct-home single-home">
                <div className="ct-hero"><h1>{tr("chat.hero")}</h1></div>
                {composer}
              </div>
            </section>:<section className="turn-page" data-session={thread.id}>
              <header className="turn-header">
                <span className="turn-header-project" title={tr("workspace.belongs",{name:project.name})}><Folder size={13}/><span className="ct-cut">{project.name}</span></span>
                <span className="turn-header-title ct-cut">{(thread.turns[0]?.goal??draft.sent??pendingChat?.body??"").replace(/\s+/g," ")}</span>
                <span className="grow"/>
                {thread.turns.length>1&&<span className="turn-header-count">{tr("chat.turns",{count:thread.turns.length})}</span>}
                {selection.toolbar}
              </header>
              <div className="turn-scroll" ref={scroll}>
                <History space={chat.context.available?id:undefined} session={thread.id} turns={thread.turns} tasks={tasks.filter(t=>t.space===id)} more={!!thread.before} older={()=>void run(sessions.older)}
                  detail={key=>void run(async()=>delivered(await api.detail({space:id,id:key})))}/>
                {draft.sent&&<div data-position={last?.position} className="chat-current-turn" inert={!!pendingChat}>
                  {lastTask?<TaskGoal key={draftKey+lastTask.id} task={lastTask}
                    disabled={!!last?.linked||busy||draft.invalidated||dispatchPaused(lastTask,lastStage)}
                    changed={taskChanged} fallback={(text,separate)=>send(text,true,separate)}/>:
                    <GoalBubble key={draftKey} text={draft.sent} busy={busy} apply={last?.task||last?.restricted||draft.invalidated?undefined:
                      action.remote||receipt?text=>change({...draft,goal:text}):text=>send(text,true)}/>}
                  <div className="chat-reply">
                    <div className="row ct-sender"><Mark/><b>Centaurus</b></div>
                    <div className="chat-reply-body">
                      {last?.task?<TaskResultCard hasProgress={!!lastTask&&!last.restricted} task={lastTask} onOpen={()=>void run(async()=>delivered(await api.detail({space:id,id:last.task!})))}/>:
                        <p className="chat-reply-note">{last?.response}</p>}
                      {receipt&&<ChatReceipt entry={receipt} act={decide} busy={busy||chat.preparing}/>}
                      {chat.context.available&&last&&!last.task&&!last.restricted&&
                        <ContextReceipt key={lastKey} space={id} session={thread.id} turn={last}/>}
                      {last&&!last.task&&!last.restricted&&!busy&&!action.remote&&!receipt&&guidance!==last.response&&
                        <small className="chat-reply-guidance">{guidance}</small>}
                      <div className="row">
                        {!last?.task&&!last?.restricted&&!draft.invalidated&&action.customRemote&&
                          <button className="outline" onClick={()=>openPersonal("custom")}>打开 {action.customRemote}</button>}
                        {!last?.task&&!last?.restricted&&!draft.invalidated&&action.intent&&!busy&&<button className="outline" onClick={()=>run(()=>dispatch(draft))}>{tr("chat.resume")}</button>}
                        {!last?.task&&!last?.restricted&&!draft.invalidated&&action.knowledge&&!busy&&<button className="outline" onClick={files.length?()=>run(()=>dispatch(draft)):()=>add()}>
                          {files.length?"前往资料库提炼":"添加提炼资料"}</button>}
                        {draft.sources.length===2&&draft.sourceKind==="patch"&&<button onClick={()=>change({...draft,ticket:undefined,sources:[...draft.sources].reverse()})}><ArrowUpDown size={14}/>交换顺序</button>}
                        {problem&&draft.model==="chatgpt"&&<button onClick={()=>configure("personal")}>连接或配置模型</button>}
                      </div>
                    </div>
                  </div>
                </div>}
                {pendingChat&&<div className="chat-current-turn">
                  <GoalBubble text={pendingChat.body} busy/>
                  <div className="chat-reply">
                    <div className="row ct-sender"><Mark/><b>ChatGPT</b></div>
                    <div className="chat-reply-body"><ChatProgress active={pendingChat} space={id} stop={chat.stop}/></div>
                  </div>
                </div>}
              </div>
              {proposal&&proposal.session===thread.id&&proposal.id===draft.ticket&&proposal.generation===thread.generation?
                <ProposedExecution plan={proposal}/>:pinned?
                <TaskExecution pinned key={draftKey+pinned.task.id+":"+pinned.turn.version} task={pinned.task} session={thread.id} turn={pinned.turn}/>:
                lastTask&&last&&!last.restricted&&
                <TaskExecution key={lastKey} onStage={onLastStage} task={lastTask} session={thread.id} turn={last}/>}
              <div className="turn-dock" inert={!!pendingChat}>{!pendingChat&&<>{selection.quotes}{composer}</>}</div>
              {selection.menu}
            </section>)}
            {page==="home"&&draft.sent&&selection.sidebar}
            {page==="library"&&<ProjectOutcomes key={libraryTarget.visit} space={id} home={homeId} project={project.name}
              snapshot={snapshot} onSnapshot={setSnapshot} ensureStudio={loadBoard}
              activeBoard={libraryTarget.fromBoard??board?.id??projectBoards[0]?.id} target={libraryTarget}
              projects={spaces} switchProject={switchLibraryProject}
              knowledge={availableKnowledge} knowledgeError={libraryError} refreshKnowledge={()=>reloadLibrary(n=>n+1)}
              legacy={b=>enter({page:"knowledge",space:id,board:b})}
              openBoard={(bId,briefAsset)=>enter({page:"board",board:bId,space:id,briefAsset})}
              open={ref=>void run(async()=>delivered(await api.detail(ref)))} reuse={reuse} changed={refresh}/>}
            {page==="console"&&canObserve&&<AgentConsole key={id} project={project} projects={spaces} busy={busy}
              switchProject={async space=>{
                let switched=false
                await run(async()=>{
                  if(!spaces.some(p=>p.id===space))throw Error("项目已变化，请重新选择。")
                  await sessions.start(space)
                  choose(space);selectCanvas(undefined);setCustomChoice(undefined)
                  switched=true
                })
                return switched
              }}
              open={task=>{delivered(task);void refresh().catch(()=>fail("任务记录暂时无法更新。"))}}/>}
            {page==="tasks"&&center&&<TaskCenter key={visit} project={project} open={openCenter} badge={setCenterCount} restore={position}/>}
            {page==="tasks"&&!center&&<section className="ct-start"><div className="project-tasks unified-center">
              <div className="filters">
                <div className="filter-pills" role="group" aria-label={tr("task.filters")}>
                  {statusChoices.map(f=><button className={filter===f?"active":""} aria-pressed={filter===f} key={f} onClick={()=>filterBy(f)}>{uiStatus(f)}</button>)}
                </div>
                <span className="grow"/>
                <button type="button" className={"ct-minor"+(scope!=="all"||modeFilter!=="all"?" active-filter":"")}
                  aria-expanded={moreFilters||scope!=="all"||modeFilter!=="all"}
                  onClick={()=>setMoreFilters(v=>!v)}>
                  {tr("task.more")}{(scope!=="all"||modeFilter!=="all")?" · "+tr("workspace.selected"):""}<ChevronDown size={13}/>
                </button>
              </div>
              {(moreFilters||scope!=="all"||modeFilter!=="all")&&<div className="filters secondary-filters">
                <select aria-label={tr("task.scope")} value={scope} onChange={e=>byScope(e.target.value)}>
                  <option value="all">{tr("task.sources")}</option><option value="projects">{tr("task.chats")}</option>
                  {(items.some(t=>t.detached)||scope==="detached")&&<option value="detached">{tr("task.removed")}</option>}
                  {data?.spaces.map(s=><option key={s.id} value={"p/"+s.id}>{tr("workspace.project")} · {s.name}</option>)}
                  {boards.map(b=><option key={b.id} value={"b/"+b.id}>{tr("workspace.board")} · {b.name}</option>)}
                </select>
                <select aria-label={tr("task.mode")} value={modeFilter} onChange={e=>filterMode(e.target.value as "all"|"work"|"coding")}>
                  <option value="all">{tr("task.types")}</option><option value="work">{tr("task.work")}</option><option value="coding">{tr("task.coding")}</option>
                </select>
                {(scope!=="all"||modeFilter!=="all")&&<button type="button" className="link" onClick={()=>{byScope("all");filterMode("all")}}>{tr("task.clear")}</button>}
              </div>}
              {taskPage.controls}
              {taskPage.visible.map(i=>i.element())}
              {!filtered.length&&<div className="project-empty"><ClipboardCheck size={20}/>{tr("task.empty")}</div>}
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
              center={center} onObservation={setObservingPlan}
              observe={center?close=><TaskCenter project={project} restore={embedded} back={close}/>:
                canObserve?close=><AgentConsole project={project} projects={[project]} close={close}/>:undefined}
              back={()=>go("tasks")} run={run} refresh={refresh} delivered={delivered}
              revise={text=>void revisePlan(text).catch(()=>fail("修改未保存，请重新打开会话。"))}/>}
            {page==="detail"&&detail&&<Delivery sessionKey={thread.space+":"+thread.id} center={center} origin={!!origin.current} key={detail.space+"/"+detail.id} task={detail} source={sourceIndex} project={projectName(detail.space)} review={review} save={save}
              learn={(tab,handoff)=>void run(()=>openLearning(tab,detail,undefined,handoff))}
              changed={taskChanged} run={run} open={open} resume={()=>void resumeSession(detail.space,detail.session)}
              reuse={reuse} revise={reviseProject} back={backFromDetail}/>}
          </div>}
      </main>}
      {!entry&&!settings&&page==="home"&&project&&inConversation&&
        <SessionStatus key={draftKey} project={project} blocked={modal}>
          <div inert={busy||!!pendingChat||!!draft.invalidated}>{preferences}</div>
        </SessionStatus>}
      </ProjectBots>
      {member.dialog&&project&&<BotMembers key={draftKey} space={id} name={project.name} session={learningBound?thread.id:undefined}
        onClose={member.close} onPick={pick=>void run(async()=>{
          if(indexOnly.current)await refresh()
          const active=sessions.latest()
          if(active.id!==thread.id||active.space&&active.space!==id)throw Error(tr("bm.repick"))
          showMemberReceipt(undefined)
          member.select(pick)
          go("home")
        })}
        onOpen={task=>{member.close();openProject({kind:"task",ref:{space:id,id:task}})}}/>}
    </div>
    {memberSending&&<MemberProgress/>}
    {notice&&<div className="toast" role="status">{notice}</div>}
    {entry&&!sheet&&problem&&<div className="toast" role="alert">{problem}</div>}
    {learning&&<LearningSheet scope={learning} close={()=>setLearning(undefined)}/>}
    {rulesProjectId&&data?.spaces.find(s=>s.id===rulesProjectId)&&
      <ProjectRules key={"rules:"+rulesProjectId} project={data.spaces.find(s=>s.id===rulesProjectId)!} open onClose={()=>setRulesProjectId(undefined)}/>}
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
        <button onClick={importFiles} disabled={busy}>{tr("nav.import")}</button><span className="grow"/><button className="primary" onClick={close}>{tr("common.done")}</button></div>
    </Sheet>}
  </DesktopFrame>
}
