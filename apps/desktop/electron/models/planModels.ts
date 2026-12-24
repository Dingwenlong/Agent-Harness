import type { PlanModel, PlanModels } from "../../shared/desktop"

// Rebuild the renderer payload from display fields only. No routing, grant,
// registration or provider response object crosses the preload boundary.
const invalid = "ERR_PLAN_CATALOG"
function label(value:any):PlanModel {
  const {display_name,slug}=value??{}
  if(typeof display_name!=="string"||!display_name.trim()||Buffer.byteLength(display_name)>256||
     /[\p{Cc}\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]/u.test(display_name)||
     typeof slug!=="string"||!/^[a-zA-Z0-9._:-]{1,128}$/.test(slug))throw invalid
  return {display_name,slug}
}

export function projectPlanModels(s:any,m:any):PlanModels|undefined {
  if(s?.auth_state!=="authorized")return
  const revision=s.config_revision
  if(!Number.isSafeInteger(revision)||revision<1||m?.config_revision!==revision)throw "ERR_POLICY_CHANGED"
  const plan:PlanModels={config_revision:revision}
  if(m.configured===true)plan.selected=label(m.selected)
  if(Array.isArray(m.models)){
    if(m.models.length>256)throw invalid
    const seen=new Set<string>()
    plan.models=m.models.map((item:any)=>{
      const model=label(item)
      if(seen.has(model.slug))throw invalid
      seen.add(model.slug)
      return model
    })
  }else if(plan.selected){
    plan.models=[plan.selected]
  }
  if(m.catalog!==undefined){
    const {expires_at,models}=m.catalog??{}
    if(!Number.isSafeInteger(expires_at)||!Array.isArray(models)||!models.length||models.length>256)throw invalid
    const slugs=new Set<string>(),tickets=new Set<string>()
    if(expires_at>Date.now())plan.catalog={expires_at,models:models.map(item=>{
      const model=label(item), ticket=item.ticket
      if(typeof ticket!=="string"||!/^[a-f0-9]{32}$/.test(ticket)||tickets.has(ticket)||slugs.has(model.slug))throw invalid
      slugs.add(model.slug)
      tickets.add(ticket)
      return {...model,ticket}
    })}
  }
  return plan
}
