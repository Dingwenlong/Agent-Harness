import type {Readable} from "node:stream"

// The native writer serializes lane and id before payload. Bound the prefix
// before buffering a partial frame, including when the peer never sends LF.
export function readFrames(input:Readable,receive:(line:string)=>void,fail:()=>void,frameSize?:()=>4095|65535){
  const decoder=new TextDecoder("utf-8",{fatal:true})
  let used=0,limit=frameSize?.()??1024,buf=Buffer.allocUnsafe(limit)
  function append(chunk:Buffer,start:number,end:number){
    while(start<end){
      if(!used&&frameSize)limit=frameSize()
      if(used===1024&&limit===1024){
        const prefix=buf.toString("ascii",0,160)
        if(!/^\{(?:"id":"[a-f0-9-]{36}",)?"lane":"(tasks|studio|personal)",/.test(prefix))throw Error()
        limit=32*1024*1024
      }
      if(used===limit)throw Error()
      if(used===buf.length){
        const next=Buffer.allocUnsafe(Math.min(limit,used*2))
        buf.copy(next,0,0,used);buf=next
      }
      const n=Math.min(end-start,buf.length-used,limit-used)
      chunk.copy(buf,used,start,start+n)
      start+=n;used+=n
    }
  }
  function data(chunk:Buffer){
    try{
      let start=0
      while(start<chunk.length){
        const lf=chunk.indexOf(10,start)
        append(chunk,start,lf<0?chunk.length:lf)
        if(lf<0)return
        const line=decoder.decode(buf.subarray(0,used))
        used=0;limit=frameSize?.()??1024
        if(buf.length>65536)buf=Buffer.allocUnsafe(1024)
        receive(line)
        start=lf+1
      }
    }catch{
      input.off("data",data)
      fail()
    }
  }
  input.on("data",data)
  input.once("end",()=>{if(used)fail()})
}

export type EventKind="changed"|"reset"|"heartbeat"
export type Subscription={
  epoch:string;stream:string;after:string
  receive:(kind:EventKind,seq?:string)=>void
}

type Entry=Subscription & {next:bigint}
const uuid=(s:unknown):s is string=>typeof s==="string"&&/^[a-f0-9]{8}(-[a-f0-9]{4}){3}-[a-f0-9]{12}$/.test(s)
export const counter=(s:unknown):s is string=>typeof s==="string"&&/^(0|[1-9]\d{0,18})$/.test(s)&&BigInt(s)<=9223372036854775807n
const exact=(v:any,keys:string[])=>v&&typeof v==="object"&&!Array.isArray(v)&&Object.keys(v).length===keys.length&&keys.every(k=>Object.hasOwn(v,k))

export function subscriptions(){
  const entries=new Map<string,Entry>(),retired=new Set<string>()
  function remove(id:string){
    if(!entries.delete(id))return
    retired.add(id)
    if(retired.size>64)retired.delete(retired.values().next().value!)
  }
  function install(reply:any,source:Subscription){
    if(!exact(reply,["v","subscription","stream","epoch","after"])||reply.v!==1||
       !uuid(reply.subscription)||entries.has(reply.subscription)||retired.has(reply.subscription)||
       !counter(reply.epoch)||!counter(reply.after)||reply.epoch!==source.epoch||
       reply.stream!==source.stream||reply.after!==source.after)throw Error()
    entries.set(reply.subscription,{...source,next:BigInt(reply.after)+1n})
  }
  function route(frame:any,size:number){
    const {id,payload:p}=frame
    if(!exact(frame,["lane","id","payload"])||size>1024||!uuid(id)||p?.v!==1||
      !["heartbeat","changed","reset"].includes(p.kind)||!counter(p.epoch)||
      typeof p.stream!=="string"||!/^[a-f0-9]{32}$/.test(p.stream))throw Error()
    const keys=["v","kind","epoch","stream"]
    if(p.kind==="changed"){
      keys.push("seq","class")
      if(!counter(p.seq)||p.seq==="0"||!["progress","attention","terminal"].includes(p.class))throw Error()
    }
    if(!exact(p,keys))throw Error()
    const entry=entries.get(id)
    if(!entry){if(retired.has(id))return;throw Error()}
    if(p.kind==="reset"||p.stream!==entry.stream||p.epoch!==entry.epoch||
       (p.kind==="changed"&&BigInt(p.seq)>entry.next)){
      remove(id)
      entry.receive("reset");return
    }
    if(p.kind==="changed"){
      if(BigInt(p.seq)<entry.next)return
      entry.next++
    }
    entry.receive(p.kind,p.seq)
  }
  return {route,install,remove,clear:()=>{entries.clear();retired.clear()}}
}
