import {createHash} from "node:crypto"
import {setTimeout as delay} from "node:timers/promises"
import {localLabels, projectTools, type LoopProgress, type PlanRow, type ProjectTool,
  type TaskDetail, type ToolFact} from "../projectTasks"

type Challenge={goal:string; action:string; account:string; model:string; maxCalls:number; seconds:number}
export type ConfirmLoop=(details:Challenge)=>Promise<number>
type Rpc=(method:string,params?:object)=>Promise<any>
export type LoopChannel=(confirm:ConfirmLoop,signal:AbortSignal,
  execute:(rpc:Rpc)=>Promise<TaskDetail|null>)=>Promise<TaskDetail|null>
type Send=<T>(cmd:unknown)=>Promise<T>
type Source={name:string;text:string}
type Choice=ProjectTool|"finish"|"stop"
type Menu={allowed:Choice[];facts:ToolFact[]}
const hash=(s:string)=>createHash("sha256").update(s).digest("hex")
const tool=(s:unknown):s is ProjectTool=>typeof s==="string"&&Object.hasOwn(projectTools,s)
const count=(x:number)=>Number.isSafeInteger(x)&&x>=0&&x<=1_048_576
function ensure(ok:unknown):asserts ok {
  if(!ok)throw Error("ERR_LOOP_INVALID")
}

// This is the entire egress projection, even if the local daemon adds fields
// to a tool result. No filenames, hashes, free text or user-supplied arguments.
function menu(value:Menu,prior:ToolFact[],last?:ProjectTool):Menu{
  ensure(Array.isArray(value.allowed)&&value.allowed.includes("stop")&&value.allowed.length<=7&&
    value.allowed.every(a=>tool(a)||a==="stop"||a==="finish")&&new Set(value.allowed).size===value.allowed.length)
  ensure(Array.isArray(value.facts)&&value.facts.length===prior.length+(last?1:0))
  const facts=value.facts.map(({action,count:n,extra},i)=>{
    const old=prior[i]
    ensure(tool(action)&&count(n)&&count(extra)&&(old?
      old.action===action&&old.count===n&&old.extra===extra:action===last))
    return {action,count:n,extra}
  })
  ensure(new Set(facts.map(f=>f.action)).size===facts.length)
  return {allowed:[...value.allowed],facts}
}

export class ProjectLoop {
  private readonly abort=new AbortController()
  private view:LoopProgress={stage:"authorizing",facts:[]}
  constructor(readonly id:string,readonly space:string){}
  private editing=false
  status(){return this.editing&&!this.abort.signal.aborted?{...this.view,stage:"paused" as const}:this.view}
  hold(paused:boolean){
    if(this.abort.signal.aborted||this.view.stage==="saving"||this.view.stage==="authorizing")return false
    this.editing=paused
    return true
  }
  stop(reason="ERR_LOOP_STOPPED"){
    if(this.view.stage==="saving"||this.abort.signal.aborted)return false
    this.view={...this.view,stage:"stopping"}
    this.abort.abort(reason)
    return true
  }

  async run(plan:PlanRow,sources:Source[],channel:LoopChannel,send:Send,
    confirm:(summary:string)=>Promise<boolean>,foreground:()=>boolean,claimed:()=>void){
    const ref={id:this.id,space:this.space}
    const signal=this.abort.signal
    let approved=false,asked=false,started=false,done=false,declined=false
    let until=0,timer:ReturnType<typeof setTimeout>|undefined
    const check=()=>{
      if(approved&&performance.now()>=until)this.stop("ERR_LOOP_TIMEOUT")
      if(signal.aborted)throw Error(signal.reason)
    }
    // No new request or local action while this workspace is in the background.
    const resume=async()=>{
      check()
      const current=this.view
      while(this.editing||!foreground()){
        this.view={...current,stage:"paused"}
        await delay(200)
        check()
      }
      this.view=current
    }
    const authorize:ConfirmLoop=async d=>{
      if(asked||!foreground()||signal.aborted)return 0
      asked=true
      ensure(d.goal===plan.goal&&d.action===plan.action&&d.maxCalls===6&&d.seconds===600&&
        typeof d.account==="string"&&d.account&&typeof d.model==="string"&&d.model)
      const names=sources.map((s,i)=>(i+1)+". "+s.name.replace(/[\p{Cc}\p{Cf}\u2028\u2029]/gu,"�")+" · "+hash(s.text).slice(0,12))
      const summary=[
        d.account+" · "+d.model+" · ChatGPT 套餐",
        "仅本次，最多追加 6 次请求，限时 10 分钟。每轮发送原目标、任务类型、固定指令和可选操作，以及已完成步骤的名称和统计值（份数、重复数、行数、字数、覆盖数）。会消耗套餐额度。",
        "本机可核对输入、统计规模、按相同正文分组、生成并核验成果。不会发送文件名、路径、文件正文或成果原文，不会修改原件或代你验收。开始后如中断，此计划将停止且不能重跑。",
        "个人项目 · "+localLabels[plan.action]+" · "+plan.title,
        "原目标\n"+plan.goal,
        names.join("\n"),
        "计划 SHA-256  "+plan.hash,
      ].filter(Boolean).join("\n\n")
      if(!await confirm(summary)||signal.aborted)return 0
      approved=true
      until=performance.now()+600_000
      timer=setTimeout(()=>this.stop("ERR_LOOP_TIMEOUT"),600_000)
      return 1
    }
    try{
      const permit=()=>send<string>({op:"plan.permission"})
      const initialPermit=await permit()
      ensure(typeof initialPermit==="string"&&/^[0-9a-f]{64}$/.test(initialPermit))
      const source=await send<{origin:string;hash:string}>({op:"loop.source",...ref})
      ensure(source.hash===plan.hash&&/^[0-9a-f]{64}$/.test(source.origin))
      check()
      return await channel(authorize,signal,async rpc=>{
        check()
        const grant=await rpc("text.loop_open",{origin:source.origin,hash:source.hash})
        ensure(grant?.ready===true&&approved)
        await resume()
        ensure(await permit()===initialPermit)
        check()
        const initial=await send<Menu>({op:"loop.start",...ref,sources})
        started=true
        claimed()
        let current=menu(initial,[])
        for(let step=1;step<=6;step++){
          await resume()
          this.view={stage:"planning",facts:current.facts}
          await send({op:"loop.mark",...ref,stage:"request",step})
          // A pause after journalling may outlive the original policy.
          while(this.editing||!foreground()){
            await resume()
            ensure(await permit()===initialPermit)
          }
          check()
          const call=await rpc("text.loop_step",current)
          ensure(call?.status==="running"&&/^[0-9a-f]{32}$/.test(call.id))
          let result
          try{
            do{
              check()
              result=await rpc("text.loop_result")
              if(result?.status==="running")await delay(220)
            }while(result?.status==="running")
          }finally{
            if(signal.aborted)await rpc("text.stop",{id:call.id}).catch(()=>{})
          }
          await resume()
          if(result?.status==="failed"){
            await send({op:"loop.mark",...ref,stage:"failed",step})
            throw result.error||"ERR_LOOP_MODEL"
          }
          const action:Choice=result?.action
          ensure(result?.status==="done"&&current.allowed.includes(action))
          await send({op:"loop.mark",...ref,stage:"completed",step})
          await resume()
          if(action==="stop"){declined=true;return null}
          if(action==="finish"){
            ensure(current.facts.at(-1)?.action==="verify")
            this.view={stage:"saving",facts:current.facts}
            const {task}=await send<{task:TaskDetail}>({op:"loop.step",...ref,action})
            ensure(task.id===plan.id&&task.space===plan.space&&task.plan?.hash===plan.hash&&
              task.outcome==="pending"&&hash(task.output)===task.hash)
            done=true
            return task
          }
          this.view={stage:"executing",facts:current.facts,tool:action}
          const next=await send<Menu>({op:"loop.step",...ref,action})
          check()
          current=menu(next,current.facts,action)
          this.view={stage:"planning",facts:current.facts}
        }
        throw Error("ERR_LOOP_TIMEOUT")
      })
    }catch(error){
      if(signal.aborted){
        if(signal.reason==="ERR_LOOP_STOPPED")return null
        throw Error(signal.reason)
      }
      if(!approved&&error==="ERR_PLAN_CANCELLED")return null
      if(error instanceof Error)throw error
      if(error==="ERR_PLAN_LIMIT")throw Error(error)
      throw Error(started?"ERR_LOOP_MODEL":"ERR_LOOP_ACCOUNT")
    }finally{
      clearTimeout(timer)
      if(started&&!done){
        // A lost finish reply must be reconciled by a read, never a new step.
        if(this.view.stage!=="saving"){
          const reason=declined?"declined":signal.reason==="ERR_LOOP_STOPPED"?undefined:"failed"
          await send({op:"loop.step",...ref,action:"stop",reason}).catch(()=>{})
        }
      }
    }
  }
}
