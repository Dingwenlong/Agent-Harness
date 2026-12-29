import {createHash,randomBytes} from "node:crypto"
import {learningPending,type LearningJournal} from "../security/learningPending"
import type {LearningItem,LearningPreview} from "../../shared/learning"
import type {botHost} from "./botHost"

type Fields=Record<string,unknown>
type Rpc=<T>(cmd:unknown)=>Promise<T>
type Space=string|null
type Selection={scope:string;kind:LearningItem["kind"]|"preview";target:string;revision:number;until:number;proof?:string}
type Current=()=>boolean
const hex=(s:unknown,n=32):s is string=>typeof s==="string"&&s.length===n&&/^[a-f0-9]+$/.test(s)
const revision=(v:unknown,min=1):v is number=>typeof v==="number"&&Number.isSafeInteger(v)&&v>=min
const proof=(v:Fields)=>createHash("sha256").update(JSON.stringify(v)).digest("hex")
const text=(s:unknown,max:number):s is string=>typeof s==="string"&&s.length<=max*2&&[...s].length<=max&&
  !/[\x00-\x08\x0b-\x1f\x7f-\x9f]/.test(s)
function check(condition:unknown):asserts condition{if(!condition)throw Error("ERR_LEARNING_CHANGED")}

export function learningHost(send:Rpc,features:string[],actions:string[],journal:LearningJournal,
  requested:boolean,bots?:ReturnType<typeof botHost>){
  const has=(...keys:string[])=>keys.every(k=>actions.includes(k))
  const receipts=features.includes("learning_maintenance_v1")&&has("learning.status","operation.get")
  const maintenance=receipts&&has("memory.list","memory.revoke","learning.withdraw")
  const enabled=requested&&maintenance&&has("learning.preview","memory.correct","learning.propose")&&
    ["memory_read_v1","memory_decision_v1","learning_read_v1","learning_decision_v1"].every(k=>features.includes(k))
  const pending=learningPending(journal,send)
  const refs=new Map<string,Selection>()
  let generation=0,view=0
  function clearView(){
    view++
    refs.clear()
  }
  function clear(){
    generation++
    clearView()
  }
  function issue(selection:Omit<Selection,"until">){
    const now=performance.now()
    for(const [key,r] of refs){
      if(now>=r.until)refs.delete(key)
      else if(selection.scope===r.scope&&selection.kind===r.kind&&selection.target===r.target&&
        selection.revision===r.revision&&selection.proof===r.proof)return key
    }
    check(refs.size<4096)
    const key=randomBytes(16).toString("hex")
    refs.set(key,{...selection,until:now+120_000})
    return key
  }
  async function invoke(write:boolean,space:Space,input:Fields,live:Current){
    check(maintenance&&live()&&(space===null||hex(space))&&input&&typeof input==="object"&&!Array.isArray(input))
    const {action,domain,session,bot_id}=input
    check(typeof action==="string"&&has(action)&&(domain==="personal"||domain==="project"||domain==="session"||domain==="bot"))
    check((domain==="personal")===(space===null)&&(space!==null||action.startsWith("memory.")))
    const route:Fields={domain}
    if(domain==="session"){
      check(hex(session))
      route.session=session
    }else if(domain==="bot"){
      check(space&&bots?.available.enabled)
      route.bot_id=bots.learningBot(space,bot_id)
    }
    // A newly issued Bot token, even for the same persistent identity,
    // must not revive a target from an earlier binding or presentation.
    const botEpoch=domain==="bot"?bots?.learningGeneration():undefined
    const scope=JSON.stringify([space,route,botEpoch,bot_id]),epoch=generation,display=view
    const bound=()=>epoch===generation&&live()&&(domain!=="bot"||botEpoch===bots?.learningGeneration())
    let until=Infinity
    const current=()=>{
      if(!bound()||view!==display||performance.now()>=until)return false
      if(domain!=="bot")return true
      try{return !!space&&bots?.learningBot(space,bot_id)===route.bot_id}catch{return false}
    }
    const request:Fields={...route,action}
    const exact=(...extra:string[])=>{
      const allowed=["action",...Object.keys(route),...extra]
      check(Object.keys(input).every(k=>allowed.includes(k)))
    }
    function take(key:unknown,kind:Selection["kind"],expected:unknown){
      check(hex(key))
      const r=refs.get(key)
      check(r&&r.scope===scope&&r.kind===kind&&r.revision===expected&&performance.now()<r.until)
      until=Math.min(until,r.until)
      return r
    }
    async function read(query:Fields){
      const row=await send<Fields>({op:"bot.read",...(space!==null&&{space}),request:query}).catch(error=>{
        if(current())clear()
        throw error
      })
      check(current()&&row&&typeof row==="object")
      return row
    }
    if(!write){
      if(action==="memory.list"){
        exact()
        const {items}=await read(request)
        check(Array.isArray(items)&&items.length<=64)
        return {items:items.map((r:Fields):LearningItem=>{
          const {target,revision:rev,kind,content,usage}=r
          check(hex(target,64)&&revision(rev)&&(kind==="memory"||kind==="attribution")&&
            (usage==="detail"||usage==="note")&&text(content,512))
          return {target:issue({scope,kind,target,revision:rev}),revision:rev,kind,usage,content:enabled?content:""}
        })}
      }
      exact("task")
      check(enabled&&action==="learning.preview"&&hex(input.task))
      const row=await read({...request,task:input.task})
      const {title,count,kind,expected}=row
      check(row.root===input.task&&hex(row.target,64)&&text(title,80)&&revision(count)&&
        (kind==="task"||kind==="method")&&revision(expected,0))
      const preview=issue({scope,kind:"preview",target:input.task,revision:expected,proof:proof(row)})
      return {preview,title,count,kind,expected} satisfies LearningPreview
    }
    const {expected,content,usage,source,source_rev}=input
    check(revision(expected,0))
    request.expected=expected
    if(action==="learning.propose"){
      exact("preview","expected")
      check(enabled)
      const old=take(input.preview,"preview",expected)
      // A replacement proof, even for the same task and revision, needs a new review.
      const row=await read({...route,action:"learning.preview",task:old.target})
      check(take(input.preview,"preview",expected).proof===proof(row))
      request.task=old.target
    }else if(action==="memory.correct"){
      exact("expected","content","usage","target","source","source_rev")
      check(enabled&&text(content,512)&&content.trim()&&(usage===undefined||usage==="note"||usage==="detail"))
      request.content=content
      if(expected>0)request.target=take(input.target,"memory",expected).target
      else check(!Object.hasOwn(input,"target"))
      if(Object.hasOwn(input,"source")||Object.hasOwn(input,"source_rev")){
        check(revision(source_rev))
        request.source=take(source,"attribution",source_rev).target
        request.source_rev=source_rev
      }
      if(usage==="detail")check(request.source&&(domain==="project"||domain==="session"))
      if(usage)request.usage=usage
    }else{
      exact("target","expected")
      check(action==="memory.revoke"||action==="learning.withdraw")
      request.target=take(input.target,action==="memory.revoke"?"memory":"attribution",expected).target
    }
    const {status,revision:rev}=await pending.submit(space,request,current,bound)
    clear()
    return {status,revision:rev}
  }
  async function recover(space:Space,live:Current,confirm:Parameters<typeof pending.recover>[2]){
    check(receipts&&live()&&(space===null||hex(space)))
    const epoch=generation,display=view
    const status=await pending.recover(space,()=>epoch===generation&&view===display&&live(),confirm)
    if(status==="accepted"||status==="cleared")clear()
    return status
  }
  return {invoke,recover,clear,clearView,available:{enabled,maintenance,bots:!!bots?.available.enabled,
    ...receipts&&!maintenance&&{lookupOnly:true}}}
}
