import {useState} from "react"
import {FilePlus2,FolderInput,ChevronRight,Archive,FolderOutput} from "lucide-react"
import type {DirectoryPage,Editor,Transfer,Destination,Format,PackageKind} from "../../../shared/directory"

const places:Record<Destination,[string,string]>={
  project:["当前项目级（推荐）","只在选定根新建标准目录，可能随仓库分享。"],
  user:["全局用户级","保存到本机用户目录，所有项目可发现，各自确认启用。"],
  plugin:["指定插件内","选择可编辑的插件源包，在旁边生成新版本草案，保留原插件。"],
  custom:["自定义目录","系统选择器仅用于本次导出。不会注册或监听所选目录。"]
}
const formats:Record<Format,[string,string]>={
  standard:["标准包","仅含通用说明与可分发文件。保留可读的依赖要求。"],
  standalone:["自包含包","仅适用于无外部依赖的纯说明技能。须在正文单独写一行「依赖：无」。"],
  enhanced:["Centaurus 增强包","独立目录保留标准技能，目录外另附依赖条件与摘要。接收项目须重新核对。"]
}
type Props={kind:PackageKind;page:DirectoryPage;busy:boolean;renewing:boolean;editor?:Editor;edit:(value?:Editor)=>void;transfer:(request:Transfer)=>void}
export function Distribution({kind,page,busy,renewing,editor,edit,transfer}:Props){
  const [to,choose]=useState<Destination>("project")
  const [format,pack]=useState<Format>("standard")
  const [selected,select]=useState("")
  const [version,change]=useState("")
  const [confirmClose,confirm]=useState(false)
  const skill=kind==="skills"
  const drafts=page.drafts?.filter(r=>r.kind===kind)??[]
  const roots=page.roots.filter(r=>!r.lost)
  const project=roots.find(r=>r.label===selected)??(!selected&&roots.length===1?roots[0]:undefined)
  const d=editor?.draft
  if(!editor||!d)return <div className="transfer-actions dir-line">
    {skill&&<button className="outline" disabled={busy} onClick={()=>edit({draft:{kind,slug:"",body:"",version:"1.0.0"},
      files:[],report:"仅在本项目编辑。保留草稿后可在此继续。"})}><FilePlus2 size={15}/>新建技能</button>}
    <button className="outline" disabled={busy} onClick={()=>transfer({action:"import",kind})}>
      <FolderInput size={15}/>{skill?"导入技能包":"导入小工具包"}</button>
    {!!drafts.length&&<details><summary>项目草稿 · {drafts.length}</summary>
      {drafts.map(row=><div className="dir-line" key={row.id}>
        <span className="grow">{row.slug} · {row.version}</span>
        <button className="link" disabled={busy} onClick={()=>transfer({action:"resume",id:row.id})}>继续编辑</button>
        <button className="ct-minor" disabled={busy} onClick={()=>transfer({action:"discard",id:row.id})}>移除草稿</button>
      </div>)}
    </details>}
  </div>
  if(d.kind!==kind)return <p>另一个页签中有未关闭的草稿，请先返回该页签核对。</p>
  const update=(changes:Partial<typeof d>)=>edit({...editor,draft:{...d,...changes}})
  const pending=!d.slug.trim()||!d.version.trim()||!d.body.trim()
  const noRoot=to==="project"&&!project
  return <fieldset className="package-editor dir-box" disabled={busy&&!renewing}>
    <div className="dir-line"><strong className="grow">{skill?"技能草稿":"小工具包"} · {page.name}</strong>
      {confirmClose?<><span>放弃本次编辑？</span>
        <button className="link" onClick={()=>confirm(false)}>继续编辑</button>
        <button className="outline" onClick={()=>{confirm(false);edit()}}>放弃编辑</button></>:
        <button className="ct-minor" onClick={()=>confirm(true)}>关闭草稿</button>}
    </div>
    <p>{editor.report}</p>
    <div className="pkg-fields">
      <label>包标识<input className="field" value={d.slug} maxLength={64} placeholder="order-review"
        onChange={e=>update({slug:e.target.value})}/></label>
      <label>版本<input className="field" value={d.version} maxLength={64}
        onChange={e=>update({version:e.target.value})}/></label>
    </div>
    <label>{skill?"技能正文 · 方法、依赖与验收步骤":"小工具声明 · 输入、输出与副作用"}
      <textarea className="field" value={d.body} rows={7} maxLength={65536}
        placeholder={"写明适用场景、步骤与验收方法。\n依赖：列出必需工具和可用的替代方案。"}
        onChange={e=>update({body:e.target.value})}/></label>
    {editor.files.length>0&&<details><summary>附带文件 · {editor.files.length}</summary>
      {editor.files.map(name=><div key={name}>{name}</div>)}</details>}
    <h3>{skill?"这个技能希望存放在哪里？":"保存小工具到"}</h3>
    <div className="pkg-fields">
      <label>保存位置<select className="field" value={to} onChange={e=>choose(e.target.value as Destination)}>
        {(Object.keys(places) as Destination[]).filter(k=>skill||k!=="plugin").map(k=><option key={k} value={k}>{places[k][0]}</option>)}
      </select></label>
      {skill&&<label>打包方式<select className="field" value={format} onChange={e=>pack(e.target.value as Format)}>
        {(Object.keys(formats) as Format[]).map(k=><option key={k} value={k}>{formats[k][0]}</option>)}
      </select></label>}
    </div>
    {to==="project"&&!!roots.length&&<label>项目根目录<select className="field" value={project?.label??""} onChange={e=>select(e.target.value)}>
      <option value="">明确选择一个目录</option>
      {roots.map(r=><option key={r.ref} value={r.label}>{r.label}</option>)}
    </select></label>}
    {noRoot&&<p className="dir-alert">{roots.length?"请先选择项目根目录。":"当前没有可用的项目根。可保留项目草稿，或在「管理目录」中添加。"}</p>}
    {to==="plugin"&&<label>插件新版本<input className="field" value={version} maxLength={64} placeholder="2.0.0" onChange={e=>change(e.target.value)}/></label>}
    <p>{places[to][1]}{skill&&formats[format][1]}</p>
    <p>下一步核对实际路径和文件清单。确认前不写入目标，不自动提交 Git。</p>
    <div className="dir-line">
      <button className="outline" disabled={busy||pending} onClick={()=>transfer({action:"retain",draft:d})}><Archive size={15}/>保留项目草稿</button>
      <div className="grow"/>
      <button className="primary" disabled={busy||pending||noRoot||to==="plugin"&&!version.trim()} onClick={()=>
        transfer({action:"save",draft:d,to,format,root:to==="project"?project!.ref:"",pluginVersion:to==="plugin"?version:""})}>
        <FolderOutput size={15}/>预览并确认<ChevronRight size={14}/></button>
    </div>
  </fieldset>
}
