import React,{useEffect,useRef,useState} from "react"
import {Archive,ArchiveRestore,ChevronDown,ChevronRight,CodeXml,FileText,Folder,MessageSquare,PanelsTopLeft,Plus} from "lucide-react"
import {fresh,GoalBubble,type RequestDraft} from "./conversation"
import type {Board} from "../shared"
import type {Page,Row} from "./centaurus"
import type {Project,SessionKey,SessionMessage,SessionPage,SessionRow,SessionTurn} from "../projectTasks"
import "./projectSessions.css"

const api=window.harness.projects
const newId=()=>crypto.randomUUID().replaceAll("-","")
type Thread=SessionKey & {generation:number;draft:RequestDraft;turns:SessionTurn[];before:number|null}
const blank=(space:string):Thread=>({space,id:newId(),generation:0,draft:fresh(),turns:[],before:null})

// One writer per window. A later keystroke can coalesce draft changes, never a sent turn.
// Navigation waits for the current write before invalidating the picker handles.
export function useProjectSessions(fail:(s:string)=>void){
  const [thread,set]=useState(()=>blank(""))
  const current=useRef(thread)
  const [revision,invalidate]=useState(0)
  const refresh=()=>invalidate(n=>n+1)
  const pending=useRef<Promise<void>|null>(null)
  const dirty=useRef(false)
  const display=(next:Thread)=>{current.current=next;set(next)}
  async function write(message:SessionMessage|null){
    const t=current.current
    const {goal,model,sources,sourceKind}=t.draft
    const generation=await api.saveSession({space:t.space,id:t.id,generation:t.generation,
      goal,model,sources,kind:sources.length&&sourceKind?sourceKind:"",message})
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
    refresh()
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
  function change(space:string,draft:RequestDraft){
    const t=current.current
    if(t.space&&t.space!==space)throw Error("请重新打开目标项目。")
    display({...t,space,draft})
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
  async function record(space:string,draft:RequestDraft,response:string,edit:boolean,separate=false){
    await flush()
    const t=current.current
    if(t.space&&t.space!==space)throw Error("请重新打开目标项目。")
    if(t.draft.invalidated||draft.invalidated)throw Error("请先核对已失效的成果引用。")
    current.current={...t,space,draft}
    try{await write({goal:draft.sent!,response,edit,...(separate?{separate:true}:{})})}catch(e){current.current=t;throw e}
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
    refresh()
    return active
  }
  return {thread,latest:()=>current.current,revision,refresh,change,start,open,older,archive,record,ticket,flush}
}

type NavProps={
  projects:Project[]; home:string; selected:string; session?:string; revision:number
  boards:Board[]; board?:Board; rows:Row[]; view:Page; detail?:string; busy:boolean
  open:(row:SessionRow)=>void; create:(space:string)=>void; add:()=>void
  archive:(row:SessionRow,archived:boolean)=>void
  switchBoard:(id:number,space:string)=>void; createBoard:(space:string)=>void; openRow:(key:string)=>void
}

export function SessionRail({projects,home,selected,session,revision,boards,board,rows,view,detail,busy,open,create,add,archive,switchBoard,createBoard,openRow}:NavProps){
  const [scope,filter]=useState<string|null>(null)
  const [archived,history]=useState(false)
  const [boardsOpen,setBoardsOpen]=useState<Record<string,boolean>>({})
  const [page,show]=useState<SessionPage>()
  const [error,fail]=useState(false)
  const [loading,wait]=useState(false)
  const request=useRef(0)
  const boardOwner=(b:Board)=>b.space??home
  async function load(before:number|null=null){
    const seq=++request.current
    fail(false);wait(true)
    try{
      const data=await api.sessions(scope,archived,before)
      if(seq===request.current)show(prev=>before&&prev?{...data,entries:prev.entries.concat(data.entries)}:data)
    }catch{if(seq===request.current){fail(true);show(undefined)}}
    finally{if(seq===request.current)wait(false)}
  }
  useEffect(()=>{
    show(undefined)
    return ()=>{request.current++}
  },[scope,archived])
  useEffect(()=>{
    const reload=()=>{show(undefined);void load()}
    const timer=setTimeout(()=>void load(),revision?100:0)
    window.addEventListener("focus",reload)
    return ()=>{clearTimeout(timer);request.current++;window.removeEventListener("focus",reload)}
  },[scope,archived,revision,projects])
  const list=(page?.entries??[]).map(row=>{
    const title=row.title||(row.first?"首个会话":"新会话")
    const project=projects.find(p=>p.id===row.space)?.name
    const active=session===row.id&&selected===row.space
    return <div className="session-line" key={row.space+row.id}>
      <button className={active?"current":""} aria-current={active?"page":undefined}
        title={[project,title,row.summary].filter(Boolean).join(" · ")} aria-label={(archived?"恢复会话 · ":"打开会话 · ")+title}
        onClick={()=>archived?archive(row,false):open(row)}>
        {archived?<ArchiveRestore/>:<MessageSquare/>}
        <span>{title}</span>{row.draft&&<small>草稿</small>}
      </button>
      {!archived&&<button className="session-icon" title="归档会话" aria-label={"归档会话 · "+title} onClick={()=>archive(row,true)}><Archive/></button>}
    </div>
  })
  const entries=<div className="session-list" aria-label={archived?"已归档对话":scope?"项目对话":"最近对话"}>
    {list}
    {error?<button onClick={()=>void load()}>重试加载对话</button>:page?.before?
      <button disabled={loading} onClick={()=>void load(page.before)}>加载更多</button>:
      !list.length&&!loading&&<small>{archived?"暂无归档":"暂无对话"}</small>}
  </div>
  return <div className="session-tree">
    <div className="nav-label">项目
      <button className="session-icon" title="创建项目" aria-label="添加项目" onClick={add}><Plus/></button></div>
    {projects.map(p=>{
      const expanded=scope===p.id
      const isCurrent=selected===p.id
      const ownedBoards=boards.filter(b=>boardOwner(b)===p.id)
      const viewingOwnedBoard=view==="board"&&!!board&&ownedBoards.some(b=>b.id===board.id)
      const showBoards=boardsOpen[p.id]??viewingOwnedBoard
      return <React.Fragment key={p.id}>
        <div className="session-line">
          <button className={isCurrent?"project-active":""} aria-expanded={expanded} aria-label={"项目 · "+p.name}
            onClick={()=>{history(false);filter(expanded?null:p.id)}}>
            {expanded?<ChevronDown/>:<Folder/>}<span>{p.name}</span></button>
          <button className="session-icon" aria-label={"新对话 · "+p.name} title={"在「"+p.name+"」中开始新对话"} onClick={()=>create(p.id)}><Plus/></button>
        </div>
        {(expanded||viewingOwnedBoard)&&<div className="project-branch">
          {expanded&&entries}
          {ownedBoards.length>0?<div className="project-boards-group">
            <div className="session-line project-boards-head">
              <button type="button" aria-expanded={showBoards}
                onClick={()=>setBoardsOpen(prev=>({...prev,[p.id]:!showBoards}))}>
                {showBoards?<ChevronDown size={13}/>:<ChevronRight size={13}/>}
                <span>画布</span><small>{ownedBoards.length}</small>
              </button>
              <button type="button" className="session-icon" disabled={busy}
                aria-label={"新建画布 · "+p.name} title={"在「"+p.name+"」中新建画布"}
                onClick={()=>createBoard(p.id)}><Plus/></button>
            </div>
            {showBoards&&ownedBoards.map(b=>{
              const lines=rows.filter(r=>r.board===b.id).slice(0,4)
              return <div className="ct-board" key={b.id}>
                <button className={b.id===board?.id&&view==="board"?"current":""}
                  disabled={busy} onClick={()=>switchBoard(b.id,p.id)}>
                  <PanelsTopLeft/><span>{b.name}</span>
                </button>
                {!!lines.length&&<div className="ct-branch">
                  {lines.map(r=><button key={r.key} title={r.title}
                    aria-label={"打开任务 · "+r.title}
                    className={view==="detail"&&r.key===detail?"here":""}
                    onClick={()=>openRow(r.key)}>{r.mode==="coding"?<CodeXml/>:<FileText/>}<span>{r.title}</span></button>)}
                </div>}
              </div>
            })}
          </div>:<button className="project-new-board" disabled={busy}
            aria-label={"启用画布 · "+p.name}
            title={"为「"+p.name+"」启用画布"}
            onClick={()=>createBoard(p.id)}><PanelsTopLeft size={14}/><span>启用画布</span></button>}
        </div>}
      </React.Fragment>
    })}
    <div className="session-line session-tabs">
      <button aria-pressed={!scope&&!archived} onClick={()=>{history(false);filter(null)}}>最近对话</button>
      <button aria-pressed={archived} title={archived?"查看活跃对话":"查看归档对话"}
        onClick={()=>history(!archived)}><Archive/>{archived?"已归档":"归档"}</button>
    </div>
    {!scope&&entries}
  </div>
}

export function History({turns,more,older,detail}:{turns:SessionTurn[];more:boolean;older:()=>void;detail:(id:string)=>void}){
  return <>
    {more&&<button className="ct-minor" onClick={older}>加载更早消息</button>}
    {turns.slice(0,-1).map(t=><div key={t.position}>
      <GoalBubble text={t.goal}/>
      {t.refs.length>0&&<small>{t.refs.map(f=>f.name).join(" · ")}</small>}
      {t.task?<button className="ct-task-card" onClick={()=>detail(t.task!)}>
        <span className="ct-glyph"><FileText size={16}/></span>
        <span className="ct-task-card-label">查看任务</span>
        <span className="grow"/>
        <ChevronRight size={15}/>
      </button>:<p>{t.response}</p>}
    </div>)}
  </>
}
