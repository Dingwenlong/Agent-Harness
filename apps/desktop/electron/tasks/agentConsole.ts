import {randomBytes} from "node:crypto"
import type {ConsoleDetail,ConsoleError,ConsoleFilter,ConsolePage,ConsoleQuery,ConsoleResult,ConsoleRow,ConsoleTarget} from "../../shared/agentConsole"
import type {NativeGate,dispatchController} from "./dispatch"
import type {TaskDetail,TaskRef} from "../../shared/projectTasks"

import {watchPage,type Send,type Watermark} from "./consoleWatch"
type NativePage=Pick<ConsolePage,"counts"|"offset"|"at"|"snapshot">&{
  watch?:Watermark
  rows:(Omit<ConsoleRow,"ref">&{id:string})[];more:boolean
}
type Binding={
  space:string;filter:ConsoleFilter;snapshot:string;seal:string;offset:number;expires:number
  tasks:Map<string,string>;pages:Map<string,number>
  live?:ReturnType<typeof watchPage>;native:NativePage
}
const key=()=>randomBytes(16).toString("hex")
const valid=(s:unknown)=>typeof s==="string"&&/^[a-f0-9]{32}$/.test(s)
const exact=(obj:unknown,fields:string[])=>!!obj&&typeof obj==="object"&&!Array.isArray(obj)&&
  Object.keys(obj).length===fields.length&&fields.every(f=>Object.hasOwn(obj,f))
function check(condition:unknown,code="ERR_SCOPE_INVALID"):asserts condition {
  if(!condition)throw Error(code)
}
// An added daemon field must never silently expand the renderer's projection.
function fields<T extends object,K extends keyof T>(value:T,...names:K[]):Pick<T,K>{
  return Object.fromEntries(names.filter(k=>Object.hasOwn(value,k)).map(k=>[k,value[k]])) as Pick<T,K>
}
function validate(input:ConsoleQuery){
  check(exact(input,["space","filter","cursor"])&&valid(input.space)&&(input.cursor===null||valid(input.cursor)))
  const f=input.filter
  check(exact(f,["mode","group","query"])&&["all","work","coding"].includes(f.mode)&&
    ["all","active","attention","acceptance","ended"].includes(f.group)&&typeof f.query==="string"&&
    [...f.query].length<=48&&!/[\p{Cc}\p{Cf}]/u.test(f.query))
}

export function supportsConsole(capabilities:unknown){
  return Array.isArray(capabilities)&&capabilities.includes("agent_console_read_v1")
}

// One instance per bound window and daemon. Keep only the current page of
// short-lived references. Native keys and cursors stay in the main process.
export function consoleReader(send:Send,original:(ref:TaskRef)=>Promise<TaskDetail>,
    enabled=()=>false,notify:(snapshot:string,reset:boolean)=>void=()=>{},issue?:ReturnType<typeof dispatchController>["issue"]){
  let page:Binding|undefined
  // Page and row references rotate on every progress update. An outstanding
  // native confirmation belongs to the project until close, reset or switch.
  let scope:{space:string}|undefined
  let generation=0
  function close(){generation++;page?.live?.close();page=undefined;scope=undefined}
  async function watch(snapshot:string){
    if(!page?.live||page.snapshot!==snapshot)return false
    const binding=page
    try{return await page.live.start()&&page===binding}
    catch{if(page===binding){close();notify(snapshot,true)}return false}
  }
  function current(){
    check(page&&performance.now()<page.expires,"ERR_CONSOLE_STALE")
    page.live?.check()
    return page
  }
  async function read<T>(fn:(assertCurrent:()=>void)=>Promise<T>,followProgress=false):Promise<ConsoleResult<T>>{
    const request=++generation
    let timer:ReturnType<typeof setTimeout>|undefined
    const assertCurrent=()=>check(request===generation,"ERR_CONSOLE_STALE")
    try{
      // Timing out observation never closes the shared pipe or repeats the operation.
      const ok=await Promise.race([fn(assertCurrent),new Promise<never>((_,reject)=>{
        timer=setTimeout(()=>reject(Error("ERR_CONSOLE_TIMEOUT")),8000)
      })])
      assertCurrent()
      return {ok}
    }catch(e){
      const code=e instanceof Error?e.message:""
      // A progress frame can arrive between the same-page update and its
      // detail read. Reauthorize the current cursor via console.changes. A
      // reset, real expiry or stale original-task navigation still clears it.
      if(followProgress&&request===generation&&code==="ERR_CONSOLE_STALE"&&
        await page?.live?.progress()&&request===generation&&page&&performance.now()<page.expires)
        return {error:"changed",progress:true}
      if(request===generation)close()
      const error:ConsoleError=code==="ERR_CONSOLE_STALE"?"changed":code==="ERR_CONSOLE_TIMEOUT"?"timeout":
        code==="ERR_SCOPE_INVALID"||code==="ERR_INVALID_REQUEST"?"denied":"unavailable"
      return {error}
    }finally{clearTimeout(timer)}
  }
  function snapshot(input:ConsoleQuery){
    return read<ConsolePage>(async assertCurrent=>{
      validate(input)
      const {space,filter,cursor}=input
      if(scope?.space!==space)scope={space}
      let after=null
      let samePage:string[]|undefined
      if(cursor!==null){
        const prev=current()
        const offset=prev.pages.get(cursor)
        check(prev.space===space&&prev.filter.group===filter.group&&prev.filter.mode===filter.mode&&
          prev.filter.query===filter.query&&offset!==undefined)
        after={snapshot:prev.seal,offset}
        if(offset===prev.offset)samePage=Array.from(prev.tasks.values())
      }
      const previous=page
      let data:NativePage
      const incremental=samePage&&previous?.live?.dirty()?previous:undefined
      if(incremental){
        const patch=await incremental.live!.changes<Pick<NativePage,"rows"|"at"|"snapshot">>()
        assertCurrent()
        const rows=[...incremental.native.rows]
        for(const row of patch.rows){
          const index=rows.findIndex(r=>r.id===row.id)
          check(index>=0&&rows[index].group===row.group,"ERR_CONSOLE_STALE")
          rows[index]=row
        }
        data={...incremental.native,rows,at:patch.at,snapshot:patch.snapshot}
      }else{
        page?.live?.close()
        page=undefined
        data=await send<NativePage>({op:"console.snapshot",space,filter,cursor:after,...enabled()?{watch:true}:{}})
      }
      assertCurrent()
      check(/^[a-f0-9]{64}$/.test(data.snapshot)&&data.rows.length<=50&&data.offset===(after?.offset??0))
      // Retain selection by position only on the very same authorized page.
      // Rotate the references even then, so an old token never gains extra time.
      if(after&&!incremental)check(data.snapshot===after.snapshot,"ERR_CONSOLE_STALE")
      if(samePage)check(samePage.length===data.rows.length&&
        samePage.every((id,i)=>id===data.rows[i].id),"ERR_CONSOLE_STALE")
      const tasks=new Map<string,string>(),pages=new Map<string,number>()
      const rows=data.rows.map(row=>{
        const {id,latest}=row
        check(valid(id))
        const ref=key()
        tasks.set(ref,id)
        return {...fields(row,"title","created","mode","revision","attempt","state","outcome",
          "stage","group","invalidated","withdrawn","failure","done","total"),
          latest:latest?fields(latest,"name","state","ordinal"):null,ref}
      })
      const link=(offset:number)=>{const cursor=key();pages.set(cursor,offset);return cursor}
      const {offset,at}=data
      const counts=fields(data.counts,"all","attention","active","ended","acceptance")
      const snapshot=key()
      let live=incremental?.live
      if(!live&&data.watch&&enabled()){
        live=watchPage(send,data.watch,reset=>{
          if(!page||page.live!==live)return
          const token=page.snapshot
          if(reset)close()
          notify(token,reset)
        },data.at)
      }
      page={space,filter,snapshot,seal:data.snapshot,offset,expires:incremental?.expires??performance.now()+120000,tasks,pages,live,native:data}
      return {snapshot,at,counts,offset,rows,current:link(offset),live:!!live,
        next:data.more?link(offset+50):null,previous:offset?link(offset-50):null}
    })
  }
  function resolve(input:ConsoleTarget){
    check(exact(input,["snapshot","ref"])&&valid(input.snapshot)&&valid(input.ref))
    const binding=current()
    const id=binding.tasks.get(input.ref)
    check(id&&binding.snapshot===input.snapshot)
    const {space,filter,offset,seal}=binding
    return {id,space,filter,cursor:{snapshot:seal,offset},...binding.live?{anchor:binding.live.anchor}:{}}
  }
  function detail(input:ConsoleTarget){
    return read<ConsoleDetail>(async assertCurrent=>{
      const target=resolve(input)
      const value=await send<Omit<ConsoleDetail,"dispatch">&{dispatch?:NativeGate}>({op:"console.detail",...target})
      assertCurrent()
      current()
      const bound=scope
      check(bound?.space===target.space)
      return {
        dispatch:issue?.(value.dispatch,target.space,target.id,()=>scope===bound),
        decision:value.decision,policy:value.policy,
        usage:fields(value.usage,"attempts","limit","reserved","modelLimit","requests","actions"),
        steps:value.steps.map(s=>fields(s,"ordinal","name","state","dependency","model","version","verifiedOutput")),
        evidence:value.evidence.map(e=>fields(e,"kind","version","attempt","digest","usable","complete")),
      }
    },true)
  }
  // Navigation uses the existing task reader. Revalidate the complete snapshot
  // before handing the original detail to the task-records view.
  function openTask(input:ConsoleTarget){
    return read(async assertCurrent=>{
      const target=resolve(input)
      const task=await original({space:target.space,id:target.id})
      assertCurrent()
      await send({op:"console.detail",...target})
      assertCurrent()
      current()
      return task
    })
  }
  return {snapshot,detail,openTask,watch,close}
}
