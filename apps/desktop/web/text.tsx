import React,{useEffect,useRef,useState} from "react"
import {createRoot} from "react-dom/client"
import {parseWorkPlan,planningGoal,planningInput,type WorkPlan} from "../workPlan"
import {isProjectInput,parseProjectPlan,projectGoal,projectInput,type ProjectPlan} from "../projectPlan"
import type {WorkSurface} from "../shared"
import {isReflection,reflectionTitle,reflectionInput,parseReflection,checkLabels} from "../reflection"
import {CustomModels} from "./customModels"
import {BotRail} from "./botRail"
import {modelWork,type Work} from "./botStatus"
import "./text.css"

type Run={id:string,partial:string,stopping:boolean}
type Delivery={ticket:string;name:string;session:string;granted:boolean;instructions:string}
type State={delivery?:Delivery|null;deliveryError?:string;teamError?:string|null,next?:{id:string;step:number}|null,account:string|null,auth:string,model:string|null,model_name?:string|null,models?:{display_name:string;slug:string}[],config:number,quota:string,run:Run|null}
type ResponseInfo={
  status:number,content_types:string[],fields:number,body:string,
  encoding:string,transfer:string,length:number|null,protocol:string
}
type TeamStep={step:number;model:string;status:string;total:number|null;passed?:boolean;candidate?:string;
  verification?:{ok:boolean;detail:string};checks?:{id:number;pass:boolean;reason:string;fix:string|null}[]}
type TeamGoal={text:string;required:string;source:string;cases:unknown[];max_repairs:number}
type Item={
  team?:{criteria:string[];steps:TeamStep[];limit?:number}
  id:string,text:string,model:string,account:string,answer:string|null,created_at_ms:number,
  status:"running"|"completed"|"failed"|"interrupted"|"stopped",outcome:string,error:string|null,
  input:number|null,output:number|null,total:number|null
  response_info?:ResponseInfo|null
}
declare global{
  interface Window{personalText:{
    readonly surface:WorkSurface
    request:(method:string,p?:object)=>Promise<any>
  }}
}
const surface=window.personalText.surface
const project=surface==="project"
const reflecting=surface==="reflect"
const exit="返回工作台"
const notes:Record<string,string>={
  ERR_TEAM_MODEL:"当前 ChatGPT 账号暂不支持双模型协作所需的型号组合，已停止。不会切换计费方式。",
  ERR_REVIEW_INVALID:"没有获得完整的验收标准或逐项意见，已停止交付。",
  ERR_REVIEW_EXHAUSTED:"复核未通过，已达到本次返工上限。可查看各轮意见。",
  ERR_VERIFIER_UNAVAILABLE:"无法核对原始用例或隔离验证器不可用，已停止交付。",
  ERR_PLAN_DISABLED:"此安装包已暂停发送，可以继续查看本机记录。",
  ERR_MODEL_CONFIG:"当前模型或服务地址不可用，请检查ChatGPT 设置。",
  ERR_PLAN_CANCELLED:"已取消，未发送。你可以继续编辑。",
  ERR_PLAN_EXPIRED:"确认或请求已超时。",
  ERR_INVALID_REQUEST:"请检查输入长度，去掉隐藏的控制字符。",
  ERR_PLAN_TEMPORARY:"暂时无法完成请求。请检查网络及 ChatGPT 服务状态。",
  ERR_PLAN_UNAVAILABLE:"当前账号或工作区不符合套餐共享条件。",
  ERR_PLAN_LIMIT:"已达到套餐用量限制。请在 ChatGPT 中管理用量，此账号已暂停发送。",
  ERR_PLAN_BUSY:"正在处理另一项操作。",
  ERR_PLAN_REAUTH_REQUIRED:"授权已过期。请"+exit+"，在「管理 ChatGPT」中重新授权。",
  ERR_PLAN_CONSENT_REQUIRED:"缺少套餐用量许可。请在「管理 ChatGPT」中重新授权。",
  ERR_PLAN_VAULT:"无法核对本机个人库，已停止操作。",
  ERR_MODEL_CAPABILITY:"当前模型返回了不支持的内容，请在「管理 ChatGPT」中检查选择。",
  ERR_MODEL_STREAM:"旧版没有收到完整、可核对的回答，未记录具体失败环节。",
  ERR_STREAM_MIME:"旧版未通过响应头检查，未记录实际格式。",
  ERR_STREAM_MEDIA:"响应头中的内容类型不受支持或相互冲突，已停止接收。",
  ERR_STREAM_ENCODING:"响应使用了不支持的内容编码，无法读取回答。",
  ERR_STREAM_BODY:"响应正文不符合预期的事件流格式，无法核对回答。",
  ERR_STREAM_READ:"读取回答时连接中断。",
  ERR_STREAM_FRAME:"收到的事件格式不正确。",
  ERR_STREAM_JSON:"收到的事件数据无法安全解析。",
  ERR_STREAM_SEQUENCE:"响应事件编号缺失、重复或不连续。",
  ERR_STREAM_ID:"收到的事件与本次回答标识不一致。",
  ERR_STREAM_METADATA:"收到的附加信息与当前回答冲突。",
  ERR_STREAM_START:"无法确认回答的开始状态。",
  ERR_STREAM_ITEM:"模型输出项与本次回答不一致。",
  ERR_STREAM_PART:"回答中的内容片段缺失或不匹配。",
  ERR_STREAM_TEXT:"收到的增量文字与完整正文不一致。",
  ERR_STREAM_FINAL:"回答结束时未能通过完整性核对。",
  ERR_STREAM_FAILURE:"服务返回了无法核对的失败事件。",
  ERR_STREAM_EVENT:"收到暂不支持的响应事件。",
  ERR_STREAM_INCOMPLETE:"服务返回了未完成的回答。",
  ERR_STREAM_USAGE:"回答附带的用量数据不一致。",
  ERR_STREAM_TRUNCATED:"接收结束时最后一个事件不完整。",
  ERR_STREAM_EOF:"连接已结束，但未收到完成事件。",
  ERR_STREAM_WORKER:"本机接收过程意外退出。",
  ERR_MODEL_LIMIT:"回复超出本机接收限制。",
  ERR_IDEMPOTENCY_CONFLICT:"本次请求已登记。请查看本机记录。",
  ERR_PROJECT_RULE:"当前项目规则禁止调用模型。请检查模型限制和必需的验收条件。",
  ERR_POLICY_CHANGED:"配置或窗口已变化，请重新核对。",
  ERR_PLAN_INTERRUPTED:"上次任务中断，无法确认远端是否完成。",
  ERR_SERVICE_CLOSED:"与本机服务的连接已断开。请"+exit+"后重新打开，查看本机记录。"
}
const describe=(e:unknown)=>Object.hasOwn(notes,String(e))?notes[String(e)]:"未能完成操作，请"+exit+"后检查管理 ChatGPT和本机记录。"
const title=(i:Item)=>i.status==="completed"?({accepted:"已采纳",rejected:"未采纳"}[i.outcome]??"待确认"):
  ({running:"生成中",stopped:"已停止",failed:"未完成",interrupted:"已中断"}[i.status])
const sample="将周五例会改为线上，写一条简短通知。"
const planSample="把我选的资料整理成项目进展报告，再根据报告写一段例会发言稿。"
const projectSamples=[
  ["拆解目标","下周要办一场 20 人的产品体验会，帮我把筹备工作拆成待办清单。"],
  ["整理资料","整理我稍后选择的会议纪要，生成逐份摘录的资料覆盖报告。"],
  ["检查源码","检查我选的源码，找出未解决的 TODO 和合并冲突。"],
  ["对比版本","把两份代码快照的改动整理成补丁，保留原文件。"],
]
function historyLabel(item:Item){
  if(isReflection(item.text))return "复盘 · "+reflectionTitle(item.text)
  if(item.team)return "协作 · "+item.text
  if(isProjectInput(item.text))return "当前项目 · "+(projectGoal(item.text)??"目标不可用")
  const goal=planningGoal(item.text)
  return goal?"规划 · "+goal:item.text
}
function ProjectPreview({plan,answer}:{plan:ProjectPlan;answer:string}){
  const tool={
    checklist:"整理清单",report:"资料覆盖报告",review:"源码检查",patch:"生成补丁",
  }[plan.action]
  return <section className="plan-preview" aria-label="模型建议的步骤">
    <small>建议的本机工具 · {tool}</small>
    <h3><bdi>{plan.title}</bdi></h3>
    {plan.action==="checklist"?<>
      <ol>{plan.items.map(item=><li key={item}><bdi>{item}</bdi></li>)}</ol>
      <p>本机工具会生成 Markdown 清单。清单中的事项由你安排，不会自动执行。</p>
    </>:<ol>
      <li>{plan.action==="patch"?"在本机依次选择原版和候选版":
        plan.action==="review"?"在本机选择 1 至 8 份源码":"在本机选择 1 至 8 份文本资料"}</li>
      <li>{plan.action==="patch"?"生成差异补丁，保留原件":
        plan.action==="review"?"检查合并冲突、TODO、FIXME 和行尾格式":"核对资料覆盖情况，每份最多摘录前 320 个字符"}</li>
    </ol>}
    <small>采纳并保存后，在当前项目中单独确认执行。默认仅在本机执行。另行授权多步执行时，会再次发送目标和步骤统计，文件与成果正文留在本机。</small>
    <details className="plan-raw"><summary>查看模型原文</summary><pre>{answer}</pre></details>
  </section>
}
function PlanPreview({plan,answer}:{plan:WorkPlan;answer:string}){
  const {materials,knowledge,action}=plan
  return <section className="plan-preview" aria-label="模型建议的步骤">
    <small>建议计划</small>
    <h3><bdi>{plan.title}</bdi></h3>
    <ol>
      <li>{materials==="*"?"手动选择本机资料":<>按名称查找资料「<bdi>{materials}</bdi>」</>}</li>
      {knowledge!==null&&<li>{knowledge==="*"?"手动选择已确认的知识":<>查找已确认的知识「<bdi>{knowledge}</bdi>」</>}</li>}
      <li>{action==="report"?"生成资料报告":"调用本机资料检查插件"}</li>
      {plan.draft&&<li>建议在本机写稿<bdi className="draft-goal">{plan.draft}</bdi></li>}
    </ol>
    {plan.draft&&<p className="draft-consent">
      工具结果验收后，需另行确认本机写稿。模型会自检、审查，最多返工 2 次。工具结果和文稿不会发回 ChatGPT。
    </p>}
    <small>采纳和保存不会启动工具。返回工作台后选择资料并确认执行。</small>
    <details className="plan-raw"><summary>查看模型原文</summary><pre>{answer}</pre></details>
  </section>
}
async function request<T>(method:string,p?:object):Promise<T>{
  const result=await window.personalText.request(method,p).catch(()=>{throw "ERR_SERVICE_CLOSED"})
  if(result?.error)throw result.error
  return result
}

const bodyLabels:Record<string,string>={
  unchecked:"未检查",sse:"SSE 事件流",validated_sse:"SSE 事件流（已核验）",
  json:"JSON",html:"HTML",other:"其他格式",empty:"空"
}
const fieldLabel=(value:string)=>value==="absent"?"未提供":value
function ResponseDetails({info}:{info:ResponseInfo}){
  const types=info.content_types
  const same=types.length>1&&types.every(v=>v===types[0])
  const media=same?types[0]+" × "+types.length:types.join(" / ")||"未提供"
  return <details className="response-info">
    <summary>网络详情</summary>
    <dl>
      <dt>HTTP 状态</dt><dd>{info.status}</dd>
      <dt>响应格式</dt><dd><bdi>{media}</bdi> · {bodyLabels[info.body]??"未知"}</dd>
      <dt>协议</dt><dd>{info.protocol}</dd>
      <dt>Content-Type 字段数</dt><dd>{info.fields}</dd>
      <dt>Content-Encoding</dt><dd>{fieldLabel(info.encoding)}</dd>
      <dt>Transfer-Encoding</dt><dd>{fieldLabel(info.transfer)}</dd>
      <dt>Content-Length</dt><dd>{info.length==null?"未提供":info.length+" 字节"}</dd>
    </dl>
  </details>
}

type Criteria={contains:string;ending:string;limit:string}
const emptyCriteria:Criteria={contains:"",ending:"",limit:""}
function LocalChecks({criteria,answer}:{criteria:Criteria;answer:string}){
  const {contains,ending,limit}=criteria
  const checks:{label:string;pass:boolean}[]=[]
  if(contains)checks.push({label:"必含文字「"+contains+"」",pass:answer.includes(contains)})
  if(ending)checks.push({label:"指定结尾「"+ending+"」",pass:answer.trimEnd().endsWith(ending)})
  if(limit){
    const count=Array.from(answer).length
    checks.push({label:"最多 "+limit+" 字，本次 "+count+" 字",pass:count<=Number(limit)})
  }
  if(!checks.length)return null
  return <section className="checks" aria-label="本机验收结果">
    <h3>本机验收结果</h3>
    <ul>{checks.map(c=><li key={c.label}>
      <strong className={c.pass?"pass":"warn"}>{c.pass?"通过":"未通过"}</strong>
      <bdi>{c.label}</bdi>
    </li>)}</ul>
    <small>只检查文字和长度。内容是否准确、是否采纳由你决定。</small>
  </section>
}

function TeamTrace({team}:{team:NonNullable<Item["team"]>}){
  return <section className="plan-preview" aria-label="协作记录">
    <h3>协作记录 · {team.steps.length} / {team.limit??9} 次</h3>
    {team.steps.map(s=><details key={s.step} open={s.step===team.steps.length}>
      <summary>{s.step===1?"规划":`第 ${Math.floor(s.step/2)} 轮 · ${s.step%2?"独立复核":s.step===2?"执行":"修正"}`} · {s.model}
        {s.passed==null?"":s.passed?" · 复核通过":" · 未通过"}</summary>
      {s.step===1&&<ol>{team.criteria.map(c=><li key={c}>{c}</li>)}</ol>}
      {s.candidate&&<p>候选 v{Math.floor(s.step/2)} · <code title={s.candidate}>{s.candidate.slice(0,12)}</code></p>}
      {s.verification&&<p>本机核验 · {s.verification.detail}</p>}
      {s.checks?.map(c=><p key={c.id}>{c.id}. {team.criteria[c.id-1]} · {c.pass?"通过":"未通过"}<br/>
        {c.reason}{c.fix&&<><br/>修改建议 · {c.fix}</>}</p>)}
      <small>{s.total??"未知"} Token</small>
    </details>)}
  </section>
}

function TextWork(){
  const [state,setState]=useState<State>()
  const [items,setItems]=useState<Item[]>([])
  const [id,select]=useState<string>()
  const [text,edit]=useState("")
  const [planning,setPlanning]=useState(false)
  const [teamMode,teamModeSet]=useState(false)
  const [repairs,setRepairs]=useState(2)
  const [required,requireText]=useState("")
  const [source,setSource]=useState("")
  const [examples,setExamples]=useState("")
  const activeTeam=useRef<string|undefined>(undefined)
  function switchTeam(value:boolean){
    if(value!==teamMode){edit("");requireText("");setSource("");setExamples("");setCriteria(emptyCriteria)}
    teamModeSet(value)
  }
  const [notice,note]=useState("")
  const [busy,lock]=useState("loading")
  const [criteria,setCriteria]=useState(emptyCriteria)
  // Never add local checks to the IPC payload, history, or saved material.
  const [checks,setChecks]=useState(()=>new Map<string,Criteria>())
  const [saved,setSaved]=useState(()=>new Set<string>())
  const [saveNote,setSaveNote]=useState("")
  const firstLoad=useRef(true)
  const gate=useRef(false)
  const queuedStop=useRef<string|undefined>(undefined)
  const input=useRef<HTMLTextAreaElement>(null)
  const article=useRef<HTMLElement>(null)
  const run=state?.run
  const entry=items.find(i=>i.id===id)
  const restricted=state?.quota==="limit_reached"?"ERR_PLAN_LIMIT":state?.quota==="unavailable"?"ERR_PLAN_UNAVAILABLE":null
  const ready=state?.auth==="authorized"&&state.model&&!restricted
  const goal=project?text.trim():""
  const outgoing=reflecting?reflectionInput(text):project?projectInput(goal):planning?planningInput(text):text
  const invalidGoal=project&&!!goal&&!projectGoal(outgoing)
  const example=planning?planSample:sample
  const bytes=new TextEncoder().encode(outgoing).length
  const projectRequest=!!entry&&!entry.team&&isProjectInput(entry.text)
  const requestedPlan=entry&&!entry.team&&(projectRequest?projectGoal(entry.text):planningGoal(entry.text))
  const planningAnswer=requestedPlan&&!run&&entry?.status==="completed"&&entry.answer
  const plan=!projectRequest&&planningAnswer?parseWorkPlan(planningAnswer,entry?.text):undefined
  const proposal=projectRequest&&planningAnswer?parseProjectPlan(planningAnswer):undefined
  const invalidLimit=criteria.limit!==""&&(!/^[0-9]+$/.test(criteria.limit)||Number(criteria.limit)<1||Number(criteria.limit)>65536)
  const plain=!project&&!reflecting&&!planning&&!teamMode
  const delivery=plain?state?.delivery:undefined
  const canSend=delivery!==null&&!state?.next&&!!ready&&!busy&&!run&&!invalidLimit&&!invalidGoal&&bytes<=(teamMode?4000:16384)&&!!text.trim()
  const rules=entry&&checks.get(entry.id)
  const suggestion=reflecting&&isReflection(entry?.text)?parseReflection(entry?.answer):undefined
  const canSave=(!reflecting||!!suggestion)&&entry?.status==="completed"&&entry.outcome==="accepted"&&!!entry.answer&&
    (!projectRequest||!!proposal)
  const alreadySaved=!!entry&&saved.has(entry.id)

  async function sync(action:string,p?:{id?:string;text?:string;expected_config_revision?:number;accept?:boolean;goal?:TeamGoal;slug?:string}){
    if(gate.current){
      if(action==="stop")queuedStop.current=run?.id??state?.next?.id
      return
    }
    if(action==="back"&&(busy||run||state?.next))return
    if(action==="stop")activeTeam.current=undefined
    if(action==="save"&&(!canSave||alreadySaved||busy||run||!entry))return
    gate.current=true
    if(action!=="status"){lock(action);note("");setSaveNote("")}
    let reading=false
    try{
      if(action==="back"){
        await request("back")
        return
      }
      if(action==="save"&&entry){
        const result=await request<{saved?:boolean;cancelled?:boolean}>(reflecting?"adoptReflection":projectRequest?"saveProject":"save",{id:entry.id})
        if(result.saved===true){
          setSaved(prev=>new Set(prev).add(entry.id))
        }
        else if(result.cancelled===true)setSaveNote("已取消保存。")
        else throw "ERR_SERVICE_CLOSED"
        return
      }
      const next=await (action==="send"&&delivery?
        request<State>("send_plain",{...p,ticket:delivery.ticket}):request<State>(action,p))
      if(action==="usage")return
      // Publish the history and its matching state together. A send can
      // finish before the first refresh, especially on a quota error.
      if(firstLoad.current||action!=="status"||(!next.run&&(!next.next||next.next.step!==state?.next?.step))){
        reading=true
        const history=await request<{items:Item[]}>("history")
        const visible=reflecting?history.items.filter(item=>!item.team&&isReflection(item.text)):project?history.items.filter(item=>!item.team&&isProjectInput(item.text)):history.items
        if(project&&next.run&&!visible.some(item=>item.id===next.run?.id))throw "ERR_SCOPE_INVALID"
        if((action==="send"||action==="team_start")&&p?.id){
          if((next.run&&next.run.id!==p.id)||!visible.some(i=>i.id===p.id))throw "ERR_SCOPE_INVALID"
          const retained=new Map<string,Criteria>()
          for(const item of visible){
            const value=item.id===p.id?criteria:checks.get(item.id)
            if(value)retained.set(item.id,value)
          }
          setChecks(retained)
          if(action==="team_start"){activeTeam.current=p.id;switchTeam(false)}
          setCriteria(emptyCriteria)
          setPlanning(false)
          edit("")
          select(p.id)
        }else if(firstLoad.current){
          if(next.run)select(next.run.id)
          else if(surface==="history"){
            const pending=visible.find(i=>i.status==="completed"&&i.outcome==="pending")
            select((pending??visible[0])?.id)
          }
        }
        firstLoad.current=false
        setItems(visible)
      }
      if(next.teamError)note(describe(next.teamError))
      setState(next)
    }catch(e){
      if(action==="team_start"||action==="status"){
        const root=activeTeam.current
        activeTeam.current=undefined
        if(root){
          try{
            const stopped=await request<State>("stop",{id:root})
            const history=await request<{items:Item[]}>("history")
            setItems(history.items)
            setState(stopped)
          }catch{setState(undefined)}
        }
      }
      // A rejected gesture consumes its disclosure. Re-read only the
      // current state so a corrected draft can be sent without replay.
      if(action==="send"&&delivery&&!reading&&["ERR_INVALID_REQUEST","ERR_PLAN_CANCELLED"].includes(String(e))){
        try{setState(await request<State>("status"))}catch{reading=true}
      }
      const invalid=reading||action==="status"||[
        "ERR_SERVICE_CLOSED","ERR_PLAN_VAULT","ERR_STORAGE_UNAVAILABLE","ERR_SCOPE_INVALID",
        "ERR_POLICY_CHANGED","ERR_PROFILE_UNBOUND","ERR_PLAN_REAUTH_REQUIRED","ERR_PLAN_CONSENT_REQUIRED"
      ].includes(String(e))
      if(invalid){
        queuedStop.current=undefined
        setState(undefined);setItems([]);select(undefined);edit("");setPlanning(false)
        setCriteria(emptyCriteria);setChecks(new Map());setSaved(new Set());setSaveNote("")
      }
      if(!invalid&&action==="save")setSaveNote(reflecting?"未能带回复盘建议，请核对当前会话。":projectRequest?
        "未能确认保存结果，请返回当前项目查看计划。":"未能确认保存结果，请返回工作台检查资料库。")
      else note(describe(e))
    }finally{
      gate.current=false
      lock("")
      const stop=queuedStop.current
      if(stop){queuedStop.current=undefined;void sync("stop",{id:stop})}
    }
  }
  useEffect(()=>{void sync("status")},[])
  useEffect(()=>{article.current?.scrollTo(0,0)},[id])
  useEffect(()=>{
    if(!run&&!state?.next)return
    // The daemon owns turn scheduling. Reading progress never sends a turn.
    const timer=setInterval(()=>void sync("status"),220)
    return ()=>clearInterval(timer)
  },[run?.id,state?.next?.id,state?.next?.step])
  function send(){
    if(!canSend||!state)return
    if(teamMode&&surface==="work"){
      let cases:unknown[]=[]
      try{
        if(examples.trim())cases=JSON.parse(examples)
        if(!Array.isArray(cases)||cases.length>4||!!source.trim()!==!!cases.length)throw Error()
      }catch{note("如需接口核验，请同时填写源码和 1 至 4 组 JSON 用例。");return}
      const encode=(v:string)=>new TextEncoder().encode(v).length
      if(encode(text)>4000||encode(source)>4000||encode(required)>400){note("目标和源码各限 4,000 字节，必含文字限 400 字节。");return}
      void sync("team_start",{id:crypto.randomUUID().replaceAll("-",""),goal:{text,required,source,cases,max_repairs:repairs},expected_config_revision:state.config})
      return
    }
    void sync("send",{id:crypto.randomUUID().replaceAll("-",""),text:outgoing,expected_config_revision:state.config})
  }
  const activity=React.useMemo<Work[]>(()=>{
    const item=run?items.find(i=>i.id===run.id):entry
    const plan=project||!!item&&!item.team&&(isProjectInput(item.text)||!!planningGoal(item.text))
    const slot=item?.team?0:plan?1:2
    const name=item?.team?"双模型协作":plan?"任务规划":reflecting?"任务复盘":"文本任务"
    if(run)return [{slot,id:run.id,title:name,status:"running",note:run.stopping?"正在停止":item?.team?
      "协作中 · 已记录 "+item.team.steps.length+" 次请求":"正在生成回答"}]
    if(state?.next)return [{slot:0,id:state.next.id,title:"双模型协作",status:"review",note:"等待确认第 "+state.next.step+" 次请求"}]
    return item?[modelWork(item,slot,name,title(item))]:[]
  },[run,entry,items,state?.next])
  function open(id?:string){
    if(run||busy||state?.next)return
    activeTeam.current=undefined
    if(!id){edit("");requireText("");setSource("");setExamples("")}
    select(id);note("");setSaveNote("")
    if(!id)requestAnimationFrame(()=>input.current?.focus())
  }
  return <>
    <nav>
      <button className="back" disabled={!!run||!!busy} onClick={()=>sync("back")}>{exit}</button>
      <button className="new" disabled={!!run||!!busy||!state} onClick={()=>open()}>新建任务</button>
      <small>{reflecting?"最近复盘":project?"最近规划":"最近任务"} · 仅在本机</small>
      <section>
        {items.length===0&&<p>发送后可在这里查看</p>}
        {items.map(i=><button key={i.id} aria-current={i.id===id} disabled={!!run||!!busy} onClick={()=>open(i.id)}>
          <span>{historyLabel(i)}</span><small>{title(i)} · {new Date(i.created_at_ms).toLocaleDateString("zh-CN")}</small>
        </button>)}
      </section>
      <small>{reflecting?"仅列出最近 8 条任务中的复盘":project?"仅列出最近 8 条任务中的项目规划":"显示最近 8 条"}<br/>新任务不会带入历史</small>
    </nav>
    <main>
      <header>
        <div className="header-model">
          {entry?.team||teamMode?<b>双模型协作（规划核验 + 执行）</b>:state?.models&&state.models.length>1?<select className="model-switch" aria-label="切换套餐模型"
            disabled={!!busy||!!run||!!state.next} value={state.model??""}
            onChange={e=>{if(e.target.value&&e.target.value!==state.model)void sync("switch_model",{expected_config_revision:state.config,slug:e.target.value})}}>
            {state.models.map(m=><option key={m.slug} value={m.slug}>{m.display_name} ({m.slug})</option>)}
          </select>:<b>{state?.model_name??state?.model??"ChatGPT 文本任务"}</b>}
          <small>{state?.account??"个人空间"} · ChatGPT 套餐</small>
        </div>
        <button disabled={!!busy||!!run||!state} onClick={()=>sync("usage")}>管理用量</button>
      </header>
      <article ref={article}>
        {notice&&<p role="alert">{notice}</p>}
        {restricted&&<p role="alert">{describe(restricted)}</p>}
        {!entry&&!run?<section className="compose">
          {reflecting?<small>记忆与技能 · ChatGPT 复盘</small>:project?<small>当前项目 · ChatGPT 规划</small>:<div className="task-kind" role="group" aria-label="任务类型">
            <button disabled={!!busy} aria-pressed={!planning&&!teamMode} onClick={()=>{switchTeam(false);setPlanning(false)}}>文本任务</button>
            <button disabled={!!busy} aria-pressed={planning} onClick={()=>{switchTeam(false);setPlanning(true)}}>规划任务</button>
            {surface==="work"&&<button disabled={!!busy} aria-pressed={teamMode} onClick={()=>{switchTeam(true);setPlanning(false)}}>协作任务</button>}
          </div>}
          <h1>{reflecting?"这次有哪些经验值得保留？":teamMode?"想让 AI 边做边检查什么任务？":project||planning?"想让 ChatGPT 规划什么任务？":"这次想让 ChatGPT 做什么？"}</h1>
          <p>{reflecting?"用不含敏感信息的例子描述做法、问题和纠正结果。只发送此处新写的内容、复盘指令和已授权的会话提示。不会自动读取任务、纠正记录或技能。":teamMode?"规划模型列出条件，执行模型交付候选。本机核验后，规划模型在独立请求中逐项复核，最终由你验收。仅使用本页输入，每次发送前单独确认。":
            project?"ChatGPT 会根据目标建议一种本机工具。本次只发送规划说明、下方目标和固定指令。保存计划后，可选择单步执行或授权 AI 根据每步结果继续。":
            planning?"只发送规划说明、下方目标和固定指令。工具结果、资料、知识和验收条件留在本机。":
            "只向 OpenAI 发送本次输入和下方指令，使用 ChatGPT 套餐额度。历史、文件和画布留在本机。"}请勿粘贴仅限本机的内容。</p>
          {delivery&&<div className="delivery">
            <div><strong><bdi>{delivery.name}</bdi></strong> · 会话 {delivery.session} · {delivery.granted?"已授权":"首次发送将开启此项目和当前会话的云端模型权限，可在项目规则中撤销。"}</div>
            <details open={delivery.instructions.includes("\n")}>
              <summary>附带指令 · 单次请求，最长 120 秒，最多接收 64 KiB</summary>
              <div>{delivery.instructions}</div>
            </details>
          </div>}
          {delivery===null&&ready&&<p role="alert">{describe(state?.deliveryError)}</p>}
          {teamMode&&<div className="team-limit">
            <label>最多返工 <select aria-label="协作最多返工" value={repairs} disabled={!!busy} onChange={e=>setRepairs(Number(e.target.value))}>
              {[0,1,2].map(n=><option key={n} value={n}>{n} 次</option>)}
            </select></label>
            <small>含首轮共至多 {repairs+1} 轮 · 合计最多 {3+repairs*2} 次套餐请求</small>
          </div>}
          {state&&!ready&&!restricted&&<p role="alert">{exit}，在「管理 ChatGPT」中完成套餐授权并选择模型。</p>}
          <div className="box">
            <textarea aria-label="本次输入" data-plain-input={delivery?"":undefined} ref={input} autoFocus rows={5} spellCheck={false} disabled={!!busy||!ready}
              placeholder={reflecting?"例如，两次月报都把退款算进销售额。下次应先统一净额口径，再核对总额。":project?"例如，下周要办一场产品体验会，帮我列出筹备步骤":
                planning?"例如先整理资料，再根据报告起草一份通知":delivery?"输入文字，按 Ctrl + Enter "+(delivery.granted?"发送":"授权并发送"):"输入文字，按 Ctrl + Enter 核对发送内容"} value={text}
              aria-invalid={invalidGoal}
              onChange={e=>edit(e.target.value)}
              onKeyDown={e=>{
                if(e.key==="Enter"&&(e.ctrlKey||e.metaKey)&&!e.nativeEvent.isComposing){e.preventDefault();if(!e.repeat)send()}
              }}/>
            <footer><small className={invalidGoal||bytes>(teamMode?4000:16384)?"warn":""}>
              {project?Array.from(goal).length+" / 500 字":bytes.toLocaleString("en-US")+(teamMode?" / 4,000 字节":" / 16,384 字节")}
            </small>
              <button className="primary" data-plain-ticket={delivery?.ticket} disabled={!canSend} onClick={send}>
                {delivery!==undefined?busy==="send"?"发送中…":delivery&&!delivery.granted?"授权并发送":"发送":
                  busy==="send"||busy==="team_start"?"等待确认…":teamMode?"核对并开始":"核对并发送"}
              </button></footer>
          </div>
          {invalidGoal&&<p role="alert">目标最多 500 字，可分行，请去掉隐藏的控制字符。</p>}
          {project&&<div className="project-examples" role="group" aria-label="试用示例">
            <small>填入示例</small>
            {projectSamples.map(([label,goal])=><button key={label} disabled={!ready||!!busy||!!text}
              onClick={()=>{edit(goal);input.current?.focus()}}>{label}</button>)}
          </div>}
          {(planning||project||reflecting)&&<details className="plan-raw">
            <summary>{reflecting?"核对复盘请求":"核对规划说明和目标"}</summary>
            <pre>{outgoing}</pre>
            <small>{reflecting?"采纳回答后可将建议带回当前会话，确认后才会保存。":project?"模型仅提供建议。保存计划后需单独确认本机工具执行。":"模型仅提供建议。工具执行和本机写稿需要分别确认。"}</small>
          </details>}
          {teamMode&&<details className="criteria"><summary>附加要求与 TypeScript 用例（可选，随任务发送）</summary>
            <p>只填写允许发送的示例。填写源码后，将在本机 QuickJS 隔离运行原版和候选，不修改文件。keep 为 true 的用例同时核对原版。</p>
            <fieldset disabled={!!busy||!ready}>
              <label>必含文字<input value={required} onChange={e=>requireText(e.target.value)}/></label>
              <label>原始源码<textarea rows={3} value={source} spellCheck={false} onChange={e=>setSource(e.target.value)} placeholder="export function price(x?: number) { return x ?? 0 }"/></label>
              <label>函数用例（JSON）<textarea rows={4} value={examples} spellCheck={false} onChange={e=>setExamples(e.target.value)}
                placeholder={'[{"symbol":"price","args":[],"expected":0,"keep":true},{"symbol":"price","args":[3],"expected":6,"keep":false}]'}/></label>
            </fieldset></details>}
          {!project&&!teamMode&&!reflecting&&<>
            <details className="criteria">
              <summary>本机验收条件</summary>
              <small>可选，仅用于{planning?"模型返回的计划原文":"本次回答"}。条件不发给模型，返回工作台后清除。</small>
              <fieldset disabled={!!busy||!ready}>
                <label>必含文字<input autoComplete="off" spellCheck={false} placeholder="例如　周五"
                  maxLength={256} value={criteria.contains} onChange={e=>setCriteria({...criteria,contains:e.target.value})}/></label>
                <label>指定结尾<input autoComplete="off" spellCheck={false} placeholder="例如　谢谢。"
                  maxLength={256} value={criteria.ending} onChange={e=>setCriteria({...criteria,ending:e.target.value})}/></label>
                <label>最多字数<input autoComplete="off" inputMode="numeric" placeholder="例如　100"
                  aria-invalid={invalidLimit} maxLength={6} value={criteria.limit} onChange={e=>setCriteria({...criteria,limit:e.target.value})}/></label>
              </fieldset>
              <small>逐字匹配，检查结尾时忽略末尾空白。字数包含空格和标点。</small>
            </details>
            {invalidLimit&&<p role="alert">最多字数请填写 1 到 65,536 之间的整数，或留空。</p>}
          </>}
          {!project&&!reflecting&&<button className="example" disabled={!ready||!!busy||!!text} onClick={()=>{edit(example);input.current?.focus()}}>试一句　{example}</button>}
        </section>:<section className="result" key={id}>
          {reflecting&&entry?.status==="completed"&&(suggestion?<section className="plan-preview">
            <h3>复盘建议</h3><p>{suggestion.cause}</p><p>建议偏好 · {suggestion.preference}</p>
            <ol>{suggestion.checks.map(k=><li key={k}>{checkLabels[k]}</li>)}</ol>
          </section>:<p role="alert">复盘格式不完整。保留原文供核对，不能带回建议。</p>)}
          {requestedPlan&&entry?<><small>本次目标</small><pre className="question">{requestedPlan}</pre>
            <details className="plan-raw"><summary>本次规划说明和目标</summary><pre>{entry.text}</pre></details></>:
            <><small>本次输入</small><pre className="question">{entry?.text}</pre></>}
          {entry?.team&&<TeamTrace team={entry.team}/>}
          <h2>{entry?.model??state?.model} · {entry?.account??state?.account}</h2>
          {run?<><small role="status">{run.stopping?"正在停止…":"正在生成，内容尚未核验"}</small>
            <pre>{run.partial}</pre></>:entry&&<>
            {state?.next?<p role="status">下一步将单独核对发送内容。</p>:entry.status==="completed"?(
              proposal&&entry.answer?<ProjectPreview plan={proposal} answer={entry.answer}/>:
              plan&&entry.answer?<PlanPreview plan={plan} answer={entry.answer}/>:<>
                {projectRequest?<p role="alert">这份回答没有可执行的项目计划。可新建任务，尝试拆解目标、整理资料、检查源码或对比版本。</p>:
                  requestedPlan&&<p role="alert">模型没有提供可执行的计划。这份回答只能作为普通文本查看和保存。</p>}
                <pre>{entry.answer}</pre>
              </>
            ):<p>{entry.status==="stopped"?"已停止。":describe(entry.error)} 未自动重发。请求可能已产生用量。</p>}
            {rules&&entry.status==="completed"&&entry.answer&&<LocalChecks criteria={rules} answer={entry.answer}/>}
            {entry.status==="failed"&&entry.error&&Object.hasOwn(notes,entry.error)&&<small>诊断代码　{entry.error}</small>}
            <div className="usage">{entry.team?.steps.length??1} 次本机尝试 · 输入 {entry.input??"未知"} / 输出 {entry.output??"未知"} / 合计 {entry.total??"未知"} Token<br/>
              金额未提供，实际用量请在 ChatGPT 设置中核对。</div>
            {entry.response_info&&<ResponseDetails key={entry.id} info={entry.response_info}/>}
          </>}
        </section>}
      </article>
      {run?<footer><small>停止后仍可能产生用量。</small><button disabled={!!busy||run.stopping} onClick={()=>sync("stop",{id:run.id})}>停止生成</button></footer>:
        state?.next?<footer><small>等待确认第 {state.next.step} 次请求</small><button disabled={!!busy} onClick={()=>sync("stop",{id:state.next!.id})}>停止协作</button></footer>:
        entry?<footer><div className="decision">
          <b>{title(entry)}</b>
          {canSave&&(reflecting?<small role="status">{saveNote||"带回后需在记忆与技能中逐项确认。"}</small>:projectRequest?<small role="status">{saveNote||(alreadySaved?"计划已保存，请返回当前项目。":"保存后转到当前项目。执行工具仍需单独确认。")}</small>:
            alreadySaved?<small role="status">{plan?"返回工作台后，选择资料并逐次确认工具调用。":"返回工作台后，可从资料库提炼知识、制作简报。"}</small>:
            <small role="status">{saveNote||(plan?"先保存计划，再返回工作台确认执行。":"可将回答另存为本机文本资料，不含问题和验收条件。")}</small>)}
        </div>
          {entry.status==="completed"&&entry.outcome==="pending"?<div>
            <button disabled={!!busy} onClick={()=>sync("review",{id:entry.id,accept:false})}>不采纳</button>
            {projectRequest&&!proposal?<button className="primary" disabled={!!busy} onClick={()=>open()}>开始新任务</button>:
              <button className="primary" disabled={!!busy} onClick={()=>sync("review",{id:entry.id,accept:true})}>采纳回答</button>}
          </div>:<div>
            <button disabled={!!busy} onClick={()=>open()}>开始新任务</button>
            {canSave&&<button className="primary" disabled={!!busy||alreadySaved} onClick={()=>sync("save")}>
              {busy==="save"?"正在核对…":reflecting?"带回建议":projectRequest?(alreadySaved?"已保存到当前项目":"保存到当前项目"):
                alreadySaved?"已保存到资料库":"保存到资料库"}
            </button>}
          </div>}</footer>:
        <div className="privacy">回答保存在本机个人库。每次独立发送，不自动续问或切换到付费 API。</div>}
    </main>
    <BotRail names={["协作助手","规划助手","文本助手"]} scope="当前文本任务" rows={activity} unavailable={!state}/>
  </>
}
createRoot(document.getElementById("root")!).render(<>
  {surface==="custom"?<CustomModels/>:<TextWork/>}
</>)
