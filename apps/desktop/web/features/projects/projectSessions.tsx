import {text as tr,uiLocale,uiStatus} from "../../../shared/uiLocale"
import React,{useEffect,useLayoutEffect,useRef,useState} from "react"
import {Archive,ArchiveRestore,Check,ChevronDown,ChevronRight,CodeXml,Ellipsis,FileText,Folder,MessageSquare,PanelsTopLeft,Plus,Settings2,Trash2,X} from "lucide-react"
import {TaskExecution} from "../tasks/execution"
import type {Anchor} from "../../../shared/conversation"
import {fresh,GoalBubble,type RequestDraft} from "../chat/conversation"
import {ContextReceipt} from "../chat/messageContext"
import type {Board} from "../../../shared/desktop"
import {Mark,type Page,type Row} from "../../shell/centaurus"
import {taskStatus,type Project,type SessionKey,type SessionMessage,type SessionPage,type SessionRow,type SessionTurn,type TaskRow} from "../../../shared/projectTasks"
import "./projectSessions.css"

const api=window.harness.projects
const newId=()=>crypto.randomUUID().replaceAll("-","")
type Thread=SessionKey & {generation:number;draft:RequestDraft;turns:SessionTurn[];before:number|null}
const blank=(space:string):Thread=>({space,id:newId(),generation:0,draft:fresh(),turns:[],before:null})
type SessionRevision={recent:number;all:number;bySpace:Record<string,number>}

// One writer per window. A later keystroke can coalesce draft changes, never a sent turn.
// Navigation waits for the current write before invalidating the picker handles.
export function useProjectSessions(fail:(s:string)=>void){
  const [thread,set]=useState(()=>blank(""))
  const current=useRef(thread)
  const [revision,invalidate]=useState<SessionRevision>({recent:0,all:0,bySpace:{}})
  // A draft save should not reload or reset pagination in other open projects.
  const refresh=(space?:string)=>invalidate(prev=>{
    const recent=prev.recent+1
    return space?{...prev,recent,bySpace:{...prev.bySpace,[space]:recent}}:{recent,all:recent,bySpace:{}}
  })
  const pending=useRef<Promise<void>|null>(null)
  const dirty=useRef(false)
  const display=(next:Thread)=>{current.current=next;set(next)}
  async function write(message:SessionMessage|null,quotes?:Anchor[]){
    const t=current.current
    const {goal,model,sources,sourceKind}=t.draft
    const generation=await api.saveSession({space:t.space,id:t.id,generation:t.generation,
      goal,model,sources,kind:sources.length&&sourceKind?sourceKind:"",message,...quotes?.length?{quotes}:{}})
    if(t.id!==current.current.id)throw Error("会话已经切换，请重新打开。")
    const turns=[...t.turns]
    if(message){
      const last=turns.at(-1)
      if(message.edit)turns.pop()
      turns.push({goal:message.goal,response:message.response,task:null,refs:[],
        position:message.edit&&last?last.position:(last?.position??0)+1,
        version:message.edit&&last?last.version+1:1})
    }
    display({...current.current,generation,turns})
    refresh(t.space)
  }
  async function flush(){
    if(pending.current)return pending.current
    if(!dirty.current)return
    pending.current=(async()=>{
      while(dirty.current){
        dirty.current=false
        try{await write(null)}catch(e){dirty.current=true;throw e}
      }
    })().finally(()=>{pending.current=null})
    return pending.current
  }
  function change(space:string,draft:RequestDraft,mode:"draft"|"bind"="draft"){
    const t=current.current
    if(t.space&&t.space!==space)throw Error("请重新打开目标项目。")
    display({...t,space,draft})
    // Picking a model on a blank page needs no stored session. Always persist
    // clears of an existing or in-flight draft and explicit scope bindings.
    if(mode==="draft"&&!t.generation&&!pending.current&&!dirty.current&&!draft.goal.trim()&&!draft.sources.length)return
    dirty.current=true
    void flush().catch(()=>fail("草稿未保存，请核对会话状态后重试。"))
  }
  async function start(space:string){
    await flush()
    await api.releaseSession()
    display(blank(space))
  }
  async function open(ref:SessionKey){
    await flush()
    const saved=await api.openSession({space:ref.space,id:ref.id})
    const {goal,model,kind,sources,invalidated}=saved.draft
    const draft={...fresh(),goal,model,sources,invalidated,sourceKind:kind||undefined,sent:saved.turns.at(-1)?.goal}
    display({...saved,draft})
    return current.current
  }
  async function older(){
    const t=current.current
    if(!t.before)return
    const saved=await api.openSession({space:t.space,id:t.id},t.before)
    if(saved.generation!==t.generation)throw Error("会话已变化，请重新打开。")
    display({...t,turns:[...saved.turns,...t.turns],before:saved.before})
  }
  async function record(space:string,draft:RequestDraft,response:string,edit:boolean,separate=false,quotes?:Anchor[]){
    await flush()
    const t=current.current
    if(t.space&&t.space!==space)throw Error("请重新打开目标项目。")
    if(t.draft.invalidated||draft.invalidated)throw Error("请先核对已失效的成果引用。")
    current.current={...t,space,draft}
    try{await write({goal:draft.sent!,response,edit,...(separate?{separate:true}:{})},quotes)}catch(e){current.current=t;throw e}
  }
  function ticket(ticket:string){
    const t=current.current
    display({...t,draft:{...t.draft,ticket}})
  }
  async function archive(row:SessionRow,archived:boolean){
    await flush()
    const {space,id}=row
    const active=current.current.id===id&&current.current.space===space
    await api.archiveSession({space,id},active?current.current.generation:row.generation,archived)
    if(active)display(blank(space))
    refresh(space)
    return active
  }
  return {thread,latest:()=>current.current,revision,refresh,change,start,open,older,archive,record,ticket,flush}
}

// Navigation hints are scoped to the local workspace. Never cache labels, drafts or file handles here.
const railKey=(home:string)=>"centaurus.projectRail.v1."+home
export type ProjectRailState={
  expanded:Set<string>;boardsOpen:Record<string,boolean>;archived:boolean
  space:string;session?:string;board?:number;unavailable?:boolean
}
export function readProjectRail(home:string,projects:Project[]):ProjectRailState{
  const state:ProjectRailState={expanded:new Set(),boardsOpen:{},archived:false,space:home}
  try{
    const saved=JSON.parse(localStorage.getItem(railKey(home))??"null")
    if(!saved)return state
    if(!Array.isArray(saved.expanded)||!projects.some(p=>p.id===saved.space))state.unavailable=true
    if(!Array.isArray(saved.expanded))return state
    const expanded=new Set(saved.expanded)
    for(const {id} of projects){
      if(expanded.has(id))state.expanded.add(id)
      if(typeof saved.boardsOpen?.[id]==="boolean")state.boardsOpen[id]=saved.boardsOpen[id]
      if(id!==saved.space)continue
      state.space=id
      if(typeof saved.session==="string"&&/^[0-9a-f]{32}$/.test(saved.session))state.session=saved.session
      else if(Number.isSafeInteger(saved.board)&&saved.board>0)state.board=saved.board
    }
    state.archived=saved.archived===true
  }catch{state.unavailable=true}
  return state
}

type NavProps={
  initial:ProjectRailState
  projects:Project[]; home:string; selected:string; session?:string; revision:SessionRevision
  boards:Board[]; board?:Board; rows:Row[]; view:Page; detail?:string; busy:boolean
  open:(row:SessionRow)=>void; create:(space:string)=>void; add:(name:string)=>Promise<boolean>
  configureProject:(space:string)=>void
  archive:(row:SessionRow,archived:boolean)=>void
  switchBoard:(id:number,space:string)=>void; createBoard:(space:string)=>void; openRow:(key:string)=>void
  canDeleteBoard?:(board:Board)=>boolean; deleteBoard?:(board:Board)=>void
}

type MenuTarget={anchor:HTMLButtonElement;row?:SessionRow;x:number;y:number}
type MenuEvent=React.MouseEvent<HTMLButtonElement>|React.KeyboardEvent<HTMLButtonElement>

// Each mounted branch owns its cursor, in-flight request and retry state.
function SessionList({scope,archived,revision,projects,menu,setMenu,children}:{
  scope:string|null;archived:boolean;revision:number;projects:Project[]
  menu?:MenuTarget;setMenu:(target:MenuTarget|undefined)=>void
  children:(row:SessionRow)=>React.ReactNode
}){
  const [page,setPage]=useState<SessionPage>()
  const [error,fail]=useState(false)
  const [loading,wait]=useState(true)
  const request=useRef(0)
  async function load(before:number|null=null){
    const seq=++request.current
    fail(false);wait(true)
    try{
      const data=await api.sessions(scope,archived,before,scope!==null)
      if(seq===request.current){
        setPage(prev=>before&&prev?{...data,entries:prev.entries.concat(data.entries)}:data)
      }
    }catch{
      if(seq===request.current){fail(true);setPage(undefined)}
    }
    finally{if(seq===request.current)wait(false)}
  }
  useEffect(()=>{
    const reload=()=>{void load()}
    const timer=setTimeout(reload,request.current?100:0)
    window.addEventListener("focus",reload)
    return ()=>{clearTimeout(timer);request.current++;window.removeEventListener("focus",reload)}
  },[scope,archived,revision,projects])
  useLayoutEffect(()=>{
    const target=menu?.row
    if(target&&(scope===null||scope===target.space)&&!page?.entries.some(r=>
      r.id===target.id&&r.space===target.space&&r.generation===target.generation))setMenu(undefined)
  },[menu,page,scope,setMenu])
  return <div className="session-list" aria-label={archived?tr("nav.archived"):scope?tr("nav.projectChats"):tr("nav.recents")} aria-busy={loading}>
    {page?.entries.map(children)}
    {error?<button onClick={()=>void load()}>{tr("workspace.retryChats")}</button>:page?.before?
      <button disabled={loading} onClick={()=>void load(page.before)}>{tr("workspace.loadMore")}</button>:
      !page?.entries.length&&!loading&&<small>{archived?tr("nav.noArchive"):tr("nav.noChats")}</small>}
  </div>
}

export function SessionRail({initial,projects,home,selected,session,revision,boards,board,rows,view,detail,busy,open,create,add,configureProject,archive,switchBoard,createBoard,openRow,canDeleteBoard,deleteBoard}:NavProps){
  const [expandedProjects,setExpandedProjects]=useState(initial.expanded)
  const filtered=projects.some(p=>expandedProjects.has(p.id))
  const [archived,history]=useState(initial.archived)
  const [boardsOpen,setBoardsOpen]=useState(initial.boardsOpen)
  const [creating,setCreating]=useState(false)
  const [newName,setNewName]=useState("")
  const [savingProject,setSavingProject]=useState(false)
  const [menu,setMenu]=useState<MenuTarget>()
  const panel=useRef<HTMLDivElement>(null)
  function showMenu(e:MenuEvent,row?:SessionRow){
    if("key" in e&&e.key!=="ContextMenu"&&!(e.shiftKey&&e.key==="F10"))return
    e.preventDefault()
    e.stopPropagation()
    if(busy)return
    const anchor=e.currentTarget
    if(e.type==="click"&&menu?.anchor===anchor){setMenu(undefined);return}
    const rect=anchor.getBoundingClientRect()
    const mouse="clientX" in e&&e.type==="contextmenu"&&(e.clientX||e.clientY)
    setMenu({anchor,row,x:mouse?e.clientX:rect.left+8,y:mouse?e.clientY:rect.bottom+4})
  }
  useLayoutEffect(()=>{
    if(menu&&(busy||!menu.anchor.isConnected))setMenu(undefined)
  },[menu,busy,projects,expandedProjects,archived])
  useLayoutEffect(()=>{
    const el=panel.current
    if(!el||!menu)return
    el.showPopover()
    el.style.left=Math.max(8,Math.min(menu.x,innerWidth-el.offsetWidth-8))+"px"
    el.style.top=Math.max(8,Math.min(menu.y,innerHeight-el.offsetHeight-8))+"px"
    el.querySelector("button")?.focus({preventScroll:true})
    const close=()=>setMenu(undefined)
    const outside=(event:Event)=>{
      const node=event.target as Node
      if(!el.contains(node)&&!menu.anchor.contains(node))close()
    }
    document.addEventListener("pointerdown",outside,true)
    document.addEventListener("focusin",outside)
    window.addEventListener("blur",close)
    window.addEventListener("scroll",close,true)
    window.addEventListener("resize",close)
    return ()=>{
      document.removeEventListener("pointerdown",outside,true)
      document.removeEventListener("focusin",outside)
      window.removeEventListener("blur",close)
      window.removeEventListener("scroll",close,true)
      window.removeEventListener("resize",close)
      if(el.matches(":popover-open"))el.hidePopover()
    }
  },[menu])
  function menuKey(e:React.KeyboardEvent<HTMLDivElement>){
    if(e.key==="Escape"||e.key==="Tab"){
      if(e.key==="Escape"){e.preventDefault();e.stopPropagation()}
      menu?.anchor.focus({preventScroll:true})
      setMenu(undefined)
      return
    }
    if(!["ArrowDown","ArrowUp","Home","End"].includes(e.key))return
    e.preventDefault()
    const items=Array.from(e.currentTarget.querySelectorAll("button"))
    const i=items.indexOf(document.activeElement as HTMLButtonElement)
    const next=e.key==="Home"?0:e.key==="End"?items.length-1:(i+(e.key==="ArrowDown"?1:-1)+items.length)%items.length
    items[next]?.focus({preventScroll:true})
  }
  const boardOwner=(b:Board)=>b.space??home
  const boardSpace=view==="board"&&board?boardOwner(board):undefined
  const openBoard=boardSpace?board?.id:undefined
  const location=useRef({space:initial.space,session:initial.session,board:initial.board})
  useLayoutEffect(()=>{
    if(busy)return
    if(view!=="settings"){
      // Entering a different board expands its project. Restoring one respects a manually collapsed branch.
      const entered=boardSpace&&openBoard!==location.current.board
      location.current={space:boardSpace??selected,session,board:openBoard}
      if(entered&&!expandedProjects.has(boardSpace)){
        setExpandedProjects(prev=>new Set(prev).add(boardSpace))
        return
      }
    }
    try{
      localStorage.setItem(railKey(home),JSON.stringify({expanded:[...expandedProjects],boardsOpen,archived,...location.current}))
    }catch{ /* Keep the rail usable even if preferences cannot be persisted. */ }
  },[home,expandedProjects,boardsOpen,archived,selected,session,boardSpace,openBoard,busy,view])
  function toggleProject(space:string){
    if(!filtered||(expandedProjects.size===1&&expandedProjects.has(space)))history(false)
    setExpandedProjects(prev=>{
      const next=new Set(prev)
      if(next.has(space))next.delete(space)
      else next.add(space)
      return next
    })
  }
  function renderRow(row:SessionRow){
    const title=row.title||tr(row.first?"workspace.firstChat":"workspace.newChat")
    const project=projects.find(p=>p.id===row.space)?.name
    const active=session===row.id&&selected===row.space
    return <div className="session-line" key={row.space+row.id}>
      <button className={active?"current":""} aria-current={active?"page":undefined}
        title={[project,title,row.summary,tr("workspace.actions")].filter(Boolean).join(" · ")} aria-label={(archived?tr("nav.restoreChat")+" · ":tr("nav.openChat")+" · ")+title}
        aria-haspopup="menu" aria-keyshortcuts="Shift+F10" aria-expanded={menu?.row?.id===row.id&&menu.row.space===row.space}
        onContextMenu={e=>showMenu(e,row)} onKeyDown={e=>showMenu(e,row)}
        onClick={()=>{setMenu(undefined);archived?archive(row,false):open(row)}}>
        {archived?<ArchiveRestore/>:<MessageSquare/>}
        <span>{title}</span>{row.draft&&<small>{tr("chat.draft")}</small>}
      </button>
    </div>
  }
  const entries=(scope:string|null)=><SessionList key={archived?"archived":"active"} scope={scope} archived={archived}
    revision={scope===null?revision.recent:revision.bySpace[scope]??revision.all} projects={projects}
    menu={menu} setMenu={setMenu}>{renderRow}</SessionList>
  const exitArchive=archived&&<button className="session-unfilter" onClick={()=>history(false)}><ChevronRight/>{tr("nav.leaveArchive")}</button>
  async function submitNewProject(e:React.FormEvent){
    e.preventDefault()
    const trimmed=newName.trim()
    if(!trimmed||busy||savingProject)return
    setSavingProject(true)
    try{
      if(await add(trimmed)){setNewName("");setCreating(false)}
    }finally{setSavingProject(false)}
  }
  return <div className="session-tree">
    <div className="nav-label">{tr("nav.projects")}
      <button className="session-icon" title={tr("nav.create")} aria-label={tr("nav.add")} disabled={busy||savingProject}
        onClick={()=>{setCreating(v=>!v);setNewName("")}}><Plus/></button></div>
    {creating&&<form className="project-inline-create" onSubmit={e=>void submitNewProject(e)}>
      <Folder size={15}/>
      <input aria-label={tr("nav.projectName")} autoFocus maxLength={64} disabled={busy||savingProject}
        placeholder={tr("nav.nameEnter")} value={newName} onChange={e=>setNewName(e.target.value)}
        onKeyDown={e=>{if(e.key==="Escape"){e.preventDefault();setCreating(false);setNewName("")}}}
        onBlur={()=>{if(!newName.trim()&&!savingProject)setCreating(false)}}/>
      <button type="submit" className="session-icon" aria-label={tr("nav.create")} title={tr("nav.create")}
        disabled={!newName.trim()||busy||savingProject}><Check size={14}/></button>
      <button type="button" className="session-icon" aria-label={tr("workspace.cancelCreate")} title={tr("common.cancel")+" (Esc)"}
        disabled={savingProject} onMouseDown={e=>e.preventDefault()}
        onClick={()=>{setCreating(false);setNewName("")}}><X size={14}/></button>
    </form>}
    {filtered&&exitArchive}
    {projects.map(p=>{
      const expanded=expandedProjects.has(p.id)
      const isCurrent=selected===p.id
      const ownedBoards=boards.filter(b=>boardOwner(b)===p.id)
      const showBoards=boardsOpen[p.id]??(boardSpace===p.id)
      return <React.Fragment key={p.id}>
        <div className="session-line">
          <button className={isCurrent?"project-active":""} aria-expanded={expanded} aria-label={tr("nav.projects")+" · "+p.name}
            aria-controls={expanded?"project-branch-"+p.id:undefined} onClick={()=>toggleProject(p.id)}>
            {expanded?<ChevronDown/>:<Folder/>}<span>{p.name}</span></button>
          <button className="session-icon" aria-label={tr("nav.rule")+" · "+p.name} title={tr("nav.configure",{name:p.name})} onClick={()=>configureProject(p.id)}><Settings2 size={14}/></button>
          <button className="session-icon" aria-label={tr("nav.home")+" · "+p.name} title={tr("nav.newInProject",{name:p.name})} onClick={()=>create(p.id)}><Plus/></button>
        </div>
        {expanded&&<div className="project-branch" id={"project-branch-"+p.id} role="group" aria-label={p.name}>
          {entries(p.id)}
          {ownedBoards.length>0?<div className="project-boards-group">
            <div className="session-line project-boards-head">
              <button type="button" aria-expanded={showBoards}
                onClick={()=>setBoardsOpen(prev=>({...prev,[p.id]:!showBoards}))}>
                {showBoards?<ChevronDown size={13}/>:<ChevronRight size={13}/>}
                <span>{tr("nav.boardGroup")}</span><small>{ownedBoards.length}</small>
              </button>
              <button type="button" className="session-icon" disabled={busy}
                aria-label={tr("nav.newBoard")+" · "+p.name} title={tr("nav.makeBoard",{name:p.name})}
                onClick={()=>createBoard(p.id)}><Plus/></button>
            </div>
            {showBoards&&ownedBoards.map(b=>{
              const lines=rows.filter(r=>r.board===b.id).slice(0,4)
              const removable=!!deleteBoard&&!!canDeleteBoard?.(b)
              return <div className="ct-board" key={b.id}>
                <div className="session-line">
                  <button className={b.id===board?.id&&view==="board"?"current":""}
                    disabled={busy} onClick={()=>switchBoard(b.id,p.id)}>
                    <PanelsTopLeft/><span>{b.name}</span>
                  </button>
                  {removable&&<button type="button" className="session-icon board-delete-btn" disabled={busy}
                    aria-label={tr("nav.removeBoard")+" · "+b.name} title={tr("nav.deleteBoard",{name:b.name})}
                    onClick={()=>deleteBoard(b)}><Trash2 size={13}/></button>}
                </div>
                {!!lines.length&&<div className="ct-branch">
                  {lines.map(r=><button key={r.key} title={r.title}
                    aria-label={tr("workspace.openTask")+" · "+r.title}
                    className={view==="detail"&&r.key===detail?"here":""}
                    onClick={()=>openRow(r.key)}>{r.mode==="coding"?<CodeXml/>:<FileText/>}<span>{r.title}</span></button>)}
                </div>}
              </div>
            })}
          </div>:<button className="project-new-board" disabled={busy}
            aria-label={tr("nav.boardOn")+" · "+p.name}
            title={tr("nav.showBoard",{name:p.name})}
            onClick={()=>createBoard(p.id)}><PanelsTopLeft size={14}/><span>{tr("nav.boardOn")}</span></button>}
        </div>}
      </React.Fragment>
    })}
    <div className="session-line session-tabs">
      <button aria-pressed={!filtered&&!archived} onContextMenu={e=>showMenu(e)} onKeyDown={e=>showMenu(e)}
        onClick={()=>{setMenu(undefined);history(false);setExpandedProjects(new Set())}}>{tr("nav.recents")}</button>
      <button aria-label={tr("nav.options")} title={tr("nav.options")} aria-haspopup="menu" aria-expanded={!!menu&&!menu.row}
        onClick={e=>showMenu(e)} onContextMenu={e=>showMenu(e)} onKeyDown={e=>showMenu(e)}><Ellipsis/></button>
    </div>
    {!filtered&&exitArchive}
    {!filtered&&entries(null)}
    {menu&&<div ref={panel} popover="manual" className="session-menu" role="menu" aria-label={menu.row?tr("nav.actions"):tr("nav.options")} onKeyDown={menuKey}>
      {menu.row&&!archived&&<button role="menuitem" onClick={()=>{setMenu(undefined);open(menu.row!)}}><MessageSquare/>{tr("nav.open")}</button>}
      {menu.row?<button role="menuitem" onClick={()=>{setMenu(undefined);archive(menu.row!,!archived)}}>
        {archived?<><ArchiveRestore/>{tr("nav.restore")}</>:<><Archive/>{tr("nav.archive")}</>}
      </button>:<button role="menuitem" onClick={()=>{setMenu(undefined);history(!archived)}}>
        {archived?<><MessageSquare/>{tr("nav.leaveArchive")}</>:<><Archive/>{tr("nav.viewArchive")}</>}
      </button>}
    </div>}
  </div>
}

export function TaskResultCard({task,onOpen,hasProgress=false}:{task?:TaskRow;onOpen:()=>void;hasProgress?:boolean}){
  const status=task?uiStatus(taskStatus(task)):""
  const isCode=task?.mode==="coding"
  const title=task?task.goal.replace(/\s+/g," "):tr("workspace.viewTask")
  const meta=task?[tr("workspace.action."+task.action),new Date(task.created).toLocaleString(uiLocale(),{month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit",hour12:false})].filter(Boolean).join(" · "):""
  return <button className="ct-task-card" aria-label={tr("workspace.viewTask")+(status?" · "+status:"")} onClick={onOpen}>
    <span className={isCode?"ct-glyph code":"ct-glyph"}>{isCode?<CodeXml size={16}/>:<FileText size={16}/>}</span>
    <span className="ct-task-card-body">
      <span className="ct-task-card-label ct-cut">{title}</span>
      {meta&&<small className="ct-task-card-meta">{meta}</small>}
    </span>
    {status&&!hasProgress&&<span className={"ct-status "+(task?.invalidated?"invalidated":task?.outcome??"")}>{status}</span>}
    <ChevronRight size={15} className="ct-task-card-arrow"/>
  </button>
}

export function History({space,session,turns,tasks,more,older,detail}:{space?:string;session?:string;turns:SessionTurn[];tasks?:TaskRow[];more:boolean;older:()=>void;detail:(id:string)=>void}){
  return <>
    {more&&<button className="ct-minor" onClick={older}>{tr("workspace.older")}</button>}
    {turns.slice(0,-1).map(t=>{
      const task=t.task?tasks?.find(row=>row.id===t.task):undefined
      return <div key={[session,t.position,t.version,t.task].join("/")} className="chat-history-turn" data-position={t.position}>
        <GoalBubble text={t.goal}/>
        {t.refs.length>0&&<div className="chat-turn-refs">{t.refs.map((f,i)=><span key={i}><FileText size={12}/>{f.name}</span>)}</div>}
        <div className="chat-reply">
          <div className="row ct-sender"><Mark/><b>Centaurus</b></div>
          <div className="chat-reply-body">
            {t.task?<TaskResultCard task={task} onOpen={()=>detail(t.task!)}/>:
              <p className="chat-reply-note">{t.response}</p>}
            {space&&session&&!t.task&&!t.restricted&&<ContextReceipt space={space} session={session} turn={t}/>}
            {session&&task&&!t.restricted&&<TaskExecution task={task} session={session} turn={t} history/>}
          </div>
        </div>
      </div>
    })}
  </>
}
