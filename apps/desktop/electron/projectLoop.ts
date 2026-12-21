import {createHash} from "node:crypto"
import {localLabels,type LoopProgress,type PlanRow,type TaskDetail} from "../projectTasks"
import type {ProjectScope} from "./projectCopy"

type Challenge={goal:string;action:string;account:string;model:string;maxCalls:number;seconds:number}
export type ConfirmLoop=(details:Challenge)=>Promise<number>
type Rpc=(method:string,params?:object)=>Promise<any>
export type LoopChannel=(confirm:ConfirmLoop,signal:AbortSignal,
  execute:(rpc:Rpc)=>Promise<TaskDetail|null>,scope:ProjectScope)=>Promise<TaskDetail|null>
type Send=<T>(cmd:unknown)=>Promise<T>
type Source={name:string;text:string}
const hash=(s:string)=>createHash("sha256").update(s).digest("hex")
function ensure(ok:unknown):asserts ok {
  if(!ok)throw Error("ERR_LOOP_INVALID")
}

// The trusted host discloses a single frozen request. It never receives a
// model decision, composes feedback, advances a step, or retries a lost reply.
export class ProjectLoop {
  private readonly abort=new AbortController()
  private approved=false
  constructor(readonly id:string,readonly space:string,private send:Send){}
  authorized(){return this.approved}
  stopped(){return this.abort.signal.aborted}
  progress():Promise<LoopProgress|null>{
    if(!this.approved)return Promise.resolve({stage:this.stopped()?"stopping":"authorizing",facts:[]})
    return this.send({op:"agent.progress",space:this.space,id:this.id})
  }
  async hold(paused:boolean):Promise<boolean>{
    return this.approved&&!this.stopped()&&this.send({op:"agent.hold",space:this.space,id:this.id,paused})
  }
  async stop():Promise<boolean>{
    if(this.stopped())return false
    if(this.approved&&!await this.send<boolean>({op:"agent.stop",space:this.space,id:this.id}))return false
    this.abort.abort()
    return true
  }

  async run(plan:PlanRow,sources:Source[],channel:LoopChannel,
    confirm:(summary:string)=>Promise<boolean>,foreground:()=>boolean,claimed:()=>void){
    const {id,space,session,hash:digest}=plan
    ensure(this.id===id&&this.space===space&&/^[a-f0-9]{32}$/.test(session))
    const signal=this.abort.signal
    let asked=false
    const authorize:ConfirmLoop=async d=>{
      if(asked||!foreground()||signal.aborted)return 0
      asked=true
      ensure(d.goal===plan.goal&&d.action===plan.action&&d.maxCalls===6&&d.seconds===600&&
        typeof d.account==="string"&&d.account&&typeof d.model==="string"&&d.model)
      const names=sources.map((s,i)=>(i+1)+". "+s.name.replace(/[\p{Cc}\p{Cf}\u2028\u2029]/gu,"�")+" · "+hash(s.text).slice(0,12))
      const summary=[
        d.account+" · "+d.model+" · ChatGPT 套餐",
        "仅本次，最多追加 6 次请求，限时 10 分钟。每轮发送原目标、任务类型、固定指令和可选操作，以及已完成步骤的名称和统计值（份数、重复数、行数、字数、覆盖数）。会消耗套餐额度。",
        "本机可核对输入、统计规模、按相同正文分组、生成并核验成果。不会发送文件名、路径、文件正文或成果原文，不会修改原件或代你验收。关闭窗口后仍会在后台继续，可从托盘重新打开。退出应用会中断任务，不能自动重跑。",
        "会话 "+session.slice(0,8)+" · "+localLabels[plan.action]+" · "+plan.title,
        "原目标\n"+plan.goal,names.join("\n"),"计划 SHA-256  "+digest,
      ].filter(Boolean).join("\n\n")
      if(!await confirm(summary)||signal.aborted||!foreground())return 0
      this.approved=true
      claimed()
      return 1
    }
    try{
      return await channel(authorize,signal,async rpc=>{
        if(signal.aborted)return null
        const task=await rpc("text.loop_run",{space,session,id,hash:digest,sources})
        if(task===null)return null
        ensure(this.approved&&task?.id===id&&task.space===space&&task.session===session&&
          task.plan?.hash===digest&&task.outcome==="pending"&&typeof task.output==="string"&&hash(task.output)===task.hash)
        return task
      },{space,session})
    }catch(error){
      if(error==="ERR_PLAN_CANCELLED")return null
      if(error instanceof Error)throw error
      if(["ERR_PLAN_LIMIT","ERR_LOOP_TIMEOUT","ERR_LOOP_INVALID","ERR_PROJECT_RULE","ERR_LOOP_MODEL"].includes(String(error)))
        throw Error(String(error))
      throw Error(this.approved?"ERR_LOOP_MODEL":"ERR_LOOP_ACCOUNT")
    }
  }
}
