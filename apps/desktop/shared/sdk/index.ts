import {historyPage,type HistoryQuery} from "../history"
import {check,checklist,events,evidence,failure,HarnessError,hex,projectPage,protocol,reads,record,
  type Capability,type Failure,type HarnessTransport,type Pending,type Preview} from "./protocol"

export {HarnessError,protocol,sdkVersion} from "./protocol"
export type {Capability,Failure,HarnessTransport,Pending,Preview} from "./protocol"

type Stream={project:string;cursor:string;seq:number;polling?:boolean;cancelled?:boolean;detach?:()=>void}
type Intent={preview:Preview;operation:Pending}
const lost=(code:Failure)=>["revoked","pairing_required","denied","disconnected","protocol_incompatible"].includes(code)

// One instance per logical connection. No public raw request method and no
// global caches. New connections must open a project and take a fresh snapshot.
export class HarnessClient{
  #host:HarnessTransport
  #caps=new Set<Capability>()
  #until=0
  #expired?:ReturnType<typeof setTimeout>
  #off?:()=>void
  #invalid?:Failure
  #onLost:(reason:Failure)=>void
  #project=""
  #rows=new Set<string>()
  #projects=new Set<string>()
  #more=false
  #epoch=0
  #stream?:Stream
  #needsSnapshot=false
  #intent?:Intent
  #writing=false
  #opening=false
  #inFlight=0
  #closing?:Promise<void>

  private constructor(host:HarnessTransport,onLost:(reason:Failure)=>void){
    this.#host=host
    this.#onLost=onLost
  }

  static async connect(host:HarnessTransport,onLost:(reason:Failure)=>void){
    const client=new HarnessClient(host,onLost)
    try{
      client.#off=host.onLost(reason=>client.#invalidate(reason))
      const v=await host.describe()
      check(record(v)&&Array.isArray(v.capabilities)&&v.capabilities.every(c=>typeof c==="string")&&
        typeof v.valid_until==="number"&&Number.isSafeInteger(v.valid_until))
      if(v.protocol!==protocol.name||v.version!==protocol.max)throw new HarnessError("protocol_incompatible")
      client.#until=v.valid_until
      client.#active()
      const offered=new Set(v.capabilities)
      if(offered.has("project.open")){
        for(const op of reads){
          if(op==="conversation.find"&&!host.find)continue
          // Typed task details include the exact versioned artifact, so the
          // combined adapter call requires both grants.
          if((op==="artifact.get"||op==="task.get")&&
            !(host.evidence&&offered.has("artifact.get")&&offered.has("task.get")))continue
          if(offered.has(op))client.#caps.add(op)
        }
        if(host.events&&events.every(op=>offered.has(op)))for(const op of events)client.#caps.add(op)
        if(host.checklist&&offered.has("checklist.local.v1"))for(const op of checklist)client.#caps.add(op)
      }
      const expire=()=>{
        const ms=client.#until-Date.now()
        if(ms<=0)client.#invalidate("revoked")
        else client.#expired=setTimeout(expire,Math.min(ms,2_147_483_647))
      }
      expire()
      return client
    }catch(e){client.disconnect();throw failure(e)}
  }

  can(op:Capability){return Date.now()<this.#until&&this.#caps.has(op)}
  #reset(){
    this.#epoch++
    this.#intent=undefined
    this.#project=""
    this.#rows.clear()
    this.#projects.clear()
    this.#more=false
    this.#stream?.detach?.()
    this.#stream=undefined
    this.#needsSnapshot=false
  }
  // Aborting a paused iterator cannot inject a frame into a stop-and-wait
  // exchange. A successful page load retires the old cursor by itself.
  #flushCancel(){
    const s=this.#stream
    if(!s?.cancelled||s.polling||this.#opening||this.#writing||this.#inFlight)return
    this.#stream=undefined
    s.detach?.()
    this.#closing=Promise.resolve().then(()=>this.#host.events!.cancel(s.project,s.cursor))
      .then(()=>{},()=>{}).finally(()=>{this.#closing=undefined})
  }
  disconnect(){
    if(!this.#invalid&&this.#stream){
      this.#stream.cancelled=true
      this.#flushCancel()
    }
    this.#invalid??="disconnected"
    this.#reset()
    this.#caps.clear()
    clearTimeout(this.#expired)
    this.#off?.()
    this.#off=undefined
  }
  #invalidate(reason:Failure){
    if(this.#invalid)return
    this.#invalid=reason
    this.disconnect()
    this.#onLost(reason)
  }
  #active(epoch=this.#epoch){
    if(Date.now()>=this.#until)this.#invalidate("revoked")
    if(this.#invalid)throw new HarnessError(this.#invalid)
    if(epoch!==this.#epoch)throw new HarnessError("stale")
  }
  #require(...ops:Capability[]){
    this.#active()
    if(!ops.every(op=>this.#caps.has(op)))throw new HarnessError("capability_unavailable")
  }
  async #call<T>(fn:()=>Promise<T>,read=false){
    const epoch=this.#epoch
    for(let attempt=0;;attempt++){
      if(this.#closing)await this.#closing
      this.#active(epoch)
      this.#inFlight++
      try{
        const value=await fn()
        this.#active(epoch)
        return value
      }catch(e){
        this.#active(epoch)
        const error=failure(e)
        if(lost(error.code))this.#invalidate(error.code)
        if(!read||attempt||error.code!=="busy")throw error
        await new Promise(resolve=>setTimeout(resolve,50))
      }finally{
        this.#inFlight--
        this.#flushCancel()
      }
    }
  }

  async open(request:{project?:string;next?:true}={}){
    this.#require("project.open")
    const {project,next}=request
    if((project!==undefined&&!this.#projects.has(project))||(next&&(!this.#more||project!==undefined)))
      throw new HarnessError("stale")
    return this.#page(()=>this.#host.open(next?{next:true}:project?{project}:{}),false)
  }
  async snapshot(){
    this.#require(...events,"project.open")
    const project=this.#project
    if(!project)throw new HarnessError("stale")
    return this.#page(()=>this.#host.events!.snapshot(project),true)
  }
  async #page(load:()=>Promise<unknown>,snapshot:boolean){
    if(this.#writing||this.#opening||this.#stream?.polling)throw new HarnessError("busy")
    const project=this.#project
    this.#opening=true
    let raw:unknown
    try{
      raw=await this.#call(load,true)
      this.#active()
      this.#reset()
    }finally{this.#opening=false;this.#flushCancel()}
    const page=projectPage(raw)
    if(snapshot){
      check(record(raw)&&page.project===project)
      const s=raw.subscription
      if(s!==null){
        check(record(s)&&hex(s.cursor,32)&&s.seq===0)
        this.#stream={project:page.project,cursor:s.cursor,seq:0}
      }
    }
    this.#project=page.project
    this.#rows=new Set(page.rows.map(r=>r.row))
    this.#projects=new Set(page.projects.map(p=>p.token))
    this.#more=page.more
    if(this.can("conversation.find"))page.history=true
    return {...page,live:!!this.#stream}
  }
  async task(row:string){
    this.#require("task.get","artifact.get")
    if(!this.#rows.has(row))throw new HarnessError("stale")
    const epoch=this.#epoch
    const data=await this.#call(()=>this.#host.evidence!(row),true)
    this.#active(epoch)
    return evidence(data)
  }
  async find(project:string,query:HistoryQuery){
    this.#require("conversation.find")
    if(!project||project!==this.#project||this.#needsSnapshot)throw new HarnessError("stale")
    const epoch=this.#epoch
    const data=await this.#call(()=>this.#host.find!(project,query),true)
    this.#active(epoch)
    try{return historyPage(data)}catch{throw new HarnessError("invalid_response")}
  }

  // Pull one coalesced hint per consumer demand. Only this snapshot owns the
  // cursor; no external resume tokens or unbounded event buffers.
  changes(signal:AbortSignal){return this.#changes(this.#stream,signal)}
  async *#changes(stream:Stream|undefined,signal:AbortSignal){
    this.#require(...events)
    const host=this.#host.events!
    if(!stream||stream!==this.#stream)throw new HarnessError("stale")
    if(stream.detach||this.#opening||this.#writing)throw new HarnessError("busy")
    const cancel=()=>{
      if(this.#stream!==stream)return
      stream.cancelled=true
      this.#flushCancel()
    }
    signal.addEventListener("abort",cancel,{once:true})
    stream.detach=()=>signal.removeEventListener("abort",cancel)
    try{
      while(!signal.aborted){
        this.#active()
        if(stream!==this.#stream)throw new HarnessError("stale")
        if(this.#opening||this.#writing)throw new HarnessError("busy")
        stream.polling=true
        const event=await this.#call(()=>host.next(stream.project,stream.cursor,1000),true)
        stream.polling=false
        this.#active()
        if(stream!==this.#stream)throw new HarnessError("stale")
        if(!record(event)||event.status==="reset"||!hex(event.cursor,32)||
          (event.status!=="changed"&&event.status!=="idle"))throw new HarnessError("stale")
        if(event.seq===stream.seq&&event.cursor===stream.cursor)continue
        if(event.status!=="changed"||event.seq!==stream.seq+1||event.cursor===stream.cursor)
          throw new HarnessError("stale")
        stream.cursor=event.cursor
        stream.seq++
        if(!signal.aborted)yield {status:"changed" as const,seq:stream.seq}
      }
    }catch(e){
      if(stream===this.#stream&&e instanceof HarnessError&&e.code==="stale"){
        // Reset invalidates every row and outstanding intention. Retain only
        // the project token required to request a new authorized snapshot.
        this.#rows.clear()
        this.#projects.clear()
        this.#intent=undefined
        this.#more=false
        this.#needsSnapshot=true
      }
      throw e
    }finally{
      stream.polling=false
      stream.detach()
      cancel()
      await this.#closing
    }
  }

  // The adapter keeps the original summary and trusted journal. Nothing in a
  // render process can confirm a native challenge or invent an accepted task.
  async #exclusive<T>(fn:(project:string)=>Promise<T>){
    this.#require(...checklist)
    if(!this.#project||this.#needsSnapshot)throw new HarnessError("stale")
    if(this.#writing||this.#opening||this.#stream?.polling)throw new HarnessError("busy")
    this.#writing=true
    try{return await fn(this.#project)}
    finally{this.#writing=false;this.#flushCancel()}
  }
  prepare(text:string,session_ref?:string){
    return this.#exclusive(async project=>{
      const host=this.#host.checklist!
      this.#intent=undefined
      if((await this.#call(()=>host.pending(project),true))!==null)throw new HarnessError("unknown")
      const op_key=crypto.randomUUID().replaceAll("-","")
      const reply=await this.#call(()=>host.prepare(project,text,op_key,session_ref))
      this.#active()
      check(record(reply)&&hex(reply.intent_ref,32)&&hex(reply.request_digest,64))
      const request_digest=reply.request_digest
      const preview=Object.freeze({intent_ref:reply.intent_ref,request_digest})
      this.#intent={preview,operation:Object.freeze({op_key,request_digest})}
      return preview
    })
  }
  submit(preview:Preview){
    return this.#exclusive(async project=>{
      const intent=this.#intent,host=this.#host.checklist!
      if(!intent||intent.preview!==preview)throw new HarnessError("stale")
      this.#intent=undefined
      const op=intent.operation
      await this.#call(()=>host.reserve(project,op))
      let reply:unknown
      try{reply=await this.#call(()=>host.submit(project,op,preview.intent_ref))}
      catch{if(this.#invalid)throw new HarnessError("unknown")}
      if(record(reply)&&reply.request_digest===op.request_digest&&reply.status==="rejected"&&Object.keys(reply).length===3){
        const code=["cancelled","idempotency_conflict","busy","not_committed"] as const
        const reason=code.find(c=>reply.code===c)
        if(reason){
          await this.#call(()=>host.settle(project,op))
          throw new HarnessError(reason)
        }
      }
      return this.#receipt(project,op,reply)
    })
  }
  recover(){
    return this.#exclusive(async project=>{
      const op=await this.#call(()=>this.#host.checklist!.pending(project),true)
      if(op===null)return null
      check(record(op)&&hex(op.op_key,32)&&hex(op.request_digest,64))
      return this.#receipt(project,op)
    })
  }
  async #receipt(project:string,op:Pending,reply?:unknown){
    const host=this.#host.checklist!
    const accepted=(v:unknown):v is {task_ref:string;revision:number}=>record(v)&&v.status==="accepted"&&
      v.request_digest===op.request_digest&&hex(v.task_ref,32)&&Number.isSafeInteger(v.revision)&&Number(v.revision)>0
    if(!accepted(reply)){
      try{reply=await this.#call(()=>host.lookup(project,op),true)}
      catch{throw new HarnessError("unknown")}
      if(record(reply)&&reply.status==="pending")throw new HarnessError("pending")
      if(!accepted(reply))throw new HarnessError("unknown")
    }
    await this.#call(()=>host.settle(project,op))
    this.#active()
    return {task_ref:reply.task_ref,revision:reply.revision}
  }
}
