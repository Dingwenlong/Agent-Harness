import {useState} from "react"
import {ChevronLeft,ChevronRight} from "lucide-react"
import {text as tr} from "../../shared/uiLocale"

// Filter first and page the resulting logical rows. Never split artifact versions.
export function useListPage<T>(rows:T[],scope:string,size=20,onPage?:()=>void){
  const [position,set]=useState({scope,index:0})
  const pages=Math.ceil(rows.length/size)
  const index=Math.max(0,Math.min(position.scope===scope?position.index:0,pages-1))
  const change=(i:number)=>{onPage?.();set({scope,index:i})}
  const controls=pages>1?<div className="ct-pages" role="group" aria-label={tr("workspace.pages")}>
    <button aria-label={tr("console.previous")} disabled={!index} onClick={()=>change(index-1)}><ChevronLeft size={16}/></button>
    <span aria-live="polite">{tr("workspace.pageNumber",{page:index+1,pages,count:rows.length})}</span>
    <button aria-label={tr("console.next")} disabled={index+1>=pages} onClick={()=>change(index+1)}><ChevronRight size={16}/></button>
  </div>:null
  return {visible:rows.slice(index*size,(index+1)*size),controls,reveal:(row:number)=>set({scope,index:Math.floor(row/size)})}
}
