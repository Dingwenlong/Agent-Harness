import {randomBytes} from "node:crypto"
import {legacyStates,type CenterPage,type CenterQuery,type CenterTarget,type CenterRow} from "../../shared/taskCenter"
import {stages,outcomes,type ConsoleResult} from "../../shared/agentConsole"
import {watchPage,type Send,type Watermark,stale} from "./consoleWatch"
import type {dispatchController,NativeGate} from "./dispatch"
type Issue=ReturnType<typeof dispatchController>["issue"]

const token=()=>randomBytes(16).toString("hex")
const valid=(s:unknown):s is string=>typeof s==="string"&&/^[0-9a-f]{32}$/.test(s)
const count=(n:unknown):n is number=>Number.isSafeInteger(n)&&Number(n)>=0
const label=(s:unknown,n:number):s is string=>typeof s==="string"&&!!s.trim()&&[...s].length<=n&&!/[\p{Cc}\p{Cs}]/u.test(s)
const exact=(v:unknown,keys:string[])=>!!v&&typeof v==="object"&&!Array.isArray(v)&&
  Object.keys(v).length===keys.length&&keys.every(k=>Object.hasOwn(v,k))
function check(ok:unknown):asserts ok{if(!ok)throw Error("ERR_SCOPE_INVALID")}
const groups=["attention","acceptance","active","ended"] as const
const kinds=["task","plan","mode","job","run"]
const modes=["work","coding"]
type Scope={space:string;board:number|null}
type Filter=Omit<CenterQuery,"cursor"|"scope">&{space:string|null;source:string;board:number|null;bots?:true}
type Cursor={snapshot:string;offset:number}
type Key=Pick<CenterTarget,"id"|"space"|"kind">
type NativeRow=Key & Omit<CenterRow,"ref"|"projectLabel"|"sourceLabel"|"removed"|"botRef"|"botLabel">&{
  boards:number[];detached:boolean;bot?:{space:string;id:string;label:string}
}
type NativePage=Omit<CenterPage,"previous"|"next"|"current"|"rows"|"scopes"|"live">&{
  rows:NativeRow[];scopes:{space:string;name:string;boards:{id:number;name:string}[]}[]
  watch?:Watermark;previous:Cursor|null;next:Cursor|null
}
type Binding={
  snapshot:string;expires:number;filter:Filter;cursor:Cursor;rows:Map<string,Key>
  members:Map<string,{row:string;space:string;bot:string}>
  pages:Map<string,Cursor>;watch?:ReturnType<typeof watchPage>
}
const equal=(a:Key,b:Key)=>a.space===b.space&&a.kind===b.kind&&a.id===b.id
const command=(input:unknown)=>({op:"space.page",view:"center",input})
export function centerReader(send:Send,events:()=>boolean,notify:(snapshot:string,reset:boolean)=>void,bots:()=>boolean=()=>false,issue?:Issue){
  const page=pageReader(send,events,notify,bots,false,issue)
  // The rail can only request a summary of a host-issued project scope.
  // Its watch has its own generation and cannot replace page or return grants.
  const rail=pageReader(send,events,notify,bots,true)
  function list(input:CenterQuery&{view:string;members?:true}):Promise<ConsoleResult<CenterPage>>{
    if(!Object.hasOwn(input,"members"))return page.list(input)
    const {members,...q}=input
    const space=page.space(q.scope)
    if(!space||members!==true||!bots()||q.mode!=="all"||q.group!=="all"||q.legacyStatus!==null||
      q.query!==""||q.cursor!==null)return Promise.resolve({error:"denied"})
    return rail.list({...q,scope:rail.project(space)})
  }
  function observation(action:"watch"|"release"|"close",input:{view:string;snapshot:string}){
    return (rail.owns(input.snapshot)?rail:page).observation(action,input)
  }
  return {list,resolve:page.resolve,project:page.project,observation,reset(){page.reset();rail.reset()}}
}
function pageReader(send:Send,events:()=>boolean,notify:(snapshot:string,reset:boolean)=>void,bots:()=>boolean,rail:boolean,issue?:Issue){
  let binding:Binding|undefined,generation=0
  let selected:Key|undefined
  // Aliases only select a filter. Every read reauthorizes that scope in Rust.
  let aliases=new Map<string,Scope>()
  let bookmark:{row:Key;cursor:Cursor;filter:Filter;expires:number;page:string|null}|undefined
  function project(space:string){
    for(const [ref,s] of aliases)if(s.space===space&&s.board===null)return ref
    const ref=token()
    aliases.set(ref,{space,board:null})
    return ref
  }
  function clear(){
    generation++
    selected=undefined
    binding?.watch?.close()
    binding=undefined
  }
  function reset(){clear();aliases.clear();bookmark=undefined}
  function observation(action:"watch"|"release"|"close",input:{view:string;snapshot:string}){
    check(exact(input,["view","snapshot"])&&input.view==="center"&&valid(input.snapshot))
    const page=binding
    if(page?.snapshot!==input.snapshot)return false
    if(action==="close"){clear();return true}
    if(action==="release"){page.watch?.close();page.watch=undefined;return true}
    if(!page.watch||performance.now()>=page.expires)return false
    return page.watch.start().then(ok=>ok&&page===binding)
  }
  function filterFor(q:CenterQuery):Filter{
    check(exact(q,["view","scope","mode","query","group","legacyStatus","cursor"])&&
      modes.concat("all").includes(q.mode)&&["all",...groups].includes(q.group)&&
      (q.cursor===null||valid(q.cursor))&&(q.legacyStatus===null||legacyStates.includes(q.legacyStatus))&&
      typeof q.query==="string"&&[...q.query].length<=48&&!/[\p{Cc}\p{Cf}\p{Cs}]/u.test(q.query))
    check(typeof q.scope==="string")
    const [alias,part,...rest]=q.scope.split("/")
    const target=aliases.get(alias)
    check(!rest.length&&(part===undefined||target?.board===null&&(part==="conversation"||part==="removed")))
    check(target||["all","conversation","removed"].includes(q.scope))
    const source=target?(target.board===null?part??"all":"board"):q.scope
    return {space:target?.space??null,board:target?.board??null,source,
      mode:q.mode,group:q.group,query:q.query,legacyStatus:q.legacyStatus,...(bots()?{bots:true as const}:{})}
  }
  function projectPage(v:NativePage,filter:Filter,after:Cursor|null):CenterPage{
    check(typeof v.snapshot==="string"&&/^[0-9a-f]{64}$/.test(v.snapshot)&&count(v.at)&&
      v.offset===(after?.offset??0)&&(!after||after.snapshot===v.snapshot)&&Array.isArray(v.scopes)&&
      Array.isArray(v.rows)&&v.rows.length<=50)
    let counts:CenterPage["counts"]=null
    if(v.coverage==="full"){
      const c=v.counts
      check(c&&count(c.all)&&groups.every(g=>count(c[g]))&&groups.reduce((n,g)=>n+c[g],0)===c.all)
      counts={all:c.all,active:c.active,attention:c.attention,acceptance:c.acceptance,ended:c.ended}
      check(v.offset+v.rows.length<=counts[filter.group])
    }else check(v.coverage==="partial"&&v.counts===null)
    const snapshot=token(),cursor={snapshot:v.snapshot,offset:v.offset}
    check(!!filter.bots===bots())
    const next:Binding={snapshot,expires:performance.now()+120000,cursor,filter,rows:new Map(),pages:new Map(),members:new Map()}
    const scopes:CenterPage["scopes"]=[],labels=new Map<string,string>(),boards=new Map<number,{space:string;name:string}>()
    const fresh=new Map<string,Scope>(),prior=new Map<string,string>()
    for(const [ref,s] of aliases)prior.set(s.space+"/"+s.board,ref)
    const add=(space:string,board:number|null,label:string,projectRef?:string)=>{
      const ref=prior.get(space+"/"+board)??token()
      fresh.set(ref,{space,board})
      scopes.push({ref,kind:board===null?"project":"board",label,projectRef:projectRef??ref})
      return ref
    }
    for(const p of v.scopes){
      check(valid(p.space)&&!labels.has(p.space)&&label(p.name,128)&&Array.isArray(p.boards))
      labels.set(p.space,p.name)
      const projectRef=add(p.space,null,p.name)
      for(const b of p.boards){
        check(count(b.id)&&b.id>0&&!boards.has(b.id)&&label(b.name,256))
        boards.set(b.id,{space:p.space,name:b.name})
        add(p.space,b.id,p.name+" · "+b.name,projectRef)
      }
    }
    check(!filter.space||labels.has(filter.space))
    check(!filter.board||boards.get(filter.board)?.space===filter.space)
    let focus:string|undefined
    const grouped=new Map<string,{label:string;refs:string[]}>(), assigned=new Set<string>()
    const rows=v.rows.map((r):CenterRow=>{
      const projectLabel=labels.get(r.space)
      const model=r.kind==="bot_model"
      check(projectLabel&&(!filter.space||filter.space===r.space)&&
        (model?filter.bots&&r.mode==="work"&&Array.isArray(r.boards)&&!r.boards.length:kinds.includes(r.kind))&&
        (model||["task","plan"].includes(r.kind)?valid(r.id):label(r.id,256))&&label(r.title,48)&&
        modes.includes(r.mode)&&(filter.mode==="all"||r.mode===filter.mode)&&groups.includes(r.group)&&
        (filter.group==="all"||r.group===filter.group)&&typeof r.stage==="string"&&typeof r.outcome==="string"&&
        (Object.hasOwn(stages,r.stage)||legacyStates.some(x=>x===r.stage))&&
        (Object.hasOwn(outcomes,r.outcome)||["revoked","blocked","stale","failed","interrupted","running","stopping","delivered"].includes(r.outcome))&&
        typeof r.invalidated==="boolean"&&typeof r.withdrawn==="boolean"&&typeof r.detached==="boolean"&&
        (r.created===null||count(r.created))&&Array.isArray(r.boards)&&r.boards.every(id=>boards.get(id)?.space===r.space))
      const ref=token()
      next.rows.set(ref,{kind:r.kind,space:r.space,id:r.id})
      // Page-local display locators are a separate namespace. Neither row
      // resolution nor a write action accepts one as an authorization token.
      check(!Object.hasOwn(r,"botRef")&&!Object.hasOwn(r,"botLabel")&&!Object.hasOwn(r,"botId"))
      let member:Pick<CenterRow,"botRef"|"botLabel">={}
      if(Object.hasOwn(r,"bot")){
        const b=r.bot
        check(filter.bots&&(r.kind==="task"||model)&&b&&exact(b,["space","id","label"])&&
          b.space===r.space&&valid(b.id)&&label(b.label,64))
        const botRef=token()
        const key=r.space+"/"+b.id,task=r.space+"/"+r.id
        const group=grouped.get(key)??{label:b.label,refs:[]}
        check(group.label===b.label&&!assigned.has(task)&&(!rail||!group.refs.length))
        group.refs.push(ref)
        grouped.set(key,group)
        assigned.add(task)
        next.members.set(botRef,{row:ref,space:r.space,bot:b.id})
        member={botRef,botLabel:b.label}
      }
      check(!rail||member.botRef)
      if(bookmark&&performance.now()<bookmark.expires&&equal(bookmark.row,r))focus=ref
      const sourceLabel=r.boards.map(id=>boards.get(id)!.name).join(" · ")||null
      return {ref,...member,kind:r.kind,title:r.title,projectLabel,sourceLabel,removed:r.detached,mode:r.mode,group:r.group,
        stage:r.stage,outcome:r.outcome,invalidated:r.invalidated,withdrawn:r.withdrawn,created:r.created,
        ...(count(r.done)?{done:r.done}:{}),...(count(r.total)&&r.total>0?{total:r.total}:{})}
    })
    const page=(c:Cursor|null,offset:number)=>{
      if(c===null)return null
      check(c.snapshot===v.snapshot&&count(c.offset)&&c.offset===offset)
      const ref=token()
      next.pages.set(ref,{snapshot:v.snapshot,offset})
      return ref
    }
    const previous=page(v.previous,v.offset-50),following=page(v.next,v.offset+50)
    if(rail)check(filter.bots&&labels.size===1&&!previous&&!following&&(!counts||counts.all===rows.length))
    const current=v.offset?page(cursor,v.offset):null
    if(v.watch&&events()){
      check(filter.space&&filter.source!=="board"&&counts)
      next.watch=watchPage(send,v.watch,hard=>{
        if(binding!==next)return
        if(hard){clear();bookmark=undefined}
        notify(snapshot,hard)
      },v.at)
    }
    aliases=fresh
    binding?.watch?.close()
    if(selected&&![...next.rows.values()].some(row=>equal(row,selected!)))selected=undefined
    binding=next
    bookmark=undefined
    return {snapshot,at:v.at,offset:v.offset,coverage:v.coverage,counts,scopes,rows,previous,next:following,current,
      live:!!next.watch,...(focus?{focus}:{}),...(filter.bots?{memberGroups:[...grouped.values()].map(g=>g.refs)}:{})}
  }
  async function read<T>(job:(checkCurrent:()=>void)=>Promise<T>):Promise<ConsoleResult<T>>{
    const sequence=++generation
    function current(){if(generation!==sequence)throw stale()}
    let timeout:ReturnType<typeof setTimeout>|undefined
    try{
      const ok=await Promise.race([job(current),new Promise<never>((_,reject)=>{
        timeout=setTimeout(()=>reject(Error("ERR_CONSOLE_TIMEOUT")),8000)
      })])
      current()
      return {ok}
    }catch(e){
      const reason=e instanceof Error?e.message:""
      if(sequence===generation){
        clear()
        if(reason!=="ERR_CONSOLE_STALE")bookmark=undefined
      }
      return {error:reason==="ERR_CONSOLE_STALE"?"changed":reason==="ERR_CONSOLE_TIMEOUT"?"timeout":
        ["ERR_SCOPE_INVALID","ERR_INVALID_REQUEST","ERR_POLICY_DENIED"].includes(reason)?"denied":"unavailable"}
    }finally{clearTimeout(timeout)}
  }
  function list(input:CenterQuery&{view:string}){
    return read(async current=>{
      check(input.view==="center")
      const filter=filterFor(input)
      let cursor:Cursor|null=null
      if(input.cursor!==null){
        const page=binding
        const src=page?.pages.has(input.cursor)?page:bookmark?.page===input.cursor?bookmark:undefined
        if(!src||performance.now()>=src.expires)throw stale()
        check(JSON.stringify(src.filter)===JSON.stringify(filter))
        cursor="pages" in src?src.pages.get(input.cursor)!:src.cursor
      }
      if(rail)check(filter.bots&&filter.space)
      const v=await send<NativePage>(command({...filter,cursor,...(rail?{rail:true}:{})}))
      current()
      return projectPage(v,filter,cursor)
    })
  }
  function resolve(input:{view:string;snapshot:string;ref:string}){
    return read(async current=>{
      check(exact(input,["view","snapshot","ref"])&&input.view==="center"&&valid(input.snapshot)&&valid(input.ref))
      const b=binding
      if(!b||b.snapshot!==input.snapshot||performance.now()>=b.expires||!!b.filter.bots!==bots())throw stale()
      const row=b.rows.get(input.ref)
      check(row)
      // Get the C2 hint first. The subsequent resolve must still authorize
      // this exact row in the same snapshot before a token is issued.
      let gate:NativeGate|undefined
      if(row.kind==="bot_model"&&issue){
        const inspection=await send<{dispatch?:NativeGate}>({op:"dispatch.inspect",space:row.space,id:row.id})
        current()
        gate=inspection.dispatch
      }
      const dest=await send<CenterTarget>(command({...b.filter,cursor:b.cursor,resolve:{...row,snapshot:b.cursor.snapshot}}))
      current()
      if(binding!==b||performance.now()>=b.expires||!!b.filter.bots!==bots())throw stale()
      check(equal(row,dest)&&(dest.session===null||valid(dest.session))&&
        (dest.board===null||count(dest.board)&&dest.board>0))
      const extra:Pick<CenterTarget,"receipt"|"dispatch">={}
      if(row.kind==="bot_model"){
        const r=dest.receipt
        check(b.filter.bots&&dest.board===null&&valid(dest.session)&&r&&
          exact(r,["model","provider","billing","version","attempts"])&&
          label(r.model,128)&&/^[A-Za-z0-9][A-Za-z0-9_.:/-]*$/.test(r.model)&&!/(?:\/\/|\.\.|:\/)/.test(r.model)&&
          count(r.version)&&r.version>0&&count(r.attempts)&&
          (r.billing==="chatgpt_plan"?r.provider==="openai"&&r.attempts===1&&!gate:
            r.billing==="api_project"&&["openai","anthropic","google","deepseek"].includes(r.provider)&&r.attempts<=6))
        extra.receipt=r
        if(!selected||!equal(selected,row))selected=row
        const scope=selected
        if(gate)extra.dispatch=issue?.(gate,row.space,row.id,()=>selected===scope&&bots())
      }else selected=undefined
      bookmark={row,filter:b.filter,cursor:b.cursor,expires:b.expires,page:
        Array.from(b.pages).find(([,c])=>c.offset===b.cursor.offset)?.[0]??null}
      return {kind:row.kind,space:row.space,id:row.id,board:dest.board,session:dest.session,...extra}
    })
  }
  return {list,resolve,reset,observation,project,owns:(snapshot:string)=>binding?.snapshot===snapshot,
    space:(ref:string)=>{const s=aliases.get(ref);return s?.board===null?s.space:undefined}}
}
