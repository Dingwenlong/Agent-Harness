import React,{useState,useEffect} from "react"
type Provider={id:string;model:string;url:string}
const examples:Record<string,string>={Claude:"输入账号可用的 Claude 模型 ID",Gemini:"例如 gemini-helium",DeepSeek:"例如 deepseek-flash"}
export function CustomModels(){
  const [profiles,set]=useState<Provider[]>([])
  const [selected,select]=useState("Claude")
  const [model,edit]=useState("")
  const [key,secret]=useState("")
  const [text,write]=useState("")
  const [result,show]=useState("")
  const [busy,lock]=useState("")
  const [notice,note]=useState("")
  const current=profiles.find(p=>p.id===selected)
  const dirty=!!key||current?.model!==model.trim()
  const ready=current?.model&&!dirty&&!busy
  function choose(id:string,all=profiles){
    select(id);edit(all.find(p=>p.id===id)?.model??"");secret("");note("");write("");show("")
  }
  const call=async(method:string,p:object={})=>{
    const r=await window.personalText.request(method,p)
    if(!r||r.error)throw Error(r?.error==="ERR_POLICY_CHANGED"?"当前项目禁止模型调用或权限已变更，未发送。":
      r?.error==="ERR_CUSTOM_HTTP"?"厂商返回 HTTP "+r.status+"。请检查密钥、模型权限和额度。":
      r?.error==="ERR_CUSTOM_INPUT"?"请检查模型 ID、密钥及输入长度。":r?.error==="ERR_CUSTOM_RESULT"?
      "没有收到完整的文本回答，未重试。厂商可能已计费。":"本机配置不可用，请检查系统加密服务和文件权限。")
    return r
  }
  async function run(action:string){
    if(busy)return
    lock(action);note("")
    try{
      if(action==="back"){await call("back");return}
      if(action!=="list"){
        const r=await call("custom_"+action,{provider:selected,...(action==="save"?{model:model.trim(),key:key.trim()}:action==="send"?{model,text}:{})})
        if(r.cancelled){note("已取消。");return}
        if(action==="send"){show(r.answer);return}
      }
      const {profiles:all}=await call("custom_list")
      set(all);choose(selected,all)
      if(action!=="list")note(action==="save"?"已保存在本机。":"已移除本机配置。")
    }catch(e){note(e instanceof Error?e.message:"操作未完成。")}
    finally{lock("")}
  }
  useEffect(()=>{void run("list")},[])
  return <>
    <nav>
      <button className="back" disabled={!!busy} onClick={()=>run("back")}>‹　返回设置</button>
      <small>自定义模型</small>
      <section>{profiles.map(p=><button key={p.id} disabled={!!busy} aria-current={p.id===selected} onClick={()=>choose(p.id)}>
        <span>{p.id}</span><small>{p.model||"未配置"}</small></button>)}</section>
      <small>使用各厂商的 API 账户单独计费</small>
    </nav>
    <main><header><b>自定义模型</b><small>仅在本机保存配置</small></header>
      <article><section className="custom-model">
        <h1>{selected}</h1>
        <p>使用自己的 API Key。密钥由 Windows 加密保存，仅发送给下方官方服务。</p>
        <small>{current?.url}</small>
        {notice&&<p role="status">{notice}</p>}
        <label>模型 ID<input spellCheck={false} disabled={!!busy} maxLength={128} placeholder={examples[selected]} value={model} onChange={e=>edit(e.target.value)}/></label>
        <label>API Key<input type="password" disabled={!!busy} autoComplete="new-password" maxLength={4096}
          placeholder={current?.model?"已保存，留空继续使用":"输入 "+selected+" API Key"} value={key} onChange={e=>secret(e.target.value)}/></label>
        <div className="custom-actions">
          {current?.model&&<button disabled={!!busy} onClick={()=>run("remove")}>移除配置</button>}
          <button className="primary" disabled={!current||!!busy||!dirty||!model.trim()||(!key.trim()&&!current.model)} onClick={()=>run("save")}>保存配置</button>
        </div>
        <h2>单次文本任务</h2>
        <p>只发送本次输入。不会带入历史、项目和画布内容，关闭页面后清除回答。</p>
        <textarea aria-label="自定义模型输入" disabled={!ready} rows={5} maxLength={16384} spellCheck={false}
          placeholder={ready?"输入要发送给 "+selected+" 的文字":"请先保存配置"} value={text} onChange={e=>{write(e.target.value);show("")}}/>
        <div className="custom-actions">
          <small>由 {selected} API 计费</small>
          <button className="primary" disabled={!ready||!text.trim()||new TextEncoder().encode(text).length>16384}
            onClick={()=>{show("");void run("send")}}>{busy==="send"?"处理中…":"核对并发送"}</button>
        </div>
        {result&&<pre>{result}</pre>}
      </section></article>
    </main>
  </>
}
