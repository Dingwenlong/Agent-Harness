import {useEffect,useRef,useState} from "react"
import type {BotPick} from "../../../shared/bots"
import {text as tr} from "../../../shared/uiLocale"

// Never persist the runnable token. A restored draft only retains a local
// indication that automatic model routing is unsafe until explicitly removed.
const marker=(key:string)=>"centaurus.bot.review.v1:"+key
const unsafe=new Set<string>()
function marked(key:string){
  if(unsafe.has(key))return true
  try{return localStorage.getItem(marker(key))==="1"}catch{return false}
}
export function useBotChoice(key:string,connected:boolean,fail:(message:string)=>void){
  const api=window.harness
  const [available,setAvailable]=useState(false)
  const [dialog,show]=useState(false)
  const [changing,wait]=useState(false)
  const [selected,choose]=useState<{key:string,pick?:BotPick}>()
  const seq=useRef(0)
  const current=useRef(key)
  current.current=key
  const restored=selected?.key!==key&&marked(key)
  const locked=changing||dialog||selected?.key===key||restored
  useEffect(()=>{
    if(!connected||!api.bots||!api.recipient)return
    let active=true
    void api.bots.available().then(v=>{if(active)setAvailable(v.enabled||v.maintenance||!!v.readOnly)}).catch(()=>{})
    const off=api.projects.console?.onDisconnect(()=>{
      active=false
      ++seq.current
      setAvailable(false);show(false);wait(false)
      choose(s=>s?{key:s.key}:undefined)
    })
    return ()=>{active=false;off?.()}
  },[connected])
  function sync(blocked:boolean,after:()=>void){
    const operation=++seq.current
    wait(true)
    // Synchronous in preload up to the IPC call. No old gesture survives.
    void api.recipient!(blocked).then(ok=>{
      if(operation!==seq.current||key!==current.current)return
      if(!ok)throw Error()
      after()
      wait(false)
    }).catch(()=>{
      if(operation===seq.current&&key===current.current){
        show(false);wait(false);choose({key});fail(tr("bm.error"))
      }
    })
  }
  useEffect(()=>{
    show(false)
    const saved=marked(key)
    choose(saved?{key}:undefined)
    if(api.recipient&&(saved||seq.current>0))sync(saved,()=>{})
  },[key])
  const pick=selected?.key===key?selected.pick:undefined
  useEffect(()=>{
    if(!pick)return
    const timer=setTimeout(()=>choose({key}),120_000)
    return ()=>clearTimeout(timer)
  },[pick,key])
  function clear(){
    show(false)
    sync(false,()=>{
      localStorage.removeItem(marker(key))
      unsafe.delete(key)
      choose(undefined)
    })
  }
  return {
    locked,pick,dialog,changing,available,
    open:()=>sync(true,()=>show(true)),
    close:()=>{if(selected?.key===key)show(false);else clear()},
    select:(choice:BotPick)=>{
      sync(true,()=>{
        unsafe.add(key)
        localStorage.setItem(marker(key),"1")
        if(localStorage.getItem(marker(key))!=="1")throw Error()
        unsafe.delete(key)
        choose({key,pick:choice})
        show(false)
      })
    },
    clear,
    invalidate:()=>choose({key}),
  }
}
