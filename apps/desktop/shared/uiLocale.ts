import {historyLocale} from "./historyLocale"
import {centerLocale} from "./centerLocale"
import {botLocale} from "./botLocale"
import {localLearningLocale} from "./localLearningLocale"
import {knowledgeLocale} from "./knowledgeLocale"
import {desktopCopy} from "./desktopCopy"
import {workspaceLocale} from "./workspaceLocale"
import {textSurfaceLocale} from "./textSurfaceLocale"
import {homeChatLocale} from "./homeChatLocale"

export const languages={"zh-CN":"简体中文",en:"English","zh-TW":"繁體中文（台灣）"} as const
export type Locale=keyof typeof languages
export const isLocale=(value:unknown):value is Locale=>typeof value==="string"&&Object.hasOwn(languages,value)
export type LocaleIssue="pairing_required"|"restore_required"|"other_session"|"unavailable"|"conflict"|"unknown"|"temporary"|"revoked"
export type LocaleState={language:Locale;persisted?:Locale;issue?:LocaleIssue;saving:boolean;temporary:boolean;connected:boolean}
export type LocaleCommand={action:"current"|"retry"|"pair"|"restore"|"revoke"|"recover"|"resolveUnknown"}|{action:"choose";language:Locale}
export type LocaleApi=(command:LocaleCommand)=>Promise<LocaleState>

const listeners=new Set<()=>void>()
let current:Locale="zh-CN"
export function uiLocale(){return current}
export function listenLocale(callback:()=>void){listeners.add(callback);return ()=>{listeners.delete(callback)}}
export function applyLocale(locale:Locale){
  if(!isLocale(locale)||locale===current)return
  current=locale
  for(const callback of listeners)callback()
}
export function uiNumber(value:number){return value.toLocaleString(current)}
export type Copy=Readonly<Record<string,readonly [string,string,string]>>
const source:Copy={...desktopCopy,...historyLocale,...workspaceLocale,...textSurfaceLocale,...homeChatLocale,...centerLocale,...botLocale,...localLearningLocale,...knowledgeLocale}
const baseline=new Map(Object.entries(source).map(([key,line])=>[key,line[0]]))
export const catalogVersion=1
const token=/\{[A-Za-z][A-Za-z0-9]*\}/g
const params=(value:string)=>value.match(token)?.sort().join(",")??""
// This resolver is for ordinary UI only. Consent windows require a complete
// matching group and never substitute these fallback strings for risk fields.
export function loadCopy(version:number,lines:Copy){
  const map=new Map<string,readonly string[]>()
  // Ignore malformed optional strings. The independent baseline remains available.
  if(version===catalogVersion)for(const [key,entry] of Object.entries(lines)){
    const original=baseline.get(key)
    if(!original||!Array.isArray(entry)||entry.length!==3)continue
    map.set(key,entry.map(value=>typeof value==="string"&&value.trim()&&
      !/[{}\0]/.test(value.replace(token,""))&&params(value)===params(original)?value:""))
  }
  return (key:string,args:Record<string,string|number>={},locale:Locale=current)=>{
    const line=map.get(key)
    const result=line?.[locale==="en"?1:locale==="zh-TW"?2:0]||line?.[0]||baseline.get(key)
    if(!result||Object.keys(args).map(v=>"{"+v+"}").sort().join(",")!==[...new Set(params(result).split(","))].join(","))
      return locale==="en"?"Unavailable":locale==="zh-TW"?"暫時無法顯示":"暂时无法显示"
    return result.replace(/\{([A-Za-z][A-Za-z0-9]*)\}/g,(_,name:string)=>{
      const value=args[name]
      return typeof value==="number"?value.toLocaleString(locale):value
    })
  }
}
export const text=loadCopy(catalogVersion,source)

const statusKeys=new Map(Object.entries(source)
  .filter(([key])=>key.startsWith("task.")||key==="common.all")
  .map(([key,line])=>[String(line[0]),key]))
// Legacy task filters store these original status labels. Translate at the
// point of display only so switching languages never changes the filter.
export function uiStatus(status:string){
  const key=statusKeys.get(status)
  return key?text(key):status
}
