import React,{useLayoutEffect,useRef,useState} from "react"
import {Pause,Play} from "lucide-react"
import type {DispatchAction} from "../../../shared/agentConsole"

// The label always follows a verified read. A submitted command never
// optimistically paints "paused" or starts a second run.
export function DispatchButton({action,disabled,recheck,confirming}:{
  action:DispatchAction;disabled?:boolean;recheck:()=>void;confirming:React.RefObject<boolean>
}){
  const [pending,wait]=useState(false)
  const [failedToken,flag]=useState<string>()
  const unknown=failedToken===action.token
  // The dialog can span several committed pages. Recheck only the latest
  // still-mounted target, never a ref from the page that opened the dialog.
  const latest=useRef<{token:string;recheck:()=>void}|undefined>(undefined)
  useLayoutEffect(()=>{
    latest.current={token:action.token,recheck}
    return ()=>{latest.current=undefined}
  },[action.token,recheck])
  const hold=action.action==="hold"
  async function submit(){
    if(pending||confirming.current)return
    if(unknown){recheck();return}
    // The native dialog can return focus before its promise resolves.
    // Delay passive focus refreshes only, never an event or scope reset.
    confirming.current=true
    wait(true)
    try{
      await window.harness.projects.dispatch(action.token)
      latest.current?.recheck()
    }catch{flag(latest.current?.token)}
    finally{confirming.current=false;wait(false)}
  }
  return <button type="button" className="dispatch-action" disabled={pending||disabled}
    onClick={()=>void submit()} title={unknown?"操作结果待核对，重新读取进度":hold?"暂停新步骤，已发出的请求可完成":"恢复原有派发资格"}>
    {pending?"核对中…":unknown?"重新核对":hold?<><Pause size={14}/>暂停执行</>:<><Play size={14}/>继续执行</>}
  </button>
}
