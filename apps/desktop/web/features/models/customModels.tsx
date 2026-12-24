import {uiLocale} from "../../../shared/uiLocale"
import React,{useState,useEffect} from "react"
import {BotRail} from "../bots/botRail"
import {modelWork,type Work} from "../bots/botStatus"
import {defaultTools,validModel,type ProviderProfile,type ProviderTask,type ToolOptions} from "../../../shared/provider"

const notices:Record<string,string>={
  ERR_POLICY_CHANGED:"项目权限或模型配置已变更。请核对本机记录和厂商用量，避免重复发送。",
  ERR_PLAN_EXPIRED:"操作已超时。已发出的请求可能产生费用，请先核对厂商用量。",
  ERR_PROJECT_RULE:"当前项目不允许外发，请检查项目的驻留规则和模型权限。",
  ERR_CUSTOM_HTTP:"请求未成功，请检查厂商账户的密钥、模型权限和额度。",
  ERR_CUSTOM_INPUT:"请检查模型 ID、密钥及输入长度。",
  ERR_INVALID_REQUEST:"请检查模型 ID 和输入内容，移除不可见的控制字符。",
  ERR_TOOL_SELECTION:"请重新选择符合限制的本机资料。",
  ERR_CUSTOM_RESULT:"没有收到完整回答，未重试。厂商可能已计费。",
  ERR_CUSTOM_HISTORY:"无法核对本机任务记录，请刷新后再查看。请勿重复发送。",
  ERR_SCOPE_INVALID:"当前会话无权访问该记录，请返回工作台核对项目和会话。",
  ERR_IDEMPOTENCY_CONFLICT:"此任务已有验收结果，请刷新记录。",
  ERR_SERVICE_CLOSED:"本机服务已断开，请返回设置后重新打开。未自动重试。",
}
const modelExamples:Record<string,string[]>={
  OpenAI:["gpt-5.4","gpt-5.4-mini","o4-mini"],
  Claude:["claude-sonnet-4-5","claude-opus-4-1"],
  Gemini:["gemini-2.5-pro","gemini-2.5-flash"],
  DeepSeek:["deepseek-chat","deepseek-reasoner"],
}
function status(item:ProviderTask){
  if(item.status==="completed")return item.outcome==="accepted"?"已采纳":item.outcome==="rejected"?"未采纳":"待确认"
  return {running:"生成中",failed:"未完成",interrupted:"已中断",stopped:"已停止"}[item.status]
}
async function call(method:string,p:object={}){
  const r=await window.personalText.request(method,p)
  if(!r||r.error)throw Error(notices[r?.error]??"本机配置不可用，请检查系统加密服务和文件权限。")
  return r
}

export function CustomModels(){
  const [profiles,set]=useState<ProviderProfile[]>([])
  const [selected,select]=useState("OpenAI")
  const [activeModel,setActiveModel]=useState("")
  const [newModel,setNewModel]=useState("")
  const [staged,setStaged]=useState<Record<string,string[]>>({})
  const [drafts,setDrafts]=useState<Record<string,string>>({})
  const text=drafts[selected]??""
  const write=(next:string,provider=selected)=>setDrafts(prev=>({...prev,[provider]:next}))
  const [tools,setTools]=useState<ToolOptions>(defaultTools)
  const [tasks,setTasks]=useState<ProviderTask[]>([])
  const [historyAvailable,setHistoryAvailable]=useState(false)
  const [opened,show]=useState("")
  const entry=tasks.find(t=>t.id===opened)
  const [busy,lock]=useState("")
  const [notice,note]=useState("")
  const current=profiles.find(p=>p.id===selected)
  const configured=!!current?.models.length
  const listedModels=configured?current!.models:(staged[selected]??[])
  const inputModel=newModel.trim()
  const activeId=configured?(current!.models.includes(activeModel)?activeModel:current!.models[0]):""
  const ready=configured&&!!activeId&&!busy
  function choose(p:ProviderProfile){
    select(p.id)
    setActiveModel(prev=>p.models.includes(prev)?prev:(p.models[0]??""))
    setNewModel("")
    note("");show("");setTools(defaultTools)
  }
  async function refresh(id=opened){
    try{
      const {items}=await call("custom_history")
      setTasks(items)
      setHistoryAvailable(true)
      if(id&&!items.some((t:ProviderTask)=>t.id===id)){
        show("")
        note("此任务已不在最近记录中。请核对本机记录，避免重复发送。")
      }else show(id)
    }catch{
      setHistoryAvailable(false);setTasks([]);show("")
      throw Error(notices.ERR_CUSTOM_HISTORY)
    }
  }
  async function updateConfiguredModels(nextModels:string[],focusModel?:string){
    if(!current||busy||!nextModels.length)return
    lock("models");note("")
    try{
      await call("custom_models",{provider:current.id,models:nextModels,expected_config_revision:current.revision})
      const {profiles:all}=await call("custom_list")
      set(all)
      const updated=all.find((p:ProviderProfile)=>p.id===current.id)
      if(updated)setActiveModel(focusModel&&updated.models.includes(focusModel)?focusModel:(updated.models[0]??""))
      setNewModel("")
      note("已更新关联模型列表。")
    }catch(e){note(e instanceof Error?e.message:"更新未完成。")}
    finally{lock("")}
  }
  function addModelToList(idToAdd:string){
    const m=idToAdd.trim()
    if(!validModel(m)||!current||busy)return
    if(listedModels.includes(m)){
      if(configured)setActiveModel(m)
      setNewModel("")
      return
    }
    if(listedModels.length>=32){note("单个厂商最多关联 32 个模型。");return}
    if(configured){
      void updateConfiguredModels([...current.models,m],m)
    }else{
      setStaged(prev=>({...prev,[selected]:[...(prev[selected]??[]),m]}))
      setNewModel("")
      note("")
    }
  }
  function removeModelFromList(m:string){
    if(!current||busy)return
    if(configured){
      const next=current.models.filter(v=>v!==m)
      if(!next.length)return
      void updateConfiguredModels(next,activeId===m?next[0]:activeId)
    }else{
      setStaged(prev=>({...prev,[selected]:(prev[selected]??[]).filter(v=>v!==m)}))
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
      if(action==="send"&&current&&activeId){
        let result
        try{
          const specified=tools.policy!=="ask"||tools.files||tools.directory||tools.knowledge
          result=await call("custom_send",{provider:current.id,model:activeId,expected_config_revision:current.revision,text,
            ...(specified?{tools}:{})})
        }catch(e){
          // A failed/ambiguous attempt can still have a charge. Read the
          // journal, never retry or copy an old task into the composer.
          await refresh()
          throw e
        }finally{setTools(defaultTools)}
        if(result.cancelled){note("已取消。");return}
        write("",current.id)
        await refresh(result.id)
        return
      }
      if(action!=="list"&&current){
        const saveModels=action==="save"?
          (configured?current.models:[...new Set([...listedModels,...(validModel(inputModel)?[inputModel]:[])])]):
          [current.model]
        if(action==="save"&&!saveModels.length)return
        const r=await call("custom_"+action,{
          provider:current.id,model:saveModels[0],
          ...(action==="save"&&saveModels.length>1?{models:saveModels}:{}),
          expected_config_revision:current.revision,
        })
        if(r.cancelled){note("已取消。");return}
      }
      try{
        const {profiles:all}=await call("custom_list")
        set(all)
        const updated=all.find((p:ProviderProfile)=>p.id===selected)??all[0]
        if(updated){
          choose(updated)
          if(action==="save")setStaged(prev=>({...prev,[updated.id]:[]}))
        }
        if(action!=="list")note(action==="save"?"已保存在本机。":"已移除本机配置。")
      }finally{
        // The user can read and review local records without a working key.
        if(action==="list")await refresh()
      }
    }catch(e){note(e instanceof Error?e.message:"操作未完成。")}
    finally{lock("")}
  }
  useEffect(()=>{void run("list")},[])
  const canSaveKey=!!current&&!busy&&(configured||listedModels.length>0||validModel(inputModel))
  const activity=React.useMemo<Work[]>(()=>busy==="send"?
    [{slot:2,id:"request",title:"自定义模型",status:"unknown",note:"正在核对请求，尚未收到回执"}]:
    entry?[modelWork(entry,2,"自定义模型",status(entry))]:[],[busy,entry])
  return <>
    <nav className="custom-nav">
      <button className="back" disabled={!!busy} onClick={()=>run("back")}>返回设置</button>
      <small>自定义模型</small>
      <section aria-label="模型配置">{profiles.map(p=><button key={p.id} disabled={!!busy} aria-current={!entry&&p.id===selected} onClick={()=>choose(p)}>
        <span>{p.id}</span><small><span>{p.models.length>1?p.models[0]+" 等 "+p.models.length+" 个":p.model||"未配置"}</span></small></button>)}</section>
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
          <small><bdi>{entry.model}</bdi> · {new Date(entry.created_at_ms).toLocaleString(uiLocale())}</small>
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
        <div className="custom-card">
          <div className="custom-head">
            <h1>{selected}</h1>
            <span className={configured?"custom-badge ready":"custom-badge"}>{configured?"已配置 · "+current!.models.length+" 个模型":"未配置"}</span>
          </div>
          <p>同一把 API Key 可关联多个模型，保存密钥后增减模型无需重复输入密钥。密钥仅加密保存在这台电脑。</p>
          <small>{current?.url}</small>
          {current&&!configured&&<p>可先添加 1 个或多个模型 ID，再点下方按钮在 Windows 安全窗口输入 API Key。</p>}
          {notice&&<p role="status">{notice}</p>}
          {!!listedModels.length&&<div className="custom-chips" role="group" aria-label="已关联模型">
            {listedModels.map(m=>{
              const active=configured&&activeId===m
              return <span key={m} className={"custom-chip"+(active?" is-active":"")}>
                <button type="button" className="custom-chip-pick" disabled={!!busy||!configured}
                  title={configured?"点击选为本次发送模型":"保存 API Key 后生效"}
                  onClick={()=>setActiveModel(m)}>{m}</button>
                {(listedModels.length>1||!configured)&&<button type="button" className="custom-chip-del" disabled={!!busy}
                  aria-label={"移除 "+m} title="移除模型" onClick={()=>removeModelFromList(m)}>×</button>}
              </span>
            })}
          </div>}
          <label>模型 ID
            <div className="custom-model-input">
              <input spellCheck={false} autoComplete="off" disabled={!!busy||!current} maxLength={128}
                placeholder={"输入 "+selected+" 可用的模型 ID，例如 "+(modelExamples[selected]?.[0]??"")} value={newModel}
                onChange={e=>setNewModel(e.target.value)}
                onKeyDown={e=>{if(e.key==="Enter"&&validModel(inputModel)){e.preventDefault();addModelToList(inputModel)}}}/>
              <button type="button" disabled={!!busy||!current||!validModel(inputModel)} onClick={()=>addModelToList(inputModel)}>添加模型</button>
            </div>
          </label>
          {!!modelExamples[selected]?.length&&<div className="custom-examples">
            <small>常用型号参考（点击即添加）：</small>
            {modelExamples[selected].map(sample=>{
              const added=listedModels.includes(sample)
              return <button key={sample} type="button" disabled={!!busy||!current} aria-pressed={added}
                onClick={()=>added&&listedModels.length>1?removeModelFromList(sample):addModelToList(sample)}>
                {added?"✓ ":""}{sample}
              </button>
            })}
          </div>}
          <div className="custom-actions">
            {configured&&<button disabled={!!busy} onClick={()=>run("remove")}>移除配置</button>}
            <button className="primary" disabled={!canSaveKey}
              onClick={()=>run("save")}>{busy==="save"?"等待确认…":configured?"更新 API Key":"配置 API Key"}</button>
          </div>
        </div>
        <div className="custom-card">
          <h2>模型任务{activeId&&<small className="custom-active-model">当前模型 · {activeId}</small>}</h2>
          <p>发送前会先让你逐字确认输入内容与已授权的提示。回答和用量保存在当前对话中。</p>
          <textarea aria-label="自定义模型输入" disabled={!ready} rows={5} maxLength={16384} spellCheck={false}
            placeholder={ready?"输入要发送给 "+selected+"（"+activeId+"）的文字":"请先保存配置"} value={text} onChange={e=>{write(e.target.value);show("")}}/>
          {configured&&<details style={{marginTop:14}}>
            <summary style={{cursor:"pointer"}}>本次辅助工具 · {tools.policy==="deny"?"已关闭":tools.policy==="allow"?"允许辅助计算与查工具":"每次调用前先问我"}
              {(tools.files||tools.directory||tools.knowledge)&&" · 已勾选本机资料"}</summary>
            <label style={{marginTop:10}}>计算、统计、分组和工具发现
              <select aria-label="本次工具权限" value={tools.policy} disabled={!ready}
                style={{marginLeft:12,padding:"5px 8px",borderRadius:6,color:"inherit",background:"var(--soft)",border:"1px solid var(--line)"}}
                onChange={e=>{
                  const policy=e.target.value as ToolOptions["policy"]
                  setTools({...(policy==="deny"?defaultTools:tools),policy})
                }}>
                <option value="ask">逐次确认</option><option value="allow">本次允许</option><option value="deny">关闭全部工具</option>
              </select>
            </label>
            {tools.policy!=="deny"&&<>
              <p>勾选后，在系统窗口选择本次资料。文件片段和目录名称每次都需核对才能发送。知识匹配内容只在本机查看。</p>
              {([["files","文件片段"],["directory","所选目录中的文件名"],["knowledge","本机知识检索"]] as const).map(([key,label])=>
                <label key={key} style={{marginTop:8,display:"flex",alignItems:"center",gap:8}}>
                  <input type="checkbox" disabled={!ready} checked={tools[key]} style={{width:16,height:16,margin:0,padding:0}}
                    onChange={e=>setTools({...tools,[key]:e.target.checked})}/>{label}
                </label>)}
            </>}
            <small>本次发送或取消后恢复默认设置。</small>
          </details>}
          <div className="custom-actions">
            <small>由 {selected} API 计费</small>
            <button className="primary" disabled={!ready||!text.trim()||new TextEncoder().encode(text).length>16384}
              onClick={()=>{show("");void run("send")}}>{busy==="send"?"处理中…":"核对并发送"}</button>
          </div>
        </div>
      </section></article>}
    </main>
    <BotRail names={["协作助手","规划助手","文本助手"]} scope="当前模型任务" rows={activity} unavailable={!historyAvailable}/>
  </>
}
