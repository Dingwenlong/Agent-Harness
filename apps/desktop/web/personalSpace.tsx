import {useEffect,useRef,useState} from "react"
import {ArrowLeft,ArrowUpRight,Bookmark,Check,ChevronRight,LockKeyhole,Pencil,Plus,Search,Trash2,UserRound} from "lucide-react"
import type {PersonalMemory} from "../projectTasks"
import {Sheet} from "./centaurus"
import "./personalSpace.css"

type Note=PersonalMemory["items"][number]
type Editor={kind:"add"|"edit"|"remove";item:Note}
type Props={
  back:()=>void
  onBusy:(value:boolean)=>void
  session?:{project:string;manage:()=>void;useNote:(text:string)=>void}
}
const choices=[
  {key:"verbosity",label:"回答详略",options:[[null,"自动"],["concise","先给结论"],["detailed","详细说明"]]},
  {key:"format",label:"呈现形式",options:[[null,"自动"],["list","清单"],["report","报告"],["code","代码示例"]]},
] as const
const readWrite=window.harness.projects.personalMemory

export function PersonalSpace({back,onBusy,session}:Props){
  const [profile,setProfile]=useState<PersonalMemory>()
  const [attempt,retry]=useState(0)
  const [editor,edit]=useState<Editor>()
  const [query,find]=useState("")
  const [error,warn]=useState("")
  const [status,tell]=useState("")
  const saving=useRef(false)
  useEffect(()=>{
    let live=true
    warn("")
    void readWrite({action:"read"}).then(data=>{if(live)setProfile(data)})
      .catch(()=>{if(live)warn("无法读取本机的个人空间。")})
    return ()=>{live=false}
  },[attempt])

  async function save(patch:Partial<Pick<PersonalMemory,"items"|"verbosity"|"format">>,message:string){
    if(!profile||saving.current)return
    saving.current=true
    onBusy(true);warn("");tell("")
    try{
      const result=await readWrite({...profile,...patch,action:"save"})
      setProfile(result)
      if(patch.items){edit(undefined);find("")}
      tell(message)
    }catch{
      warn("未保存。请重新读取最新内容后再试。")
    }finally{
      saving.current=false
      onBusy(false)
    }
  }

  const items=profile?.items??[]
  const matches=items.filter(item=>item.text.toLowerCase().includes(query.trim().toLowerCase()))
  const text=editor?.item.text.trim()??""
  const length=[...text].length
  const invalid=length>240||/[\p{Cc}\p{Cs}\p{Cf}\p{Zl}\p{Zp}]/u.test(text)
  const removing=editor?.kind==="remove"
  function submit(){
    if(!editor||(!removing&&(!length||invalid)))return
    const item={...editor.item,text}
    const next=editor.kind==="add"?[item,...items]:
      removing?items.filter(i=>i.id!==item.id):items.map(i=>i.id===item.id?item:i)
    void save({items:next},removing?"已从个人记忆中移除":"记忆已保存")
  }
  function close(){if(!saving.current)edit(undefined)}
  const failure=error&&<div className="ps-error" role="alert">{error}
    <button className="link" onClick={()=>{retry(n=>n+1);edit(undefined);setProfile(undefined);tell("");find("")}}>重新读取</button>
  </div>

  return <section className="ct-start personal-space">
    <div className="ps-body">
      <div className="ps-identity">
        <span className="ps-avatar"><UserRound size={27}/></span>
        <div><h1>个人空间</h1><span className="ps-local"><LockKeyhole size={12}/>仅保存在这台电脑上</span></div>
        <button className="ct-minor" onClick={back}><ArrowLeft size={15}/>{session?"返回当前会话":"返回新建任务"}</button>
      </div>
      {!editor&&failure}
      {!profile&&!error&&<p role="status">正在读取个人空间…</p>}
      {profile&&<>
        <section aria-labelledby="ps-memory">
          <div className="ps-heading">
            <h2 id="ps-memory">个人记忆{!!items.length&&<span>{items.length}</span>}</h2>
            <button className="primary" disabled={items.length>=32}
              onClick={()=>edit({kind:"add",item:{id:crypto.randomUUID().replaceAll("-",""),text:""}})}>
              <Plus size={16}/>添加记忆
            </button>
          </div>
          {!items.length?<div className="ps-empty">
            <div className="ps-illustration" aria-hidden="true"><span><Bookmark size={18}/><i/><i/></span></div>
            <div><strong>有哪些事，希望 AI 记得？</strong>
              <p>比如「我的读者是产品经理，技术术语请附上解释」。</p>
              <p>记忆由你挑选，确认后才用于某个会话。</p>
            </div>
          </div>:<>
            <p>{session?"选一条带入「"+session.project+"」当前会话，确认后才生效。":"打开一个会话后，可以从这里挑选记忆带入。"}
              {items.length===32&&" 已达 32 条上限。"}</p>
            {items.length>5&&<label className="ps-search"><Search size={15}/><input type="search" placeholder="搜索记忆"
              aria-label="搜索个人记忆" value={query} onChange={e=>find(e.target.value)}/></label>}
            <ul className="ps-list">
              {matches.map(item=><li key={item.id}>
                <Bookmark size={16}/><span dir="auto">{item.text}</span>
                <div className="ps-actions">
                  {session&&<button className="ps-use" onClick={()=>session.useNote(item.text)}>带入会话<ArrowUpRight size={14}/></button>}
                  <button aria-label="编辑记忆" title="编辑记忆" onClick={()=>edit({kind:"edit",item})}><Pencil size={15}/></button>
                  <button aria-label="移除记忆" title="移除记忆" onClick={()=>edit({kind:"remove",item})}><Trash2 size={15}/></button>
                </div>
              </li>)}
            </ul>
            {!matches.length&&<p>没有找到相关记忆。</p>}
          </>}
        </section>
        <section aria-labelledby="ps-defaults">
          <div className="ps-heading"><h2 id="ps-defaults">回答偏好</h2>
            <span role="status">{status&&<><Check size={14}/>{status}</>}</span>
          </div>
          <p>作为所有项目的本机默认值。会话中单独设置的选项优先。</p>
          {choices.map(({key,label,options})=><div className="ps-option" key={key}>
            <strong>{label}</strong>
            <div role="group" aria-label={label}>{options.map(([value,name])=>
              <button key={name} aria-pressed={profile[key]===value} onClick={()=>{
                if(profile[key]!==value)void save({[key]:value},"偏好已保存")
              }}>{name}</button>)}
            </div>
          </div>)}
        </section>
        {session&&<button className="ps-manage" onClick={session.manage}>会话偏好与技能<ChevronRight size={15}/></button>}
      </>}
    </div>
    {editor&&<Sheet title={removing?"移除记忆":editor.kind==="add"?"添加记忆":"编辑记忆"} close={close}>
      <form className="ps-form" onSubmit={e=>{e.preventDefault();submit()}}>
        {removing?<><p>{editor.item.text}</p><small>移除后不能再选用这条记忆。已带入的会话和本机历史版本会保留。</small></>:
          <><textarea className="field" rows={4} autoFocus aria-label="记忆内容" autoComplete="off" value={editor.item.text}
            onChange={e=>edit({...editor,item:{...editor.item,text:e.target.value.replace(/\r\n?|\n/g," ")}})}
            placeholder="写下希望 AI 记住的背景、习惯或工作要求"/>
            <div className="row spread"><small>{invalid?"请用 240 字以内的纯文本。":"只保存到个人空间，不会自动加入会话。"}</small>
              <small>{length} / 240</small></div></>}
        {failure}
        <div className="row"><button type="button" onClick={close}>取消</button>
          <button type="submit" className={removing?"ps-remove":"primary"} disabled={!removing&&(!length||invalid)}>
            {removing?"确认移除":"保存记忆"}
          </button>
        </div>
      </form>
    </Sheet>}
  </section>
}
