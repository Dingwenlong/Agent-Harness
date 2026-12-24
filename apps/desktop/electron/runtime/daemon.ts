import {app} from "electron"
import {spawn} from "node:child_process"
import {randomUUID} from "node:crypto"
import {join} from "node:path"
import {readFrames,subscriptions,type Subscription} from "./daemonFrames"
import {createConnection,type Socket} from "node:net"
import {executionAuthority} from "./executionAuthority"
import {desktopChannel,exact,hex,type RuntimeChannel} from "./desktopChannel"
import type {RuntimeMode} from "../../shared/runtime"

type Lane="tasks"|"studio"|"locale"|"history"
type Request={lane:Lane;generation:number;op?:string;subscription?:Subscription;resolve:(value:any)=>void;reject:(error:Error)=>void}
type Listener={id:string;generation:number;receive:(message:any)=>void;close:()=>void}
const MiB=1024*1024
const unavailable=()=>Error("本机服务已断开，请重新打开应用并核对任务记录。")

// A packaged Windows launch either owns the original stdio pair or receives
// a one-shot local pipe introduction from its own verified native child.
// No renderer can choose a pipe, lease, envelope id or profile.
export function startDaemon(firstProfile?:string,requireOwned=false){
  const binary=process.platform==="win32"?"agent-daemon.exe":"agent-daemon"
  const file=app.isPackaged?join(process.resourcesPath,binary):join(app.getAppPath(),"../../target/release",binary)
  const resident=process.platform==="win32"&&app.isPackaged
  const args=[resident?"desktop-resident":"desktop",app.getPath("userData")]
  if(resident&&firstProfile)args.push("--first-profile")
  const child=spawn(file,args,{
    windowsHide:true,shell:false,detached:resident,stdio:["pipe","pipe","ignore"]})
  if(resident&&firstProfile)child.stdin.write(firstProfile+"\n")
  if(resident)child.unref()
  let pipe:Socket|undefined,ready=!resident
  let independent:RuntimeChannel|undefined
  let negotiated!:(result:RuntimeMode)=>void
  const mode=new Promise<RuntimeMode>(resolve=>{negotiated=resolve})
  const reattached=mode.then(result=>result==="reattached")
  if(!resident)negotiated("owned")
  const timeout=resident?setTimeout(shutdown,firstProfile?135_000:25_000):undefined
  const localeListeners=new Set<(revision:number)=>void>()
  function onLocaleChanged(callback:(revision:number)=>void){
    localeListeners.add(callback)
    return ()=>{localeListeners.delete(callback)}
  }
  const events=subscriptions()
  const requests=new Map<string,Request>()
  const tasks=bind("tasks")
  const runs=executionAuthority(tasks,shutdown)
  let personal:Listener|undefined
  let stopped=false
  let disconnected!:()=>void
  const closed=new Promise<void>(resolve=>{disconnected=resolve})
  function shutdown(){
    if(stopped)return
    stopped=true
    runs.disconnect()
    disconnected()
    negotiated("unavailable")
    clearTimeout(timeout)
    independent?.close()
    const listener=personal
    personal=undefined
    listener?.close()
    for(const r of requests.values())r.reject(unavailable())
    localeListeners.clear()
    requests.clear()
    events.clear()
    child.stdin.end()
    pipe?.end()
    if(resident){child.stdout.destroy();pipe?.unref()}
  }
  function release(){
    if(stopped||ready)return shutdown()
    clearTimeout(timeout)
    ready=true
    negotiated(pipe?"reattached":"owned")
  }
  function write(lane:Lane|"personal",id:string,payload:unknown,limit:number){
    const output=pipe??child.stdin
    if(stopped||!ready||!output.writable)throw unavailable()
    const body=JSON.stringify(payload)
    if(!body||Buffer.byteLength(body)+1>limit)throw Error("资料或请求过大。")
    if(output.writableLength>32*MiB)throw Error("本机服务正忙，请稍后核对。")
    const frame='{"lane":"'+lane+'","id":"'+id+'","payload":'+body+'}\n'
    output.write(frame)
  }
  // No queue before negotiation and no retries across transport changes.
  function route(line:string){
    if(stopped)return
    try{
      const frame=JSON.parse(line)
      const {id,lane,payload}=frame
      if(lane==="locale"&&id==="locale"){
        if(!exact(payload,["event","revision"])||payload.event!=="settings.locale.changed"||
          !Number.isSafeInteger(payload.revision)||payload.revision<1)return shutdown()
        for(const receive of localeListeners)receive(payload.revision)
        return
      }
      if(lane==="events")return events.route(frame,Buffer.byteLength(line))
      if(lane==="personal"){
        // Late challenges and replies must never enter a new document lease.
        if(personal&&personal.id===id){
          if(payload?.foreground)runs.install(payload.foreground,personal.generation,id)
          else if(payload?.closed===true)personal.close()
          else personal.receive(payload)
        }
        return
      }
      const request=requests.get(id)
      if(!request||request.lane!==lane||!payload||typeof payload!=="object")return shutdown()
      if(typeof payload.error==="string")request.reject(Error(payload.error))
      else if(Object.hasOwn(payload,"ok")){
        if(request.lane==="tasks"&&request.op==="task_space_v1"&&payload.ok?.capability==="task_space_v1")
          runs.negotiate(payload.ok.capabilities)
        if(payload.ok&&Object.hasOwn(payload.ok,"foreground")){
          if(request.lane!=="tasks"||!["task.control","task.mode.submit","plan.submit","loop.start"].includes(request.op??""))return shutdown()
          runs.install(payload.ok.foreground,request.generation,"tasks")
          delete payload.ok.foreground
        }
        // One data chunk can contain both the ACK and the first event.
        if(request.subscription)events.install(payload.ok,request.subscription)
        request.resolve(payload.ok)
      }
      else return shutdown()
      requests.delete(id)
    }catch{shutdown()}
  }
  function childEnded(){if(!pipe&&!independent)shutdown()}
  child.on("error",childEnded)
  child.on("close",childEnded)
  child.stdin.on("error",childEnded)
  child.stdout.on("error",childEnded)
  child.stdout.on("end",childEnded)
  readFrames(child.stdout,line=>{
    if(stopped||pipe||independent)return
    if(ready)return route(line)
    try{
      const offer=JSON.parse(line)
      if(exact(offer,["resident"])&&offer.resident===true)return release()
      if(requireOwned||firstProfile)return shutdown()
      if(offer?.runtime_attached===true){
        clearTimeout(timeout)
        independent=desktopChannel(offer,()=>negotiated("runtime_attached"),shutdown)
        return
      }
      const {connect,proof}=offer
      if(!exact(offer,["connect","proof"])||!hex(connect,64)||!hex(proof,64))return shutdown()
      pipe=createConnection("\\\\.\\pipe\\centaurus-desktop-"+connect)
      pipe.on("error",shutdown)
      pipe.on("close",shutdown)
      pipe.on("end",shutdown)
      readFrames(pipe,body=>{
        if(ready)return route(body)
        // The proof is delivered through the child's inherited stdout. No
        // application bytes go to the named pipe until its server proves it.
        if(body!==JSON.stringify({proof}))return shutdown()
        release()
      },shutdown)
    }catch{shutdown()}
  },shutdown)
  app.once("will-quit",shutdown)
  function bind(lane:Lane){
    return function send<T>(command:unknown,subscription?:Subscription):Promise<T>{
      const commandHead=command as {op?:string;subscription?:string}
      if(lane==="tasks"&&commandHead?.op==="console.unsubscribe"&&commandHead.subscription)events.remove(commandHead.subscription)
      const urgent=lane==="tasks"&&["run.release","run.release_all","run.renew","dispatch.receipt","dispatch.cancel"].includes(commandHead?.op??"")
      if(stopped||!ready||requests.size>=(urgent?256:240))return Promise.reject(unavailable())
      if(!urgent&&lane!=="locale"&&runs.wait())return Promise.reject(Error("ERR_SCOPE_INVALID"))
      const id=randomUUID()
      return new Promise<T>((resolve,reject)=>{
        write(lane,id,command,(lane==="studio"?12:8)*MiB)
        requests.set(id,{lane,resolve,reject,subscription,op:commandHead?.op,generation:runs.generation()})
      })
    }
  }
  function lease(binary:string,receive:Listener["receive"],close:Listener["close"]){
    if(personal||stopped||!ready||runs.wait()||binary!==file)throw unavailable()
    const id=randomUUID()
    write("personal",id,{lease:"open"},MiB)
    personal={id,receive,close,generation:runs.generation()}
    return {
      write(message:unknown){
        if(personal?.id!==id)throw unavailable()
        const large=(message as {method?:string})?.method==="text.loop_run"
        write("personal",id,message,large?8*MiB:MiB)
      },
      release(){
        if(personal?.id!==id)return
        personal=undefined
        runs.releasePersonal(id)
        try{write("personal",id,{lease:"close"},MiB)}catch{shutdown()}
      },
    }
  }
  function releaseRuns(){
    const result=runs.releaseAll()
    personal?.close()
    return result
  }
  return {tasks,studio:bind("studio"),locale:bind("locale"),onLocaleChanged,history:bind("history"),lease,mode,reattached,closed,releaseRuns,independent:()=>independent,shutdown}
}
export type DesktopDaemon=ReturnType<typeof startDaemon>
