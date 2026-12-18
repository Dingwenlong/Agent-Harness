import React, {useLayoutEffect, useMemo, useRef, useState} from "react"
import {Bell, BookOpen, FileText, ListChecks,
  PanelLeftOpen, PanelsTopLeft, Search} from "lucide-react"
import type {Asset, Board, InboxState, Snapshot} from "../shared"
import {Sheet, type Row} from "./centaurus"
import {watchText} from "./portable"
import {mountRail} from "./railLayout"
import logo from "./centaurus.svg"
import "./shell.css"

const api = window.harness
function Inbox({info,openFolder}:{info:InboxState|null;openFolder:()=>void}) {
  const [open,toggle]=useState(false)
  const [error,fail]=useState(false)
  const [busy,wait]=useState(false)
  async function disconnect() {
    if (!info || busy) return
    wait(true)
    try { await api.inboxAction(info.session,"close"); toggle(false) }
    catch {fail(true)} finally {wait(false)}
  }
  return <>
    <button className="shell-inbox" aria-label={info?.changed?"收件提醒，有变化":"收件提醒"}
      title="收件提醒" onClick={()=>{toggle(true); fail(false)}}><Bell/>{info?.changed&&<i/>}</button>
    {open && <Sheet title="收件提醒" close={()=>toggle(false)}>
      {info ? <>
        <p>{info.name} · {watchText[info.watch]}</p>
        <p>{info.entries.length} 份可用文件 · {info.changed?"有变化，请刷新列表核对":"暂无变化"}</p>
        {error&&<p role="alert">未能断开，请重试。</p>}
      </> : <p>当前画布未连接收件箱。可在「文件夹连接」选择本机文件夹。</p>}
      <div className="row">
        <button className="primary" disabled={busy} onClick={()=>{toggle(false);openFolder()}}>打开收件箱</button>
        {info&&<button className="outline" disabled={busy} onClick={disconnect}>断开收件箱</button>}
      </div>
    </Sheet>}
  </>
}

type FrameProps = {
  inbox?:InboxState|null
  openFolder?:()=>void; find?:()=>void; blocked?:boolean; children:React.ReactNode
}
export function DesktopFrame({inbox,openFolder,find,blocked,children}:FrameProps) {
  const root=useRef<HTMLDivElement>(null)
  const available=!!find
  useLayoutEffect(()=>{if(available) return mountRail(root.current!)},[available])
  return <div className="desktop" ref={root}>
    <div className="shell-bar" role="banner">
      <div className="shell-location" inert={blocked}>
        <button className="shell-restore" data-left-restore="" aria-controls="left-navigation" aria-label="展开侧栏" title="展开侧栏" hidden><PanelLeftOpen/></button>
        <span className="shell-brand"><img src={logo} alt=""/>Centaurus</span>
      </div>
      {available && <button className="shell-find" aria-label="全局搜索" disabled={blocked} onClick={find}>
        <Search/><span>搜索工作区</span><kbd>Ctrl K</kbd>
      </button>}
      <div className="shell-tools" inert={blocked}>
        {openFolder && <Inbox info={inbox??null} openFolder={openFolder}/>}
      </div>
    </div>
    {children}
  </div>
}

export function RailSplitter(){
  return <div role="separator" aria-orientation="vertical" aria-label="调整左侧栏宽度" aria-controls="left-navigation"
    aria-valuemin={192} tabIndex={0} data-left-grip="" title="拖动调宽，向左拖动隐藏，双击复位"/>
}

const types = {task:["任务",ListChecks],board:["画布",PanelsTopLeft],asset:["资料",FileText],atom:["知识",BookOpen]} as const
export type SearchHit = {title:string; hint:string} & (
  {type:"task";key:string} | {type:"board"|"asset"|"atom";id:number}
)
type SearchProps={rows:Row[];boards:Board[];assets:Asset[];atoms:Snapshot["atoms"];close:()=>void;open:(hit:SearchHit)=>void}
export function WorkspaceSearch({rows,boards,assets,atoms,close,open}:SearchProps){
  const [query,change]=useState("")
  const [cursor,setCursor]=useState(0)
  const list=useRef<HTMLDivElement>(null)
  const matches=useMemo(()=>{
    const names=new Map(boards.map(b=>[b.id,b.name]))
    const term=query.trim().toLowerCase()
    const objects:SearchHit[]=[
      ...rows.map(r=>({type:"task" as const,key:r.key,title:r.title,hint:[names.get(r.board),r.status].join(" · ")})),
      ...boards.map(b=>({type:"board" as const,id:b.id,title:b.name,hint:"画布"})),
      ...assets.map(a=>({type:"asset" as const,id:a.id,title:a.name,hint:"v"+a.version})),
      ...atoms.filter(a=>names.has(a.board)).map(a=>({type:"atom" as const,id:a.id,title:a.name,hint:names.get(a.board)+" · v"+a.version})),
    ]
    const score=(v:SearchHit)=>v.title.toLowerCase()===term?0:v.title.toLowerCase().startsWith(term)?1:2
    const groups=Object.keys(types).map(type=>objects.filter(v=>v.type===type &&
      (v.title.toLowerCase().includes(term) || (v.type==="task" && v.hint.toLowerCase().includes(term))))
      .sort((a,b)=>score(a)-score(b)))
    return groups.filter(g=>g.length).sort((a,b)=>score(a[0])-score(b[0])).flat()
  },[rows,boards,assets,atoms,query])
  const index=Math.min(cursor,matches.length-1)
  useLayoutEffect(()=>{list.current?.querySelector('[aria-selected=true]')?.scrollIntoView({block:"nearest"})},[index,query])
  return <Sheet title="全局搜索" close={close}>
    <input className="field" aria-label="搜索目标" role="combobox" aria-controls="workspace-results" aria-expanded="true"
      aria-activedescendant={index>=0?"hit-"+index:undefined} autoFocus placeholder="搜索任务、画布、资料或知识标题" value={query}
      onChange={e=>{change(e.target.value);setCursor(0)}}
      onKeyDown={e=>{
        if(e.nativeEvent.isComposing||index<0)return
        if(e.key==="Enter"){e.preventDefault();open(matches[index])}
        if(e.key==="ArrowDown"||e.key==="ArrowUp"){
          e.preventDefault()
          setCursor((index+(e.key==="ArrowDown"?1:-1)+matches.length)%matches.length)
        }
      }}/>
    <div className="shell-results" id="workspace-results" role="listbox" aria-label="工作区匹配项" ref={list}>
      {matches.map((hit,i)=>{
        const [group,Icon]=types[hit.type]
        return <React.Fragment key={hit.type+":"+(hit.type==="task"?hit.key:hit.id)}>
          {matches[i-1]?.type!==hit.type&&<div className="shell-group" role="presentation">{group}</div>}
          <button role="option" id={"hit-"+i} aria-selected={i===index} tabIndex={-1} onClick={()=>open(hit)}>
            <Icon/><span>{hit.title}</span><small>{hit.hint}</small>
          </button>
        </React.Fragment>
      })}
    </div>
    {!matches.length && <p role="status" className="ct-note">没有匹配的内容</p>}
  </Sheet>
}
