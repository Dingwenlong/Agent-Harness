import {useEffect,useRef,useState} from "react"
import {BookOpen,Check,FileText,FolderOpen,LockKeyhole,Plus,Sparkles,X} from "lucide-react"
import type {Asset,Command} from "../../../shared/desktop"
import type {Decision,LibraryAtom} from "../../../shared/library"
import {canRetireSuperseded} from "../../../shared/knowledgePolicy"
import {text as tr} from "../../../shared/uiLocale"
import {AtomEditor,type Editor,states,types} from "./knowledge"
import "./knowledgeHub.css"

const api=window.harness.library
const current=(a:LibraryAtom)=>a.state==="candidate"||a.state==="active"
export const knowledgeStatus=(a:LibraryAtom)=>!current(a)?"历史":!a.fresh?"待复核":a.state==="candidate"?"待确认":"使用中"
const toggle=(ids:number[],id:number)=>ids.includes(id)?ids.filter(n=>n!==id):[...ids,id]
const tabs=["全部","待确认","使用中","待复核","历史"]
type KnowledgeProps={
  space:string;project:string;assets:Asset[];sources:Asset[];knowledge:LibraryAtom[]
  initial?:{personal?:boolean;note?:number;ids?:number[]}
  changed:()=>void;open:(asset:Asset,note?:LibraryAtom)=>void;legacy?:()=>void
}

// Only explicit user actions start extraction. Mounting the page, following a
// search result or moving between tabs must never replay a previous request.
export function useKnowledge(p:KnowledgeProps){
  const [personal,setPersonal]=useState(!!p.initial?.personal)
  const [ids,choose]=useState<number[]>(p.initial?.ids??[])
  const [focus,select]=useState(p.initial?.note)
  const [message,tell]=useState("")
  const [error,fail]=useState("")
  const [progress,report]=useState("")
  const [busy,lock]=useState(false)
  const [picker,pick]=useState(false)
  const [query,search]=useState("")
  const [filter,view]=useState("全部")
  const [editor,edit]=useState<Editor>()
  const [checked,check]=useState<number[]>([])
  const extracting=useRef(false)
  const mounted=useRef(false)
  const scope=personal?"personal":p.space
  const label=personal?"个人通用":p.project
  const items=p.knowledge.filter(k=>k.scope===scope)
  const term=query.trim().toLowerCase()
  const shown=items.filter(a=>(filter==="全部"||knowledgeStatus(a)===filter)&&
    (!term||[a.name,a.body,a.filename,...a.aliases].some(s=>s.toLowerCase().includes(term))))
  const active=shown.find(k=>k.id===focus)??shown[0]
  const eligible=shown.filter(a=>knowledgeStatus(a)==="待确认").map(a=>a.id)
  const selected=eligible.filter(n=>checked.includes(n))
  function reset(next="全部",id?:number){
    view(next);search("");check([]);select(id)
  }
  function switchScope(shared:boolean,note?:number){
    setPersonal(shared);choose([]);pick(false);fail("");tell("");reset("全部",note)
  }
  useEffect(()=>{
    mounted.current=true
    const off=api.progress(text=>{if(extracting.current)report(text)})
    return ()=>{
      mounted.current=false
      off()
      if(extracting.current)void api.cancel().catch(()=>{})
    }
  },[])
  async function run(work:()=>Promise<void>){
    if(busy)return false
    lock(true);fail("");tell("")
    try{await work();return true}
    catch(e){fail(String(e).split("Error: ").at(-1)||"请重试。");return false}
    finally{lock(false)}
  }
  function queue(next:number[]){
    pick(false);choose(next);fail("");tell("");check([])
  }
  function extract(files:number[],destination=scope){
    if(!files.length)return
    if(destination!==scope)switchScope(destination==="personal")
    queue(files)
    void run(async()=>{
      extracting.current=true
      report("正在核对原文…")
      try{
        const r=await api.extract(destination,files,p.space)
        if(!mounted.current)return
        if(r.added.length)reset("待确认",r.added[0])
        tell([r.cancelled?"已停止":"提炼完成","新增 "+r.added.length+" 条待确认知识",
          r.duplicates.length?"跳过重复 "+r.duplicates.length+" 条":"",
          r.blocked.length?"已有同名候选，未覆盖 "+r.blocked.join("、"):"",
          r.skipped?"已跳过 "+r.skipped+" 处内容，请核对原文":"",
          !r.added.length&&!r.cancelled&&!r.duplicates.length&&!r.blocked.length&&!r.errors.length?
            "没有找到能用原文验证的知识，可手动补充。":""].filter(Boolean).join(" · "))
        fail(r.errors.join("\n"))
        if(!r.errors.length&&!r.cancelled)choose([])
      }finally{
        extracting.current=false;report("")
        if(mounted.current)p.changed()
      }
    })
  }
  function review(rows:number[],decision:Decision){
    void run(async()=>{
      const next=await api.review(scope,rows,decision)
      if(!next||!mounted.current)return
      p.changed()
      check([])
      if(decision==="approve"&&!next.some(a=>knowledgeStatus(a)==="待确认"))reset("使用中",rows[0])
      tell("已"+({approve:"确认",reject:"忽略",retire:"停用"})[decision]+" "+rows.length+" 条知识")
    })
  }
  return {p,scope,label,personal,items,ids,choose,queue,active,select,shown,query,filter,
    search:(q:string)=>{search(q);check([])},view:(f:string)=>{view(f);check([]);select(undefined)},
    busy,picker,pick,editor,edit,eligible,selected,check,progress,report,extract,review,error,message,
    switchScope,save:async(cmd:Command)=>run(async()=>{
      if(cmd.op!=="propose")throw Error("请检查候选。")
      const {name,kind,body,aliases,source,quote}=cmd.draft
      const old=items.find(k=>k.id===editor?.previous?.id)
      const result=await api.save(scope,{name,kind,body,aliases,source,quote},old?.state==="candidate"?old.id:undefined,p.space)
      if(!result.added.length)throw Error(result.duplicates.length?"已有相同知识。":"存在同名候选，请先核对。")
      p.changed();reset("待确认",result.added[0])
    })}
}

type Model=ReturnType<typeof useKnowledge>
export function KnowledgeHub({model:m}:{model:Model}){
  const {p,active:a,ids,choose,busy,editor,edit,extract,review,selected,eligible,check}=m
  const [canRetire,setRetire]=useState<string>()
  useEffect(()=>{
    if(a?.state!=="superseded")return
    let current=true
    const clear=()=>{current=false;setRetire(undefined)}
    const stop=window.harness.projects.console?.onDisconnect(clear)
    void window.harness.learning?.available().then(v=>{
      if(current&&canRetireSuperseded(v))setRetire(a.seal)
    }).catch(()=>{})
    return ()=>{current=false;stop?.();setRetire(undefined)}
  },[a?.state,a?.seal,p.space])
  const picked=ids.map(id=>p.sources.find(a=>a.id===id)).filter((a):a is Asset=>!!a)
  const original=a&&p.assets.find(s=>s.id===a.source)
  const latest=a&&p.sources.find(s=>s.series===a.series)
  const old=a&&m.items.find(k=>k.id===a.previous)
  const pending=a?.state==="candidate"
  const stale=!!a&&current(a)&&!a.fresh
  const card=useRef<HTMLElement>(null)
  useEffect(()=>{
    if(a?.id===p.initial?.note)card.current?.focus({preventScroll:true})
  },[a?.id,p.initial?.note])
  return <div className="kh-page">
    <div className="row ao-wrap ao-toolbar">
      <div className="ao-filters" role="group" aria-label="知识筛选">
        {tabs.map(t=><button key={t} aria-pressed={t===m.filter} className={t===m.filter?"active":""} onClick={()=>m.view(t)}>{t}</button>)}
      </div>
      <div className="row ao-wrap">
        <select aria-label="知识适用范围" value={m.scope} disabled={busy}
          onChange={e=>m.switchScope(e.target.value==="personal")}>
          <option value={p.space}>本项目</option><option value="personal">个人通用</option>
        </select>
        <button className="outline" aria-expanded={m.picker} disabled={busy||!p.sources.length}
          onClick={()=>m.pick(!m.picker)}><FolderOpen size={15}/>{m.picker?"收起文件":"选择文件提炼"}</button>
        <button className="ct-minor" disabled={!p.sources.length||busy} onClick={()=>edit({source:picked[0]?.id??p.sources[0].id})}><Plus size={15}/>手动添加</button>
      </div>
    </div>
    {m.picker&&<div className="kh-picker">
      {p.sources.map(s=><label key={s.id}><input type="checkbox" checked={ids.includes(s.id)}
        disabled={busy||(!ids.includes(s.id)&&ids.length>=16)} onChange={()=>choose(toggle(ids,s.id))}/>
        {s.name} · v{s.version}</label>)}
    </div>}
    {!!ids.length&&<div className="kh-picked">
      {picked.map(s=><div key={s.id} className="row">
        <FileText size={15}/><button className="link" disabled={busy} onClick={()=>p.open(s)}>{s.name} · v{s.version}</button>
        <span className="grow"/><button aria-label={"移除 "+s.name} disabled={busy} onClick={()=>choose(toggle(ids,s.id))}><X size={15}/></button>
      </div>)}
      {picked.length!==ids.length&&<p role="alert" className="k-warning">部分来源已变更或不适用，请重新选择当前项目的最新文本。<button className="link" disabled={busy} onClick={()=>choose([])}>清空</button></p>}
    </div>}
    {(m.personal||!!ids.length||m.picker||p.legacy)&&<div className="row ao-wrap kh-note">
      <LockKeyhole size={14}/><span className="grow">{m.progress||"仅在本机处理。确认后"+(m.personal?"各项目都可引用。":"仅「"+m.label+"」可引用。")}</span>
      {p.legacy&&<button className="link" disabled={busy} onClick={p.legacy}>旧画布知识</button>}
      {m.progress?<button className="outline" onClick={()=>{m.report("正在停止…");void api.cancel().catch(()=>m.report("未能停止，请重试。"))}}>停止提炼</button>:
        !!ids.length&&<button className="primary" disabled={busy||picked.length!==ids.length} onClick={()=>extract(ids)}>
          <Sparkles size={15}/>开始提炼</button>}
    </div>}
    {m.message&&<p className="kh-receipt" role="status">{m.message}</p>}
    {m.error&&!editor&&<p className="k-warning" role="alert">{m.error}</p>}
    {!!eligible.length&&<div className="row kh-batch">
      <label><input type="checkbox" checked={selected.length===Math.min(eligible.length,256)}
        onChange={e=>check(e.target.checked?eligible.slice(0,256):[])}/>全选待确认{eligible.length>256?"（前 256 条）":""}</label>
      <span className="grow"/>{!!selected.length&&<>
        <button disabled={busy} className="link" onClick={()=>review(selected,"reject")}>忽略所选</button>
        <button disabled={busy} className="primary" onClick={()=>review(selected,"approve")}>确认所选（{selected.length}）</button></>}
    </div>}
    {!a?<div className="ao-empty">
      <BookOpen size={28}/>
      {!m.items.length&&!m.query&&m.filter==="全部"?<>
        <h2>{ids.length?"核对来源后开始提炼":"还没有知识笔记"}</h2>
        <p>{ids.length?"本机提炼会保留原文依据，确认后才可引用。":p.sources.length?"选择文件提炼，或从文件预览中直接提炼知识。":"导入文档或新建笔记，再从原文中提炼知识。"}</p>
      </>:<p>没有符合条件的知识笔记。</p>}
    </div>:<div className="ao-layout">
      <div className="kh-list" role="group" aria-label="知识列表">
        {m.shown.map(item=>{
          const status=knowledgeStatus(item)
          return <div key={item.id} className={"kh-item"+(item.id===a.id?" active":"")}>
            {status==="待确认"&&<input type="checkbox" aria-label={"选择 "+item.name} checked={selected.includes(item.id)}
              disabled={busy||(!selected.includes(item.id)&&selected.length>=256)} onChange={()=>check(toggle(selected,item.id))}/>}
            <button aria-pressed={item.id===a.id} onClick={()=>m.select(item.id)} title={item.name}>
              <b className="ct-cut">{item.name}</b>
              <span className="row"><small className="ct-cut">{item.filename}</small><small>{status}</small></span>
            </button>
          </div>
        })}
      </div>
      <article className="k-card" ref={card} tabIndex={-1} key={a.id}>
        <div className="row ao-wrap">
          <h3 className="grow">{a.name}</h3>
          <span className={"k-state "+(stale?"amber":knowledgeStatus(a)==="使用中"?"green":"")}>{current(a)?knowledgeStatus(a):states[a.state]}</span>
        </div>
        <p className="k-desc">{types[a.kind]} · v{a.version} · {m.label} · {a.generator==="local"?"本机提炼":"手动整理"}</p>
        <p className="k-copy">{a.body}</p>
        {!!a.aliases.length&&<p className="k-desc">别名 · {a.aliases.join("、")}</p>}
        {old&&pending&&<div className="k-warning">确认后将替换 v{old.version} · {old.body}</div>}
        {stale&&<p className="k-warning">来源已变更，任务已停止引用这条知识。请核对最新资料。</p>}
        <h4>原文依据</h4>
        <p className="k-desc">{a.filename} · v{a.sourceVersion} · {a.location}</p>
        <blockquote>{a.quote}</blockquote>
        <div className="row k-footer">
          {original&&<button className="link" disabled={busy} onClick={()=>p.open(original,a)}>查看来源</button>}
          <span className="grow"/>
          {stale&&latest&&<button className="outline" disabled={busy} onClick={()=>extract([latest.id])}>用新版更新</button>}
          {current(a)&&latest&&<button className="link" disabled={busy}
            onClick={()=>edit({source:latest.id,previous:a})}>{pending?"编辑":"修订"}</button>}
          {pending&&<button className="link" disabled={busy} onClick={()=>review([a.id],"reject")}>忽略</button>}
          {pending&&!stale&&<button className="primary" disabled={busy} onClick={()=>review([a.id],"approve")}>确认生效</button>}
          {a.state==="active"&&<button className="link" disabled={busy} onClick={()=>review([a.id],"retire")}>停用</button>}
          {a.state==="superseded"&&canRetire===a.seal&&<button className="link" disabled={busy}
            onClick={()=>review([a.id],"retire")}>{tr("kp.retire")}</button>}
        </div>
      </article>
    </div>}
    {editor&&<AtomEditor scope={m.label} atoms={[]} editor={editor} sources={p.sources} busy={busy}
      close={()=>edit(undefined)} save={m.save} message={m.error}/>}
  </div>
}
