import type {CanvasInput,PackageKind} from "../../shared/directory"
import {check, sealed} from "./directoryPackages"
import type {Entry,Layout} from "./directoryStore"

const stale="ERR_APPROVAL_STALE"
export type Link={key:string;digest:string}
export type BoardStamp={board:number;revision:number;library:string;layout:number}
type Send=<T>(input:unknown)=>Promise<T>
export async function boardStamp(send:Send,input:CanvasInput){
  const {board,revision,space,change}=input
  check(Number.isSafeInteger(board)&&board>0&&Number.isSafeInteger(revision)&&revision>0&&change)
  const {action}=change
  const fields=action==="list"?[]:action==="fold"?["kind"]:action==="move"?["ref","before"]:["ref"]
  check(["list","add","remove","move","fold"].includes(action)&&Object.keys(change).length===fields.length+1&&
    fields.every(k=>Object.hasOwn(change,k)))
  if(action==="fold")check(change.kind==="tools"||change.kind==="skills")
  if("ref" in change)check(typeof change.ref==="string"&&/^[a-f0-9]{32}$/.test(change.ref))
  if(action==="move")check(typeof change.before==="string"&&(!change.before||/^[a-f0-9]{32}$/.test(change.before)))
  const value=await send<{library:string;revision:number}>({op:"directory.board",space,board})
  check(sealed(value.library)&&value.revision===revision,stale)
  return {library:value.library,board,revision}
}

export function canvasRows(input:CanvasInput,entries:Entry[],layout:Layout,refs?:Map<string,Link>){
  const available=entries.filter(e=>e.active&&!e.blocked&&e.value.kind!=="plugins")
  const allowed=new Map(available.map(e=>[e.value.key,e]))
  const {change}=input
  const find=(ref:string)=>{
    const link=refs?.get(ref),row=link&&allowed.get(link.key)
    check(row&&row.value.digest===link!.digest,stale)
    return row
  }
  // Reauthorizing, replacing or restoring a version never resurrects a card.
  let cards=layout.cards.filter(c=>{
    const entry=allowed.get(c.key)
    return entry&&entry.active?.revision===c.grant&&entry.value.digest===c.digest
  })
  let folded=layout.folded
  if(change.action==="fold"){
    check(cards.some(c=>allowed.get(c.key)?.value.kind===change.kind),stale)
    folded=folded.includes(change.kind)?folded.filter(k=>k!==change.kind):[...folded,change.kind]
  }else if(change.action!=="list"){
    const row=find(change.ref)
    const {key,digest}=row.value
    const index=cards.findIndex(c=>c.key===key)
    if(change.action==="add"){
      check(index<0&&cards.length<64)
      cards.push({key,digest,grant:row.active!.revision})
      folded=folded.filter(k=>k!==row.value.kind)
    }else{
      check(index>=0,stale)
      const [item]=cards.splice(index,1)
      if(change.action==="move"){
        const next=change.before?find(change.before):undefined
        check(!next||next.value.kind===row.value.kind)
        const at=next?cards.findIndex(c=>c.key===next.value.key):cards.length
        check(at>=0,stale)
        cards.splice(at,0,item)
      }
    }
  }
  folded=folded.filter((kind:PackageKind)=>cards.some(c=>allowed.get(c.key)?.value.kind===kind))
  return {entries:available,layout:{...layout,cards,folded}}
}
