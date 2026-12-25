import {legacyStates,type CenterQuery} from "../../shared/taskCenter"
import type {Project} from "../../shared/projectTasks"

export type CenterLink=(spaces:Project[],saved?:string)=>CenterQuery
const fields=["space","mode","group","source","query","legacyStatus"]
const id=/^[a-f0-9]{32}$/

// Only a recognized local route can be consumed before desktop IPC. Invalid
// filters remain a denied route, never an implicit request for the global list.
export function centerLink(hash:string):CenterLink|undefined{
  if(!/^#(?:tasks|task-center|console)(?:\?|$)/.test(hash))return
  return (spaces,saved)=>{
    const link=hash
    hash="" // Do not retain raw project keys or search text after resolution.
    return resolve(link,spaces,saved)??{scope:"",mode:"all",group:"all",query:"",legacyStatus:null,cursor:null}
  }
}

function resolve(hash:string,spaces:Project[],saved?:string):CenterQuery|undefined{
  if(!hash||hash.length>1024||hash.includes("#",1))return
  const separator=hash.indexOf("?")
  const route=separator<0?hash:hash.slice(0,separator)
  const params=new Map<string,string>()
  if(separator>=0)for(const pair of hash.slice(separator+1).split("&")){
    const i=pair.indexOf("=")
    const key=pair.slice(0,i)
    if(i<=0||!fields.includes(key)||params.has(key))return
    // URLSearchParams silently replaces malformed UTF-8 or escapes.
    try{params.set(key,decodeURIComponent(pair.slice(i+1).replaceAll("+"," ")))}
    catch{return}
  }
  const mode=params.get("mode")??"all"
  const group=params.get("group")??"all"
  const source=params.get("source")??"all"
  const text=params.get("query")??""
  const legacy=params.get("legacyStatus")
  const legacyStatus=legacyStates.find(s=>s===legacy)??null
  if(mode!=="all"&&mode!=="work"&&mode!=="coding")return
  if(group!=="all"&&group!=="attention"&&group!=="acceptance"&&group!=="active"&&group!=="ended")return
  if(source!=="all"&&source!=="conversation"&&source!=="removed")return
  if(legacy!==undefined&&!legacyStatus)return
  if([...text].length>48||/[\p{Cc}\p{Cf}\p{Cs}]/u.test(text))return
  const space=params.get("space")??(route==="#console"?saved??"":undefined)
  let scope:string=source
  if(space!==undefined){
    if(!id.test(space))return
    const matches=spaces.filter(p=>p.id===space)
    const ref=matches[0]?.centerRef
    if(matches.length!==1||!ref||!id.test(ref)||ref===space)return
    scope=source==="all"?ref:ref+"/"+source
  }
  return {scope,mode,group,query:text.trim(),legacyStatus,cursor:null}
}
