import {useEffect,useRef,useState} from "react"
import {ArrowDown,ArrowUp,BookOpen,ChevronDown,GripVertical,Plus,Wrench,X} from "lucide-react"
import {categories,rights,type CanvasChange,type DirectoryPage,type PackageKind,type ResourceRow} from "../../../shared/directory"
import type {Board} from "../../../shared/desktop"
import "./directoryCanvas.css"

const api=window.harness.projects
const drag="application/x-centaurus-extension"
export function CanvasLinks({space,board}:{space:string;board:Board}){
  const [page,set]=useState<DirectoryPage>()
  const [menu,choose]=useState<PackageKind|"add">()
  const [detail,show]=useState<string>()
  const [busy,wait]=useState(false)
  const [failed,warn]=useState(false)
  const lock=useRef(false),live=useRef(false)
  const refresh=()=>void update({action:"list"})
  async function update(change:CanvasChange){
    if(lock.current||!live.current)return
    lock.current=true;wait(true);warn(false)
    try{
      const result=await api.directory({space,op:"canvas",board:board.id,revision:board.revision,change})
      if(!live.current)return
      set(result?.page)
      show(undefined)
      if(change.action==="add")choose(undefined)
    }catch{
      if(live.current){warn(true);set(undefined);show(undefined);choose(undefined)}
    }finally{lock.current=false;if(live.current)wait(false)}
  }
  useEffect(()=>{
    live.current=true;refresh()
    const stop=api.console.onDisconnect(()=>{live.current=false;set(undefined);choose(undefined);show(undefined);warn(false)})
    window.addEventListener("focus",refresh)
    return ()=>{live.current=false;stop();window.removeEventListener("focus",refresh)}
  },[])
  useEffect(()=>{
    if(!page)return
    const timer=setTimeout(()=>{
      if(document.hasFocus())refresh()
      else {set(undefined);choose(undefined);show(undefined)}
    },115000)
    return ()=>clearTimeout(timer)
  },[page])
  if(failed)return <button type="button" className="link" onClick={refresh}>重新核对画布引用</button>
  if(!page?.canvas||!page.discover)return null
  const canvas=page.canvas
  const index=new Map(page.items.map(r=>[r.ref,r]))
  const cards=canvas.cards.map(k=>index.get(k)).filter((r):r is ResourceRow=>!!r)
  const options=page.items.filter(r=>r.kind===menu&&!canvas.cards.includes(r.ref))
  function section(kind:PackageKind){
    const rows=cards.filter(r=>r.kind===kind)
    if(!rows.length)return null
    const folded=canvas.folded.includes(kind)
    const Icon=kind==="tools"?Wrench:BookOpen
    const move=(ref:string,before:string)=>void update({action:"move",ref,before})
    return <section key={kind} className="canvas-links" aria-label={"画布"+categories[kind]}>
      <button type="button" className="cl-header" disabled={busy} aria-expanded={!folded}
        onClick={()=>void update({action:"fold",kind})}>
        <Icon size={15}/>{categories[kind]} · {rows.length}<span className="grow"/><ChevronDown size={14}/></button>
      {!folded&&rows.map((r,i)=><div className="cl-card" key={r.ref} draggable={!busy}
        onDragStart={e=>{e.dataTransfer.setData(drag,r.ref);e.dataTransfer.effectAllowed="move"}}
        onDragOver={e=>{if(e.dataTransfer.types.includes(drag))e.preventDefault()}}
        onDrop={e=>{
          e.preventDefault()
          const from=rows.findIndex(item=>item.ref===e.dataTransfer.getData(drag))
          if(from>=0&&from!==i)move(rows[from].ref,from<i?rows[i+1]?.ref??"":r.ref)
        }}>
        <div className="cl-line"><GripVertical size={13}/>
          <button type="button" className="cl-name ct-cut" onClick={()=>show(detail===r.ref?undefined:r.ref)}
            title={r.name} aria-expanded={detail===r.ref}>{r.name}</button>
          {rows.length>1&&<>
            <button type="button" disabled={busy||!i} aria-label={"上移 "+r.name} onClick={()=>move(r.ref,rows[i-1].ref)}><ArrowUp size={13}/></button>
            <button type="button" disabled={busy||i===rows.length-1} aria-label={"下移 "+r.name}
              onClick={()=>move(r.ref,rows[i+2]?.ref??"")}><ArrowDown size={13}/></button></>}
          <button type="button" aria-label={"移除 "+r.name} disabled={busy} title="只移除本画布引用"
            onClick={()=>void update({action:"remove",ref:r.ref})}><X size={14}/></button>
        </div>
        {detail===r.ref&&<div className="cl-detail">
          <strong>{r.slug} · {r.version}</strong>
          <p>{r.label} {r.provider} · {rights[r.access!]}</p>
          {kind==="tools"&&<p>声明的副作用 · {r.effects?.join("、")||"未声明"}</p>}
          <p>依赖与权限 · {r.requirements.filter(k=>!r.effects?.includes(k)).join("、")||"无额外要求"}</p>
          <p>仅引用此版本。未读取资料、运行或计费。</p>
          <code title={r.digest}>{r.digest.slice(0,16)}</code>
        </div>}
      </div>)}
    </section>
  }
  return <div className="canvas-catalog">
    <button type="button" className="ct-minor cl-add" aria-expanded={!!menu}
      onClick={()=>{choose(menu?undefined:"add");if(!menu)refresh()}}><Plus size={15}/>添加扩展</button>
    {menu&&<div className="cl-choose">
      <div className="cl-line">
        {(["tools","skills"] as const).map(k=><button type="button" key={k} aria-pressed={menu===k}
          onClick={()=>choose(k)}>添加{categories[k]}</button>)}
      </div>
      {menu!=="add"&&(!options.length?<p>暂无可添加版本，请在扩展中心核对项目启用状态。</p>:
        options.map(r=><button type="button" key={r.ref} disabled={busy} className="cl-option"
          onClick={()=>void update({action:"add",ref:r.ref})}><strong>{r.name} · {r.version}</strong>
          <small>{r.label} {r.provider} · {r.slug}</small></button>))}
    </div>}
    {section("tools")}{section("skills")}
  </div>
}
