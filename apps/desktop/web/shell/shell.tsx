import React, {useLayoutEffect, useRef, useState} from "react"
import {Bell, PanelLeftClose, PanelLeftOpen, Search} from "lucide-react"
import {captionHeight, type InboxState, type WorkSurface} from "../../shared/desktop"
import {Sheet} from "./centaurus"
import {watchText} from "../features/extensions/portable"
import {mountRail} from "./railLayout"
import logo from "../assets/centaurus.svg"
import "./shell.css"

declare const __APP_VERSION__: string

const api = window.harness
function ShellLogo(){
  return <span className="shell-logo" role="img" aria-label="Centaurus">
    <img src={logo} alt=""/>
    <svg viewBox="0 0 80 80" aria-hidden="true" fill="currentColor">
      <defs>
        <linearGradient id="shell-spark" x1=".6" y1=".25" x2=".35" y2=".88">
          <stop stopColor="#06e5ff"/><stop offset=".43" stopColor="#0095fe"/><stop offset="1" stopColor="#0022e3"/>
        </linearGradient>
      </defs>
      <path d="M8 53C6.1 40 17 30 34 23.9C19 32 16 54 37 62C26 61 14 58 8 53Z"/>
      <path d="M8 53C3 39 8 26 19 15C33 1 53 1 65 14C67 16 70 19.5 69.7 20.8Q69.3 22.2 64.6 24.8Q63.5 25.5 62.5 24.7C55 18.8 44 17.5 33.5 24.4C17 33 7 44 8 53Z"/>
      <path d="M8.4 48.8C19 62 53 72 74.8 46.5C70.2 64.6 54.7 77.8 36 74.7C20 72 5.9 59.8 8.4 48.8Z"/>
      <path fill="url(#shell-spark)" d="M52.7 27.2L55.6 36.7L65.4 39.7L55.6 42.7L52.7 52.2L49.7 42.7L40 39.7L49.7 36.7Z"/>
    </svg>
  </span>
}

const workTitles:Record<WorkSurface,string>={
  work:"ChatGPT",history:"模型任务记录",project:"ChatGPT 规划",custom:"自定义模型",reflect:"任务复盘",
}
const OverlayTitle=React.createContext<string|undefined>(undefined)
const SetOverlayTitle=React.createContext<(title?:string)=>void>(()=>{})

// The parent page stays mounted while a plan console or model view occupies the workspace.
export function ShellTitles({children}:{children:React.ReactNode}){
  const [title,setTitle]=useState<string>()
  return <SetOverlayTitle.Provider value={setTitle}>
    <OverlayTitle.Provider value={title}>{children}</OverlayTitle.Provider>
  </SetOverlayTitle.Provider>
}
export function useOverlayTitle(title?:string){
  const setTitle=React.useContext(SetOverlayTitle)
  useLayoutEffect(()=>{
    if(!title)return
    setTitle(title)
    return ()=>setTitle()
  },[title,setTitle])
}
export function useOpenWork(){
  const setTitle=React.useContext(SetOverlayTitle)
  return async (surface:WorkSurface)=>{
    setTitle(workTitles[surface])
    try{return await api.openWork(surface)}
    finally{setTitle()}
  }
}

function Inbox({info,openFolder}:{info:InboxState[];openFolder:()=>void}) {
  const [open,toggle]=useState(false)
  const [error,fail]=useState(false)
  const [busy,wait]=useState(false)
  async function disconnect() {
    if (!info.length || busy) return
    wait(true)
    try { await api.inboxDisconnect(info[0].board); toggle(false) }
    catch {fail(true)} finally {wait(false)}
  }
  const changed = info.some(folder=>folder.changed)
  return <>
    <button className="shell-inbox" aria-label={changed?"收件提醒，有变化":"收件提醒"}
      title="收件提醒" onClick={()=>{toggle(true); fail(false)}}><Bell/>{changed&&<i/>}</button>
    {open && <Sheet title="收件提醒" close={()=>toggle(false)}>
      {info.length ? <>
        {info.map(folder=><p key={folder.session}>
          <b>{folder.name}</b> · {watchText[folder.watch]} · {folder.entries.length} 份文件
          {folder.changed && " · 有变化，请刷新列表核对"}
        </p>)}
        {error&&<p role="alert">未能断开，请重试。</p>}
      </> : <p>在画布或收件箱连接本机文件夹，选择文档导入资料库、发起任务或提炼知识。</p>}
      <div className="row">
        <button className="primary" disabled={busy} onClick={()=>{toggle(false);openFolder()}}>打开收件箱</button>
        {info.length > 0 && <button className="outline" disabled={busy} onClick={disconnect}>
          {info.length === 1 ? "断开收件箱" : "断开全部连接"}
        </button>}
      </div>
    </Sheet>}
  </>
}

type FrameProps = {
  title:string
  inbox?:InboxState[]
  openFolder?:()=>void; find?:()=>void; blocked?:boolean; children:React.ReactNode
}
export function DesktopFrame({title,inbox,openFolder,find,blocked,children}:FrameProps) {
  const root=useRef<HTMLDivElement>(null)
  const overlayTitle=React.useContext(OverlayTitle)
  const available=!!find
  useLayoutEffect(()=>{if(available) return mountRail(root.current!)},[available])
  return <div className="desktop" ref={root} style={{"--bar-height":captionHeight+"px"} as React.CSSProperties}>
    <div className="shell-bar" role="banner">
      <div className="shell-location" inert={blocked}>
        <ShellLogo/>
        {available && <>
          <button className="shell-toggle" data-left-restore="" aria-controls="left-navigation" disabled={blocked}>
            <PanelLeftClose className="rail-close"/><PanelLeftOpen className="rail-open"/>
          </button>
          <button className="shell-find" aria-label="全局搜索" title="全局搜索 (Ctrl+K)"
            aria-keyshortcuts="Control+K Meta+K" disabled={blocked} onClick={find}><Search/></button>
        </>}
        <span className="shell-beta">Alpha <span className="shell-version">v{__APP_VERSION__}</span></span>
      </div>
      <h1 className="shell-page-title">{overlayTitle??title}</h1>
      <div className="shell-tools" inert={blocked}>
        {openFolder && <Inbox info={inbox??[]} openFolder={openFolder}/>}
      </div>
    </div>
    {children}
  </div>
}

export function RailSplitter(){
  return <div role="separator" aria-orientation="vertical" aria-label="调整左侧栏宽度" aria-controls="left-navigation"
    aria-valuemin={192} tabIndex={0} data-left-grip="" title="拖动调宽，向左拖动隐藏，双击复位"/>
}
