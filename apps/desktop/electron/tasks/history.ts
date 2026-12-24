import {exact,hex} from "../runtime/desktopChannel"
import type {HistoryItem,HistoryPage,HistoryQuery} from "../../shared/history"

function check(ok:unknown):asserts ok{if(!ok)throw Error("unavailable")}
const integer=(n:unknown)=>Number.isSafeInteger(n)&&Number(n)>0
export function historyQuery(space:string,q:HistoryQuery,session?:string){
  check(hex(space))
  const base={project_ref:space,limit:12,mode:q?.mode}
  switch(q?.mode){
    case "previous":
      check(hex(session)&&q.session===session&&exact(q,["mode","session"]))
      return {...base,source_session_ref:session}
    case "search":
      if("query" in q){
        check(typeof q.query==="string"&&Buffer.byteLength(q.query)<=256&&!/[\x00-\x1f\x7f-\x9f]/.test(q.query))
        if(exact(q,["mode","query"]))return {...base,query:q.query}
        check(exact(q,["mode","query","cursor"])&&hex(q.cursor,64))
        return {...base,query:q.query,cursor:q.cursor}
      }
      check(exact(q,["mode","source_ref"])&&hex(q.source_ref,64))
      return {...base,source_ref:q.source_ref}
    case "only_this":
      if(exact(q,["mode"]))return base
      check(exact(q,["mode","source_ref"])&&hex(q.source_ref,64))
      return {...base,source_ref:q.source_ref}
    default:throw Error("unavailable")
  }
}
function item(row:any):HistoryItem{
  const {source_ref,position,version,role,range,text,local_only,provenance,availability,reason_code}=row
  check(hex(source_ref,64)&&integer(position)&&integer(version)&&(role==="user"||role==="assistant"))
  const {start,end}=range
  check(Number.isSafeInteger(start)&&start>=0&&integer(end)&&typeof text==="string"&&text.trim()&&
    text.length===end-start&&text.length<=4096&&local_only===true&&availability==="available")
  check(provenance==="verified"&&reason_code==="ok"&&role==="user"||
    provenance==="unverified"&&reason_code==="source_unverified")
  return {source_ref,position,version,role,range:{start,end},text,local_only,provenance,availability,reason_code}
}
export function historyPage(data:any):HistoryPage{
  const {items,cursor,local_only,provenance,availability,reason_code}=data
  check(local_only===true&&Array.isArray(items)&&items.length<=12&&(cursor===null||hex(cursor,64)))
  const rows:HistoryItem[]=items.map(item)
  if(availability==="available"){
    const unverified=rows.some(x=>x.provenance==="unverified")
    check(reason_code===(unverified?"source_unverified":"ok")&&
      provenance===(unverified?"unverified":rows.length?"verified":"unknown"))
  }else check(provenance==="unknown"&&!rows.length&&!cursor&&
    (availability==="missing"&&reason_code==="previous_missing"||availability==="stale"&&reason_code==="version_changed"))
  return {items:rows,cursor,local_only,provenance,availability,reason_code}
}
