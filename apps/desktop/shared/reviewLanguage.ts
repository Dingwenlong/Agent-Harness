import {providerIds} from "./provider"
import {reviewCopy} from "./reviewCopy"
import type {Locale} from "./uiLocale"

type Id=keyof typeof reviewCopy
type Text=Record<Id,string>
type LocalePack={version:number;explanation:number;strings:Partial<Text>}
export type ReviewPacks=Record<Locale,LocalePack>
const pack=(n:number):LocalePack=>({version:1,explanation:1,strings:
  Object.fromEntries(Object.entries(reviewCopy).map(([id,lines])=>[id,lines[n]]))})
export const packs:ReviewPacks={"zh-CN":pack(0),en:pack(1),"zh-TW":pack(2)}
const required=["recipient","model","scope","outbound","billing","limit","consequence"] as const
const slots=(line:string)=>line.match(/\{[a-z]+\}/g)?.sort().join(",")??""
const bad=()=>{throw Error("ERR_REVIEW_VERSION")}
const exact=(value:any,keys:string[])=>value&&typeof value==="object"&&!Array.isArray(value)&&
  Object.keys(value).length===keys.length&&keys.every(key=>Object.hasOwn(value,key))
const hex=(value:unknown,n:number)=>typeof value==="string"&&value.length===n&&/^[a-f0-9]+$/.test(value)

function complete(pack:LocalePack){
  if(pack?.version!==1||pack.explanation!==1)bad()
  let missing=false
  for(const id of Object.keys(reviewCopy) as Id[]){
    const line=pack.strings[id]
    if(line===undefined||typeof line==="string"&&!line.trim()){missing=true;continue}
    if(typeof line!=="string"||/[{}\0]/.test(line.replace(/\{[a-z]+\}/g,""))||
      slots(line)!==slots(reviewCopy[id][0]))bad()
  }
  return !missing
}

// Legacy personal_text_v1 has a fixed private, typed request schema. It is
// distinct from Runtime Lite and C2. No renderer can select an older version.
export type ReviewRequest={id:string;expiresAt:number;resource:number;explanation:number;required:readonly string[];
  locale:Locale;details:unknown}
export function requestReview(id:string,expiresAt:number,locale:Locale,details:unknown):ReviewRequest{
  return {id,expiresAt,resource:1,explanation:1,required,locale,details}
}
export function renderReview(r:ReviewRequest,resources:ReviewPacks=packs,now=Date.now()){
  if(!exact(r,["id","expiresAt","resource","explanation","required","locale","details"])||
    !hex(r.id,32)||!Number.isSafeInteger(r.expiresAt)||r.expiresAt<=now||r.expiresAt-now>115_000||
    r.resource!==1||r.explanation!==1||!Object.hasOwn(resources,r.locale)||
    JSON.stringify(r.required)!==JSON.stringify(required))bad()
  const locale=complete(resources[r.locale])?r.locale:"zh-CN"
  if(!complete(resources[locale]))bad()
  const lines=resources[locale].strings as Text
  const copy=(key:Id,args:Record<string,string|number>={})=>lines[key].replace(/\{([a-z]+)\}/g,(_,name)=>String(args[name]))
  const d=r.details as any
  const base=["account","model","text","instructions","seconds","maxBytes"]
  const vendor=!!d?.vendor
  const tools=vendor&&d?.tools===true
  const step=vendor&&d?.step!==undefined
  const extra=tools?["tools","selection","guidance","toolPolicy"]:step?["step"]:[]
  if(!exact(d,vendor?[...base,"vendor",...extra]:base)||d.seconds!==120||d.maxBytes!==65536||
      !base.slice(0,4).every(k=>typeof d[k]==="string"&&d[k].trim()&&!d[k].includes("\0"))||
      (vendor&&(!providerIds.includes(d.vendor)||d.vendor!==d.account)))bad()
  const fields={badge:lines.badge,heading:copy("heading",{vendor:d.vendor??"OpenAI"}),account:String(d.account),model:String(d.model),
    billing:vendor?lines.api:lines.billing,inputLabel:lines.input,text:String(d.text),guidanceLabel:lines.extra,guidance:"",
    label:vendor?lines.url:lines.label,instructions:String(d.instructions),scope:lines.scope,meter:vendor?lines.once:lines.meter,
    retention:vendor?lines.store:lines.retention,hint:lines.hint,no:lines.no,yes:lines.yes}
  if(tools){
    const selection=d.selection
    if(!["ask","allow","deny"].includes(d.toolPolicy)||typeof d.guidance!=="string"||d.guidance.includes("\0")||
      !exact(selection,["files","directory","knowledgeLocal"])||!Array.isArray(selection.files)||
      !selection.files.every((x:unknown)=>typeof x==="string"&&x.length>0)||!Array.isArray(selection.directory)||
      typeof selection.knowledgeLocal!=="boolean")bad()
    const scope=[selection.files.length?copy("files",{files:JSON.stringify(selection.files)}):"",
      selection.directory.length?copy("directory",{count:selection.directory.length}):"",
      selection.knowledgeLocal?lines.private:""].filter(Boolean).join(" · ")
    fields.guidance=d.guidance
    fields.scope=[lines[d.toolPolicy as "ask"|"allow"|"deny"],scope?copy("bound",{scope}):"",
      d.toolPolicy==="deny"?"":lines.tools].filter(Boolean).join(" ")
    if(d.toolPolicy!=="deny")fields.meter=lines.limit
    fields.yes=lines.start
  }else if(step){
    if(!Number.isInteger(d.step)||d.step<1||d.step>5||!["calculate","text_stats","group_items","tool_search",
      "file_excerpt","list_directory","knowledge_search"].includes(d.instructions))bad()
    fields.heading=copy("step",{step:d.step})
    fields.label=lines.tool
    fields.inputLabel=lines.arguments
    fields.scope=d.instructions==="knowledge_search"?lines.knowledge:lines.result
    fields.meter=lines.cost
    fields.yes=lines.send
  }
  return {locale,title:lines.title,overview:lines.overview,fields}
}
export type Presentation=ReturnType<typeof renderReview>
export function reviewBytes(r:ReviewRequest,p:Presentation){
  // Tuple order fixes the transcript. The original payload is bound in full
  // as well as the presented strings, including tool scope and billing.
  return new TextEncoder().encode(JSON.stringify(["personal-text-review-v1",r.id,r.expiresAt,r.explanation,r.resource,
    r.required,r.details,p.locale,p.title,p.overview,Object.entries(p.fields),"approve"]))
}
export function approved(decision:any,r:ReviewRequest,presentation_digest:string,now=Date.now()){
  return exact(decision,["id","presentation_digest"])&&r.expiresAt>now&&r.id===decision.id&&
    hex(decision.presentation_digest,64)&&presentation_digest===decision.presentation_digest
}
