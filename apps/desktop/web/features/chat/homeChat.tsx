import React,{useEffect,useRef,useState} from "react"
import {Check,Square} from "lucide-react"
import {chatError,chatKind,kindLabel,teamGoal,emptyTeam,type ChatDelivery,type ChatReply,type ChatResult,type CommittedTurn,type HistoryOptions} from "../../../shared/homeChat"
import {text as tr} from "../../../shared/uiLocale"
import {ContextLine} from "./messageContext"
import {CriteriaFields,LocalChecks,emptyCriteria,invalidLength,type Criteria} from "../../components/localChecks"
import type {PlanModels} from "../../../shared/desktop"
import {projectGoal,projectInput} from "../../../shared/projectPlan"
import {useBotActivity} from "../bots/botRail"
import {modelWork} from "../bots/botStatus"
import "./homeChat.css"

const api=window.harness
const delay=(ms:number)=>new Promise<void>(done=>setTimeout(done,ms))
type Pending={body:string;partial?:string;step?:number;stopping?:boolean}
type Receipt={key:string;ticket:string;reply:ChatReply;saved?:boolean;criteria?:Criteria}
type Prepared={key:string;delivery?:ChatDelivery;error?:string}

export function useHomeChat(space:string,session:string,plan:PlanModels|undefined,enabled:boolean,body:string,generation=0){
  const [prepared,prepare]=useState<Prepared>()
  const [nonce,reload]=useState(0)
  const [choices,choose]=useState<HistoryOptions>({})
  const openPicker=useRef<()=>void>(null)
  const [historyKey,allow]=useState("")
  const [receipt,record]=useState<Receipt>()
  const [pending,show]=useState<Pending>()
  const [criteria,setCriteria]=useState(emptyCriteria)
  const [extra,setExtra]=useState(emptyTeam)
  const [expanded,expand]=useState(false)
  const kind=chatKind(body)
  const fields=kind==="team"&&Object.values(extra).some(Boolean)?extra:undefined
  const invalid=inputError(body)||(fields&&!expanded?"展开核对附加内容后再发送。":
    fields&&!teamGoal(body,fields)?"请核对附加要求、源码和用例。":
    kind!=="team"&&invalidLength(criteria)?"请核对本机验收字数。":undefined)
  const clear=()=>{setCriteria(emptyCriteria);setExtra(emptyTeam);expand(false)}
  useEffect(clear,[space,session,kind])
  const cancel=useRef(false)
  const model=plan?.selected?.slug,config=plan?.config_revision
  const identity=JSON.stringify([space,session,model,config])
  useEffect(()=>{choose({})},[space,session,model,config])
  const key=enabled&&model&&config&&!pending?JSON.stringify([space,session,model,config,nonce,generation,body,choices]):undefined
  useEffect(()=>{
    prepare(undefined)
    if(!key||!model||!config)return
    let active=true
    let expires:ReturnType<typeof setTimeout>|undefined
    // A just-created local session can still be flushing its initial draft.
    async function open(){
      if(body)await delay(130)
      for(let attempt=0;active;attempt++){
        const response:ChatResult=await api.homeChat({action:"prepare",space,session,model:model!,config:config!,body,options:choices})
          .catch(()=>({error:"ERR_SERVICE_CLOSED"}))
        if(!active)return
        if(attempt<5&&["ERR_PLAN_BUSY","ERR_SCOPE_INVALID","ERR_APPROVAL_STALE"].includes(response.error??"")){
          await delay(140)
          continue
        }
        prepare({key:key!,...response})
        if(response.delivery?.history)allow(identity)
        if(response.delivery?.history)expires=setTimeout(()=>reload(n=>n+1),110_000)
        return
      }
    }
    void open()
    return ()=>{active=false;clearTimeout(expires)}
  },[key])
  useEffect(()=>api.projects.console.onDisconnect(()=>{prepare(undefined);allow("");reload(n=>n+1)}),[])
  useEffect(()=>{record(undefined)},[space,session])
  const refresh=()=>reload(n=>n+1)
  const ready=prepared?.key===key?prepared:undefined
  useEffect(()=>{
    if(!ready?.delivery?.history)return
    // A foreground return may follow a change in another client. A native
    // permission window performs its own status re-read on completion.
    const focus=()=>{if(!document.querySelector(".ctx-reader"))refresh()}
    window.addEventListener("focus",focus)
    return ()=>window.removeEventListener("focus",focus)
  },[ready?.delivery?.ticket])
  async function execute(ticket:string,body:string,submit:()=>Promise<ChatResult>,save:(response:string,committed?:CommittedTurn)=>Promise<string>){
    cancel.current=false
    show({body})
    try{
      let state=await submit()
      if(state.error)throw Error(chatError(state.error))
      record(undefined)
      let stopped=false
      while(state.running){
        show({body,partial:state.partial,step:state.step,stopping:cancel.current})
        await delay(320)
        const stop:boolean=cancel.current&&!stopped
        const result=await api.homeChat({action:stop?"stop":"poll",ticket})
        if(result.error==="ERR_PLAN_BUSY")continue
        state=result
        if(state.error)throw Error(chatError(state.error))
        stopped||=stop
      }
      if(!state.result)throw Error(chatError("ERR_SERVICE_CLOSED"))
      if(state.unbound)throw Error(state.result.status==="completed"?tr("ctx.unbound"):state.result.body)
      const reply=state.result
      const key=await save(reply.body,state.committed)
      choose({})
      record({key,ticket,reply,criteria:kind==="team"?undefined:criteria})
      clear()
    }finally{
      show(undefined)
      refresh()
    }
  }
  async function decide(action:"save"|"review",accept:boolean){
    if(!receipt)return
    const ticket=receipt.ticket
    const result=await api.homeChat(action==="review"?{action,ticket,accept}:{action,ticket})
    if(result.error)throw Error(chatError(result.error))
    if(result.result)record({...receipt,reply:result.result})
    if(result.asset!==undefined||result.projectPlan)record({...receipt,saved:true})
    return result
  }
  function stop(){cancel.current=true;show(old=>old&&{...old,stopping:true})}
  // Preparing the next message and reviewing this reply share one host channel.
  // A failed preparation is settled too. Keep the previous receipt actionable.
  const history=ready?.delivery?.history
  const context={space,session,blank:!generation,choices,choose,delivery:ready?.delivery,refresh,openPicker,available:enabled&&historyKey===identity}
  return {ready,preparing:!!key&&!ready,refresh,execute,receipt,pending,decide,stop,fields,context,
    invalid:invalid||history?.error||history?.pending,
    options:{kind,extra,setExtra,criteria,setCriteria,invalid,expanded,expand,context}}
}

function inputError(body:string){
  const kind=chatKind(body)
  if(kind==="plan"&&body&&!projectGoal(projectInput(body)))return "规划目标限 500 字，请精简或改为普通提问。"
  if(new TextEncoder().encode(body).length>(kind==="team"?4000:16384))
    return kind==="team"?"协作目标超过 4,000 字节，请精简后发送。":"输入超过 16,384 字节，请精简后发送。"
}

export function ChatHint({body,ready,problem,rules,retry,options}:{body:string;ready?:Prepared;problem?:string;rules:()=>void;retry:()=>void;options:ReturnType<typeof useHomeChat>["options"]}){
  const {kind,extra,setExtra,criteria,setCriteria,invalid,expanded,expand}=options
  const hasExtra=kind==="team"&&Object.values(extra).some(Boolean)
  const error=problem||(ready?.error&&chatError(ready.error))
  const delivery=ready?.delivery
  if(!body&&!error)return null
  return <div className="home-chat-hint">
    <ContextLine context={options.context} issue={ready?.error}/>
    {error?<span role="alert">{error} {ready?.error==="ERR_PROJECT_RULE"?
      <button onClick={rules}>项目规则</button>:ready?.error&&<button onClick={retry}>重新核对</button>}</span>:
      !delivery?<span>正在核对项目与模型…</span>:
      <details open={expanded} onToggle={e=>expand(e.currentTarget.open)}>
        <summary>自动 · {kindLabel[kind]}　{!delivery.granted?"发送即授权当前项目与会话。":""}
          {kind==="team"&&"双模型将连续生成和复核，可随时停止。"}
          {hasExtra&&"本次含附加内容。"}</summary>
        <div>{delivery.name} · {delivery.session} · ChatGPT 套餐。用量由 ChatGPT 管理。{delivery.history?.items.length?"附件和画布留在本机。":"历史、附件和画布留在本机。"}</div>
        {kind==="text"?<div>本次输入会和以下指令一起发送给 OpenAI。{"\n"}{delivery.instructions}</div>:kind==="plan"?
          <details><summary>核对规划指令 · 本机执行另需授权</summary><div>{projectInput(body)}</div></details>:
          <>
            <div>由 Astra 规划和复核，Sol 生成候选。后续请求会使用本次目标、标准、候选及本轮核验信息，最终由你验收。</div>
            <fieldset className="home-team-fields">
              <legend>可选 · 下列内容随本轮协作发送</legend>
              {hasExtra&&<button onClick={()=>setExtra(emptyTeam)}>清空附加内容</button>}
              <label>必含文字<input maxLength={400} value={extra.required} onChange={e=>setExtra({...extra,required:e.target.value})}/></label>
              <label>原始源码<textarea rows={2} maxLength={4000} spellCheck={false} value={extra.source}
                onChange={e=>setExtra({...extra,source:e.target.value})} placeholder="仅粘贴允许外发的 TypeScript 示例"/></label>
              <label>函数用例（JSON）<textarea rows={2} maxLength={8192} spellCheck={false} value={extra.examples}
                onChange={e=>setExtra({...extra,examples:e.target.value})} placeholder="与源码一起填写 1 至 4 组用例，本机隔离核验"/></label>
            </fieldset>
          </>}
        {kind!=="team"&&<CriteriaFields criteria={criteria} setCriteria={setCriteria}/>}
      </details>}
    {!error&&invalid&&<span role="alert">{invalid}</span>}
  </div>
}

export function ChatProgress({active,space,stop}:{active:Pending;space:string;stop:()=>void}){
  const kind=chatKind(active.body)
  const note=active.stopping?"正在停止…":kind==="plan"?"正在规划…":kind==="team"?
    active.step?"正在协作 · 第 "+active.step+" 步":"正在生成并复核…":"正在生成回答…"
  const observation=React.useMemo(()=>({space,rows:[modelWork({id:"home-chat",status:"running",outcome:"pending"},
    kind==="team"?0:kind==="plan"?1:2,"ChatGPT · "+kindLabel[kind],note)]}),[space,kind,note])
  useBotActivity(observation)
  return <div className="home-chat-progress">
    {active.partial&&<p className="chat-reply-note">{active.partial}</p>}
    <div className="row"><small role="status">{note}</small>
      <button disabled={active.stopping} onClick={stop}><Square size={12}/>停止生成</button></div>
  </div>
}

export function ChatReceipt({entry,act,busy}:{entry:Receipt;act:(action:"review"|"save",accept?:boolean)=>void;busy:boolean}){
  const {reply,saved}=entry
  return <div className="home-chat-receipt">
    <small>{kindLabel[reply.kind]} · {reply.model} · {reply.total===undefined?"用量待核对":reply.total+" Token"}</small>
    {entry.criteria&&reply.status==="completed"&&<LocalChecks criteria={entry.criteria} answer={reply.body}/>}
    {reply.steps&&<details><summary>协作记录 · {reply.steps.length} 步</summary>
      {reply.steps.map(s=><div key={s.step}>{s.step} · {s.step===1?"规划":s.step%2?"复核":"执行"} · {s.model} · {s.status==="completed"?"已完成":"未完成"}</div>)}</details>}
    {reply.canSave&&(reply.outcome==="pending"?<>
      <button disabled={busy} onClick={()=>act("review",false)}>不采纳</button>
      <button disabled={busy} className="outline" onClick={()=>act("review",true)}><Check size={14}/>采纳回答</button>
    </>:reply.outcome==="accepted"?saved?<small>已保存</small>:
      <button disabled={busy} className="outline" onClick={()=>act("save")}>{reply.kind==="plan"?"保存计划":"保存到资料库"}</button>:<small>未采纳</small>)}
  </div>
}
