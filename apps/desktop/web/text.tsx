import React,{useEffect,useRef,useState} from "react"
import {createRoot} from "react-dom/client"
import "./text.css"

type Run={id:string,partial:string,stopping:boolean}
type State={account:string|null,auth:string,model:string|null,config:number,quota:string,run:Run|null}
type Item={
  id:string,text:string,model:string,account:string,answer:string|null,created_at_ms:number,
  status:"running"|"completed"|"failed"|"interrupted"|"stopped",outcome:string,error:string|null,
  input:number|null,output:number|null,total:number|null
}
declare global{
  interface Window{personalText:{request:(method:string,p?:object)=>Promise<any>}}
}
const notes:Record<string,string>={
  ERR_PLAN_DISABLED:"此安装包已暂停发送，可以继续查看本机记录。",
  ERR_MODEL_CONFIG:"当前模型或服务地址不可用，请检查个人模型设置。",
  ERR_PLAN_CANCELLED:"已取消，未发送。你可以继续编辑。",
  ERR_PLAN_EXPIRED:"确认或请求已超时。",
  ERR_INVALID_REQUEST:"请检查输入长度，去掉隐藏的控制字符。",
  ERR_PLAN_TEMPORARY:"暂时无法完成请求。请检查网络及 ChatGPT 服务状态。",
  ERR_PLAN_UNAVAILABLE:"当前账号或工作区不符合套餐共享条件。",
  ERR_PLAN_LIMIT:"已达到套餐用量限制。请在 ChatGPT 中管理用量，此账号已暂停发送。",
  ERR_PLAN_BUSY:"正在处理另一项操作。",
  ERR_PLAN_REAUTH_REQUIRED:"授权已过期。请关闭此窗口，在个人模型中重新授权。",
  ERR_PLAN_CONSENT_REQUIRED:"缺少套餐用量许可。请在个人模型中重新授权。",
  ERR_PLAN_VAULT:"无法核对本机个人库，已停止操作。",
  ERR_MODEL_CAPABILITY:"当前模型返回了不支持的内容，请在个人模型中检查选择。",
  ERR_MODEL_STREAM:"没有收到完整、可核对的回答。",
  ERR_MODEL_LIMIT:"回复超出本机接收限制。",
  ERR_IDEMPOTENCY_CONFLICT:"本次请求已登记。请查看本机记录。",
  ERR_POLICY_CHANGED:"配置或窗口已变化，请重新核对。",
  ERR_PLAN_INTERRUPTED:"上次任务中断，无法确认远端是否完成。",
  ERR_SERVICE_CLOSED:"与本机服务的连接已断开。请关闭窗口后重新打开，查看本机记录。"
}
const describe=(e:unknown)=>notes[String(e)]??"未能完成操作，请关闭窗口后检查个人模型和本机记录。"
const title=(i:Item)=>i.status==="completed"?({accepted:"已采纳",rejected:"未采纳"}[i.outcome]??"待验收"):
  ({running:"生成中",stopped:"已停止",failed:"未完成",interrupted:"已中断"}[i.status])
const sample="将周五例会改为线上，写一条简短通知。"
async function request<T>(method:string,p?:object):Promise<T>{
  const result=await window.personalText.request(method,p)
  if(result.error)throw result.error
  return result
}

function TextWork(){
  const [state,setState]=useState<State>()
  const [items,setItems]=useState<Item[]>([])
  const [id,select]=useState<string>()
  const [text,edit]=useState("")
  const [notice,note]=useState("")
  const [busy,lock]=useState("")
  const gate=useRef(false)
  const queuedStop=useRef<string|undefined>(undefined)
  const input=useRef<HTMLTextAreaElement>(null)
  const article=useRef<HTMLElement>(null)
  const run=state?.run
  const entry=items.find(i=>i.id===id)
  const restricted=state?.quota==="limit_reached"?"ERR_PLAN_LIMIT":state?.quota==="unavailable"?"ERR_PLAN_UNAVAILABLE":null
  const ready=state?.auth==="authorized"&&state.model&&!restricted
  const bytes=new TextEncoder().encode(text).length
  const canSend=!!ready&&!busy&&!run&&bytes<=16384&&!!text.trim()

  async function sync(action:string,p?:object){
    if(gate.current){
      if(action==="stop"&&run)queuedStop.current=run.id
      return
    }
    gate.current=true
    if(action!=="status"){lock(action);note("")}
    try{
      const next=await request<State>(action,p)
      if(action==="usage")return
      // Publish the history and its matching state together. A send can
      // finish before the first refresh, especially on a quota error.
      if(action==="send"&&next.run){
        edit("")
        select(next.run.id)
      }
      if(action!=="status"||!next.run){
        const history=await request<{items:Item[]}>("history")
        setItems(history.items)
      }
      setState(next)
    }catch(e){
      note(describe(e))
      if(action==="status"||["ERR_SERVICE_CLOSED","ERR_PLAN_VAULT","ERR_STORAGE_UNAVAILABLE","ERR_SCOPE_INVALID"].includes(String(e)))setState(undefined)
    }finally{
      gate.current=false
      if(action!=="status")lock("")
      const stop=queuedStop.current
      if(stop){queuedStop.current=undefined;void sync("stop",{id:stop})}
    }
  }
  useEffect(()=>{void sync("status")},[])
  useEffect(()=>{article.current?.scrollTo(0,0)},[id])
  useEffect(()=>{
    if(!run)return
    const timer=setInterval(()=>void sync("status"),220)
    return ()=>clearInterval(timer)
  },[run?.id])
  function send(){
    if(!canSend||!state)return
    void sync("send",{id:crypto.randomUUID().replaceAll("-",""),text,expected_config_revision:state.config})
  }
  function open(id?:string){
    if(run||busy)return
    select(id);note("")
    if(!id)requestAnimationFrame(()=>input.current?.focus())
  }
  return <>
    <nav>
      <strong>Centaurus</strong>
      <button className="new" disabled={!!run||!!busy} onClick={()=>open()}>新建文本任务</button>
      <small>最近任务 · 仅在本机</small>
      <section>
        {items.length===0&&<p>发送后可在这里查看</p>}
        {items.map(i=><button key={i.id} aria-current={i.id===id} disabled={!!run||!!busy} onClick={()=>open(i.id)}>
          <span>{i.text}</span><small>{title(i)} · {new Date(i.created_at_ms).toLocaleDateString("zh-CN")}</small>
        </button>)}
      </section>
      <small>显示最近 8 条<br/>新任务不会带入历史</small>
    </nav>
    <main>
      <header>
        <div><b>{state?.model??"ChatGPT 文本任务"}</b><small>{state?.account??"个人空间"} · ChatGPT 套餐</small></div>
        <button disabled={!!busy||!!run||!state} onClick={()=>sync("usage")}>管理用量</button>
      </header>
      <article ref={article}>
        {notice&&<p role="alert">{notice}</p>}
        {restricted&&<p role="alert">{describe(restricted)}</p>}
        {!entry&&!run?<section className="compose">
          <small>WORK &nbsp; / &nbsp; 个人文本任务</small>
          <h1>这次想让 ChatGPT 做什么？</h1>
          <p>只发送你在这里输入的文字和固定指令。请勿粘贴仅限本机的内容。</p>
          {state&&!ready&&!restricted&&<p role="alert">关闭此窗口，在「个人模型」中完成套餐授权并选择模型。</p>}
          <div className="box">
            <textarea aria-label="本次输入" ref={input} autoFocus rows={5} spellCheck={false} disabled={!!busy||!ready}
              placeholder="输入文字，按 Ctrl + Enter 核对发送内容" value={text}
              onChange={e=>edit(e.target.value)}
              onKeyDown={e=>{
                if(e.key==="Enter"&&(e.ctrlKey||e.metaKey)&&!e.nativeEvent.isComposing){e.preventDefault();send()}
              }}/>
            <footer><small className={bytes>16384?"warn":""}>{bytes.toLocaleString("en-US")} / 16,384 字节</small>
              <button className="primary" disabled={!canSend} onClick={send}>{busy==="send"?"等待确认…":"核对并发送"}</button></footer>
          </div>
          <button className="example" disabled={!ready||!!busy||!!text} onClick={()=>{edit(sample);input.current?.focus()}}>试一句　{sample}</button>
        </section>:<section className="result">
          <small>本次输入</small><pre className="question">{entry?.text}</pre>
          <h2>{entry?.model??state?.model} · {entry?.account??state?.account}</h2>
          {run?<><small role="status">{run.stopping?"正在停止…":"正在生成，内容尚未核验"}</small>
            <pre>{run.partial}</pre></>:entry&&<>
            {entry.status==="completed"?<pre>{entry.answer}</pre>:<p>{entry.status==="stopped"?"已停止。":describe(entry.error)} 未自动重发。请求可能已产生用量。</p>}
            <div className="usage">1 次本机尝试 · 输入 {entry.input??"未知"} / 输出 {entry.output??"未知"} / 合计 {entry.total??"未知"} Token<br/>
              金额未提供，实际用量请在 ChatGPT 设置中核对。</div>
          </>}
        </section>}
      </article>
      {run?<footer><small>停止后仍可能产生用量。</small><button disabled={!!busy||run.stopping} onClick={()=>sync("stop",{id:run.id})}>停止生成</button></footer>:
        entry?<footer><b>{title(entry)}</b>
          {entry.status==="completed"&&entry.outcome==="pending"?<div>
            <button disabled={!!busy} onClick={()=>sync("review",{id,accept:false})}>不采纳</button>
            <button className="primary" disabled={!!busy} onClick={()=>sync("review",{id,accept:true})}>采纳回答</button>
          </div>:<button onClick={()=>open()}>开始新任务</button>}</footer>:
        <div className="privacy">回答保存在本机个人库。每次独立发送，不自动续问或切换到付费 API。</div>}
    </main>
  </>
}
createRoot(document.getElementById("root")!).render(<TextWork/>)
