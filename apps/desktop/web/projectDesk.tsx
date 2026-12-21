import React, {useEffect,useRef,useState} from "react"
import {ArrowLeft,Check,CheckCircle2,ChevronRight,ClipboardCheck,CodeXml,Download,FileText,Folder,Plus,Sparkles,ArrowUpDown} from "lucide-react"
import {localLabels,taskStatus,type ProjectState,type TaskDetail,type TaskRow,type LocalAction,type Executor} from "../projectTasks"
import type {Snapshot,WorkExit,WorkSurface} from "../shared"
import {DesktopFrame,RailSplitter} from "./shell"
import {WorkspaceSearch,type ProjectNavigation,type ProjectHit,type SearchHit} from "./workspaceEntries"
import {Mark,Sheet,Rail,Line,taskRows,type Page} from "./centaurus"
import {Composer,GoalBubble,fresh,inferGoal,type RequestDraft} from "./conversation"
import {clean} from "./board"
import {ProjectTransition} from "./ProjectTransition"
import {ProjectOutcomes,TaskOutcomes} from "./ProjectOutcomes"
import {ProjectRules,UnitResults} from "./projectRules"
import {LearningSheet,canLearn,type LearningScope} from "./projectLearning"
import type {ReuseTarget} from "../outcomes"
import {isActive} from "./writing"
import {SettingsPage} from "./settings"
import {useAppearance} from "./appearancePanel"
import {PlanEvidence,ProjectPlanView} from "./projectPlanView"
import {History,SessionRail,useProjectSessions} from "./projectSessions"
import {Attempts,TaskActions,TaskGoal} from "./taskLifecycle"
import {useListPage} from "./ListPage"
import "./projectDesk.css"

export type StudioEntry={page:Page;create?:boolean;board?:number;detail?:string;indexGoal?:string;assetId?:number;atomId?:number;space?:string;knowledgeIds?:number[];libraryId?:number;saved?:Extract<WorkExit,{status:"closed"}>}
type Leave=(page:"home"|"tasks",goal?:string,board?:number,ids?:number[])=>void
type Props={studio:(entry:StudioEntry,leave:Leave,appearance:ReturnType<typeof useAppearance>,projects:ProjectNavigation)=>React.ReactNode}
const api=window.harness.projects
const desktop=window.harness
const maxSources=(action:LocalAction)=>action==="patch"?2:action==="checklist"?0:8
const time=(value:number)=>new Date(value).toLocaleString("zh-CN",{month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit",hour12:false})
const refOf=(r:TaskRow)=>({space:r.space,id:r.id})
const titleOf=(r:TaskRow)=>r.goal.replace(/\s+/g," ")
// Keep extraction separate from tasks that merely ask to use existing knowledge.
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
        <span className="project-path ct-cut">{project} · {localLabels[task.action]}{task.related?" · 关联任务":""}</span>
      </div>
      <TaskGoal key={task.id} task={task} fallback={revise} changed={changed} disabled={!!task.parent||!!task.planTask&&task.state!=="completed"}/>
      <div className="row project-state">{task.state==="completed"?<><CheckCircle2 size={17}/>执行完成</>:taskStatus(task)}
        <span className="grow"/><small>{time(task.created)} · 本机工具</small></div>
      {task.state==="completed"&&task.hash&&<div className="ct-result">
        <div className="row project-file"><FileText size={17}/>{task.filename||"消息交付"} · v{task.artifacts?.[0]?.version??task.attempt??1}<span className="grow"/>
          {task.filename&&<button className="ct-minor" onClick={save}><Download size={15}/>导出副本</button>}
        </div>
        <div className="ct-result-body"><pre className={task.mode==="coding"?"project-code":""}>{task.output}</pre></div>
      </div>}
      <TaskOutcomes task={task} changed={changed} reuse={reuse}/>
      {task.invalidated?<p className="ct-ref-warning" role="alert">上游成果已撤回或引用失效。保留执行记录，不能继续验收通过或复用，请重新选择有效版本。</p>:
        task.withdrawn?<p className="ct-ref-warning">本次验收已撤回，全部交付项停止复用。</p>:
        task.state==="completed"&&task.outcome==="pending"&&!!task.hash&&<p className="ct-review-note">
          执行已完成，等待你核对验收条件和证据。{(task.artifacts?.length??0)>1?"本次 "+task.artifacts!.length+" 项成果一并验收。":!task.filename?"本次验收对象为消息正文。":""}
        </p>}
      {task.state==="completed"&&<div className="ct-decisions row">
        <strong className={"project-outcome "+(task.invalidated?"invalidated":task.outcome)}>{taskStatus(task)}</strong><span className="grow"/>
        {canLearn(task)&&<><button className="ct-minor" onClick={()=>learn("memory")}>记忆与技能</button>
          <button className="outline" onClick={()=>learn("learn")}><Sparkles size={15}/>提炼技能</button></>}
        {task.outcome==="pending"&&!!task.hash&&!task.paused&&<>
          <button className="outline" onClick={()=>review(false)}>不采用</button>
          <button className="primary" disabled={task.invalidated} onClick={()=>review(true)}><Check size={16}/>验收通过</button>
        </>}
      </div>}
      <TaskActions key={task.id} task={task} changed={changed} run={run} resume={resume}/>
    </article>
    <aside className="ct-proof">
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
    </aside>
  </section>
}

export function ProjectDesk({studio}:Props){
  const appearance=useAppearance()
  const [entry,enter]=useState<StudioEntry>()
  const [data,setData]=useState<ProjectState>()
  const [snapshot,setSnapshot]=useState<Snapshot>()
  const [active,choose]=useState("")
  const [canvas,selectCanvas]=useState<number>()
  const [page,navigate]=useState<"home"|"tasks"|"detail"|"plan"|"library">("home")
  const [planId,viewPlan]=useState("")
  const [settings,configure]=useState<"main"|"personal">()
  const [sheet,show]=useState<"name"|"switch"|"find"|"inputs">()
  const [filter,filterBy]=useState("全部")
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
  const saved=plans.filter(p=>!p.delivered&&!p.blocked)
  const currentPlan=plans.find(p=>p.id===planId&&p.space===id)
  const projectName=(key:string)=>data?.spaces.find(p=>p.id===key)?.name??""
  const boards=snapshot?.boards??[]
  const canvasAllowed=!!id&&id===data?.home
  const board=canvasAllowed?boards.find(b=>b.id===canvas):undefined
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
  const modal=!!sheet||!!learning
  const go=(dest:typeof page)=>{
    navigate(dest);configure(undefined);show(undefined);fail("");tell("")
    if(dest==="tasks"&&page!=="detail"){filterBy("全部");byScope("all")}
  }
  const switchTo=async(space:string)=>{
    await sessions.start(space)
    choose(space);selectCanvas(undefined);go("home")
  }
  const resumeSession=(space:string,id:string)=>run(async()=>{
    await refresh()
    await sessions.open({space,id})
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
  const openPersonal=(surface:WorkSurface)=>run(async()=>{
    const current=sessions.latest()
    if((current.space||data?.home)!==id)throw Error("请先从左栏打开目标项目的会话。")
    if(current.space&&!current.generation){
      // An explicitly created session must be bound before opening a model.
      // Never inherit the default project's authority for a new project.
      sessions.change(current.space,current.draft)
      await sessions.flush()
    }
    setPersonal(true)
    try{
      const result=await desktop.openWork(surface)
      if(surface==="custom"&&result.status!=="closed")fail("请在 Windows 个人试用包中打开自定义模型。")
      else if(result.status==="setup")fail("需要先在设置中连接 ChatGPT 并确认套餐模型。草稿已保留。")
      else if(result.status!=="closed")fail("无法打开 ChatGPT 任务，请回到当前窗口后重试。")
      else if(result.projectPlan)await resume(result.projectPlan)
      else if(result.asset!==undefined)enter({page:"library",saved:result})
    }finally{setPersonal(false)}
  })
  const open=(task:TaskRow)=>run(async()=>delivered(await api.detail(refOf(task))))
  const create=()=>run(async()=>{
    const state=await api.create(name.trim())
    if(!state)return
    const added=state.spaces.find(p=>!data?.spaces.some(s=>s.id===p.id))
    setData(state)
    if(added)await switchTo(added.id)
  })
  const openRow=(key:string,boardId=rows.find(r=>r.key===key)?.board)=>{
    show(undefined);enter({page:"detail",detail:key,board:boardId})
  }
  const renderPage=(p:Page)=>{
    if(busy)return
    if(p==="home")start()
    else if(p==="tasks"){go("tasks");void run(async()=>{await refresh();await existing()})}
    else if(p==="library")void run(async()=>go("library"))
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
    if(!board||!canvasAllowed||sessions.latest().id!==thread.id)throw Error("请重新选择个人项目画布。")
    const result=await desktop.importFiles()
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
      if(boardId!=null&&(id!==data?.home||d.ids.some(k=>!selected?.scene.nodes.some(n=>n.id===k)||!asset(k))))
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
    if(boardId!=null&&id!==data?.home)return {note:"当前画布仅关联个人项目，请切换到个人项目或移除画布。"}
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
    if(boardId!=null&&(space!==data?.home||next.sources.length))throw Error("请核对画布所属项目和附件。")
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
    if(next!=null&&!canvasAllowed){fail("该画布没有绑定到当前项目。");return}
    if(next!=null&&draft.sources.length){fail("请先移除本机附件，再选择画布。");return}
    if(draft.ids.length)change({...draft,ids:[]})
    selectCanvas(next)
    go("home")
  }
  async function openLearning(tab:LearningScope["tab"],task?:TaskDetail,title?:string){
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
    setLearning({space,session:selected.id,project:projectName(space),tab,title,
      task:task?{id:task.id,title:task.goal.slice(0,72)}:undefined})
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
    enter(undefined)
    go(destination)
    void run(async()=>{
      await refresh()
      const state=await loadBoard()
      if(destination==="home"&&!text)await switchTo(id)
      if(text&&boardId){
        if(!canvasAllowed)throw Error("请先切换到个人项目，再从画布发起任务。")
        if(!state.boards.some(b=>b.id===boardId))throw Error("原画布不可用。")
        await sessions.start(id)
        selectCanvas(boardId)
        const next={...fresh(),sent:text,ids:ids??[]}
        await sessions.record(id,next,route(next,boardId,state).note,false)
        await dispatch(next,id,boardId,state)
      }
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
    enter(undefined)
    void existing().catch(()=>fail("请重新核对画布列表。"))
    close()
    if(hit.kind==="session"){void resumeSession(hit.ref.space,hit.ref.id);return}
    if(hit.kind==="space"){void run(()=>switchTo(hit.space));return}
    if(hit.kind==="plan"){void run(()=>resume(hit.id));return}
    void run(async()=>{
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
    if(file)sessions.change(target.space,{...fresh(),sources:[file],sourceKind:target.action,
      goal:target.purpose==="revise"?"生成新版资料覆盖报告":target.action==="patch"?"对比两个版本":target.action==="review"?"检查源码":"核对资料并生成覆盖报告"})
  })

  const pending=tasks.filter(t=>!t.invalidated&&t.outcome==="pending"&&t.state==="completed").length+rows.filter(t=>t.pending).length
  const spaces=data?.spaces.filter(s=>s.name.toLowerCase().includes(query.trim().toLowerCase()))??[]
  const alert=problem&&<p className="project-error" role="alert">{problem}</p>
  const pageTitle=settings?"设置":page==="library"?"资料空间":page==="home"?(draft.sent?"任务对话":"新建任务"):page==="tasks"?"任务中心":page==="plan"?"已保存的计划":"任务详情"
  const action=route(draft,canvas)
  const openSwitch=()=>{search("");show("switch")}
  const composer=draft.invalidated?<div className="ct-ref-warning" role="alert">
    <b>草稿中的成果引用已失效</b>
    <p>失效版本已停止引用。请确认移除后再选择有效版本。目标和其余有效附件会保留。</p>
    <button className="outline" disabled={busy} onClick={()=>change({...draft,invalidated:false,ticket:undefined})}>确认移除失效引用</button>
  </div>:<>
    <Composer key={draftKey} draft={draft} change={change} send={send} board={board} boards={boards}
    canvasAllowed={canvasAllowed} choose={chooseCanvas} initialize={()=>void run(async()=>{
      if(!canvasAllowed||draft.sources.length)throw Error("请在个人项目中移除本机附件后启用画布。")
      const s=await loadBoard()
      chooseCanvas(s.boards[0]?.id)
    })} load={async()=>{if(canvasAllowed)try{await existing()}catch{fail("画布暂不可用。")}}}
    project={project?.name??""} openProject={openSwitch} busy={busy} add={add} files={files} custom={()=>openPersonal("custom")}/>
    {project&&<div className="project-tools"><ProjectRules key={id} project={project}/><ProjectTransition project={project} command={api.transition}/>
      <button className="ct-minor" title="查看本轮偏好、摘要和已加载的技能" onClick={()=>void run(()=>openLearning("memory"))}>
        <Sparkles size={15}/>记忆与技能</button>
      <span className="grow"/>{board&&<label><input type="checkbox" checked={backfill} onChange={e=>setBackfill(e.target.checked)}/>交付后回填画布</label>}
      {!board&&<label><input type="checkbox" checked={messageOnly} onChange={e=>asMessage(e.target.checked)}/>仅交付消息</label>}
    </div>}
  </>
  function openHit(hit:SearchHit){
    close()
    if(hit.type==="project")openProject(hit.hit)
    else if(hit.type==="task")openRow(hit.key)
    else if(hit.type==="board")enter({page:"board",board:hit.id})
    else if(hit.type==="atom")enter({page:"knowledge",board:snapshot?.atoms.find(a=>a.id===hit.id)?.board,atomId:hit.id})
    else if(hit.type==="library")enter({page:"knowledge",space:hit.scope,libraryId:hit.id})
    else if(hit.type==="asset")enter({page:"library",assetId:hit.id})
  }
  const linked=(t:TaskRow)=>(t.boards??[]).flatMap(id=>boards.filter(b=>b.id===id).map(b=>b.name))
  const locationOf=(t:TaskRow)=>[projectName(t.space),...linked(t),...(t.detached?["原画布不可用"]:[])].join(" · ")
  const items=[
    ...tasks.map(t=>({boards:t.boards??[],detached:!!t.detached,scope:"p/"+t.space,status:taskStatus(t),mode:t.mode,created:t.created,element:
      <button key={"p/"+t.space+"/"+t.id} className="ct-line project-row" onClick={()=>open(t)}>
        <span className="ct-glyph">{t.mode==="coding"?<CodeXml/>:<FileText/>}</span><span className="ct-cut">{titleOf(t)}</span>
        <small className="ct-cut" title={locationOf(t)}>{locationOf(t)}</small><span className="grow"/>
        <span className={"ct-status "+(t.invalidated?"invalidated":t.outcome)}>{taskStatus(t)}</span><time>{time(t.created)}</time></button>})),
    ...saved.map(p=>({boards:[] as number[],detached:false,scope:"p/"+p.space,status:p.blocked?"执行受阻":"待执行",mode:p.action==="patch"||p.action==="review"?"coding":"work",created:Infinity,element:
      <button key={"plan/"+p.id} className="ct-line project-row project-plan-row" onClick={()=>run(()=>resume(p.id))}>
        <span className="ct-glyph"><Sparkles/></span><span className="ct-cut">{p.title}</span>
        <small>{projectName(p.space)} · {localLabels[p.action]}</small><span className="grow"/>{p.blocked?"执行受阻":"待执行"}<ChevronRight size={15}/></button>})),
    ...rows.map(r=>({boards:[r.board],detached:false,scope:"p/"+data?.home,status:r.status,mode:r.mode,created:r.created,element:<Line key={"b/"+r.key} row={r} boards={boards} open={openRow}/>}))
  ]
  const filtered=items.filter(t=>(filter==="全部"||filter===t.status||filter===t.mode)&&
    (scope==="all"||scope===t.scope||scope==="projects"&&!t.boards.length&&!t.detached||
     scope==="detached"&&t.detached||t.boards.some(b=>scope==="b/"+b))).sort((a,b)=>b.created-a.created)
  const taskPage=useListPage(filtered,scope+":"+filter)
  if(entry)return studio({space:id,...entry},leave,appearance,{state:data,open:openProject})
  const latest=(snapshot?.assets??[]).filter((a,i,all)=>all.findIndex(s=>s.series===a.series)===i)
  return <DesktopFrame find={find} openFolder={()=>enter({page:"inbox",board:canvas})} blocked={busy||modal}>
    <div className="shell project-shell" inert={personal}>
      <nav id="left-navigation" data-left-rail="" inert={busy||modal} aria-label="主菜单">
        <Rail sessions={data&&<SessionRail projects={data.spaces} selected={id} revision={sessions.revision}
          session={!settings&&page==="home"?thread.id:undefined}
          create={space=>void run(()=>switchTo(space))}
          add={()=>{rename("");show("name")}} open={row=>void resumeSession(row.space,row.id)}
          archive={(row,archived)=>void run(async()=>{
            const active=await sessions.archive(row,archived)
            if(active){selectCanvas(undefined);if(page==="home")go("home")}
            tell(archived?"会话已归档，关联任务保留在任务中心。":"会话已恢复。")
          })}/>}
          view={settings?"settings":page==="library"?"library":page==="home"?draft.sent?"detail":"home":"tasks"} rows={rows} boards={boards} board={board}
          busy={busy} pending={pending} candidates={(snapshot?.atoms.filter(a=>a.state==="candidate").length??0)+availableKnowledge.filter(a=>a.state==="candidate"&&a.fresh).length}
          go={renderPage} open={openRow} switchBoard={board=>enter({page:"board",board})}
          create={()=>enter({page:"board",create:true})}/>
      </nav>
      <RailSplitter/>
      <main aria-label={pageTitle} className={settings?"show-settings":undefined}>
        {!sheet&&alert}
        {settings?<SettingsPage appearance={appearance} openTasks={openPersonal} back={()=>configure(undefined)} personal={settings==="personal"}
          busy={busy}/>:
          !project?<div className="start"><Mark/>{!problem?"正在打开本机项目…":<button onClick={()=>location.reload()}>重新载入</button>}</div>:
          <div className="workspace" inert={busy&&page!=="plan"||modal}>
            {page==="home"&&(!draft.sent?<section className="ct-start">
              <div className="ct-home single-home">
                <div className="ct-hero"><Mark/><h1>今天想完成什么？</h1></div>
                {composer}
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
                {last?.task?<button className="ct-minor" onClick={()=>void run(async()=>delivered(await api.detail({space:id,id:last.task!})))}>
                  查看任务{lastTask?" · "+taskStatus(lastTask):""}<ChevronRight size={14}/></button>:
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
            {page==="library"&&<div className="project-library">
              <div className="row"><strong>项目成果</strong><span className="grow"/>
                <button className="ct-minor" onClick={()=>enter({page:"library",board:canvas})}>画布资料</button></div>
              <ProjectOutcomes space={id} project={project.name} open={ref=>void run(async()=>delivered(await api.detail(ref)))} reuse={reuse} changed={refresh}/>
            </div>}
            {page==="tasks"&&<section className="ct-start"><div className="project-tasks unified-center">
              <div className="row spread"><h1>任务中心</h1><button className="ct-minor" onClick={()=>openPersonal("history")}>ChatGPT 任务记录<ChevronRight size={14}/></button></div>
              <div className="filters">
                <select aria-label="任务归属" value={scope} onChange={e=>byScope(e.target.value)}>
                  <option value="all">全部任务</option><option value="projects">未关联画布</option>
                  {(items.some(t=>t.detached)||scope==="detached")&&<option value="detached">原画布不可用</option>}
                  {data?.spaces.map(s=><option key={s.id} value={"p/"+s.id}>项目 · {s.name}</option>)}
                  {boards.map(b=><option key={b.id} value={"b/"+b.id}>画布 · {b.name}</option>)}
                </select>
                {["全部","待验收","已验收","未采用"].map(f=><button className={filter===f?"active":""} key={f} onClick={()=>filterBy(f)}>{f}</button>)}
                <select aria-label="任务状态或工作方式" value={filter} onChange={e=>filterBy(e.target.value)}>
                  {[...new Set(["全部","待验收","已验收","未采用",...items.map(i=>i.status),"work","coding"])].map(f=>
                    <option key={f} value={f}>{f==="work"?"Work":f==="coding"?"Coding":f==="全部"?"全部状态":f}</option>)}
                </select>
              </div>
              {taskPage.controls}
              {taskPage.visible.map(i=>i.element)}
              {!filtered.length&&<div className="project-empty"><ClipboardCheck size={20}/>暂无符合条件的任务</div>}
            </div></section>}
            {page==="plan"&&currentPlan&&<ProjectPlanView key={currentPlan.id} plan={currentPlan} project={projectName(currentPlan.space)} busy={busy}
              back={()=>go("tasks")} run={run} refresh={refresh} delivered={delivered}
              revise={text=>void revisePlan(text).catch(()=>fail("修改未保存，请重新打开会话。"))}/>}
            {page==="detail"&&detail&&<Delivery task={detail} source={sourceIndex} project={projectName(detail.space)} review={review} save={save}
              learn={tab=>void run(()=>openLearning(tab,detail))}
              changed={taskChanged} run={run} open={open} resume={()=>void resumeSession(detail.space,detail.session)}
              reuse={reuse} revise={reviseProject} back={()=>go("tasks")}/>}
          </div>}
      </main>
    </div>
    {notice&&<div className="toast" role="status">{notice}</div>}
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
