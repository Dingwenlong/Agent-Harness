import {text,uiLocale} from "../../../shared/uiLocale"
import {useEffect,useEffectEvent,useRef,useState} from "react"
import {BookOpen,Boxes,ChevronDown,FolderPlus,History,Layers3,RefreshCw,Search,ShieldCheck,Wrench} from "lucide-react"
import {categories,rights,type Category,type DirectoryInput,type DirectoryResult,type ResourceRow,type Editor,type Transfer} from "../../../shared/directory"
import {Distribution} from "./distribution"
import "./directory.css"

const labels={personal:"用户目录",project:"项目目录",portable:"个人导入库"}
const guide={
  plugins:"插件可以附带技能和小工具。启用插件后，附带项仍需分别授权。",
  skills:"技能描述工作步骤和验收方法。项目提炼的技能可在原会话中审核和载入。",
  tools:"小工具描述一项可复用的操作。目前只开放版本登记和本机阅读。"
}
type Action=DirectoryInput extends infer I?I extends DirectoryInput?Omit<I,"space">:never:never
const api=window.harness.projects

export function Directory({space,kind}:{space:string;kind:Category}){
  const [result,set]=useState<DirectoryResult|null>()
  const [error,warn]=useState("")
  const [query,search]=useState("")
  const [source,filter]=useState("all")
  const [busy,wait]=useState(false)
  const [renewing,renew]=useState(false)
  const [menu,toggle]=useState<"roots"|"log">()
  const [open,expand]=useState<string>()
  const [note,reading]=useState<string>()
  const [editor,edit]=useState<Editor>()
  const lock=useRef(false),live=useRef(false)
  const page=result?.page
  async function act(action:Action,row?:string,soft=false){
    if(lock.current||!live.current)return
    lock.current=true
    wait(true);renew(soft);warn("");reading(undefined)
    try{
      const next=await api.directory({...action,space})
      if(live.current){
        set(next)
        if(next?.editor)edit(next.editor)
        if(action.op==="read")reading(row)
        if(action.op==="remove"||action.op==="stop")expand(undefined)
      }
    }catch(error){
      if(live.current){
        const reason=error instanceof Error?error.message.split("Error: ").at(-1):undefined
        warn(action.op==="transfer"?(reason||"未能完成操作。")+" 草稿仍保留。":
          (reason?.startsWith("无法确认该本机目录")?reason:"未能核对当前授权。")+"请刷新后重试。")
        expand(undefined)
        if(action.op==="transfer")try{
          const next=await api.directory({op:"list",space})
          if(live.current)set(next)
        }catch{if(live.current)set(undefined)}
        else set(undefined)
      }
    }finally{lock.current=false;if(live.current){wait(false);renew(false)}}
  }
  const recheck=useEffectEvent((expired:boolean)=>{
    if(lock.current||!live.current)return
    const editing=editor?.draft.kind===kind&&document.hasFocus()
    if(!expired||editing){
      void act({op:"list"},undefined,editing)
      return
    }
    set(undefined);expand(undefined);reading(undefined);warn("本次目录核对已过期，请刷新。")
  })
  useEffect(()=>{
    live.current=true
    void act({op:"list"})
    const lost=api.console.onDisconnect(()=>{
      live.current=false;set(undefined);edit(undefined);wait(false);warn("本机连接已断开，请重新打开应用。")
    })
    const focus=()=>recheck(false)
    window.addEventListener("focus",focus)
    return ()=>{live.current=false;lost();window.removeEventListener("focus",focus)}
  },[space])
  useEffect(()=>{
    search("");filter("all");expand(undefined);reading(undefined)
    set(previous=>previous?{page:previous.page}:previous)
  },[kind])
  useEffect(()=>{
    if(!page)return
    // Renew references in place while editing. Typing never extends a reference.
    const timer=setTimeout(()=>recheck(true),120000)
    return ()=>clearTimeout(timer)
  },[page])
  const term=query.trim().toLowerCase()
  const transfer=(request:Transfer)=>void act({op:"transfer",request})
  const match=(...values:string[])=>values.join(" ").toLowerCase().includes(term)
  const items=page?.items.filter(r=>r.kind===kind&&(source==="all"||source===r.origin||source==="on"&&r.access)
    &&match(r.name,r.slug,r.label,r.provider??"",r.version))??[]
  const learned=page&&kind==="skills"&&["all","learned"].includes(source)?page.learned.filter(r=>match(r.name)):[]
  const grants=page?.lost.filter(r=>!page.maintenance||r.kind===kind)??[]
  function entry(r:ResourceRow){
    const key=[r.label,r.slug,r.provider,r.digest].join("/")
    const Icon=kind==="plugins"?Boxes:kind==="skills"?BookOpen:Wrench
    const allowed=page?.enabled&&!r.blocked
    return <li className="dir-row" key={key}>
      <div className="dir-line">
        <span className="dir-icon"><Icon size={19}/></span>
        <div className="dir-info">
          <strong>{r.name}</strong> <small>{r.version}</small>
          <p>{r.origin==="project"?"项目目录 · ":""}{r.label}{r.provider?" · 插件附带 · "+r.provider:""}</p>
        </div>
        {r.access&&<span className="dir-on"><ShieldCheck size={14}/>{rights[r.access]}</span>}
        <button className="ct-minor" aria-expanded={open===key} onClick={()=>{
          expand(open===key?undefined:key);reading(undefined)
        }}>核对<ChevronDown size={14}/></button>
        {r.access?<button className="outline" disabled={busy} onClick={()=>void act({op:"disable",ref:r.ref})}>项目停用</button>:
          <button className="outline" disabled={!allowed||busy} onClick={()=>void act({op:"enable",ref:r.ref,access:"index"})}>
            {r.replace?"重新授权":"项目启用"}</button>}
      </div>
      {r.blocked&&<p className="dir-alert">{r.blocked}</p>}
      {open===key&&<div className="dir-details">
        <p>标识 · {r.slug}{r.revision?"　授权修订 "+r.revision:""}</p>
        <p>SHA-256 · <code>{r.digest}</code></p>
        <p>声明依赖与权限 · {r.requirements.join("、")||"无额外声明"}（不授予执行权）</p>
        {r.replace&&<p>此版本需重新核对。确认后会替换原绑定，附带项需重新启用。</p>}
        {r.access&&<div className="dir-line">
          {r.access==="read"&&<button className="ct-minor" disabled={busy||!allowed}
            onClick={()=>void act({op:"read",ref:r.ref},key)}>查看说明</button>}
          {page?.distribution&&r.access==="read"&&kind!=="plugins"&&<button className="ct-minor" disabled={busy||!allowed||!!editor}
            onClick={()=>transfer({action:"copy",ref:r.ref})}>{kind==="skills"?"另存技能":"导出小工具"}</button>}
          <button className="ct-minor" disabled={busy||!allowed}
            onClick={()=>void act({op:"enable",ref:r.ref,access:r.access==="index"?"read":"index"})}>
            {r.access==="index"?"允许本机阅读":"改为仅登记版本"}</button>
        </div>}
        {note===key&&result?.note&&<pre>{result.note}</pre>}
      </div>}
    </li>
  }
  if(result===null)return <p>此版本未提供项目扩展目录，仍可使用原有入口。</p>
  return <section className="project-directory" aria-label={text("dir.project")} aria-busy={busy}>
    <div className="dir-line dir-title">
      <h2>{text("dir."+kind)}</h2>
      {page&&<span className="bundle-count">{page.maintenance?grants.length:items.length+learned.length}</span>}
      <div className="grow"/>
      {page&&<span className="dir-project"><Layers3 size={15}/>{page.name}</span>}
      <button className="ct-minor" disabled={busy} onClick={()=>void act({op:"list"})}>
        <RefreshCw size={14}/>{text(busy?"dir.checking":"common.refresh")}</button>
      {!page?.maintenance&&<button className="ct-minor" disabled={!page||page.pending} aria-expanded={menu==="log"}
        onClick={()=>toggle(menu==="log"?undefined:"log")}><History size={15}/>授权记录</button>}
      <button className="outline" disabled={!page||page.pending} aria-expanded={menu==="roots"}
        onClick={()=>toggle(menu==="roots"?undefined:"roots")}>{text("dir.manage")}</button>
    </div>
    <p>{page?.maintenance?text("dir.maintenance"):guide[kind]}</p>
    {error&&<p role="alert">{error}</p>}
    {page?.pending&&<div className="dir-box dir-line">
      <span className="grow">{text("dir.auditDetail")}</span>
      <button className="outline" disabled={busy} onClick={()=>void act({op:"reconcile"})}>{text("dir.audit")}</button>
    </div>}
    {page&&!page.pending&&<>
      {menu==="roots"&&<div className="dir-box">
        <div className="dir-line">
          <strong className="grow">{text("dir.scope")}</strong>
          {(!page.maintenance||page.discover)&&<button className="ct-minor" disabled={busy||!page.discover&&!page.enabled}
            onClick={()=>void act({op:page.discover?"stop":"start"})}>{page.discover?text("dir.stop"):"恢复发现"}</button>}
          {!page.maintenance&&<button className="outline" disabled={busy||!page.discover||!page.enabled||page.roots.length>=8}
            onClick={()=>void act({op:"bind"})}><FolderPlus size={15}/>添加项目目录</button>}
        </div>
        {!page.maintenance&&<p>用户目录从 ~/.centaurus 发现。项目只检查选定目录下的 .agents/skills、.centaurus/plugins 和 .centaurus/tools。</p>}
        {page.roots.map(r=><div key={r.ref} className="dir-line">
          <span className="grow">{r.label}{r.lost?" · 无法核验":""}</span>
          <button className="ct-minor" disabled={busy} onClick={()=>void act({op:"remove",ref:r.ref})}>{text("dir.remove")}</button>
        </div>)}
      </div>}
      {menu==="log"&&!page.maintenance&&<div className="dir-box dir-log">
        <strong>项目目录 · 最近 30 条记录</strong>
        {!page.log.length&&<p>暂无授权记录</p>}
        {page.log.map(r=><div key={r.revision} className="dir-line">
          <small>#{r.revision} · {new Date(r.at).toLocaleString(uiLocale())}</small>
          <span>{r.kind==="root"?"项目目录":r.kind==="directory"?"扩展中心":categories[r.kind]}</span>
          <span>{r.action}</span><code title={r.digest}>{r.digest.slice(0,12)}</code>
        </div>)}
      </div>}
      {page.distribution&&page.enabled&&page.discover&&kind!=="plugins"&&
        <Distribution key={kind} {...{kind,page,editor,edit,busy,renewing,transfer}}/>}
      {result?.message&&<p role="status">{result.message}</p>}
      {!page.enabled&&!page.maintenance&&<p>当前项目已停止新提交，仍可撤销许可。</p>}
      {page.issues.map(s=><p className="dir-alert" key={s}>{s}</p>)}
      {grants.map(r=><div className={page.maintenance?"dir-line":"dir-line dir-alert"} key={r.ref}>
        <span className="grow" title={r.digest}>{text("dir."+r.kind)} · {r.digest.slice(0,12)} · {page.maintenance&&r.access?
          text("dir."+r.access)+" · #"+r.revision:"许可待复核，已阻止使用"}</span>
        <button className="ct-minor" disabled={busy} onClick={()=>void act({op:"disable",ref:r.ref})}>{text("dir.revoke")}</button>
      </div>)}
      {page.maintenance?!grants.length&&<p>{text("dir.none")}</p>:!page.discover?<p>已关闭发现。可在「管理目录」中恢复。</p>:<>
        <div className="dir-line dir-search">
          <label className="grow"><Search size={15}/><input placeholder="搜索名称、来源或版本" aria-label="搜索项目扩展" maxLength={80}
            value={query} onChange={e=>search(e.target.value)}/></label>
          <select aria-label="筛选项目扩展" className="field" value={source} onChange={e=>filter(e.target.value)}>
            <option value="all">全部来源</option>
            {Object.entries(labels).map(([k,label])=><option key={k} value={k}>{label}</option>)}
            {kind==="skills"&&<option value="learned">项目提炼</option>}
            <option value="on">项目已启用</option>
          </select>
        </div>
        {items.length+learned.length?<ul className="dir-results">{items.map(entry)}
          {learned.map(r=><li key={r.digest} className="dir-row">
            <strong>{r.name}</strong> <small>v{r.version} · 项目提炼</small>
            <p>原项目归档 · {r.digest.slice(0,12)} · 请在会话中载入</p>
            {r.ref&&<button className="outline" disabled={busy||!!editor} onClick={()=>transfer({action:"copy",ref:r.ref!})}>另存通用步骤</button>}
          </li>)}
        </ul>:<div className="dir-empty">
          {term||source!=="all"?"没有符合条件的扩展":<>
            <span>尚未发现可用的{categories[kind]}</span>
            {page.enabled&&<button className="ct-minor" disabled={busy} onClick={()=>void act({op:"bind"})}>
              <FolderPlus size={15}/>选择项目目录</button>}
          </>}
        </div>}
      </>}
    </>}
  </section>
}
