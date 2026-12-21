import {useEffect,useRef,useState} from "react"
import {Search,Sparkles,Undo2} from "lucide-react"
import {checkLabels,type CheckId,type Reflection} from "../reflection"
import type {TaskRow} from "../projectTasks"
import {Sheet} from "./centaurus"
import "./projectLearning.css"

type Entry={id:string;label:string;origin:string;state:string;quality:string;count:number;value:string}
type Target="preference"|"skill"
type Prompt={source:string;version:number;prefix:string;state?:"draft"|"approved"|"expired";id?:string;text?:string}
type Memory={revision:number;mode:string;items:Entry[];summary:string;cache:string;local:string[];remote:string[];remoteAllowed:boolean;prompts:Partial<Record<Target,Prompt>>}
type Skill={slug:string;version:number;name:string;digest:string;scripts:false}
type Turn={memory:Memory;skill:(Skill&{body:string})|null}
type Source={id:string;title:string}
export type LearningScope={space:string;session:string;project:string;task?:Source;tab:"memory"|"learn";title?:string}
export const canLearn=(t:TaskRow)=>t.state==="completed"&&t.outcome==="accepted"&&!!t.hash&&
  !t.invalidated&&!t.withdrawn&&!t.paused&&!t.parent

const preferences=[
  ["concise","简洁回答，先给结论"],["detailed","详细说明步骤与依据"],
  ["list","优先整理为清单"],["report","优先整理为报告"],["code","优先给出代码示例"]
]

type Save=(input:object,message:string)=>void
function validText(s:string){
  return !!s.trim()&&[...s.trim()].length<=240&&new TextEncoder().encode(s.trim()).length<=720
}
function CloudPrompt({target,card,allowed,save,draft,onDraft}:{
  target:Target;card:Prompt;allowed:boolean;save:Save;draft?:string;onDraft:(value:string|undefined)=>void
}){
  // Never prefill a sendable field from a local note, skill or task.
  const value=draft??card.text??""
  const updated=value.trim()!==(card.text??"")
  const name=target==="skill"?"技能提示":"偏好提示"
  return <section className="learning-card learning-prompt">
    <strong>云端{name} · v{card.version}</strong>
    <small>另写一条可发给模型的通用指引。不要复制本机原文、专有名称或敏感数据。</small>
    <form onSubmit={e=>{
      e.preventDefault()
      if(validText(value)&&updated)save({action:"draft_prompt",target,source:card.source,text:value.trim()},"草稿已保存。核对并授权后才会发送。")
    }}>
      <label>脱敏后的{name}<input className="field" value={value} onChange={e=>onDraft(e.target.value)}
        autoComplete="off" placeholder={target==="skill"?"例如，先归类，再列出每类缺口和检查方法":"例如，用简短段落解释变化，并注明单位"}/></label>
      <div className="row learning-form-foot"><small className="grow">最多 240 字。保存修改会撤销上次授权。</small>
        <button className="outline" disabled={!updated||!validText(value)}>保存提示草稿</button>
      </div>
    </form>
    {card.id&&<>
      <small>{card.state==="approved"?"已授权 · 本会话发送前仍可核对":card.state==="expired"?"授权已失效，请重新编写":"待核对 · 尚未外发"}</small>
      <p className="learning-review">{card.prefix}{card.text}</p>
      <div className="row learning-form-foot">
        <button className="ct-minor" onClick={()=>{onDraft(undefined);save({action:"revoke_prompt",target},"已清除提示，后续请求不会使用。")}}>
          {card.state==="approved"?"撤销云端授权":"丢弃草稿"}
        </button>
        {card.state==="draft"&&<button className="primary" disabled={!allowed||updated}
          onClick={()=>save({action:"review_prompt",target,draft:card.id},"已授权，仅用于当前会话。")}>核对并授权</button>}
      </div>
    </>}
    {!allowed&&<small>当前会话尚未获准使用云端模型，可以先保存草稿。</small>}
  </section>
}

export function LearningSheet({scope,close}:{scope:LearningScope;close:()=>void}){
  const {space,session}=scope
  const [tab,select]=useState(scope.tab)
  const [turn,setTurn]=useState<Turn>()
  const [tasks,setTasks]=useState<Source[]>(scope.task?[scope.task]:[])
  const [task,pick]=useState(scope.task?.id)
  const [title,rename]=useState(scope.title??"")
  const [query,find]=useState("")
  const [skills,list]=useState<Skill[]>()
  const [revision,refresh]=useState(0)
  const [value,choose]=useState("concise")
  const [remote,permit]=useState(false)
  const [instruction,write]=useState("")
  const [proposal,suggest]=useState<Reflection>()
  const [checks,setChecks]=useState<CheckId[]>([])
  const [correction,correct]=useState("")
  const [promptDrafts,setPromptDrafts]=useState<Record<string,string>>({})
  const [busy,wait]=useState(true)
  const [error,warn]=useState("")
  const [notice,tell]=useState("")
  const lock=useRef(false)
  const memory=turn?.memory, loaded=turn?.skill
  const call=(kind:"turn"|"learn"|"memory",input:object)=>window.harness.projects.learning({space,session,kind,input})
  const read=():Promise<Turn>=>call("turn",memory?{cache:memory.cache}:{})
  const search=async(text:string):Promise<Skill[]>=>{
    const result=await call("learn",{op:"search",query:text.trim()})
    return result.items.filter((entry:Skill)=>entry.scripts===false)
  }
  useEffect(()=>{
    let current=true
    if(!scope.task){
      void call("learn",{op:"sources"}).then(({items}:{items:Source[]})=>{
        if(current){setTasks(items);pick(items[0]?.id)}
      }).catch(()=>{if(current)warn("无法读取最近验收记录，请从任务详情提炼技能。")})
    }
    void read().then(result=>{if(current)setTurn(result)})
      .catch(()=>{if(current)warn("无法读取会话记忆，请重新打开此会话。")})
      .finally(()=>{if(current)wait(false)})
    return ()=>{current=false}
  },[space,session])
  useEffect(()=>{
    if(tab!=="learn")return
    let current=true
    list(undefined)
    const timer=setTimeout(()=>{
      void search(query).then(result=>{if(current)list(result)})
        .catch(()=>{if(current){list([]);warn("读取本机技能失败，请重新查询。")}})
    },query?200:0)
    return ()=>{current=false;clearTimeout(timer)}
  },[tab,query,revision])

  async function reflect(){
    if(!memory||lock.current||busy)return
    lock.current=true;wait(true);warn("");tell("")
    try{
      const response=await window.harness.openWork("reflect")
      if(response.status!=="closed"){
        warn(response.status==="setup"?"请先在设置中连接 ChatGPT 套餐并选择模型。":"无法打开复盘，请先核对当前会话。")
        return
      }
      if(!response.reflection)return
      // Recheck the original active session before displaying any suggestion.
      setTurn(await read())
      suggest(response.reflection)
      setChecks([])
      tell("复盘建议已带回。可选择写入草稿或为技能增加核对项，尚未保存。")
    }catch{warn("会话已变化，请重新打开记忆与技能。")}
    finally{lock.current=false;wait(false)}
  }

  async function update(kind:"learn"|"memory",input:object,message:string){
    if(!memory||busy||lock.current)return
    lock.current=true;wait(true);warn("");tell("")
    try{
      const result=await call(kind,kind==="memory"?{...input,revision:memory.revision}:input)
      if(result.cancelled){
        setTurn(await read())
        tell(kind==="learn"&&"op" in input&&input.op==="draft"?"已取消发布。若重新提炼了当前技能，请重新核对云端提示。":"已取消，本次设置未变更。")
        return
      }
      if(kind==="memory"){
        permit(false)
        if("action" in input&&input.action==="note")write("")
        if("action" in input&&input.action==="correct")correct("")
        if("action" in input&&(input.action==="draft_prompt"||input.action==="revoke_prompt")&&"target" in input){
          const prefix=String(input.target)+":"
          setPromptDrafts(prev=>Object.fromEntries(Object.entries(prev).filter(([k])=>!k.startsWith(prefix))))
        }
      }
      if(kind==="learn"&&"op" in input&&input.op==="draft"){
        rename("");find("");setChecks([])
      }
      if(kind==="learn")refresh(n=>n+1)
      setTurn(await read())
      tell(message)
    }catch{
      warn("action" in input&&input.action==="draft_prompt"?"提示未保存。请另写至少 4 个字，不要包含原文、密钥、链接或文件路径。":"请核对会话权限、验收状态和当前版本，再重试。")
      try{setTurn(await read())}catch{setTurn(undefined)}
    }finally{lock.current=false;wait(false)}
  }
  const save=(input:object,message:string)=>void update("memory",input,message)
  const learn=(input:object,message:string)=>void update("learn",input,message)
  const name=title.trim()
  const valid=/^[\p{L}\p{N} _·（）()-]{0,48}$/u.test(name)
  const prompt=(target:Target)=>{
    const card=memory?.prompts?.[target]
    if(!card)return null
    const key=target+":"+card.source+":"+(card.id??"")
    return <CloudPrompt key={key} target={target} card={card} allowed={!!memory?.remoteAllowed} save={save}
      draft={promptDrafts[key]} onDraft={next=>setPromptDrafts(prev=>{
        if(next===undefined){const copy={...prev};delete copy[key];return copy}
        return {...prev,[key]:next}
      })}/>
  }
  const source=task&&<label>已验收的任务<select className="field" value={task} onChange={e=>{pick(e.target.value);correct("");setChecks([])}}>
    {tasks.map(t=><option key={t.id} value={t.id}>{t.title}</option>)}
  </select></label>
  return <Sheet title="记忆与技能" variant="drawer" close={()=>{if(!lock.current)close()}}>
    <div className="learning-sheet" aria-busy={busy}>
      <div className="learning-context"><small>{scope.project} · 当前会话</small></div>
      <div className="row learning-switch">
        {(["memory","learn"] as const).map(k=><button key={k} disabled={busy} aria-pressed={tab===k}
          onClick={()=>{select(k);warn("");tell("")}}>{k==="memory"?"会话记忆":"本机技能"}</button>)}
      </div>
      {error&&<p className="ct-ref-warning" role="alert">{error}</p>}
      {notice&&<p role="status">{notice}</p>}
      {!turn&&busy&&<p>正在读取本机会话…</p>}
      {memory&&<fieldset disabled={busy}>
        <section className="learning-summary">
          <strong>下一轮可用</strong>
          <p>{memory.local.join("、")||"尚未设置偏好"}</p>
          {!!memory.remote.length&&<details><summary>已授权的云端提示 · {memory.remote.length} 条</summary><pre>{memory.remote.join("\n")}</pre></details>}
          {loaded?.scripts===false?<details><summary>已加载 · {loaded.name} v{loaded.version}</summary>
            <pre>{loaded.body}</pre></details>:<small>未加载技能</small>}
          <details><summary>会话摘要 · 仅在本机</summary><pre>{memory.summary||"暂无摘要"}</pre></details>
        </section>
        <section className="learning-card learning-reflect">
          <div className="row spread"><strong>AI 复盘</strong>
            <button type="button" className="outline" onClick={()=>void reflect()}><Sparkles size={14}/>用 ChatGPT 复盘</button>
          </div>
          <small>另写脱敏案例，按次核对发送。任务原文、纠正记录和技能留在本机。</small>
          {proposal&&<>
            <p>{proposal.cause}</p>
            <p className="learning-review">{proposal.preference}</p>
            <div className="row learning-form-foot">
              <button type="button" className="outline" disabled={!!instruction.trim()&&instruction!==proposal.preference}
                onClick={()=>{write(proposal.preference);select("memory");tell("请核对下方本机偏好，保存后才会生效。")}}>填入本机偏好</button>
              <button type="button" className="ct-minor" onClick={()=>{select("learn");tell("")}}>查看技能核对项</button>
              <button type="button" className="ct-minor" onClick={()=>{suggest(undefined);setChecks([]);tell("")}}>收起建议</button>
            </div>
          </>}
        </section>
        {tab==="memory"?<>
          <form className="learning-card" onSubmit={e=>{e.preventDefault()
            if(validText(instruction))save({action:"note",text:instruction.trim()},"偏好已保存，仅在本机使用。")
          }}>
            <label>本机偏好<input className="field" value={instruction} autoComplete="off" onChange={e=>write(e.target.value)}
              placeholder="例如，说明变更时先写影响范围，再列验证办法"/></label>
            <div className="row learning-form-foot"><small className="grow">最多 240 字。保存后替换本会话上一条文字偏好。</small>
              <button className="primary" disabled={!validText(instruction)}>保存本机偏好</button></div>
          </form>
          <div className="learning-card">
            <label>学习模式<select className="field" value={memory.mode}
              onChange={e=>save({action:"mode",mode:e.target.value},"学习模式已更新。")}>
              <option value="hybrid">混合学习</option><option value="deep_dialectic">深度辩证</option>
            </select></label>
          </div>
          {!!memory.items.length&&<div className="learning-card learning-list">
            {memory.items.map(m=>{
              const active=m.state==="current"
              const tone=!active?"muted":m.quality!=="active"?"warn":memory.remote.includes(m.label)?"accent":"ok"
              const status=!active?(m.state==="suppressed"?"已撤销":"已失效"):
                m.quality==="quarantined"?"暂停使用":m.quality==="downranked"?"已降权":
                  memory.remote.includes(m.label)?"可用于授权的云端请求":"仅本机"
              return <div className="row learning-line" key={m.id}>
                <span className="grow">
                  <span className="learning-item-title">{m.label}</span>
                  <small className="learning-meta">
                    <span>{m.origin==="explicit_default"?"明确偏好":"自动学习 · "+m.count+" 份依据"}</span>
                    <span className={"learning-badge "+tone}>{status}</span>
                  </small>
                </span>
                {active&&m.value==="instruction"&&<button className="ct-minor" onClick={()=>write(m.label)}>{m.origin==="explicit_default"?"编辑":"编辑采纳"}</button>}
                {active&&<button className="ct-minor" onClick={()=>save({action:"undo",id:m.id},"已撤销，不会自动恢复。")}><Undo2 size={14}/>撤销</button>}
                {(!active||m.quality!=="active")&&
                  <button className="ct-minor" onClick={()=>save({action:"restore",id:m.id},"已恢复为本机偏好。")}>恢复</button>}
              </div>
            })}
          </div>}
          {prompt("preference")}
          <form className="learning-card" onSubmit={e=>{e.preventDefault();save({action:"set",value,remote:remote&&memory.remoteAllowed===true},"明确偏好已更新。")}}>
            <label>设置明确偏好<select className="field" value={value} onChange={e=>{choose(e.target.value);permit(false)}}>
              {preferences.map(([v,text])=><option key={v} value={v}>{text}</option>)}
            </select></label>
            <div className="row learning-form-foot">
              <label className="row grow"><input type="checkbox" disabled={!memory.remoteAllowed} checked={remote&&!!memory.remoteAllowed} onChange={e=>permit(e.target.checked)}/>
                {memory.remoteAllowed?"允许已授权的云端请求使用此偏好":"仅在本机使用 · 项目尚未授权云端"}</label>
              <button className="outline">保存偏好</button>
            </div>
            {remote&&memory.remoteAllowed&&<small>发送前可核对这条偏好。摘要、技能和其他本机内容仍留在本机。</small>}
          </form>
          {source&&<div className="learning-card">{source}<div className="row learning-form-foot">
            <small className="grow">这次交付符合偏好吗？</small>
            {[true,false].map(positive=><button key={String(positive)} className="outline"
              onClick={()=>save({action:"feedback",task,positive},"已记录反馈。")}>{positive?"符合":"不符合"}</button>)}
          </div>
          <form className="learning-correction" onSubmit={e=>{e.preventDefault()
            if(validText(correction))save({action:"correct",task,text:correction.trim()},"已记录纠正。不同任务反复出现的要求可成为本机参考。")
          }}>
            <label>下次应该怎么做？<input className="field" autoComplete="off" value={correction} onChange={e=>correct(e.target.value)}
              placeholder="例如，先按日期排序，再标出延期事项"/></label>
            <small>同一任务只取最后一次纠正。两项独立验收出现相同要求后形成参考，不覆盖明确偏好。</small>
            <div className="row learning-form-foot">
              <button type="button" className="ct-minor" onClick={()=>save({action:"correct",task,text:""},"已撤回这项任务的纠正。")}>撤回纠正</button>
              <button className="outline" disabled={!validText(correction)||[...correction.trim()].length<4}>记录纠正</button>
            </div>
          </form></div>}
        </>:<>
          {source?<form className="learning-card" onSubmit={e=>{
            e.preventDefault()
            if(valid)learn({op:"draft",task,...(name?{name}:{}),...(checks.length?{checks}:{})},"技能已发布。需要使用时，请在下方加载。")
          }}>
            {source}
            {proposal&&<div className="learning-checks">
              <strong>复盘建议 · 额外核对项</strong>
              <small>仅将勾选项加入这份技能草案。切换来源后需重新勾选。</small>
              {proposal.checks.map(key=><label key={key}><input type="checkbox" checked={checks.includes(key)}
                onChange={e=>setChecks(e.target.checked?proposal.checks.filter(k=>k===key||checks.includes(k)):checks.filter(k=>k!==key))}/>
                {checkLabels[key]}</label>)}
            </div>}
            <label>技能名称<input className="field" value={title} maxLength={48} onChange={e=>rename(e.target.value)}
              placeholder="可选，留空自动命名"/></label>
            {!valid&&<p role="alert">名称最多 48 字，可用文字、数字、空格和 - _ · （ ）</p>}
            <div className="row learning-form-foot"><small className="grow">核对后发布，同名技能保留旧版本。也可输入 /learn。</small>
              <button className="primary" disabled={!valid}><Sparkles size={15}/>提炼技能</button>
            </div>
          </form>:<div className="learning-card"><p>请先验收一项本机任务，再从任务详情提炼技能，或在对应会话输入 /learn。</p></div>}
          <div className="learning-card learning-list">
            <label className="row learning-search"><Search size={15}/>查找项目技能<input className="field" type="search" value={query} maxLength={64}
              onChange={e=>{warn("");find(e.target.value)}} placeholder="输入技能名称"/></label>
            {loaded&&<button className="ct-minor" onClick={()=>learn({op:"unload"},"本会话已卸载技能。")}>卸载当前技能</button>}
            {skills?.map(({slug,version,digest,name})=><div className="row learning-line" key={digest}>
              <span className="grow learning-item-title">{name} · v{version}</span>
              {digest===loaded?.digest?<span className="learning-badge ok">已加载</span>:
                <button className="outline" onClick={()=>learn({op:"load",slug,version,digest},"已加载到当前会话。")}>加载</button>}
            </div>)}
            {!skills?.length&&<p>{skills?"没有匹配的技能":"正在查询…"}</p>}
            <small>技能正文仅在本机参考，不执行脚本。加载后可单独编写云端提示，卸载或版本变化后需重新授权。</small>
          </div>
          {loaded&&prompt("skill")}
        </>}
      </fieldset>}
    </div>
  </Sheet>
}
