import type {RuntimeApi,RuntimeResult} from "../../shared/runtime"
import {HarnessError,type HarnessTransport} from "../../shared/sdk"

type Reader={
  runtime:RuntimeApi
  onRuntimeClosed:(listener:()=>void)=>()=>void
}

// Map the small, read-only runtime_attached preload surface. No pass-through
// for operation names, native handoff, privileged IPC, or caller-supplied grants.
export function desktopTransport(bridge:Reader):HarnessTransport{
  function unwrap(reply:RuntimeResult){
    if("error" in reply)throw new HarnessError(reply.error==="unavailable"?"disconnected":reply.error)
    return reply
  }
  return {
    onLost:notify=>bridge.onRuntimeClosed(()=>notify("disconnected")),
    async describe(){
      const reply=unwrap(await bridge.runtime({action:"describe"}))
      if("session" in reply)return reply.session
      throw new HarnessError("invalid_response")
    },
    async open({project,next}){
      const reply=unwrap(await bridge.runtime(next?{action:"next"}:project?{action:"list",project}:{action:"list"}))
      if("page" in reply)return reply.page
      throw new HarnessError("invalid_response")
    },
    async evidence(row){
      const reply=unwrap(await bridge.runtime({action:"read",row}))
      if("detail" in reply)return reply.detail
      throw new HarnessError("invalid_response")
    },
    async find(project,query){
      const reply=unwrap(await bridge.runtime({action:"history",project,query}))
      if("history" in reply)return reply.history
      throw new HarnessError("invalid_response")
    }
  }
}
