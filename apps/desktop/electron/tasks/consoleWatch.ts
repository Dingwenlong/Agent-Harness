import {counter,type Subscription} from "../runtime/daemonFrames"

export type Send=<T>(input:unknown,subscription?:Subscription)=>Promise<T>
export type Watermark={anchor:string;stream:string;epoch:string;head:string;deadline:number}
export const stale=()=>Error("ERR_CONSOLE_STALE")

// One owner, project, page and native connection. Never advance the applied
// cursor to a re-read head until all intervening notifications have arrived.
export function watchPage(send:Send,watermark:Watermark,update:(reset:boolean)=>void,snapshotAt?:number){
  const {anchor,stream,epoch,deadline}=watermark
  let head=watermark.head,seen=BigInt(head)
  if(!counter(head)||!counter(epoch)||!Number.isSafeInteger(deadline)||
    !/^[a-f0-9]{32}$/.test(stream)||!/^[a-f0-9-]{36}$/.test(anchor))throw stale()
  let closed=false,subscription:string|undefined,starting:Promise<boolean>|undefined
  let timer:ReturnType<typeof setTimeout>|undefined
  let heartbeat:ReturnType<typeof setTimeout>|undefined
  let renewal:ReturnType<typeof setTimeout>|undefined
  let renewing=false
  let queued:ReturnType<typeof setTimeout>|undefined
  let resumed:(()=>void)|undefined
  const waiting=new Set<()=>void>()
  const dirty=()=>!closed&&!renewing&&seen>BigInt(head)
  const wake=()=>{for(const finish of waiting)finish()}
  function release(id:string){
    void send({op:"console.unsubscribe",subscription:id}).catch(()=>{})
  }
  function close(){
    if(closed)return
    closed=true
    clearTimeout(timer);clearTimeout(heartbeat);clearTimeout(queued);clearTimeout(renewal)
    if(subscription)release(subscription)
    resumed?.();wake()
  }
  function reset(){
    if(closed)return
    close()
    update(true)
  }
  function check(){
    if(closed||Date.now()>=deadline)throw stale()
  }
  function poke(){
    clearTimeout(heartbeat)
    heartbeat=setTimeout(reset,15000)
  }
  const pending=()=>!closed&&(renewing||seen>BigInt(head))
  function signal(){
    if(!queued&&pending()){
      queued=setTimeout(()=>{queued=undefined;if(pending())update(false)},16)
    }
  }
  function start(){
    check()
    if(!starting){
      timer=setTimeout(reset,Math.min(8000,Math.max(0,deadline-Date.now())))
      starting=send<{subscription:string}>({op:"console.subscribe",anchor,after:head},{
        epoch,stream,after:head,receive(kind,seq){
          if(closed)return
          if(kind==="reset")return reset()
          poke()
          if(seq){seen=BigInt(seq);resumed?.();wake();signal()}
        },
      }).then(ack=>{
        if(closed){release(ack.subscription);return false}
        subscription=ack.subscription
        clearTimeout(timer)
        const remaining=Math.max(0,deadline-Date.now())
        timer=setTimeout(reset,remaining)
        // A console page may renew its *same* cursor while the old grant
        // still covers the 8 s read. An earlier approval deadline, a missed
        // heartbeat or a daemon reset always invalidates the page outright.
        if(snapshotAt!==undefined&&deadline===snapshotAt+120000&&remaining>10000){
          renewal=setTimeout(()=>{
            if(closed)return
            if(deadline-Date.now()<=8000)return reset()
            renewing=true
            signal()
          },remaining-10000)
        }
        poke()
        return true
      }).catch(()=>{reset();return false})
    }
    signal()
    return starting
  }
  async function changes<T>(){
    check()
    const after=head
    const result=await send<T & {head:string}>({op:"console.changes",anchor,after})
    if(!counter(result.head)||BigInt(result.head)<BigInt(after))throw stale()
    while(!closed&&seen<BigInt(result.head)){
      await new Promise<void>(resolve=>{resumed=resolve})
      resumed=undefined
    }
    check()
    if(after!==head)throw stale()
    head=result.head
    return result
  }
  // The WAL reader can emit a committed progress frame just after the
  // corresponding stale-detail response. Wait only on this live subscription.
  async function progress(){
    if(!subscription||closed||renewing||Date.now()>=deadline)return false
    if(dirty())return true
    return new Promise<boolean>(resolve=>{
      const finish=()=>{
        clearTimeout(timeout)
        waiting.delete(finish)
        resolve(dirty()&&Date.now()<deadline)
      }
      const timeout=setTimeout(finish,150)
      waiting.add(finish)
    })
  }
  return {anchor,check,start,close,changes,dirty,progress}
}
