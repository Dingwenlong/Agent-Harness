import {app} from "electron"
import {spawn} from "node:child_process"
import {randomUUID} from "node:crypto"
import {join} from "node:path"
import {createInterface} from "node:readline"

type Lane="tasks"|"studio"
type Request={lane:Lane;resolve:(value:any)=>void;reject:(error:Error)=>void}
type Listener={id:string;receive:(message:any)=>void;close:()=>void}
const MiB=1024*1024
const unavailable=()=>Error("本机服务已断开，请重新打开应用并核对任务记录。")

// One child and one pair of pipes for this application profile. A renderer
// cannot specify the lane, native lease, envelope id or filesystem root.
export function startDaemon(){
  const binary=process.platform==="win32"?"agent-daemon.exe":"agent-daemon"
  const file=app.isPackaged?join(process.resourcesPath,binary):join(app.getAppPath(),"../../target/release",binary)
  const child=spawn(file,["desktop",app.getPath("userData")],{windowsHide:true,shell:false,stdio:["pipe","pipe","ignore"]})
  const requests=new Map<string,Request>()
  let personal:Listener|undefined
  let stopped=false
  function shutdown(){
    if(stopped)return
    stopped=true
    const listener=personal
    personal=undefined
    listener?.close()
    for(const r of requests.values())r.reject(unavailable())
    requests.clear()
    child.stdin.end()
  }
  function write(lane:Lane|"personal",id:string,payload:unknown,limit:number){
    if(stopped||!child.stdin.writable)throw unavailable()
    const body=JSON.stringify(payload)
    if(!body||Buffer.byteLength(body)+1>limit)throw Error("资料或请求过大。")
    if(child.stdin.writableLength>32*MiB)throw Error("本机服务正忙，请稍后核对。")
    child.stdin.write('{"lane":"'+lane+'","id":"'+id+'","payload":'+body+'}\n')
  }
  child.on("error",shutdown)
  child.on("close",shutdown)
  child.stdin.on("error",shutdown)
  child.stdout.on("error",shutdown)
  const lines=createInterface({input:child.stdout})
  lines.on("close",shutdown)
  lines.on("line",line=>{
    if(stopped)return
    try{
      const {id,lane,payload}=JSON.parse(line)
      if(lane==="personal"){
        // Late challenges and replies must never enter a new document lease.
        if(personal&&personal.id===id)personal.receive(payload)
        return
      }
      const request=requests.get(id)
      if(!request||request.lane!==lane||!payload||typeof payload!=="object")return shutdown()
      if(typeof payload.error==="string")request.reject(Error(payload.error))
      else if(Object.hasOwn(payload,"ok"))request.resolve(payload.ok)
      else return shutdown()
      requests.delete(id)
    }catch{shutdown()}
  })
  app.once("will-quit",shutdown)
  function bind(lane:Lane){
    return function send<T>(command:unknown):Promise<T>{
      if(stopped||requests.size>=256)return Promise.reject(unavailable())
      const id=randomUUID()
      return new Promise<T>((resolve,reject)=>{
        write(lane,id,command,(lane==="studio"?12:8)*MiB)
        requests.set(id,{lane,resolve,reject})
      })
    }
  }
  function lease(binary:string,receive:Listener["receive"],close:Listener["close"]){
    if(personal||stopped||binary!==file)throw unavailable()
    const id=randomUUID()
    write("personal",id,{lease:"open"},MiB)
    personal={id,receive,close}
    return {
      write(message:unknown){
        if(personal?.id!==id)throw unavailable()
        const large=(message as {method?:string})?.method==="text.loop_run"
        write("personal",id,message,large?8*MiB:MiB)
      },
      release(){
        if(personal?.id!==id)return
        personal=undefined
        try{write("personal",id,{lease:"close"},MiB)}catch{shutdown()}
      },
    }
  }
  return {tasks:bind("tasks"),studio:bind("studio"),lease}
}
export type DesktopDaemon=ReturnType<typeof startDaemon>
