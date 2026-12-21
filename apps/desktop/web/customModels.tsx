import React,{useState,useEffect} from "react"
import {validModel,type ProviderProfile,type ProviderTask} from "../provider"

const notices:Record<string,string>={
  ERR_POLICY_CHANGED:"项目权限或模型配置已变更。请核对本机记录和厂商用量，避免重复发送。",
  ERR_PLAN_EXPIRED:"操作已超时。已发出的请求可能产生费用，请先核对厂商用量。",
  ERR_PROJECT_RULE:"当前项目不允许外发，请检查项目的驻留规则和模型权限。",
  ERR_CUSTOM_HTTP:"请求未成功，请检查厂商账户的密钥、模型权限和额度。",
  ERR_CUSTOM_INPUT:"请检查模型 ID、密钥及输入长度。",
  ERR_INVALID_REQUEST:"请检查模型 ID 和输入内容，移除不可见的控制字符。",
  ERR_CUSTOM_RESULT:"没有收到完整回答，未重试。厂商可能已计费。",
  ERR_CUSTOM_HISTORY:"无法核对本机任务记录，请刷新后再查看。请勿重复发送。",
  ERR_SCOPE_INVALID:"当前会话无权访问该记录，请返回工作台核对项目和会话。",
  ERR_IDEMPOTENCY_CONFLICT:"此任务已有验收结果，请刷新记录。",
  ERR_SERVICE_CLOSED:"本机服务已断开，请返回设置后重新打开。未自动重试。",
}
function status(item:ProviderTask){
  if(item.status==="completed")return item.outcome==="accepted"?"已采纳":item.outcome==="rejected"?"未采纳":"待验收"
  return {running:"生成中",failed:"未完成",interrupted:"已中断",stopped:"已停止"}[item.status]
}
async function call(method:string,p:object={}){
  const r=await window.personalText.request(method,p)
  if(!r||r.error)throw Error(notices[r?.error]??"本机配置不可用，请检查系统加密服务和文件权限。")
  return r
}

export function CustomModels(){
  const [profiles,set]=useState<ProviderProfile[]>([])
  const [selected,select]=useState("Claude")
  const [model,edit]=useState("")
  const [text,write]=useState("")
  const [tasks,setTasks]=useState<ProviderTask[]>([])
  const [opened,show]=useState("")
  const entry=tasks.find(t=>t.id===opened)
  const [busy,lock]=useState("")
  const [notice,note]=useState("")
  const current=profiles.find(p=>p.id===selected)
  const modelId=model.trim()
  const ready=current?.model&&current.model===modelId&&!busy
  function choose(p:ProviderProfile){
    select(p.id);edit(p.model);note("");write("");show("")
  }
  async function refresh(id=opened){
    try{
      const {items}=await call("custom_history")
      setTasks(items)
      if(id&&!items.some((t:ProviderTask)=>t.id===id)){
        show("")
        note("此任务已不在最近记录中。请核对本机记录，避免重复发送。")
      }else show(id)
    }catch{
      setTasks([]);show("")
      throw Error(notices.ERR_CUSTOM_HISTORY)
    }
  }
  async function run(action:"back"|"list"|"save"|"remove"|"send"|"refresh"|"review",accept?:boolean){
    if(busy)return
    lock(action);note("")
    try{
      if(action==="back"){await call("back");return}
      if(action==="refresh"){await refresh();return}
      if(action==="review"){
        if(entry?.status!=="completed"||entry.outcome!=="pending"||typeof accept!=="boolean")return
        try{await call("custom_review",{id:entry.id,accept})}
        finally{await refresh()}
        return
      }
      if(action==="send"&&current){
        let result
        try{
          result=await call("custom_send",{provider:current.id,model:modelId,expected_config_revision:current.revision,text})
        }catch(e){
          // A failed/ambiguous attempt can still have a charge. Read the
          // journal, never retry or copy an old task into the composer.
          await refresh()
          throw e
        }
        if(result.cancelled){note("已取消。");return}
        write("")
        await refresh(result.id)
        return
      }
      if(action!=="list"&&current){
        const r=await call("custom_"+action,{
          provider:current.id,model:action==="remove"?current.model:modelId,
          expected_config_revision:current.revision,
        })
        if(r.cancelled){note("已取消。");return}
      }
      try{
        const {profiles:all}=await call("custom_list")
        set(all)
        choose(all.find((p:ProviderProfile)=>p.id===selected))
        if(action!=="list")note(action==="save"?"已保存在本机。":"已移除本机配置。")
      }finally{
        // The user can read and review local records without a working key.
        if(action==="list")await refresh()
      }
    }catch(e){note(e instanceof Error?e.message:"操作未完成。")}
    finally{lock("")}
  }
  useEffect(()=>{void run("list")},[])
  return <>
    <nav className="custom-nav">
      <button className="back" disabled={!!busy} onClick={()=>run("back")}>返回设置</button>
      <small>自定义模型</small>
      <section aria-label="模型配置">{profiles.map(p=><button key={p.id} disabled={!!busy} aria-current={!entry&&p.id===selected} onClick={()=>choose(p)}>
        <span>{p.id}</span><small><span>{p.model||"未配置"}</span></small></button>)}</section>
      <small>当前会话 · 最近 8 条</small>
      <section aria-label="API 任务历史">
        {tasks.map(t=><button key={t.id} disabled={!!busy} aria-current={entry?.id===t.id}
          onClick={()=>{show(t.id);note("")}}>
          <span><bdi>{t.text}</bdi></span><small>{t.account} · {status(t)}</small>
        </button>)}
        {!tasks.length&&!busy&&<p>暂无记录</p>}
      </section>
      <small>使用各厂商的 API 账户单独计费</small>
    </nav>
    <main><header><b>{entry?"文本任务 · "+entry.account:"自定义模型"}</b>
      <button disabled={!!busy} onClick={()=>run("refresh")}>刷新本机记录</button>
    </header>
      {entry?<><article key={entry.id}>
        {notice&&<p role="alert">{notice}</p>}
        <section className="result" aria-label="API 任务详情">
          <small><bdi>{entry.model}</bdi> · {new Date(entry.created_at_ms).toLocaleString("zh-CN")}</small>
          <h2>本次输入</h2>
          <pre className="question">{entry.text}</pre>
          {entry.status==="completed"?<><h2>回答</h2><pre>{entry.answer}</pre></>:
            <p>{status(entry)}。本机不会自动重发，请核对厂商用量。</p>}
          <div className="usage">输入 {entry.input??"未知"} / 输出 {entry.output??"未知"} / 合计 {entry.total??"未知"} Token</div>
        </section>
      </article>
      <footer>
        <div className="decision"><b>{status(entry)}</b><small>验收仅保存在当前会话，不会再次调用模型。</small></div>
        {entry.status==="completed"&&entry.outcome==="pending"?<div>
          <button disabled={!!busy} onClick={()=>run("review",false)}>不采纳</button>
          <button className="primary" disabled={!!busy} onClick={()=>run("review",true)}>采纳回答</button>
        </div>:null}
        <button disabled={!!busy} onClick={()=>{show("");note("")}}>返回输入</button>
      </footer></>:<article><section className="custom-model">
        <h1>{selected}</h1>
        <p>填写模型 ID 后，在单独的 Windows 窗口输入 API Key。密钥由 Windows 加密保存，仅用于下方官方服务。</p>
        <small>{current?.url}</small>
        {current&&!current.model&&<p>旧版密钥不会自动导入。升级后首次使用请重新输入。</p>}
        {notice&&<p role="status">{notice}</p>}
        <label>模型 ID<input spellCheck={false} autoComplete="off" disabled={!!busy||!current} maxLength={128}
          placeholder={"请输入 "+selected+" 账户可用的模型 ID"} value={model} onChange={e=>edit(e.target.value)}/></label>
        <div className="custom-actions">
          {current?.model&&<button disabled={!!busy} onClick={()=>run("remove")}>移除配置</button>}
          <button className="primary" disabled={!current||!!busy||!validModel(modelId)}
            onClick={()=>run("save")}>{busy==="save"?"等待确认…":current?.model?"更新模型或密钥":"配置 API Key"}</button>
        </div>
        <h2>模型任务</h2>
        <p>发送前核对本次输入和明确允许的偏好。模型可请求计算、统计或分组，每步需确认，最多 6 轮。回答和用量保存在本机会话中。</p>
        <textarea aria-label="自定义模型输入" disabled={!ready} rows={5} maxLength={16384} spellCheck={false}
          placeholder={ready?"输入要发送给 "+selected+" 的文字":"请先保存配置"} value={text} onChange={e=>{write(e.target.value);show("")}}/>
        <div className="custom-actions">
          <small>由 {selected} API 计费</small>
          <button className="primary" disabled={!ready||!text.trim()||new TextEncoder().encode(text).length>16384}
            onClick={()=>{show("");void run("send")}}>{busy==="send"?"处理中…":"核对并发送"}</button>
        </div>
      </section></article>}
    </main>
  </>
}
