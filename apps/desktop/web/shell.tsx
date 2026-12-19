import React, {useLayoutEffect, useRef, useState} from "react"
import {Bell, PanelLeftOpen, Search} from "lucide-react"
import type {InboxState} from "../shared"
import {Sheet} from "./centaurus"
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
      </> : <p>打开收件箱后，可连接本机文件夹，挑选 Markdown 和 TXT 文件导入资料空间。</p>}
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
      {available && <button className="shell-find" aria-label="全局搜索" aria-keyshortcuts="Control+K Meta+K" disabled={blocked} onClick={find}>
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
