import { useEffect, useRef, useState } from "react"
import { Check, FileText, FolderOpen, LockKeyhole, Search, Sparkles, Upload, X } from "lucide-react"
import type { Asset, Snapshot } from "../shared"
import type { Project } from "../projectTasks"
import type { Decision, LibraryAtom } from "../library"
import { AtomEditor, type Editor, states, types } from "./knowledge"
import "./knowledgeHub.css"

const api=window.harness.library
type Props={
  scope:string; changeScope:(id:string)=>void; projects:Project[]
  state:Snapshot; sources:Asset[]; ids:number[]; choose:(ids:number[])=>void
  open:(source:Asset)=>void; update:(value:Snapshot)=>void; changed:()=>void
  settings:()=>void; legacy? :()=>void; target?:number
}
const live=(a:LibraryAtom)=>a.state==="candidate"||a.state==="active"
const status=(a:LibraryAtom)=>!live(a)?"历史":!a.fresh?"需复核":states[a.state]
const toggle=(ids:number[],id:number)=>ids.includes(id)?ids.filter(n=>n!==id):[...ids,id]
const errorText=(e:unknown)=>String(e).split("Error: ").at(-1) || "请重试。"
const tabs=["当前","待确认","已生效","需复核","历史"]

export function KnowledgeHub(p:Props){
  const {scope,state,ids,sources,choose}=p
  const [items,setItems]=useState<LibraryAtom[]>([])
  const [message,tell]=useState("")
  const [error,fail]=useState("")
  const [progress,report]=useState("")
  const [busy,lock]=useState(false)
  const [picker,pick]=useState(false)
  const [query,search]=useState("")
  const [filter,view]=useState("当前")
  const [editor,edit]=useState<Editor>()
  const [checked,check]=useState<number[]>([])
  const extracting=useRef(false)
  const label=p.projects.find(s=>s.id===scope)?.name??"个人通用"
  const picked=ids.map(id=>sources.find(a=>a.id===id)).filter((a):a is Asset=>!!a)
  const shown=items.filter(a=>(filter==="当前"?live(a):status(a)===filter)&&
    [a.name,a.body,a.filename,...a.aliases].some(s=>s.toLowerCase().includes(query.trim().toLowerCase())))
  const eligible=shown.filter(a=>status(a)==="待确认").map(a=>a.id)
  const selected=eligible.filter(n=>checked.includes(n))
  function reset(tab="当前"){
    view(tab)
    search("")
    check([])
  }
  useEffect(()=>{
    let active=true
    api.list(scope).then(rows=>{if(active)setItems(rows)}).catch(e=>{if(active)fail(errorText(e))})
    return ()=>{active=false}
  },[scope,state.assets.length])
  useEffect(()=>{
    if(!p.target||!items.length)return
    const a=items.find(k=>k.id===p.target)
    if(!a)return
    reset(live(a)?"当前":"历史")
    const frame=requestAnimationFrame(()=>{
      const el=document.getElementById("library-"+a.id)
      el?.focus({preventScroll:true})
      el?.scrollIntoView({block:"center"})
    })
    return ()=>cancelAnimationFrame(frame)
  },[p.target,!!items.length])
  useEffect(()=>{
    const off=api.progress(text=>{if(extracting.current)report(text)})
    return ()=>{off();if(extracting.current)void api.cancel().catch(()=>{})}
  },[])
  async function run(work:()=>Promise<void>){
    if(busy)return false
    lock(true);fail("");tell("")
    try{await work();return true}
    catch(e){fail(errorText(e));return false}
    finally{lock(false)}
  }
  const upload=()=>run(async()=>{
    const res=await api.upload()
    if(!res)return
    p.update(res.snapshot)
    choose(res.ids)
    pick(false)
    fail(res.errors.join("\n"))
  })
  const extract=()=>run(async()=>{
    extracting.current=true
    report("正在准备本机模型…")
    try{
      const r=await api.extract(scope,ids)
      setItems(await api.list(scope))
      p.changed()
      if(r.added.length)reset("待确认")
      tell([r.cancelled?"已停止":"提炼完成","已保存 "+r.added.length+" 条待确认知识",
        r.duplicates.length?"跳过重复 "+r.duplicates.length+" 条":"",
        r.blocked.length?"已有同名候选，未覆盖 "+r.blocked.join("、"):"",
        r.skipped?"未采用 "+r.skipped+" 处内容，请核对原文":"",
        !r.added.length&&!r.cancelled&&!r.duplicates.length&&!r.blocked.length&&!r.errors.length?
          "没有找到能用原文验证的知识，可选择其他资料或手动补充。":""].filter(Boolean).join(" · "))
      fail(r.errors.join("\n"))
      if(!r.errors.length&&!r.cancelled&&r.added.length)choose([])
    }finally{extracting.current=false;report("")}
  })
  function review(ids:number[],decision:Decision){
    void run(async()=>{
      const next=await api.review(scope,ids,decision)
      if(!next)return
      setItems(next)
      p.changed()
      check([])
      if(decision==="approve"&&!next.some(a=>status(a)==="待确认"))reset("已生效")
      tell("已"+({approve:"确认",reject:"忽略",retire:"停用"})[decision]+" "+ids.length+" 条知识")
    })
  }
  const ready=state.modelsReady
  return <section className="k-page kh-page">
    <div className="kh-wrap">
      <div className="row kh-head">
        <h2>知识库</h2>
        <select aria-label="知识适用范围" className="field" value={scope} disabled={busy}
          onChange={e=>p.changeScope(e.target.value)}>
          {p.projects.map(s=><option key={s.id} value={s.id}>{s.name}</option>)}
          <option value="personal">个人通用</option>
        </select>
        <span className="grow"/>
        {p.legacy&&<button className="link" disabled={busy} onClick={p.legacy}>旧画布知识</button>}
        <button className="link" disabled={!sources.length||busy} onClick={()=>edit({source:picked[0]?.id??sources[0].id})}>手动添加</button>
      </div>
      <div className="kh-intake">
        <div className="row kh-actions">
          <i><Sparkles size={20}/></i>
          <div className="grow"><h3>让 AI 从文件中提炼知识</h3>
            <p className="k-desc">支持 TXT、Markdown、Word、Excel、CSV 和文字版 PDF</p>
          </div>
          <button className="outline" disabled={busy||!sources.length} onClick={()=>pick(!picker)}>
            <FolderOpen size={15}/>{picker?"收起资料":"从资料空间选择"}</button>
          <button className="primary" disabled={busy} onClick={upload}><Upload size={15}/>选择文件</button>
        </div>
        {picker&&<div className="kh-picker">
          {sources.map(a=><label key={a.id}><input type="checkbox" checked={ids.includes(a.id)}
            disabled={busy||(!ids.includes(a.id)&&ids.length>=16)} onChange={()=>choose(toggle(ids,a.id))}/>
            {a.name} · v{a.version}</label>)}
        </div>}
        {!!ids.length&&<div className="kh-picked">
          {picked.map(a=><div key={a.id} className="row">
            <FileText size={15}/><button className="link" onClick={()=>p.open(a)}>{a.name} · v{a.version}</button>
            <span className="grow"/><button aria-label={"移除 "+a.name} disabled={busy} onClick={()=>choose(toggle(ids,a.id))}><X size={15}/></button>
          </div>)}
          {picked.length!==ids.length&&<p className="k-warning">部分资料已更新，请重新选择最新版本。<button className="link" onClick={()=>choose([])}>清空</button></p>}
        </div>}
        <div className="row kh-actions kh-note">
          <LockKeyhole size={14}/><span className="grow">{progress||"仅在本机处理。确认后"+(scope==="personal"?"各项目都可引用。":"仅「"+label+"」可引用。")}</span>
          {progress?<button className="outline" onClick={()=>{report("正在停止…");void api.cancel()}}>停止提炼</button>:
            !ready?<button className="link" disabled={busy} onClick={p.settings}>启用本机模型</button>:
            !!ids.length&&<button className="primary" disabled={busy||picked.length!==ids.length} onClick={extract}>
              <Sparkles size={15}/>开始提炼</button>}
        </div>
        {!!ids.length&&!ready&&<p className="k-warning">文件已保存在本机。请在设置中启用或导入模型包，再返回这里开始提炼。</p>}
        {busy&&!progress&&<p role="status">正在处理…</p>}
      </div>
      {message&&<p className="kh-receipt" role="status">{message}</p>}
      {error&&!editor&&<p className="k-warning" role="alert">{error}</p>}
      <div className="row spread k-filters">
        <div className="filters">{tabs.map(t=><button key={t} className={t===filter?"active":""} onClick={()=>{view(t);check([])}}>
          {t}{t==="待确认"&&items.some(a=>status(a)===t)?" "+items.filter(a=>status(a)===t).length:""}</button>)}</div>
        <label className="search"><Search size={16}/><input placeholder="搜索知识或来源" value={query} onChange={e=>{search(e.target.value);check([])}}/></label>
      </div>
      {!!eligible.length&&<div className="row kh-batch">
        <label><input type="checkbox" checked={selected.length===eligible.length}
          onChange={e=>check(e.target.checked?eligible.slice(0,256):[])}/>全选待确认</label>
        <span className="grow"/>{!!selected.length&&<>
          <button disabled={busy} className="link" onClick={()=>review(selected,"reject")}>忽略所选</button>
          <button disabled={busy} className="primary" onClick={()=>review(selected,"approve")}><Check size={14}/>确认所选（{selected.length}）</button></>}
      </div>}
      {!shown.length&&<div className="kh-empty">
        {!items.length&&!query?<><h3>从一份资料开始</h3><p>选择文件后，AI 会逐条整理知识点并附上原文。你可以修改、忽略或批量确认。</p></>:
          <p>当前筛选下没有知识。</p>}
      </div>}
      {shown.map(a=>{
        const original=state.assets.find(s=>s.id===a.source)
        const latest=sources.find(s=>s.series===a.series)
        const old=items.find(k=>k.id===a.previous)
        const pending=a.state==="candidate"
        const stale=live(a)&&!a.fresh
        return <article className="k-card" id={"library-"+a.id} key={a.id} tabIndex={-1}>
          <div className="row kh-title">
            {pending&&!stale&&<input type="checkbox" aria-label={"选择 "+a.name} checked={checked.includes(a.id)}
              onChange={()=>check(toggle(checked,a.id))}/>}
            <h3>{a.name}</h3><small>v{a.version}</small>
            <span className="k-kind">{types[a.kind]}</span>
            <span className={"k-state "+(stale?"amber":status(a)==="已生效"?"green":"")}>{stale?"需复核":states[a.state]}</span>
            {pending&&!stale&&<small>{old?(a.body===old.body?"内容未变 · 更新出处":"与已生效版本冲突"):"新增"}</small>}
          </div>
          <p className="k-copy">{a.body}</p>
          {a.aliases.length>0&&<p className="k-desc">别名 · {a.aliases.join("、")}</p>}
          {old&&pending&&<div className="k-warning">确认后将替换 v{old.version} · {old.body}</div>}
          {stale&&<p className="k-warning">来源或关联版本已变更，任务已停止引用这条知识。请核对最新资料。</p>}
          <details open={pending}><summary>原文依据 · {a.filename} · v{a.sourceVersion} · {a.location}</summary>
            <blockquote>{a.quote}</blockquote></details>
          <div className="row k-footer">
            {original&&<button className="link" onClick={()=>p.open(original)}>查看来源</button>}
            <small>{a.generator==="local"?"本机 AI":"手动整理"}</small>
            <span className="grow"/>
            {stale&&latest&&<button className="outline" disabled={busy} onClick={e=>{
              choose([latest.id]);e.currentTarget.closest("section")?.scrollTo({top:0})
            }}>用最新版提炼</button>}
            {live(a)&&latest&&<button className="link" disabled={busy}
              onClick={()=>edit({source:latest.id,previous:a})}>{pending?"编辑":"修订"}</button>}
            {pending&&<button className="link" disabled={busy} onClick={()=>review([a.id],"reject")}>忽略</button>}
            {pending&&!stale&&<button className="primary" disabled={busy} onClick={()=>review([a.id],"approve")}>确认生效</button>}
            {a.state==="active"&&<button className="link" disabled={busy} onClick={()=>review([a.id],"retire")}>停用</button>}
          </div>
        </article>
      })}
    </div>
    {editor&&<AtomEditor scope={label} atoms={[]} editor={editor} sources={sources} busy={busy}
      close={()=>edit(undefined)} save={cmd=>run(async()=>{
        if(cmd.op!=="propose")throw Error("请检查候选。")
        const {name,kind,body,aliases,source,quote}=cmd.draft
        const old=items.find(k=>k.id===editor.previous?.id)
        await api.save(scope,{name,kind,body,aliases,source,quote},old?.state==="candidate"?old.id:undefined)
        setItems(await api.list(scope));p.changed();reset("待确认")
      })} message={error}/>}
  </section>
}
