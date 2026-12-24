import {useEffect,useState} from "react"
import type {PlanCatalog} from "../../../shared/desktop"

// The daemon checks both clocks independently. This timer only retires stale UI.
export function usePlanCatalog(catalog?:PlanCatalog){
  const [,tick]=useState(0)
  useEffect(()=>{
    if(!catalog)return
    const timer=setTimeout(()=>tick(n=>n+1),Math.max(0,catalog.expires_at-Date.now()+1))
    return ()=>clearTimeout(timer)
  },[catalog?.expires_at])
  return catalog&&catalog.expires_at>Date.now()?catalog.models:undefined
}
