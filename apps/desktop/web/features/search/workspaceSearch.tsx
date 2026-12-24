import React, {useEffect,useLayoutEffect,useMemo,useRef,useState} from "react"
import {ArrowDown,ArrowUp,BookOpen,ChevronLeft,ChevronRight,CornerDownLeft,
  FileCode2,FileInput,FileOutput,FileText,Folder,Inbox,ListChecks,PanelsTopLeft,Search,Sparkles,X} from "lucide-react"
import {Sheet} from "../../shell/centaurus"
import {buildIndex,categories,searchIndex,type Entry,type Category} from "./searchIndex"
import "./workspaceSearch.css"

const icons={task:ListChecks,plan:Sparkles,space:Folder,source:FileInput,output:FileOutput,
  board:PanelsTopLeft,asset:FileText,atom:BookOpen,code:FileCode2,inbox:Inbox}
const pageSize=60
type Props<T>={
  entries:Entry<T>[]; groups:Category[]; scope:string; note?:string; busy?:boolean
  open:(item:T)=>void;close:()=>void
}

export function WorkspaceFinder<T>({entries,groups,scope,note,busy,open,close}:Props<T>){
  const [query,change]=useState("")
  const [kind,select]=useState<Category>()
  const [cursor,move]=useState(0)
  const [help,show]=useState(false)
  const list=useRef<HTMLDivElement>(null)
  const field=useRef<HTMLInputElement>(null)
  const index=useMemo(()=>buildIndex(entries),[entries])
  const {rows,totals}=useMemo(()=>searchIndex(index,query),[index,query])
  const matches=useMemo(()=>kind?rows.filter(row=>row.kind===kind):rows,[rows,kind])
  const current=Math.min(cursor,matches.length-1)
  const offset=Math.max(0,Math.floor(current/pageSize)*pageSize)
  const pages=Math.ceil(matches.length/pageSize)
  function focus(){field.current?.focus()}
  function filter(next?:Category){select(next);move(0);focus()}
  function reset(){change("");filter()}
  useLayoutEffect(()=>{
    const active=list.current?.querySelector("[aria-selected=true]")
    if(current===offset&&list.current)list.current.scrollTop=0
    else active?.scrollIntoView({block:"nearest"})
  },[current,offset,query,kind,matches])
  useEffect(()=>{
    const again=(e:KeyboardEvent)=>{
      if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==="k"&&!e.isComposing){
        e.preventDefault();focus();field.current?.select()
      }
    }
    window.addEventListener("keydown",again)
    return ()=>window.removeEventListener("keydown",again)
  },[])
  function keydown(e:React.KeyboardEvent<HTMLInputElement>){
    if(e.nativeEvent.isComposing||e.keyCode===229||current<0)return
    const n=matches.length
    switch(e.key){
      case "Enter":open(matches[current].target);break
      case "ArrowDown":move((current+1)%n);break
      case "ArrowUp":move((current+n-1)%n);break
      case "PageDown":move(Math.min(n-1,current+pageSize));break
      case "PageUp":move(Math.max(0,current-pageSize));break
      default:return
    }
    e.preventDefault()
  }
  return <Sheet title="全局搜索" close={close}>
    <div className="workspace-finder">
      <div className="finder-query">
        <Search size={19}/>
        <input ref={field} autoFocus autoComplete="off" spellCheck={false} role="combobox"
          aria-label="搜索目标" aria-controls="workspace-results" aria-expanded="true"
          aria-autocomplete="list" aria-activedescendant={current>=0?"hit-"+current:undefined}
          maxLength={256} placeholder="搜索名称、相对路径，或输入 *.md" value={query}
          onChange={e=>{change(e.target.value);move(0)}} onKeyDown={keydown}/>
        {query&&<button aria-label="清空搜索" onClick={()=>{change("");move(0);focus()}}><X size={15}/></button>}
        <button className="finder-guide" aria-expanded={help} onClick={()=>{show(!help);focus()}}>搜索语法</button>
      </div>
      {help&&<div className="finder-help">
        <span><code>周报 预算</code> 同时包含</span><span><code>"项目 A"</code> 连续短语</span>
        <span><code>*.md</code> 匹配 Markdown 文件</span><span><code>ext:ts;tsx</code> 扩展名</span>
        <span><code>path:src !test</code> 路径包含 src，排除 test</span><span><code>type:文件</code> 按类型筛选</span>
        <span><code>name:报告</code> 仅匹配名称</span><span><code>v?.txt</code> 以 ? 匹配单个字符</span>
      </div>}
      <div className="finder-tabs" role="group" aria-label="结果类型">
        <button aria-pressed={!kind} onClick={()=>filter()}>全部 <span>{rows.length}</span></button>
        {groups.map(group=><button key={group} aria-pressed={kind===group} onClick={()=>filter(group)}>
          {categories[group]} <span>{totals.get(group)??0}</span></button>)}
      </div>
      <div className="finder-scope">
        <span>{scope}</span>
        <span aria-live="polite">{busy?"正在读取文件名…":"共 "+matches.length+" 项"}</span>
      </div>
      {note&&<div className="finder-note" role="status">{note}</div>}
      <div className="shell-results" id="workspace-results" role="listbox" aria-label="工作区匹配项" ref={list}>
        {matches.slice(offset,offset+pageSize).map((entry,i)=>{
          const pos=offset+i,Icon=icons[entry.kind]
          const group=!kind&&!query.trim()&&(i===0||matches[pos-1].kind!==entry.kind)
          return <React.Fragment key={entry.key}>
            {group&&<div className="shell-group" role="presentation">{categories[entry.kind]}</div>}
            <button role="option" id={"hit-"+pos} aria-selected={pos===current} aria-posinset={pos+1}
              aria-setsize={matches.length} tabIndex={-1} onClick={()=>open(entry.target)}>
              <Icon/>
              <span className="finder-name" title={entry.name}>{entry.name}</span>
              <span className="finder-path" title={entry.location}>{entry.location}</span>
              <small>{entry.info||categories[entry.kind]}</small>
            </button>
          </React.Fragment>
        })}
        {!busy&&!matches.length&&<div className="finder-empty">
          <Search size={24}/><strong role="status">没有匹配的内容</strong>
          <span>试试更短的名称，或检查文件是否已加入工作区。</span>
          {(kind||query)&&<button className="link" onClick={reset}>清除筛选条件</button>}
        </div>}
      </div>
      <div className="finder-footer">
        <ArrowUp size={13}/><ArrowDown size={13}/> 选择 <CornerDownLeft size={14}/> 打开 <kbd>Esc</kbd> 关闭
        <span className="grow"/>
        {pages>1&&<>
          <button disabled={!offset} aria-label="上一页" onClick={()=>{move(offset-pageSize);focus()}}><ChevronLeft size={15}/></button>
          {offset/pageSize+1} / {pages}
          <button disabled={offset+pageSize>=matches.length} aria-label="下一页" onClick={()=>{move(offset+pageSize);focus()}}><ChevronRight size={15}/></button>
        </>}
      </div>
    </div>
  </Sheet>
}
