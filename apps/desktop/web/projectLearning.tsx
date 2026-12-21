import {useEffect,useRef,useState} from "react"
import {Search,Sparkles,Undo2} from "lucide-react"
import type {TaskRow} from "../projectTasks"
import {Sheet} from "./centaurus"
import "./projectLearning.css"

type Entry={id:string;label:string;origin:string;state:string;quality:string;count:number}
type Memory={revision:number;mode:string;items:Entry[];summary:string;cache:string;local:string[];remote:string[];remoteAllowed:boolean}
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

// A snapshot is for display only. Neither the summary nor the skill body is
// copied into the draft. Mutations send stable identifiers and revisions.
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

  async function update(kind:"learn"|"memory",input:object,message:string){
    if(!memory||busy||lock.current)return
    lock.current=true;wait(true);warn("");tell("")
    try{
      const result=await call(kind,kind==="memory"?{...input,revision:memory.revision}:input)
      if(result.cancelled){tell("已取消，本次设置未变更。");return}
      if(kind==="memory")permit(false)
      if(kind==="learn"&&"op" in input&&input.op==="draft"){
        rename("");find("")
      }
      if(kind==="learn")refresh(n=>n+1)
      setTurn(await read())
      tell(message)
    }catch{
      warn("请核对会话权限、验收状态和当前版本，再重试。")
      try{setTurn(await read())}catch{setTurn(undefined)}
    }finally{lock.current=false;wait(false)}
  }
  const save=(input:object,message:string)=>void update("memory",input,message)
  const learn=(input:object,message:string)=>void update("learn",input,message)
  const name=title.trim()
  const valid=/^[\p{L}\p{N} _·（）()-]{0,48}$/u.test(name)
  const source=task&&<label>已验收的任务<select className="field" value={task} onChange={e=>pick(e.target.value)}>
    {tasks.map(t=><option key={t.id} value={t.id}>{t.title}</option>)}
  </select></label>
  return <Sheet title="记忆与技能" close={()=>{if(!lock.current)close()}}>
    <div className="learning-sheet" aria-busy={busy}>
      <small>{scope.project} · 当前会话</small>
      <div className="row learning-switch">
        {(["memory","learn"] as const).map(k=><button key={k} disabled={busy} aria-pressed={tab===k}
          onClick={()=>{select(k);warn("");tell("")}}>{k==="memory"?"会话记忆":"本机技能"}</button>)}
      </div>
      {error&&<p className="ct-ref-warning" role="alert">{error}</p>}
      {notice&&<p role="status">{notice}</p>}
      {!turn&&busy&&<p>正在读取本机会话…</p>}
      {memory&&<fieldset disabled={busy}>
        <section>
          <strong>下一轮可用</strong>
          <p>{memory.local.join("、")||"尚未设置偏好"}</p>
          {loaded?.scripts===false?<details><summary>已加载 · {loaded.name} v{loaded.version}</summary>
            <pre>{loaded.body}</pre></details>:<small>未加载技能</small>}
          <details><summary>会话摘要 · 仅在本机</summary><pre>{memory.summary||"暂无摘要"}</pre></details>
        </section>
        {tab==="memory"?<>
          <label>学习模式<select className="field" value={memory.mode}
            onChange={e=>save({action:"mode",mode:e.target.value},"学习模式已更新。")}>
            <option value="hybrid">混合学习</option><option value="deep_dialectic">深度辩证</option>
          </select></label>
          {memory.items.map(m=>{
            const active=m.state==="current"
            const status=!active?(m.state==="suppressed"?"已撤销":"已失效"):
              m.quality==="quarantined"?"暂停使用":m.quality==="downranked"?"已降权":
                memory.remote.includes(m.label)?"可用于授权的云端请求":"仅本机"
            return <div className="row learning-line" key={m.id}>
              <span className="grow">{m.label}<small>{m.origin==="explicit_default"?"明确偏好":"自动学习 · "+m.count+" 份依据"} · {status}</small></span>
              {active&&<button className="ct-minor" onClick={()=>save({action:"undo",id:m.id},"已撤销，不会自动恢复。")}><Undo2 size={14}/>撤销</button>}
              {(!active||m.quality!=="active")&&
                <button className="ct-minor" onClick={()=>save({action:"restore",id:m.id},"已恢复为本机偏好。")}>恢复</button>}
            </div>
          })}
          <form onSubmit={e=>{e.preventDefault();save({action:"set",value,remote:remote&&memory.remoteAllowed===true},"明确偏好已更新。")}}>
            <label>设置明确偏好<select className="field" value={value} onChange={e=>{choose(e.target.value);permit(false)}}>
              {preferences.map(([v,text])=><option key={v} value={v}>{text}</option>)}
            </select></label>
            <div className="row">
              <label className="row grow"><input type="checkbox" disabled={!memory.remoteAllowed} checked={remote&&!!memory.remoteAllowed} onChange={e=>permit(e.target.checked)}/>
                {memory.remoteAllowed?"允许已授权的云端请求使用此偏好":"仅在本机使用 · 项目尚未授权云端"}</label>
              <button className="outline">保存偏好</button>
            </div>
            {remote&&memory.remoteAllowed&&<small>发送前可核对这条偏好。摘要、技能和其他本机内容仍留在本机。</small>}
          </form>
          {source&&<div>{source}<div className="row">
            <small className="grow">这次交付符合偏好吗？</small>
            {[true,false].map(positive=><button key={String(positive)} className="outline"
              onClick={()=>save({action:"feedback",task,positive},"已记录反馈。")}>{positive?"符合":"不符合"}</button>)}
          </div></div>}
        </>:<>
          {source?<form onSubmit={e=>{
            e.preventDefault()
            if(valid)learn({op:"draft",task,...(name?{name}:{})},"技能已发布。需要使用时，请在下方加载。")
          }}>
            {source}
            <label>技能名称<input className="field" value={title} maxLength={48} onChange={e=>rename(e.target.value)}
              placeholder="可选，留空自动命名"/></label>
            {!valid&&<p role="alert">名称最多 48 字，可用文字、数字、空格和 - _ · （ ）</p>}
            <div className="row"><small className="grow">核对后发布，同名技能保留旧版本。也可输入 /learn。</small>
              <button className="primary" disabled={!valid}><Sparkles size={15}/>提炼技能</button>
            </div>
          </form>:<p>请先验收一项本机任务，再从任务详情提炼技能，或在对应会话输入 /learn。</p>}
          <div>
            <label className="row"><Search size={15}/>查找项目技能<input className="field" type="search" value={query} maxLength={64}
              onChange={e=>{warn("");find(e.target.value)}} placeholder="输入技能名称"/></label>
            {loaded&&<button className="ct-minor" onClick={()=>learn({op:"unload"},"本会话已卸载技能。")}>卸载当前技能</button>}
            {skills?.map(({slug,version,digest,name})=><div className="row learning-line" key={digest}>
              <span className="grow">{name} · v{version}</span>
              {digest===loaded?.digest?<small>已加载</small>:
                <button className="outline" onClick={()=>learn({op:"load",slug,version,digest},"已加载到当前会话。")}>加载</button>}
            </div>)}
            {!skills?.length&&<p>{skills?"没有匹配的技能":"正在查询…"}</p>}
            <small>技能仅在本机作为参考，不运行脚本，不发送给云端。</small>
          </div>
        </>}
      </fieldset>}
    </div>
  </Sheet>
}
