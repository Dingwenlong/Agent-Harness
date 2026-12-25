import {exact,hex} from "../runtime/desktopChannel"
import type {HistoryQuery} from "../../shared/history"
export {historyPage} from "../../shared/history"

function check(ok:unknown):asserts ok{if(!ok)throw Error("unavailable")}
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
