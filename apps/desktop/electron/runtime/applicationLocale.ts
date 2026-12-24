import {applyLocale,isLocale,type Locale,type LocaleState,type LocaleIssue} from "../../shared/uiLocale"
import {exact} from "./desktopChannel"

type Bridge={locale:(request:object)=>Promise<unknown>;onLocaleChanged:(fn:(revision:number)=>void)=>()=>void;closed:Promise<void>}
function issue(error:unknown):LocaleIssue {
  switch(error instanceof Error?error.message:error){
    case "pairing_required":return "pairing_required"
    case "restore_required":return "restore_required"
    case "other_session":return "other_session"
    case "revoked":return "revoked"
    case "revision_conflict":case "conflict":return "conflict"
    default:return "unavailable"
  }
}
function validRevision(n:unknown):n is number{return Number.isSafeInteger(n)&&Number(n)>=0}

// Application scope is supplied by the verified native peer. The renderer
// cannot select a profile, provide a CAS revision or replay a pending key.
export function applicationLocale(notify:(snapshot:LocaleState)=>void){
  let peer:Bridge|undefined,off:(()=>void)|undefined
  let state:LocaleState={language:"zh-CN",saving:false,temporary:false,connected:false}
  let saved:Locale|undefined,revision=-1,desired:Locale|undefined,version=0
  let blockedThrough=0,pending=false,blocked=false,refreshing=false,watermark=-1,checking=false
  let queue=Promise.resolve()
  const enqueue=(run:()=>Promise<void>)=>{queue=queue.then(run,run);return queue}
  const publish=(patch:Partial<LocaleState>)=>{
    const next={...state,...patch}
    if((Object.keys(patch) as (keyof LocaleState)[]).every(key=>state[key]===next[key]))return
    state=next
    applyLocale(state.language)
    notify({...state})
  }
  function failed(error:unknown){
    const reason=issue(error)
    blockedThrough=version
    blocked=true
    checking=false
    publish({saving:false,connected:false,temporary:!!desired,issue:reason})
  }
  async function recover(){
    if(!peer)return
    const result=await peer.locale({op:"settings.locale.recover"}) as {pending:number;receipts:unknown[]}
    if(!validRevision(result?.pending)||!Array.isArray(result.receipts))throw Error()
    pending=result.pending>0
  }
  async function read(lookup=false){
    if(!peer)return
    try{
      const value=await peer.locale({op:"settings.locale.get"}) as {uiLocale:Locale;revision:number}
      if(!isLocale(value?.uiLocale)||!validRevision(value.revision)||value.revision<1||value.revision<revision)throw Error()
      if(lookup||!checking){
        await recover()
        if(!peer)return
        checking=true
      }
      revision=value.revision
      saved=value.uiLocale
      if(!pending&&desired===saved&&!state.saving)desired=undefined
      blocked=false
      publish({language:desired??saved,persisted:saved,connected:true,temporary:!!desired,issue:pending?"unknown":
        desired?(state.issue==="conflict"?"conflict":"temporary"):undefined})
    }catch(error){failed(error)}
  }
  function refresh(){
    if(!peer||refreshing)return
    refreshing=true
    void enqueue(async()=>{
      const before=watermark
      await read()
      refreshing=false
      if(watermark>before&&watermark>revision)refresh()
    })
  }
  async function attach(service:Bridge){
    peer=service
    off=service.onLocaleChanged(next=>{
      if(!validRevision(next)||next<=revision||next<=watermark)return
      watermark=next
      refresh()
    })
    void service.closed.then(()=>{off?.();peer=undefined;failed("offline")})
    // A missing registration is a normal first run. Never open a window here.
    await enqueue(()=>read(true))
  }
  function choose(language:Locale){
    desired=language
    const seq=++version
    const allowed=!!peer&&!blocked&&!pending&&revision>=0
    publish({language,temporary:true,saving:allowed,issue:allowed?undefined:(state.issue??"temporary")})
    if(!allowed)return
    void enqueue(async()=>{
      if(seq!==version)return
      if(seq<=blockedThrough||!peer||blocked||pending||revision<0){publish({saving:false});return}
      if(saved===language){
        desired=undefined
        publish({saving:false,temporary:false,issue:undefined})
        return
      }
      const expected=revision
      try{
        const value=await peer.locale({op:"settings.locale.set",uiLocale:language,expected_revision:expected}) as
          {op_ref:string;status:string;result_revision:number;result_locale:Locale}
        if(value?.status==="conflict")throw Error("conflict")
        if(value?.status!=="committed"||typeof value.op_ref!=="string"||!/^[0-9a-f]{32}$/.test(value.op_ref)||
          !validRevision(value.result_revision)||value.result_revision!==expected+1||value.result_locale!==language)throw Error()
        revision=value.result_revision
        saved=language
        if(seq===version){desired=undefined;publish({saving:false,temporary:false,persisted:saved,issue:undefined})}
      }catch(error){
        // No resend, even on a transport failure. Rust alone can resolve the
        // original operation from its private DPAPI journal.
        const code=issue(error)
        blockedThrough=version
        blocked=true
        if(code!=="conflict")pending=true
        publish({saving:false,temporary:true,issue:code==="conflict"?"conflict":"unknown"})
        await read(true)
      }
    })
  }
  async function invoke(input:any){
    if(exact(input,["action","language"])&&input.action==="choose"&&isLocale(input.language)){
      if(!state.saving||desired!==input.language)choose(input.language)
    }else if(exact(input,["action"])){
      const action=input.action
      if(action==="current")return {...state}
      if(!peer||state.saving)return {...state}
      if(action==="retry"||action==="recover"){
        const seq=version
        await enqueue(()=>read(true))
        if(seq===version&&action==="retry"&&desired&&!pending&&!blocked)choose(desired)
      }else if(action==="pair"&&state.issue==="pairing_required"||action==="restore"&&state.issue==="restore_required"||
        action==="revoke"&&state.connected&&!pending){
        publish({saving:true})
        await enqueue(async()=>{
          try{
            if(!peer)throw Error()
            await peer.locale({op:"settings.locale."+action})
            if(action==="revoke"){checking=false;failed("revoked")}
            else await read(true)
          }catch{await read()}
          publish({saving:false})
        })
      }else throw Error("ERR_LOCALE_ACTION")
    }else throw Error("ERR_LOCALE_REQUEST")
    return {...state}
  }
  return {attach,refresh,invoke,dispose:()=>{off?.();peer=undefined}}
}
