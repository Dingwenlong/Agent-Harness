import React,{useSyncExternalStore} from "react"
import {text,applyLocale,isLocale,languages,type LocaleCommand,type LocaleState} from "../../../shared/uiLocale"

const listeners=new Set<()=>void>()
let state:LocaleState={language:"zh-CN",saving:false,temporary:false,connected:false}
let sequence=0
function accept(next:LocaleState){
  if(!next||!isLocale(next.language))return
  sequence++
  state=next
  document.documentElement.lang=next.language
  applyLocale(next.language)
  for(const listener of listeners)listener()
}
async function send(command:LocaleCommand){
  const prior=sequence
  try{
    const next=await window.harness.locale(command)
    if(sequence===prior)accept(next)
  }catch{
    if(sequence===prior)accept({...state,issue:"unavailable",saving:false,connected:false})
  }
}
export async function startLocale(){
  if(!window.harness.onLocale)return
  const close=window.harness.onLocale(accept)
  window.addEventListener("pagehide",close,{once:true})
  await send({action:"current"})
}
function subscribe(listener:()=>void){listeners.add(listener);return ()=>{listeners.delete(listener)}}
const snapshot=()=>state
export const useLocale=()=>useSyncExternalStore(subscribe,snapshot)

export function LanguagePicker(){
  const {language,persisted,saving,temporary,issue,connected}=useLocale()
  const command=issue==="pairing_required"||issue==="revoked"?"pair":issue==="restore_required"?"restore":
    issue==="unknown"?"recover":issue?"retry":connected?"revoke":undefined
  const warning=issue==="unavailable"&&(temporary||language!=="zh-CN")?"temporary":issue
  return <div className="pref-row language-row">
    <div>
      <h3>{text("locale.title")}</h3>
      <p>{text("locale.summary")}</p>
      <div role="status">
        {saving?text("locale.saving"):warning&&text("locale."+warning)}
        {!saving&&temporary&&issue==="pairing_required"&&" "+text("locale.temporary")}
        {temporary&&connected&&persisted&&persisted!==language&&" "+text("locale.persisted",{language:languages[persisted]})}
        {command&&<button type="button" disabled={saving} className="link" data-locale-action={command}
          onClick={()=>void send({action:command})}>
          {text(command==="retry"?"common.retry":issue==="revoked"?"locale.repair":"locale."+command)}
        </button>}
        {issue==="unknown"&&connected&&<button type="button" disabled={saving} className="link"
          data-locale-action="resolveUnknown" onClick={()=>void send({action:"resolveUnknown"})}>
          {text("locale.resolveUnknown")}
        </button>}
      </div>
    </div>
    <select aria-label={text("locale.title")} data-locale="" value={language} onChange={event=>{
      const next=event.currentTarget.value
      if(isLocale(next))void send({action:"choose",language:next})
    }}>
      {Object.entries(languages).map(([value,label])=><option key={value} value={value} lang={value}>{label}</option>)}
    </select>
  </div>
}

export function WindowLanguage(){
  const {language}=useLocale()
  return <select aria-label={text("locale.local")} title={text("locale.temporary")} value={language}
    onChange={event=>{
      const next=event.currentTarget.value
      if(isLocale(next))void send({action:"choose",language:next})
    }}>
    {Object.entries(languages).map(([value,label])=><option key={value} value={value} lang={value}>{label}</option>)}
  </select>
}
