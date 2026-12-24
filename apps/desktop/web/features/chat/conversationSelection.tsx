import {uiLocale} from "../../../shared/uiLocale"
import React,{useEffect,useLayoutEffect,useRef,useState} from "react"
import {Bookmark,Check,LocateFixed,MessageCircleQuestion,Quote,Trash2,X} from "lucide-react"
import type {Anchor,Excerpt,PrivateMark,TextRange} from "../../../shared/conversation"
import type {SessionKey,SessionTurn} from "../../../shared/projectTasks"
import "./conversationSelection.css"

type Choice={ref:TextRange;text:string;x:number;y:number}
type Draft={quotes:Anchor[];sides:{ref:Anchor;question:string}[]}
type Props={space:string;session:string;project:string;turns:SessionTurn[];enabled:boolean;busy:boolean
  run:(work:()=>Promise<void>)=>Promise<void>
  jump:(ref:Anchor)=>Promise<void>;fail:(s:string)=>void;tell:(s:string)=>void}
const api=window.harness.projects
const bodySelector=".goal-message .goal-body,.chat-reply-note"
const target=(node:Node|null)=>node instanceof Element?node:node?.parentElement
function selection(session:string,turns:SessionTurn[]):Choice|undefined{
  const selected=window.getSelection()
  if(!selected||selected.isCollapsed||selected.rangeCount!==1)return
  const range=selected.getRangeAt(0)
  const body=target(range.startContainer)?.closest(bodySelector)
  if(!body||!body.closest(".turn-page .turn-scroll")||!body.contains(range.endContainer))return
  const position=Number(body.closest<HTMLElement>("[data-position]")?.dataset.position)
  const turn=turns.find(t=>t.position===position)
  const role=body.matches(".goal-body")?"user":"assistant"
  if(!turn||turn.restricted||role==="assistant"&&turn.task)return
  const canonical=role==="user"?turn.goal:turn.response
  const text=range.toString()
  if(!text.trim()||canonical!==body.textContent)return
  const prefix=document.createRange()
  prefix.selectNodeContents(body)
  prefix.setEnd(range.startContainer,range.startOffset)
  const start=prefix.toString().length,end=start+text.length
  if(canonical.slice(start,end)!==text)return
  const rect=range.getBoundingClientRect()
  return {ref:{session,position,version:turn.version,role,start,end},text,
    x:Math.max(8,Math.min(rect.left,window.innerWidth-384)),y:rect.top>=56?rect.top-50:rect.bottom+8}
}
function highlight(item:Excerpt){
  const {position,role,start,end}=item.ref
  const root=document.querySelector<HTMLElement>(".turn-page")
  if(root?.dataset.session!==item.ref.session)return
  const body=root.querySelector('[data-position="'+position+'"] '+(role==="user"?".goal-message .goal-body":".chat-reply-note"))
  if(!body||body.textContent?.slice(start,end)!==item.text)return
  const walker=document.createTreeWalker(body,NodeFilter.SHOW_TEXT)
  let offset=0
  const range=document.createRange()
  for(let n=walker.nextNode();n;n=walker.nextNode()){
    const next=offset+(n.textContent?.length??0)
    if(offset<=start&&start<next)range.setStart(n,start-offset)
    if(offset<end&&end<=next){range.setEnd(n,end-offset);break}
    offset=next
  }
  if(range.toString()!==item.text)return
  const rect=range.getBoundingClientRect(),scroll=body.closest(".turn-scroll")!
  scroll.scrollTop+=rect.top-scroll.getBoundingClientRect().top-scroll.clientHeight/3
  const marker=new Highlight(range)
  CSS.highlights.set("conversation-source",marker)
  setTimeout(()=>{if(CSS.highlights.get("conversation-source")===marker)CSS.highlights.delete("conversation-source")},2600)
  return true
}
const label=(entry:Excerpt)=>[entry.title||"未命名会话",entry.ref.role==="user"?"我":"Centaurus",
  entry.time?new Date(entry.time).toLocaleString(uiLocale(),{hour12:false}):"第 "+entry.ref.position+" 轮"].join(" · ")
const focusComposer=()=>requestAnimationFrame(()=>document.querySelector<HTMLTextAreaElement>(".turn-page .ct-composer textarea")?.focus({preventScroll:true}))

export function useConversationSelection({space,session,project,turns,enabled,busy,run,jump,fail,tell}:Props){
  const key=space+"/"+session
  const drafts=useRef(new Map<string,Draft>())
  const draft=drafts.current.get(key)??{quotes:[],sides:[]}
  const [,setTyping]=useState(0)
  const [revision,refresh]=useState(0)
  const [projectWide,all]=useState(false)
  const [panel,show]=useState<"marks"|number>()
  const [choice,choose]=useState<Choice>()
  const [locating,queue]=useState<Excerpt>()
  const [loaded,load]=useState<{key:string;entries:Excerpt[];marks:PrivateMark[]}>()
  const live=useRef("")
  const generation=useRef(0)
  const last=turns.at(-1)
  const scope={space,id:session}
  const entries=loaded?.key===key?loaded.entries:[]
  const marks=loaded?.key===key?loaded.marks:[]
  const find=(ref:Anchor)=>entries.find(item=>item.ref.digest===ref.digest)
  const pending=marks.filter(item=>!item.checked).length
  const side=typeof panel==="number"?draft.sides[panel]:undefined
  function save(next:Draft){
    if(live.current!==key)return
    drafts.current.set(key,next)
    refresh(n=>n+1)
  }
  function clearSelection(){
    generation.current++
    load(undefined);choose(undefined);show(undefined);all(false);queue(undefined)
    CSS.highlights.delete("conversation-source")
    refresh(n=>n+1)
  }
  function archived(source:SessionKey){
    drafts.current.delete(source.space+"/"+source.id)
    // A project-wide mark can also have been quoted into a different session.
    for(const [owner,value] of drafts.current){
      if(!owner.startsWith(source.space+"/"))continue
      const quotes=value.quotes.filter(ref=>ref.session!==source.id)
      const sides=value.sides.filter(s=>s.ref.session!==source.id)
      if(quotes.length||sides.length)drafts.current.set(owner,{quotes,sides})
      else drafts.current.delete(owner)
    }
    if(source.space===space)clearSelection()
  }
  useEffect(()=>api.console.onDisconnect(()=>{
    live.current=""
    drafts.current.clear()
    clearSelection()
  }),[])
  useLayoutEffect(()=>{
    live.current=enabled?key:""
    load(undefined);choose(undefined);show(undefined);all(false)
    return ()=>{live.current="";generation.current++;CSS.highlights.delete("conversation-source")}
  },[enabled,key])
  // Opening the session and prepending older pages can commit separately.
  // Wait for the navigation lock to release and the final DOM to be in place.
  useLayoutEffect(()=>{
    if(!locating||busy)return
    queue(undefined)
    const {ref}=locating
    if(!enabled||session!==ref.session)return
    const turn=turns.find(t=>t.position===ref.position)
    if(!turn||turn.restricted||turn.version!==ref.version||!highlight(locating))
      fail("无法定位当前版本，请重新打开来源会话。")
  },[locating,busy,enabled,session,turns])
  useEffect(()=>{
    if(!enabled)return
    const clear=()=>{generation.current++;load(undefined);choose(undefined)}
    async function read(){
      if(live.current!==key)return
      const request=++generation.current
      try{
        const refs=[...draft.quotes,...draft.sides.map(s=>s.ref)]
        const entries:Excerpt[]=[]
        for(let i=0;i<refs.length;i+=16){
          const result=await api.excerpts({...scope,action:"resolve",ranges:refs.slice(i,i+16)})
          for(const row of result)if(row)entries.push(row)
        }
        const marks=await api.marks({...scope,action:"list",project:projectWide})
        if(generation.current===request)load({key,entries,marks})
      }catch{if(generation.current===request)clear()}
    }
    void read()
    window.addEventListener("focus",read)
    const timer=setInterval(()=>{if(document.hasFocus()&&(draft.quotes.length||draft.sides.length||panel!==undefined))void read()},6000)
    return ()=>{generation.current++;window.removeEventListener("focus",read);clearInterval(timer)}
  },[enabled,key,revision,projectWide,last?.position,last?.version,last?.task,panel])
  useLayoutEffect(()=>{
    if(side)document.querySelector<HTMLTextAreaElement>(".side-question textarea")?.focus({preventScroll:true})
  },[panel])
  function report(){
    if(live.current===key){
      load(undefined);refresh(n=>n+1)
      fail("无法核对选段，原文或权限可能已变化，请重新选择。")
    }
  }
  async function resolve(ref:Anchor|TextRange){
    const [item]=await api.excerpts({...scope,action:"resolve",ranges:[ref]})
    if(!item||live.current!==key)throw Error()
    return item
  }
  function add(item:Excerpt){
    const current=drafts.current.get(key)??draft
    if(!current.quotes.some(r=>r.digest===item.ref.digest)){
      if(current.quotes.length>=16){fail("每条消息最多带入 16 处引用。");return}
      save({...current,quotes:[...current.quotes,item.ref]})
    }
    if(window.matchMedia("(max-width: 1150px)").matches)show(undefined)
    focusComposer()
  }
  async function act(item:Choice,action:"quote"|"mark"|"side"){
    choose(undefined);window.getSelection()?.removeAllRanges()
    if(item.text.length>4096){fail("选段过长，请缩短到 4096 个字符以内。");return}
    try{
      const entry=await resolve(item.ref)
      if(entry.text!==item.text)throw Error()
      if(action==="quote")return add(entry)
      if(action==="mark"){
        await api.marks({...scope,action:"add",ref:entry.ref})
        if(live.current===key){tell("已加入个人标记清单");refresh(n=>n+1)}
        return
      }
      const current=drafts.current.get(key)??draft
      save({...current,sides:[...current.sides,{ref:entry.ref,question:""}]})
      show(current.sides.length)
    }catch{report()}
  }
  useEffect(()=>{
    if(!enabled||busy){choose(undefined);return}
    function update(){choose(selection(session,turns))}
    function close(){choose(undefined)}
    function keydown(e:KeyboardEvent){
      if(e.key==="Escape"){close();return}
      if(!e.ctrlKey||e.shiftKey||e.altKey||e.metaKey||e.isComposing||e.repeat||
        target(e.target as Node)?.closest("input,textarea,[contenteditable=true],[role=dialog]"))return
      const key=e.key.toLowerCase()
      if(key!=="l"&&key!=="e")return
      const value=selection(session,turns)
      if(!value)return
      e.preventDefault();void act(value,key==="l"?"quote":"side")
    }
    document.addEventListener("selectionchange",update)
    window.addEventListener("keydown",keydown)
    window.addEventListener("scroll",close,true)
    window.addEventListener("resize",close)
    return ()=>{
      document.removeEventListener("selectionchange",update)
      window.removeEventListener("keydown",keydown)
      window.removeEventListener("scroll",close,true)
      window.removeEventListener("resize",close)
    }
  },[key,turns,enabled,busy,revision])
  function locate(ref:Anchor){
    return run(async()=>{
      const item=await resolve(ref).catch(()=>undefined)
      if(!item)return report()
      show(undefined)
      queue(item)
      try{await jump(ref)}catch(error){queue(undefined);throw error}
    })
  }
  async function mutate(item:PrivateMark,remove=false){
    try{
      const target={...scope,ref:item.ref,revision:item.revision}
      await api.marks(remove?{...target,action:"remove"}:{...target,action:"check",checked:!item.checked})
      if(live.current===key)refresh(n=>n+1)
    }catch{report()}
  }
  function card(ref:Anchor,index:number){
    const item=find(ref)
    return <div key={ref.digest} className="excerpt-card">
      {item?<button className="excerpt-body" title="定位原文" onClick={()=>void locate(ref)}>
        <small className="ct-cut">{label(item)}</small><span className="ct-cut">{item.text}</span>
      </button>:<span>{loaded?"引用已失效，请移除后重新选择":"正在核对引用…"}</span>}
      <button aria-label={"移除引用 "+(index+1)} onClick={()=>{
        save({...draft,quotes:draft.quotes.filter(r=>r.digest!==ref.digest)});focusComposer()
      }}><X size={14}/></button>
    </div>
  }
  return {
    locating:!!locating,archived,
    refs:draft.quotes,
    sent:()=>save({...draft,quotes:[]}),
    toolbar:<>
      <button className="ct-minor open-marks" aria-label="个人标记清单" aria-expanded={panel==="marks"}
        onClick={()=>{all(false);show(panel==="marks"?undefined:"marks")}}>
        <Bookmark size={14}/>标记{pending>0&&<b>{pending}</b>}
      </button>
      {!!draft.sides.length&&<button className="ct-minor" onClick={()=>show(side?undefined:draft.sides.length-1)}>
        <MessageCircleQuestion size={14}/>侧问 {draft.sides.length}</button>}
    </>,
    quotes:draft.quotes.length?<div className="excerpt-tray">{draft.quotes.map(card)}</div>:null,
    menu:choice&&<div role="toolbar" aria-label="选段操作" className="excerpt-menu"
      style={{left:choice.x,top:choice.y}} onMouseDown={e=>e.preventDefault()}>
      <button onClick={()=>void act(choice,"quote")} aria-keyshortcuts="Control+l"><Quote size={14}/>引用 <kbd>Ctrl+L</kbd></button>
      <button onClick={()=>void act(choice,"side")} aria-keyshortcuts="Control+e">侧边提问 <kbd>Ctrl+E</kbd></button>
      <button onClick={()=>void act(choice,"mark")}><Bookmark size={14}/>加入标记清单</button>
    </div>,
    sidebar:panel!==undefined&&<aside className="selection-panel" aria-label={side?"侧边提问":"个人标记清单"}>
      <div className="row"><strong>{side?"侧边提问":"个人标记清单"}</strong><span className="grow"/>
        <button className="ct-minor" onClick={()=>show(undefined)}><X size={16}/>收起</button></div>
      {panel==="marks"?<>
        <div className="mark-filters">
          <button aria-pressed={!projectWide} onClick={()=>all(false)}>本会话</button>
          <button aria-pressed={projectWide} onClick={()=>all(true)}>本项目</button>
        </div>
        {!loaded?<p>暂未取得标记，请重新核对。</p>:<small>{pending} 条待核对 · 仅本人可见</small>}
        {marks.map(item=><article className="personal-mark" key={item.ref.digest}>
          <small>{project} · {label(item)}</small>
          <blockquote>{item.text}</blockquote>
          <div className="row">
            <button className="ct-minor" aria-pressed={item.checked} onClick={()=>void mutate(item)}>
              <Check size={14}/>{item.checked?"重新打开":"标为已核对"}</button>
            <button className="ct-minor" title="定位原文" onClick={()=>void locate(item.ref)}><LocateFixed size={14}/>定位</button>
            <button aria-label="移除标记" onClick={()=>void mutate(item,true)}><Trash2 size={14}/></button>
          </div>
          <button className="outline" onClick={()=>void resolve(item.ref).then(add).catch(report)}>添加到输入框</button>
        </article>)}
      </>:side&&<div className="side-question">
        <div className="mark-filters">{draft.sides.map((_,i)=><button key={i} aria-pressed={i===panel} onClick={()=>show(i)}>侧问 {i+1}</button>)}</div>
        {find(side.ref)?<><small>{label(find(side.ref)!)}</small><blockquote>{find(side.ref)!.text}</blockquote></>:<p>选段待核对</p>}
        <textarea aria-label="侧问草稿" placeholder="围绕选段提问…" value={side.question} onChange={e=>{
          drafts.current.set(key,{...draft,sides:draft.sides.map((s,i)=>i===panel?{...s,question:e.target.value}:s)})
          choose(undefined)
          setTyping(n=>n+1)
        }}/>
        <p>{find(side.ref)?.bound?"此任务尚无独立的分支授权和预算。":"本机会话尚无单独授权的侧问通道。"}问题保留在本窗口，未发送。</p>
        <button className="ct-minor" onClick={()=>{
          const sides=draft.sides.filter((_,i)=>i!==panel)
          save({...draft,sides});show(sides.length?sides.length-1:undefined)
        }}>关闭此侧问</button>
      </div>}
    </aside>
  }
}
