import type {LearningApi} from "./learning"
import type {KnowledgeMode,Routing} from "./projectTasks"
import {text as tr} from "./uiLocale"

// Revocation remains available after rollback, but a receipt-only connection
// cannot change knowledge. This gate never authorizes new pins or budgets.
type LearningAccess=Pick<Awaited<ReturnType<LearningApi["available"]>>,"enabled"|"maintenance"|"lookupOnly">
export function canRetireSuperseded(access?:LearningAccess){
  return !!access&&!access.lookupOnly&&(access.enabled===true||access.maintenance===true)
}

// Omitted items have no name, body or source in the receipt. A skipped
// slot must not consume the next actual citation.
export function knowledgeNotes(route:Routing){
  if(route.knowledgeBlocked)return [tr("kp.blocked")]
  let cursor=0
  return (route.knowledgePolicy??[]).map(({mode,status},i)=>{
    const prefix=(i+1)+". "
    if(status!=="used")return prefix+tr("kp."+status)
    const k=route.knowledge?.[cursor++]
    return k?prefix+tr("kp."+mode)+" · "+tr(k.scope==="personal"?"kp.personal":"kp.project")+" · "+
      k.name+" v"+k.version+" · "+k.filename+" v"+k.sourceVersion:prefix+tr("kp.blocked")
  })
}

export function matchesPlan(route:Routing,picks:{mode:KnowledgeMode;seal:string}[]){
  const policies=route.knowledgePolicy
  if(route.knowledgeBlocked||!policies||policies.length!==picks.length||!Array.isArray(route.knowledge))return false
  let cursor=0
  for(const [i,{mode,status}] of policies.entries()){
    if(mode!==picks[i].mode)return false
    if(status==="used"){
      if(route.knowledge[cursor++]?.seal!==picks[i].seal)return false
    }else if(mode!=="optional"||!(status==="capacity"||status==="unavailable"))return false
  }
  return cursor===route.knowledge.length
}
