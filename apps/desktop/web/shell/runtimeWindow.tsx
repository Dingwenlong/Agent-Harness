import React,{useEffect,useState} from "react"
import {ArrowRight,ClipboardList,RefreshCw} from "lucide-react"
import type {RuntimeAction,RuntimeEvidence,RuntimeMode,RuntimePage} from "../../shared/runtime"
import type {RuntimeReview} from "../../shared/projectTasks"
import {useAppearance} from "../features/settings/appearancePanel"
import {DesktopFrame} from "./shell"
import "./runtimeWindow.css"

export function RuntimeWindow({children}:{children:(review?:RuntimeReview)=>React.ReactNode}){
  const [mode,setMode]=useState<RuntimeMode>()
  const [review,setReview]=useState<RuntimeReview>()
  useEffect(()=>{
    let disconnected=false
    const off=window.harness.onRuntimeClosed(()=>{disconnected=true;setMode("unavailable")})
    void window.harness.runtime({action:"mode"}).then(result=>{
      if(!disconnected)setMode("mode" in result?result.mode:"unavailable")
    }).catch(()=>setMode("unavailable"))
    return off
  },[])
  if(!mode)return null
  if(mode==="owned"||mode==="reattached")return children(review)
  return <Attached key={mode} unavailable={mode==="unavailable"}
    ready={value=>{setReview(value);setMode("owned")}} offline={()=>setMode("unavailable")}/>
}

function Attached({unavailable,ready,offline}:{
  unavailable:boolean;ready:(review?:RuntimeReview)=>void;offline:()=>void
}){
  useAppearance()
  const [page,setPage]=useState<RuntimePage>()
  const [view,setView]=useState<{row:string;detail:RuntimeEvidence}>()
  const [busy,wait]=useState(false)
  const [error,notice]=useState("")
  async function act(command:RuntimeAction){
    if(busy||unavailable)return
    wait(true);notice("")
    try{
      const result=await window.harness.runtime(command)
      if("page" in result){setPage(result.page);setView(undefined)}
      else if("detail" in result&&command.action==="read")setView({row:command.row,detail:result.detail})
      else if("ready" in result)ready(result.review)
      else if("error" in result){
        if(result.error==="unavailable")return offline()
        if(result.error==="stale"){setPage(undefined);setView(undefined);notice("清单或访问范围已变化，请刷新列表。")}
        if(result.error==="busy")notice("仍有连接或任务在运行。请等待任务结束并关闭其他连接后再试。")
        if(result.error==="cancelled")notice("未切换。请在当前窗口操作。")
      }
    }catch{offline()}finally{wait(false)}
  }
  useEffect(()=>{if(!unavailable)void act({action:"list"})},[unavailable])
  const detail=view?.detail
  return <DesktopFrame title="本机清单">
    <main className="runtime-browser">
      {unavailable?<div className="runtime-empty" role="alert">
        <h2>本机服务不可用</h2>
        <p>请检查资料目录、服务版本和配对状态，再重新打开 Centaurus。</p>
      </div>:<>
        <header>
          <h2>本机清单</h2><span>只读</span>
          <select aria-label="项目" disabled={busy||!page} value={page?.project??""}
            onChange={e=>void act({action:"list",project:e.target.value})}>
            {page?.projects.map(p=><option key={p.token} value={p.token}>{p.name}</option>)}
          </select>
          <button className="outline" disabled={busy} onClick={()=>void act({action:"list",...(page?{project:page.project}:{})})}>
            <RefreshCw size={14}/>刷新
          </button>
        </header>
        {error&&<p role="alert">{error}</p>}
        <div className="runtime-columns">
          <nav aria-label="清单任务">
            {page?.rows.map(item=><button key={item.row} aria-pressed={item.row===view?.row} disabled={busy}
              onClick={()=>void act({action:"read",row:item.row})}>
              <ClipboardList size={16}/><span>{item.title}</span><small>{item.state}</small>
            </button>)}
            {page?.more&&<button disabled={busy} onClick={()=>void act({action:"next"})}>下一页 <ArrowRight size={14}/></button>}
            {!page?.rows.length&&<p>{busy?"正在读取…":"当前项目还没有本机清单。"}</p>}
          </nav>
          <article aria-label="执行证据">
            {!detail?<p>选择一条清单，查看任务和执行证据。</p>:<>
              <h2>{detail.title}</h2>
              <small>{detail.state}</small>
              <h3>任务要求</h3><p>{detail.goal}</p>
              <h3>验收条件</h3><p>{detail.criterion}</p>
              {detail.version&&<>
                <h3>清单 · v{detail.version}</h3>
                <pre>{detail.output}</pre>
                <h3>执行证据</h3><p>{detail.evidence}</p>
                <small>SHA-256 · {detail.hash}</small>
              </>}
            </>}
          </article>
        </div>
        <footer>
          <span>切换前将等待独立服务停止接收新任务并释放资料库。验收由你在桌面确认。</span>
          {view?.detail.reviewable?
            <button className="primary" data-runtime-handoff={view.row} disabled={busy}
              onClick={()=>void act({action:"handoff",row:view.row})}>回到桌面验收 <ArrowRight size={15}/></button>:
            <button className="outline" data-runtime-handoff="desktop" disabled={busy}
              onClick={()=>void act({action:"handoff"})}>切换到桌面工作台 <ArrowRight size={15}/></button>}
        </footer>
      </>}
    </main>
  </DesktopFrame>
}
