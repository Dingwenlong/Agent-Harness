import React, {useEffect,useRef,useState} from "react"
import {ArrowLeft,Check,CheckCircle2,ChevronRight,ClipboardCheck,CodeXml,Download,FileText,Folder,Plus,Sparkles,ArrowUpDown} from "lucide-react"
import {localLabels,taskStatus,type ProjectState,type TaskDetail,type TaskRow,type LocalAction} from "../projectTasks"
import type {Snapshot,WorkExit,WorkSurface,ModeDraft,TaskMode} from "../shared"
import {DesktopFrame,RailSplitter} from "./shell"
import {WorkspaceSearch,type ProjectNavigation,type ProjectHit,type SearchHit} from "./workspaceEntries"
import {Mark,Sheet,Rail,Line,taskRows,type Page} from "./centaurus"
import {Composer,GoalBubble,fresh,inferGoal,type RequestDraft} from "./conversation"
import {clean} from "./board"
import {TaskPreview,type Prepared} from "./taskModes"
import {ModelDialog,isActive} from "./writing"
import {SettingsPage} from "./settings"
import {useAppearance} from "./appearancePanel"
import {PlanEvidence,ProjectPlanView} from "./projectPlanView"
import {History,SessionRail,useProjectSessions} from "./projectSessions"
import {Attempts,TaskActions,TaskGoal} from "./taskLifecycle"
import "./projectDesk.css"

export type StudioEntry={page:Page;create?:boolean;folder?:boolean;board?:number;detail?:string;indexGoal?:string;assetId?:number;atomId?:number;saved?:Extract<WorkExit,{status:"closed"}>}
type Leave=(page:"home"|"tasks",goal?:string,board?:number,ids?:number[])=>void
type Props={studio:(entry:StudioEntry,leave:Leave,appearance:ReturnType<typeof useAppearance>,projects:ProjectNavigation)=>React.ReactNode}
const api=window.harness.projects
const desktop=window.harness
const maxSources=(action:LocalAction)=>action==="patch"?2:action==="checklist"?0:8
const time=(value:number)=>new Date(value).toLocaleString("zh-CN",{month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit",hour12:false})
const refOf=(r:TaskRow)=>({space:r.space,id:r.id})
const titleOf=(r:TaskRow)=>r.goal.replace(/\s+/g," ")

function Delivery({task,project,back,review,save,revise,source,changed,run,resume,open}:{
  changed:(task:TaskDetail)=>Promise<void>;run:(fn:()=>Promise<void>)=>Promise<void>;resume:()=>void;open:(task:TaskRow)=>void
  source?:number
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
      {task.state==="completed"&&task.filename&&<div className="ct-result">
        <div className="row project-file"><FileText size={17}/>{task.filename} · v{task.attempt??1}<span className="grow"/>
          <button className="ct-minor" onClick={save}><Download size={15}/>导出副本</button>
        </div>
        <div className="ct-result-body"><pre className={task.mode==="coding"?"project-code":""}>{task.output}</pre></div>
      </div>}
      {task.state==="completed"&&<div className="ct-decisions row">
        <strong className={"project-outcome "+task.outcome}>{taskStatus(task)}</strong><span className="grow"/>
        {task.outcome==="pending"&&!!task.hash&&!task.paused&&<>
          <button className="outline" onClick={()=>review(false)}>不采用</button>
          <button className="primary" onClick={()=>review(true)}><Check size={16}/>验收通过</button>
        </>}
      </div>}
      <TaskActions key={task.id} task={task} changed={changed} run={run} resume={resume}/>
    </article>
    <aside className="ct-proof">
      <h2>验收依据</h2>
      <h3>验收条件</h3><p>{task.criterion}</p>
      {task.evidence&&<><h3>执行证据</h3><p>{task.evidence}</p></>}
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
  const [page,navigate]=useState<"home"|"tasks"|"detail"|"plan">("home")
  const [planId,viewPlan]=useState("")
  const [settings,configure]=useState<"main"|"personal">()
  const [sheet,show]=useState<"name"|"switch"|"find"|"inputs"|"confirm">()
  const [filter,filterBy]=useState("全部")
  const [scope,byScope]=useState("all")
  const [name,rename]=useState("")
  const [query,search]=useState("")
  const [detail,inspect]=useState<TaskDetail>()
  const [sourceIndex,focusSource]=useState<number>()
  const [drafts,setDrafts]=useState<Record<string,RequestDraft>>({})
  const [busy,wait]=useState(false)
  const [notice,tell]=useState("")
  const [problem,fail]=useState("")
  const [personal,setPersonal]=useState(false)
  const [prepared,prepare]=useState<Prepared>()
  const [modelDialog,setModel]=useState<TaskMode>()
  const [cited,setCited]=useState<number[]>([])
  const lock=useRef(false)
  const sessions=useProjectSessions(fail)
  const thread=sessions.thread
  const scroll=useRef<HTMLDivElement>(null)
  const id=active||data?.home||""
  const project=data?.spaces.find(s=>s.id===id)
  const tasks=data?.tasks??[]
  const plans=data?.plans??[]
  const saved=plans.filter(p=>!p.delivered&&!p.blocked)
  const currentPlan=plans.find(p=>p.id===planId&&p.space===id)
  const projectName=(key:string)=>data?.spaces.find(p=>p.id===key)?.name??""
  const boards=snapshot?.boards??[]
  const board=boards.find(b=>b.id===canvas)
  const keyFor=(space:string,b?:number)=>b==null?"session:"+space+":"+thread.id:"board:"+b
  const draftKey=keyFor(id,canvas)
  const draft=canvas!=null?drafts[draftKey]??fresh():thread.space&&thread.space!==id?fresh():thread.draft
  const last=canvas==null&&thread.space===id?thread.turns.at(-1):undefined
  const lastTask=last?.task?tasks.find(t=>t.space===id&&t.id===last.task):undefined
  useEffect(()=>{
    if(scroll.current)scroll.current.scrollTop=scroll.current.scrollHeight
  },[draftKey,draft.sent,last?.position,page])
  const put=(key:string,value:RequestDraft)=>setDrafts(prev=>({...prev,[key]:value}))
  const change=(next:RequestDraft)=>{
    fail("")
    if(canvas==null)sessions.change(id,next)
    else put(draftKey,next)
  }
  const item=(key:number)=>snapshot?.assets.find(a=>a.id===key)
  const files=board?draft.ids.map(key=>item(key)?.name??"版本已失效"):draft.sources.map(f=>f.name)
  const rows=snapshot?taskRows(snapshot):[]
  const working=snapshot?.runs.find(isActive)
  const modal=!!sheet||!!modelDialog||!!prepared
  const go=(dest:typeof page)=>{
    navigate(dest);configure(undefined);show(undefined);fail("");tell("")
    if(dest==="tasks"){filterBy("全部");byScope("all")}
  }
  const switchTo=async(space:string)=>{
    await sessions.start(space)
    choose(space);selectCanvas(undefined);go("home")
  }
  const resumeSession=(space:string,id:string)=>run(async()=>{
    await sessions.open({space,id})
    choose(space);selectCanvas(undefined);go("home")
  })
  const close=()=>{if(!lock.current)show(undefined)}
  const start=()=>run(async()=>{
    if(canvas==null)await switchTo(id)
    else{if(draft.sent)put(draftKey,fresh());go("home")}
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
    const plan=state.plans.find(p=>p.id===key&&p.space===state.home)
    if(!plan)throw Error("计划不可用，请在个人项目核对记录。")
    if(plan.delivered){delivered(await api.detail({space:plan.space,id:plan.id}));return}
    choose(plan.space);selectCanvas(undefined);viewPlan(key);go("plan")
  }
  const openPersonal=(surface:WorkSurface)=>run(async()=>{
    setPersonal(true)
    try{
      const result=await desktop.openWork(surface)
      if(result.status==="setup")fail("需要先在设置中连接 ChatGPT 并确认套餐模型。草稿已保留。")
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
    else if(p==="settings")configure("main")
    else enter({page:p,board:canvas})
  }
  const add=()=>run(async()=>{
    if(board){show("inputs");return}
    if(canvas!=null)throw Error("原画布不可用，请重新选择。")
    const intent=inferGoal(draft.sent||draft.goal,files)
    const kind=intent==="review"||intent==="patch"?intent:"report"
    const sources=await api.select(id,kind,thread.id)
    if(!sources.length)return
    if(sources.length+draft.sources.length>maxSources(kind))throw Error("本次最多选择 "+maxSources(kind)+" 份文件。")
    if(draft.sources.length&&draft.sourceKind!==kind)throw Error("文件用途已变化，请移除旧选择并重新选取。")
    change({...draft,sources:[...draft.sources,...sources],sourceKind:kind,ticket:undefined})
  })
  const toggle=(key:number)=>change({...draft,ids:draft.ids.includes(key)?draft.ids.filter(i=>i!==key):[...draft.ids,key]})
  const importFiles=()=>run(async()=>{
    if(!board)return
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
    const intent=inferGoal(text,names)
    if(d.model==="chatgpt"){
      if(names.length)return {note:"所选资料仅供本机使用。请切回本机处理，或移除附件后在独立窗口核对文字。"}
      if(id!==data?.home||boardId!=null)return {note:"ChatGPT 使用个人项目的独立文字通道。当前任务和画布资料留在本机。"}
      return {note:"ChatGPT 在独立窗口中接收你确认的文字。当前草稿不会自动带入，发送前可核对模型和套餐用量。",remote:true}
    }
    if(!text)return {note:"请先输入目标。"}
    if([...text].length>500)return {note:"目标超过 500 字，请点消息下方的笔缩短后再提交。"}
    if(intent==="clarify")return {note:"你希望得到什么结果？可以补充一句，例如「把这些事项整理成待办清单」。"}
    if(intent==="index")return boardId==null?{note:"需要在画布中选择项目目录。可新建任务并选择画布，不会自动授权目录。"}:{intent,note:"请选择要检查的项目目录。"}
    if(boardId==null){
      if(intent==="write"||intent==="code"||d.model==="local")
        return {note:"当前项目支持本机整理清单、核对资料、源码检查和版本对比。使用本机模型写作或修改代码需要选择画布。"+(id===data?.home?"也可以在下方切换到 ChatGPT。":"")}
      const action:LocalAction=intent==="brief"?"report":intent
      if(d.sources.length&&d.sourceKind!==action)return {note:"这些文件的授权用途与当前目标不一致。请移除原文件，按新用途重新选择。"}
      if(action==="patch"&&names.length!==2)return {note:"需要两个版本。请用加号依次添加原版和候选版。"}
      if(!names.length&&action!=="checklist")return {note:"请用加号选择本次用于「"+localLabels[action]+"」的文件。"}
      return {intent:action,note:"正在准备"+localLabels[action]+"，只使用当前项目的输入。"}
    }
    if(d.ids.some(k=>!selected?.scene.nodes.some(n=>n.id===k)||!asset(k)||state?.mode_tasks?.some(t=>t.output===k)))
      return {note:"所选版本已变化或需要单独引用。请重新选择输入。"}
    if(intent==="write"||intent==="code"||d.model==="local"){
      if(!state?.modelsReady)return {note:"本机模型尚未启用。请在设置中启用模型包，原目标已保留。"}
      if(state.runs.some(isActive))return {note:"已有本机任务正在执行。请等待完成后再继续。"}
      if((intent==="code"||intent==="review"||intent==="patch")&&!names.length)
        return {note:"请用加号选择源码快照，再核对允许修改的范围。"}
      return {intent:intent==="review"||intent==="patch"?"code":intent==="code"?"code":"write",note:"本机处理。请核对目标、所选输入及验收条件。"}
    }
    if((intent==="brief"||intent==="checklist")&&[...text].length>90)return {note:"画布简报或待办的标题最多 90 字，请缩短目标。"}
    if(intent==="patch"&&names.length!==2)return {note:"请依次添加原版和候选版。"}
    if(!names.length&&intent!=="checklist")return {note:"需要本次使用的"+(intent==="review"?"源码快照":"资料")+"。请点加号选择。"}
    return {intent,note:intent==="checklist"?"将在当前画布创建待办。":"只使用本次选中的快照，原件保持不变。"}
  }
  async function dispatch(next:RequestDraft,space=id,boardId=canvas,source=snapshot){
    const text=next.sent!
    const key=keyFor(space,boardId)
    const {intent}=route(next,boardId,source)
    if(!intent)return
    if(boardId==null){
      if(intent!=="checklist"&&intent!=="report"&&intent!=="patch"&&intent!=="review")return
      const ticket=next.ticket??await api.draft()
      const active=sessions.latest()
      if(active.space!==space||!active.generation)throw Error("请先重新打开当前会话。")
      sessions.ticket(ticket)
      const task=await api.run(ticket,{space,session:active.id,generation:active.generation,goal:text,action:intent,sources:next.sources})
      if(!task){tell("已取消执行，原目标和选择已保留。");return}
      await sessions.open({space,id:task.session})
      delivered(task)
      await refresh()
      return
    }
    const b=source?.boards.find(b=>b.id===boardId)
    if(!b)throw Error("画布不可用，请重新选择。")
    if(intent==="index"){enter({page:"board",board:b.id,indexGoal:text});return}
    if(intent==="write"||intent==="code"){
      setCited([])
      setModel(intent==="code"?"coding":"work")
      return
    }
    const selection={key:next.ticket??crypto.randomUUID(),board:b.id,revision:b.revision,inputs:next.ids,atoms:[]}
    put(key,{...next,ticket:selection.key})
    if(intent==="brief"||intent==="checklist"){
      show("confirm")
      return
    }
    if(intent!=="review"&&intent!=="patch"&&intent!=="report")return
    const value:ModeDraft={...selection,task_mode:intent==="report"?"work":"coding",action:intent,title:text,after:null}
    const state=await desktop.command({op:"mode_preview",draft:value})
    setSnapshot(state)
    if(!state.mode_preview)throw Error("请重新核对输入。")
    prepare({draft:value,preview:state.mode_preview})
  }
  const send=(text:string,replace=false,separate=false)=>run(async()=>{
    if(canvas!=null&&!board)throw Error("原画布暂不可用，请重新选择。")
    const previous=canvas!=null&&!replace&&draft.sent?[...draft.previous??[],draft.sent]:draft.previous
    const next={...draft,previous,sent:text.trim(),goal:replace?draft.goal:"",ticket:undefined}
    if(canvas==null)await sessions.record(id,next,route(next).note,replace,separate)
    else change(next)
    await dispatch(next)
  })
  const complete=(row:string,state:Snapshot)=>{
    setSnapshot(state);show(undefined);prepare(undefined);setModel(undefined)
    change(fresh())
    openRow(row,canvas)
  }
  const confirmTool=()=>run(async()=>{
    if(!board||!draft.sent||!draft.ticket)return
    const intent=route(draft,board.id).intent
    if(intent!=="brief"&&intent!=="checklist")return
    const next=await desktop.command({op:"run",key:draft.ticket,kind:intent==="brief"?"brief":"todo",
      title:draft.sent,inputs:draft.ids,atoms:[],board:board.id,revision:board.revision})
    if(!next.result)throw Error("请在任务中心核对本次任务。")
    complete("job:"+next.result,next)
  })
  const confirmMode=()=>run(async()=>{
    if(!board||!prepared||board.id!==prepared.draft.board)return
    const next=await desktop.command({op:"mode_submit",draft:prepared.draft,digest:prepared.preview.digest})
    const task=next.mode_tasks.find(t=>t.key===prepared.draft.key)
    if(!task)throw Error("请在任务中心核对本次任务。")
    complete("mode:"+task.id,next)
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
    if(destination==="home"&&!text&&draft.sent&&canvas!=null)put(draftKey,fresh())
    go(destination)
    void run(async()=>{
      await refresh()
      const state=await loadBoard()
      if(destination==="home"&&!text&&canvas==null)await switchTo(id)
      if(text&&boardId){
        if(!state.boards.some(b=>b.id===boardId))throw Error("原画布不可用。")
        selectCanvas(boardId)
        const next={...fresh(),sent:text,ids:ids??[]}
        put(keyFor(id,boardId),next)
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
    close()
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
  if(entry)return studio(entry,leave,appearance,{state:data,open:openProject})
  const pending=tasks.filter(t=>t.outcome==="pending"&&t.state==="completed").length+rows.filter(t=>t.pending).length
  const spaces=data?.spaces.filter(s=>s.name.toLowerCase().includes(query.trim().toLowerCase()))??[]
  const alert=problem&&<p className="project-error" role="alert">{problem}</p>
  const pageTitle=settings?"设置":page==="home"?(draft.sent?"任务对话":"新建任务"):page==="tasks"?"任务中心":page==="plan"?"已保存的计划":"任务详情"
  const action=route(draft,canvas)
  const openSwitch=()=>{search("");show("switch")}
  const composer=<Composer key={draftKey} draft={draft} change={change} send={send} board={board} boards={boards}
    choose={id=>{selectCanvas(id);go("home")}} initialize={()=>void run(async()=>{const s=await loadBoard();selectCanvas(s.boards[0]?.id)})} load={async()=>{try{await existing()}catch{fail("画布暂不可用。")}}}
    project={project?.name??""} openProject={openSwitch} busy={busy} add={add} files={files}/>
  function openHit(hit:SearchHit){
    close()
    if(hit.type==="project")openProject(hit.hit)
    else if(hit.type==="task")openRow(hit.key)
    else if(hit.type==="board")enter({page:"board",board:hit.id})
    else if(hit.type==="atom")enter({page:"knowledge",board:snapshot?.atoms.find(a=>a.id===hit.id)?.board,atomId:hit.id})
    else if(hit.type==="asset")enter({page:"library",assetId:hit.id})
  }
  const items=[
    ...tasks.map(t=>({scope:"p/"+t.space,status:taskStatus(t),mode:t.mode,created:t.created,element:
      <button key={"p/"+t.space+"/"+t.id} className="ct-line project-row" onClick={()=>open(t)}>
        <span className="ct-glyph">{t.mode==="coding"?<CodeXml/>:<FileText/>}</span><span className="ct-cut">{titleOf(t)}</span>
        <small className="ct-cut">{projectName(t.space)}</small><span className="grow"/>
        <span className={"ct-status "+t.outcome}>{taskStatus(t)}</span><time>{time(t.created)}</time></button>})),
    ...saved.map(p=>({scope:"p/"+p.space,status:p.blocked?"执行受阻":"待执行",mode:p.action==="patch"||p.action==="review"?"coding":"work",created:Infinity,element:
      <button key={"plan/"+p.id} className="ct-line project-row project-plan-row" onClick={()=>run(()=>resume(p.id))}>
        <span className="ct-glyph"><Sparkles/></span><span className="ct-cut">{p.title}</span>
        <small>个人项目 · {localLabels[p.action]}</small><span className="grow"/>{p.blocked?"执行受阻":"待执行"}<ChevronRight size={15}/></button>})),
    ...rows.map(r=>({scope:"b/"+r.board,status:r.status,mode:r.mode,created:r.created,element:<Line key={"b/"+r.key} row={r} boards={boards} open={openRow}/>}))
  ]
  const filtered=items.filter(t=>(filter==="全部"||filter===t.status||filter===t.mode)&&
    (scope==="all"||scope===t.scope||scope==="projects"&&t.scope.startsWith("p/"))).sort((a,b)=>b.created-a.created)
  const latest=(snapshot?.assets??[]).filter((a,i,all)=>all.findIndex(s=>s.series===a.series)===i)
  return <DesktopFrame find={find} openFolder={()=>enter({page:"apps",folder:true,board:canvas})} blocked={busy||modal}>
    <div className="shell project-shell" inert={personal}>
      <nav id="left-navigation" data-left-rail="" inert={busy||modal} aria-label="主菜单">
        <Rail sessions={data&&<SessionRail projects={data.spaces} selected={id} revision={sessions.revision}
          session={!settings&&page==="home"&&canvas==null?thread.id:undefined}
          create={space=>void run(()=>switchTo(space))}
          add={()=>{rename("");show("name")}} open={row=>void resumeSession(row.space,row.id)}
          archive={(row,archived)=>void run(async()=>{
            const active=await sessions.archive(row,archived)
            if(active&&page==="home"&&canvas==null)go("home")
            tell(archived?"会话已归档，关联任务保留在任务中心。":"会话已恢复。")
          })}/>}
          view={settings?"settings":page==="home"?draft.sent?"detail":"home":"tasks"} rows={rows} boards={boards} board={board}
          busy={busy} pending={pending} candidates={snapshot?.atoms.filter(a=>a.state==="candidate").length??0}
          go={renderPage} open={openRow} switchBoard={board=>enter({page:"board",board})}
          create={()=>enter({page:"board",create:true})}/>
      </nav>
      <RailSplitter/>
      <main aria-label={pageTitle} className={settings?"show-settings":undefined}>
        {!sheet&&alert}
        {settings?<SettingsPage appearance={appearance} back={()=>configure(undefined)} personal={settings==="personal"}
          busy={busy} {...(snapshot?{
            modelsReady:snapshot.modelsReady,models:snapshot.modelPack,modelBusy:!!working,
            onModel:async(source:Parameters<typeof desktop.modelPack>[0])=>{
              const next=await desktop.modelPack(source)
              if(next)setSnapshot(next)
              return !!next
            }
          }:{openStudio:()=>void run(async()=>{await loadBoard()})})}/>:
          !project?<div className="start"><Mark/>{!problem?"正在打开本机项目…":<button onClick={()=>location.reload()}>重新载入</button>}</div>:
          <div className="workspace" inert={busy&&page!=="plan"||modal}>
            {page==="home"&&(!draft.sent?<section className="ct-start">
              <div className="ct-home single-home">
                <div className="ct-hero"><Mark/><h1>今天想完成什么？</h1></div>
                {composer}
              </div>
            </section>:<section className="turn-page">
              <div className="turn-scroll" ref={scroll}>
                {canvas==null&&<>
                  <div className="session-context">{project.name}</div>
                  <History turns={thread.turns} more={!!thread.before} older={()=>void run(sessions.older)}
                    detail={key=>void run(async()=>delivered(await api.detail({space:id,id:key})))}/>
                </>}
                {canvas!=null&&draft.previous?.map((text,i)=><GoalBubble key={i} text={text}/>)}
                {lastTask?<TaskGoal key={draftKey+lastTask.id} task={lastTask} disabled={!!last?.linked||busy}
                  changed={taskChanged} fallback={(text,separate)=>send(text,true,separate)}/>:
                  <GoalBubble key={draftKey} text={draft.sent} busy={busy} apply={last?.task?undefined:text=>send(text,true)}/>}

                <div className="row ct-sender"><Mark/><b>Centaurus</b></div>
                {last?.task?<button className="ct-minor" onClick={()=>void run(async()=>delivered(await api.detail({space:id,id:last.task!})))}>
                  查看任务{lastTask?" · "+taskStatus(lastTask):""}<ChevronRight size={14}/></button>:
                  <p>{canvas==null&&action.intent&&!busy?"目标已保存，继续执行前会再次确认。":action.note}</p>}
                <div className="row">
                  {!last?.task&&action.remote&&<>
                    <button className="outline" onClick={()=>openPersonal("work")}>打开 ChatGPT</button>
                    <button className="outline" onClick={()=>openPersonal("project")}>ChatGPT 规划</button>
                  </>}
                  {!last?.task&&action.intent&&!busy&&<button className="outline" onClick={()=>run(()=>dispatch(draft))}>继续执行</button>}
                  {draft.sources.length===2&&draft.sourceKind==="patch"&&<button onClick={()=>change({...draft,ticket:undefined,sources:[...draft.sources].reverse()})}><ArrowUpDown size={14}/>交换顺序</button>}
                  {problem&&draft.model==="chatgpt"&&<button onClick={()=>configure("personal")}>连接或配置模型</button>}
                </div>
              </div>{composer}
            </section>)}
            {page==="tasks"&&<section className="ct-start"><div className="project-tasks unified-center">
              <div className="row spread"><h1>任务中心</h1><button className="ct-minor" onClick={()=>openPersonal("history")}>ChatGPT 任务记录<ChevronRight size={14}/></button></div>
              <div className="filters">
                <select aria-label="任务归属" value={scope} onChange={e=>byScope(e.target.value)}>
                  <option value="all">全部任务</option><option value="projects">未关联画布</option>
                  {data?.spaces.map(s=><option key={s.id} value={"p/"+s.id}>项目 · {s.name}</option>)}
                  {boards.map(b=><option key={b.id} value={"b/"+b.id}>画布 · {b.name}</option>)}
                </select>
                {["全部","待验收","已验收","未采用"].map(f=><button className={filter===f?"active":""} key={f} onClick={()=>filterBy(f)}>{f}</button>)}
                <select aria-label="任务状态或工作方式" value={filter} onChange={e=>filterBy(e.target.value)}>
                  {[...new Set(["全部","待验收","已验收","未采用",...items.map(i=>i.status),"work","coding"])].map(f=>
                    <option key={f} value={f}>{f==="work"?"Work":f==="coding"?"Coding":f==="全部"?"全部状态":f}</option>)}
                </select>
              </div>
              {filtered.map(i=>i.element)}
              {!filtered.length&&<div className="project-empty"><ClipboardCheck size={20}/>暂无符合条件的任务</div>}
            </div></section>}
            {page==="plan"&&currentPlan&&<ProjectPlanView key={currentPlan.id} plan={currentPlan} busy={busy}
              back={()=>go("tasks")} run={run} refresh={refresh} delivered={delivered}
              revise={text=>void revisePlan(text).catch(()=>fail("修改未保存，请重新打开会话。"))}/>}
            {page==="detail"&&detail&&<Delivery task={detail} source={sourceIndex} project={projectName(detail.space)} review={review} save={save}
              changed={taskChanged} run={run} open={open} resume={()=>void resumeSession(detail.space,detail.session)}
              revise={reviseProject} back={()=>go("tasks")}/>}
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
    {sheet==="switch"&&<Sheet title="选择项目" close={close}>
      <input className="field" aria-label="搜索项目" autoFocus value={query} placeholder="搜索项目" onChange={e=>search(e.target.value)}/>
      {spaces.map(s=><button className="ct-option" key={s.id} onClick={()=>void run(()=>switchTo(s.id))}>
        <Folder size={16}/><span className="ct-cut">{s.name}</span><span className="grow"/>{id===s.id&&<Check size={16}/>}</button>)}
      <button className="link" onClick={()=>{rename("");show("name")}}><Plus size={15}/>新建项目</button>
    </Sheet>}
    {sheet==="find"&&<WorkspaceSearch rows={rows} projects={data} boards={boards} assets={latest} atoms={snapshot?.atoms??[]} open={openHit} close={close}/>}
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
    {sheet==="confirm"&&board&&<Sheet title={action.intent==="brief"?"生成资料简报":"创建待办"} close={close}>
      <p className="ct-target">{draft.sent}</p><p>{board.name} · 本机处理 · {files.length} 份输入</p>
      {files.map((name,i)=><p key={i}>{name} · v{item(draft.ids[i])?.version}</p>)}
      {alert}<div className="row"><button className="outline" onClick={close} disabled={busy}>取消</button>
        <button className="primary" onClick={confirmTool} disabled={busy}>确认提交</button></div></Sheet>}
    {prepared&&snapshot&&<TaskPreview prepared={prepared} state={snapshot} busy={busy} close={()=>prepare(undefined)} submit={confirmMode}/>}
    {modelDialog&&board&&snapshot&&<ModelDialog boardId={board.id} coding={modelDialog==="coding"} initialGoal={draft.sent}
      available={snapshot.modelsReady} selected={draft.ids.map(i=>item(i)!)} atoms={snapshot.atoms.filter(a=>a.board===board.id)}
      ids={cited} setIds={setCited} busy={busy||!!working} close={()=>setModel(undefined)} start={async(input,targets)=>{
        let done=false
        await run(async()=>{
          const selection={key:crypto.randomUUID(),board:board.id,revision:board.revision,inputs:draft.ids,atoms:cited}
          const next=await desktop.command("max_chars" in input?{op:"chief_start",task:{...selection,...input}}:
            targets?{op:"project_start",task:{...selection,...input},targets}:{op:"code_start",task:{...selection,...input}})
          complete(selection.key,next)
          done=true
        })
        return done
      }}/>}
  </DesktopFrame>
}
