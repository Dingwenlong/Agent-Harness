import React,{useEffect,useMemo,useState} from "react"
import type {Asset,Board,InboxState,IndexInfo,IndexName,Snapshot} from "../../../shared/desktop"
import {taskStatus,type ProjectState,type TaskFiles,type TaskRef} from "../../../shared/projectTasks"
import type {Row} from "../../shell/centaurus"
import type {Category,Entry} from "./searchIndex"
import {WorkspaceFinder} from "./workspaceSearch"

const api=window.harness
export type ProjectHit=
  | {kind:"space";space:string}
  | {kind:"session";ref:TaskRef}
  | {kind:"plan";id:string;space?:string}
  | {kind:"task";ref:TaskRef;file?:{name:string;source?:number}}
export type ProjectNavigation={state?:ProjectState;open:(hit:ProjectHit)=>void}
export type SearchHit=
  | {type:"project";hit:ProjectHit}
  | {type:"task";key:string}
  | {type:"board"|"asset"|"atom";id:number}
  | {type:"library";id:number;scope:string}
  | {type:"code";session:string;id:number}
  | {type:"inbox";session:string;revision:number;id:string}

type Props={
  library?:import("../../../shared/library").LibraryAtom[]
  projects?:ProjectState;rows:Row[];boards:Board[];assets:Asset[];atoms:Snapshot["atoms"]
  inbox?:InboxState[];project?:IndexInfo;close:()=>void;open:(hit:SearchHit)=>void
}
const groups:Category[]=["space","task","plan","source","output","board","asset","atom","code","inbox"]
const bucket=(ref:TaskRef)=>ref.space+"/"+ref.id
function projectEntries(state:ProjectState,files:TaskFiles[]){
  const items:Entry<SearchHit>[]=[]
  const names=new Map(state.spaces.map(s=>[s.id,s.name]))
  const byTask=new Map(files.map(f=>[bucket(f),f]))
  const target=(hit:ProjectHit):SearchHit=>({type:"project",hit})
  for(const task of state.tasks){
    const location=names.get(task.space)
    if(!location)continue
    const ref={space:task.space,id:task.id}
    const key="local/"+bucket(ref)
    items.push({key,kind:"task",name:task.goal,location,info:taskStatus(task),target:target({kind:"task",ref})})
    const record=byTask.get(bucket(ref))
    if(!record)continue
    const parent=location+"/"+task.goal
    record.sources.forEach((name,source)=>items.push({key:key+"/"+source,kind:"source",name,location:parent,
      target:target({kind:"task",ref,file:{name,source}})}))
    items.push({key:key+"/output",kind:"output",name:record.filename,location:parent,
      target:target({kind:"task",ref,file:{name:record.filename}})})
  }
  for(const plan of state.plans){
    if(plan.delivered||plan.blocked||!names.has(plan.space))continue
    items.push({key:"plan/"+bucket(plan),kind:"plan",name:plan.title,location:names.get(plan.space)+"/"+plan.goal,
      target:target({kind:"plan",id:plan.id,space:plan.space})})
  }
  for(const space of state.spaces)items.push({key:"space/"+space.id,kind:"space",name:space.name,location:"",
    target:target({kind:"space",space:space.id})})
  return items
}
function parts(path:string){
  const normalized=path.replaceAll("\\","/")
  const split=normalized.lastIndexOf("/")
  return {name:normalized.slice(split+1),location:split<0?"":normalized.slice(0,split)}
}

export function WorkspaceSearch({projects,rows,boards,assets,atoms,library,inbox,project,close,open}:Props){
  const [fresh,setFresh]=useState<{state:ProjectState;files:TaskFiles[]}|null>()
  const [code,setCode]=useState<{session:string;paths:IndexName[]|null}>()
  const hasProjects=!!projects
  useEffect(()=>{
    if(!hasProjects)return
    let request=0
    function reload(){
      const current=++request
      setFresh(undefined)
      Promise.all([api.projects.list(),api.projects.files()]).then(([state,files])=>{
        if(current===request)setFresh({state,files})
      },()=>{if(current===request)setFresh(null)})
    }
    reload()
    window.addEventListener("focus",reload)
    return ()=>{++request;window.removeEventListener("focus",reload)}
  },[hasProjects])
  const session=project?.session,board=project?.board
  useEffect(()=>{
    if(!session||board===undefined){setCode(undefined);return}
    let live=true
    api.indexNames(session,board).then(paths=>{if(live)setCode({session,paths})},
      ()=>{if(live)setCode({session,paths:null})})
    return ()=>{live=false}
  },[session,board])
  const paths=code&&code.session===session?code.paths:undefined
  const entries=useMemo(()=>{
    const names=new Map(boards.map(b=>[b.id,b.name]))
    const items=hasProjects&&fresh?projectEntries(fresh.state,fresh.files):[]
    for(const r of rows)if(names.has(r.board))items.push({key:"row/"+r.key,kind:"task",name:r.title,
      location:names.get(r.board)!,info:r.status,target:{type:"task",key:r.key}})
    for(const b of boards)items.push({key:"board/"+b.id,kind:"board",name:b.name,location:"",target:{type:"board",id:b.id}})
    for(const a of assets)items.push({key:"asset/"+a.id,kind:"asset",...parts(a.name),info:"资料 · v"+a.version,target:{type:"asset",id:a.id}})
    for(const a of atoms)if(names.has(a.board))items.push({key:"atom/"+a.id,kind:"atom",name:a.name,
      location:names.get(a.board)!,info:"知识 · v"+a.version,target:{type:"atom",id:a.id}})
    for(const a of library??[])if(a.state==="active"||a.state==="candidate")
      items.push({key:"library/"+a.id,kind:"atom",name:a.name,
        location:a.scope==="personal"?"个人通用":projects?.spaces.find(p=>p.id===a.scope)?.name??"项目知识",
        info:(!a.fresh?"需复核":a.state==="active"?"已生效":"待确认")+" · v"+a.version,
        target:{type:"library",scope:a.scope,id:a.id}})
    if(session&&paths)for(const file of paths)items.push({key:session+"/"+file.id,kind:"code",...parts(file.path),
      target:{type:"code",session,id:file.id}})
    for(const folder of inbox??[])if(!folder.changed)for(const f of folder.entries)
      items.push({key:folder.session+"/"+f.id,kind:"inbox",name:f.name,location:folder.name,
        target:{type:"inbox",session:folder.session,revision:folder.revision,id:f.id}})
    return items.sort((a,b)=>groups.indexOf(a.kind)-groups.indexOf(b.kind))
  },[hasProjects,fresh,rows,boards,assets,atoms,library,session,paths,inbox])
  const visible=groups.filter(kind=>entries.some(e=>e.kind===kind))
  const notes=[
    fresh===null&&"项目任务与文件暂不可用，请重新打开搜索。",
    paths===null&&"源码索引已失效，请重新连接。",
    project?.limited&&"源码仅包含已索引的文件。",
    inbox?.some(folder=>folder.changed)&&"收件箱已变化，请刷新后再搜索。",
  ].filter(Boolean)
  return <WorkspaceFinder entries={entries} groups={visible} scope="仅限当前工作区 · 不搜索正文"
    note={notes.join(" ")} busy={(hasProjects&&fresh===undefined)||(!!session&&paths===undefined)}
    open={open} close={close}/>
}
