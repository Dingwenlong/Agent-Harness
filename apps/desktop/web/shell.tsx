import React, {useLayoutEffect, useRef, useState} from "react"
import {Bell, PanelLeftOpen, Search} from "lucide-react"
import type {InboxState} from "../shared"
import {Sheet} from "./centaurus"
import {watchText} from "./portable"
import {mountRail} from "./railLayout"
import logo from "./centaurus.svg"
import "./shell.css"

declare const __APP_VERSION__: string

const api = window.harness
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
  inbox?:InboxState[]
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
        <span className="shell-brand">
          <img src={logo} alt=""/>Centaurus
          <span className="shell-beta">Alpha <span className="shell-version">v{__APP_VERSION__}</span></span>
        </span>
      </div>
      {available && <button className="shell-find" aria-label="全局搜索" aria-keyshortcuts="Control+K Meta+K" disabled={blocked} onClick={find}>
        <Search/><span>搜索工作区</span><kbd>Ctrl K</kbd>
      </button>}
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
