import {useState} from "react"
import {ChevronLeft,ChevronRight} from "lucide-react"

// Filter first and page the resulting logical rows. Never split artifact versions.
export function useListPage<T>(rows:T[],scope:string,size=20,onPage?:()=>void){
  const [position,set]=useState({scope,index:0})
  const pages=Math.ceil(rows.length/size)
  const index=Math.max(0,Math.min(position.scope===scope?position.index:0,pages-1))
  const change=(i:number)=>{onPage?.();set({scope,index:i})}
  const controls=pages>1?<div className="ct-pages" role="group" aria-label="分页">
    <button aria-label="上一页" disabled={!index} onClick={()=>change(index-1)}><ChevronLeft size={16}/></button>
    <span aria-live="polite">第 {index+1} / {pages} 页 · 共 {rows.length} 项</span>
    <button aria-label="下一页" disabled={index+1>=pages} onClick={()=>change(index+1)}><ChevronRight size={16}/></button>
  </div>:null
  return {visible:rows.slice(index*size,(index+1)*size),controls,reveal:(row:number)=>set({scope,index:Math.floor(row/size)})}
}
