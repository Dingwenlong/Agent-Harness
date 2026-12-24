import {randomBytes} from "node:crypto"
import type {DispatchAction} from "../../shared/agentConsole"
import type {Send} from "./consoleWatch"

export type NativeGate={
  action:"hold"|"release"; run_id:string; expected_revision:number; expected_gate_revision:number; guard:string
}
type Intent={space:string;id:string;gate:NativeGate;until:number;current:()=>boolean}
type Decision={decided:number;held:boolean;gate_revision:number;state:string}
const key=()=>randomBytes(16).toString("hex")
const hex=(v:unknown)=>typeof v==="string"&&/^[a-f0-9]{64}$/.test(v)
const positive=(v:number)=>Number.isSafeInteger(v)&&v>0
const stale=()=>Error("ERR_APPROVAL_STALE")

// Only this window can resolve an issued action. No native identities, run
// keys, revisions, permission epochs or operation keys come from the renderer.
export function dispatchController(send:Send,enabled:()=>boolean,
  confirm:(title:string,message:string,detail:string,action:string)=>Promise<boolean>){
  const pending=new Map<string,Intent>()
  const busy=new Set<string>()
  let epoch=0
  function clear(){pending.clear();epoch++}
  function issue(gate:NativeGate|null|undefined,space:string,id:string,current:()=>boolean):DispatchAction|undefined {
    if(!enabled()||!gate)return
    if(!hex(gate.run_id)||!hex(gate.guard)||!positive(gate.expected_revision)||!positive(gate.expected_gate_revision)||
        !["hold","release"].includes(gate.action))throw stale()
    const now=performance.now()
    for(const [token,prior] of pending)if(prior.until<=now||!prior.current())pending.delete(token)
    if(pending.size>=128)pending.delete(pending.keys().next().value!)
    const token=key()
    pending.set(token,{space,id,gate,until:now+120000,current})
    return {token,action:gate.action}
  }
  async function timed<T>(command:object){
    let timer:ReturnType<typeof setTimeout>|undefined
    try{return await Promise.race([send<T>(command),new Promise<never>((_,reject)=>{
      timer=setTimeout(()=>reject(Error("ERR_DISPATCH_UNKNOWN")),8000)
    })])}finally{clearTimeout(timer)}
  }
  async function act(token:unknown){
    if(typeof token!=="string"||!enabled())throw stale()
    const intent=pending.get(token)
    pending.delete(token)
    if(!intent||!intent.current()||performance.now()>=intent.until)throw stale()
    const {gate,id,space}=intent
    const version=epoch,hold=gate.action==="hold"
    if(busy.has(gate.run_id))throw stale()
    busy.add(gate.run_id)
    try{
      const title=hold?"暂停执行":"继续执行"
      const current=await timed<{dispatch:NativeGate|null;title:string}>({op:"dispatch.inspect",space,id})
      const live=()=>version===epoch&&enabled()&&performance.now()<intent.until
      const fresh=current.dispatch
      if(!live()||!intent.current()||!fresh||fresh.guard!==gate.guard||fresh.action!==gate.action||
        fresh.run_id!==gate.run_id||fresh.expected_gate_revision!==gate.expected_gate_revision||
        fresh.expected_revision!==gate.expected_revision||typeof current.title!=="string")throw stale()
      if(!await confirm(title,current.title,hold?
        "暂停后不再开始新步骤。已发出的请求仍可返回结果并计入用量，原授权时限继续计算。":
        "仅恢复本次执行的派发资格。排队任务仍需按原流程启动，已完成的步骤不会重跑。",title))return false
      if(!live()||!intent.current())throw stale()
      const input={space_id:space,task_id:id,run_id:gate.run_id,expected_revision:gate.expected_revision,
        expected_gate_revision:gate.expected_gate_revision,guard:gate.guard,operation_id:key()}
      let result:Decision|null
      try{result=await timed<Decision>({op:"dispatch."+gate.action,input})}
      catch(error){
        // Never retry a write. Read the original decision only, even after a timeout.
        if(!enabled()||version!==epoch)throw Error("ERR_DISPATCH_UNKNOWN")
        result=await timed<Decision|null>({op:"dispatch.receipt",hold,input}).catch(()=>null)
        if(!result)throw error
      }
      if(!result||result.decided!==gate.expected_gate_revision+1||result.gate_revision!==result.decided||
          result.held!==hold||!enabled()||version!==epoch)throw Error("ERR_DISPATCH_UNKNOWN")
      return true
    }finally{busy.delete(gate.run_id)}
  }
  return {issue,act,clear}
}
