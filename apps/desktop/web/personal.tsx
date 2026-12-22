import React, { useEffect, useRef, useState } from "react"
import { createPortal } from "react-dom"
import type { PersonalAction, PersonalView } from "../shared"
import { Check, RefreshCw, X } from "lucide-react"
import { usePlanCatalog } from "./planCatalog"
import "./personal.css"

const titles = {
  disconnected:"未连接", authorizing:"等待授权", identity_only:"仅已登录",
  authorized:"套餐已授权", reauth_required:"需要重新授权",
}
const descriptions = {
  disconnected:"使用你的 ChatGPT 账号登录，授权 Centaurus 使用套餐额度。无需填写 API Key。",
  authorizing:"请在系统浏览器中完成登录。返回 Centaurus 后，确认保存这次授权。",
  identity_only:"已验证账号身份。若要使用套餐，请另行授予用量权限。",
  authorized:"可同时关联多个当前账号可用的套餐模型，关联后即可在「新对话」直接切换，发送前仍需确认。",
  reauth_required:"会话已失效或上一次续期未完成。请使用原账号重新授权。",
}
const messages:Record<string,string>={
  ERR_PLAN_DISABLED:"此安装包已暂停新授权。本机数据仍可查看。",
  ERR_PLAN_CANCELLED:"操作已取消，原配置保持不变。",
  ERR_PLAN_EXPIRED:"授权或确认已超时，请重新开始。",
  ERR_PLAN_CALLBACK:"无法完成浏览器回调。请允许默认浏览器访问本机回环地址，再重试。",
  ERR_PLAN_IDENTITY:"无法核验登录身份。请检查系统时间，并确认选择了原账号和工作区。",
  ERR_PLAN_TEMPORARY:"暂时无法连接 OpenAI。请检查网络，稍后再试。",
  ERR_PLAN_CATALOG:"未能读取可用模型。当前关联保持不变。",
  ERR_PLAN_DEV_BUILD:"当前运行的是开发版，无法访问套餐凭据。请打开 Windows 个人 Beta 版 Centaurus.exe，再到「模型与授权」连接 ChatGPT。",
  ERR_PLAN_PLATFORM:"ChatGPT 套餐连接目前仅支持 Windows 个人 Beta 版。",
  ERR_PLAN_PACKAGE:"当前安装包缺少个人版组件或版本不匹配。请从完整的 Windows 个人 Beta 版目录打开 Centaurus.exe。",
  ERR_PLAN_UNAVAILABLE:"暂时无法使用 ChatGPT 套餐。请检查连接和账号的套餐授权。",
  ERR_CREDENTIAL_REQUIRED:"请先连接你的 ChatGPT 账号。",
  ERR_PROFILE_UNBOUND:"无法核对个人区的归属，已停止读取。请保留原数据。",
  ERR_PLAN_BUSY:"另一项授权操作正在进行，请稍候。",
  ERR_PLAN_REAUTH_REQUIRED:"请重新授权后再试。",
  ERR_PLAN_CONSENT_REQUIRED:"请先授予 ChatGPT 套餐用量权限。",
  ERR_PLAN_VAULT:"无法安全读写本机凭据。请关闭其他 Centaurus 实例后重试。",
  ERR_PROJECT_ACL:"项目任务库允许其他 Windows 用户或组读取。云模型已暂停，请先检查个人数据目录的访问权限。本机任务仍可使用。",
  ERR_POLICY_CHANGED:"配置已变化，请检查最新状态后再操作。",
  ERR_PLAN_LIMIT:"已达到用量限制。请在 ChatGPT 中管理用量。",
  ERR_MODEL_CAPABILITY:"此账号当前不支持该能力。",
  ERR_ISOLATED_PROFILE:"自定义数据目录与个人凭据隔离。请直接打开 Centaurus 个人 Beta 版。",
  LOCAL_ONLY:"本机已断开，远端撤销未确认。可在 ChatGPT 设置中检查授权。",
  REVOKED:"本机已断开，远端会话已撤销。",
  MODEL_SAVED:"已更新默认套餐模型。不会自动切换至 API Key。",
}

export const planNotice=(notice:string)=>messages[notice]??"请检查当前连接状态后重试。"

export type OpenTaskView=(mode:"work"|"history"|"custom")=>Promise<unknown>

export function PersonalSettings({initialOpen,disabled,openTasks,buttonLabel="管理 ChatGPT"}:{
  initialOpen:boolean;disabled:boolean;openTasks:OpenTaskView;buttonLabel?:string
}){
  const [opened,open]=useState(initialOpen)
  const [state,set]=useState<PersonalView>()
  const [viewing,setViewing]=useState(false)
  async function launch(mode:"work"|"history"|"custom"){
    if(disabled||viewing)return
    // Release the settings dialog while the isolated view owns focus.
    // If we return here, remount it to recheck the account and model.
    setViewing(true)
    try{await openTasks(mode)}finally{setViewing(false)}
  }
  return <>
    <button className="outline" onClick={()=>open(true)} disabled={disabled} aria-haspopup="dialog" title="管理 OpenAI Token Plan（ChatGPT 套餐）授权与模型关联">
      {buttonLabel}
    </button>
    {opened&&!viewing&&createPortal(<PlanDialog state={state} update={set} dismiss={()=>open(false)} launch={launch}/>,document.body)}
  </>
}

function PlanDialog({state,update,dismiss,launch}:{state?:PersonalView;update:(v:PersonalView)=>void;dismiss:()=>void;launch:OpenTaskView}){
  const ref=useRef<HTMLDialogElement>(null)
  const [pending,setPending]=useState<PersonalAction>()
  const busy=useRef(false)
  const [fault,error]=useState(false)
  const [loading,load]=useState(true)
  const auth=state?.auth_state??"disconnected"
  const waiting=auth==="authorizing"
  const unavailable=!!state&&!state.config_revision
  const linked=auth!=="disconnected"&&!waiting
  const locked=!!pending&&pending!=="status"
  const notice=state?.notice
  const models=usePlanCatalog(state?.catalog)
  const enabledModels=state?.models??(state?.selected?[state.selected]:[])
  const enabledSlugs=new Set(enabledModels.map(m=>m.slug))
  const [query,search]=useState("")
  const matches=models?.filter(m=>(m.display_name+" "+m.slug).toLowerCase().includes(query.trim().toLowerCase()))
  const allAssociated=!!models?.length&&models.every(m=>enabledSlugs.has(m.slug))
  const missing=!!models&&!!state?.selected&&!models.some(m=>m.slug===state.selected?.slug)
  async function perform(action:PersonalAction,ticket?:string,extra?:{tickets?:string[];slug?:string}){
    if(busy.current)return
    busy.current=true
    setPending(action)
    try{
      const v=await window.harness.personal(action,action==="status"||action==="usage"?undefined:state?.config_revision,action==="cancel"?state?.flow:undefined,ticket,extra)
      if(!["select","toggle","set_models","activate","remove"].includes(action))search("")
      update(v)
      error(false)
    }catch{error(true)}
    finally{setPending(undefined);busy.current=false;load(false)}
  }
  useEffect(()=>{
    const dialog=ref.current!
    dialog.showModal()
    void perform("status")
    return ()=>dialog.close()
  },[])
  useEffect(()=>{
    if(!waiting||fault||loading)return
    const timer=setInterval(()=>void perform("status"),900)
    return ()=>clearInterval(timer)
  },[waiting,fault,loading])
  const canCompose=auth==="authorized"&&state?.configured===true&&enabledModels.length>0
  async function close(){
    if(locked||busy.current)return
    if(waiting)await perform("cancel")
    dismiss()
  }
  const label=loading?"正在读取":notice==="ERR_PLAN_DEV_BUILD"?"开发版":fault||unavailable?"连接不可用":titles[auth]
  return <dialog aria-label="ChatGPT 账号与模型" className="ct-plan" data-authorized={auth==="authorized"&&!loading&&!fault&&!unavailable} ref={ref}
    onCancel={e=>{e.preventDefault();void close()}}>
    <header><h2>ChatGPT 账号与模型</h2><button type="button" aria-label="关闭 ChatGPT 账号与模型" disabled={locked}
      onClick={()=>void close()}>关闭</button></header>
    <section>
      <div className="ct-plan-line">
        <strong>ChatGPT{!loading&&!fault&&state?.account_label&&<small className="ct-plan-id">{state.account_label}</small>}</strong>
        <span role="status" data-active={auth==="authorized"&&!unavailable}>{label}</span>
      </div>
      {!loading&&!fault&&!unavailable&&<>
        {(!models||auth!=="authorized")&&<p>{descriptions[auth]}</p>}
        {linked&&<dl>
          <div><dt>计费来源</dt><dd>ChatGPT 套餐</dd></div>
          <div><dt>已关联模型</dt><dd>{enabledModels.length>1?<>已关联 {enabledModels.length} 个<small>默认 · {state?.selected?.display_name??enabledModels[0].display_name}</small></>:state?.selected?<><bdi>{state.selected.display_name}</bdi><small>{state.selected.slug}</small></>:"尚未关联"}</dd></div>
          <div><dt>用量</dt><dd>{state?.quota_state==="limit_reached"?"已达限制":
            state?.quota_state==="unavailable"?"暂不可用":"以 ChatGPT 为准"}</dd></div>
        </dl>}
      </>}
      {!loading&&!fault&&!unavailable&&auth==="authorized"&&<>
        {!!enabledModels.length&&<div className="ct-saved-models" aria-label="已关联套餐模型">
          {enabledModels.map(m=>{
            const active=state?.selected?.slug===m.slug
            return <span key={m.slug} className={"ct-saved-chip"+(active?" is-default":"")}>
              <button type="button" className="ct-saved-pick" disabled={locked||active}
                title={active?"当前默认模型 · "+m.slug:"点击设为默认模型 · "+m.slug}
                onClick={()=>perform("activate",undefined,{slug:m.slug})}>
                <bdi>{m.display_name}</bdi>{active&&<em>默认</em>}
              </button>
              <button type="button" className="ct-saved-del" disabled={locked} aria-label={"取消关联 "+m.display_name} title="取消关联"
                onClick={()=>perform("remove",undefined,{slug:m.slug})}><X size={12}/></button>
            </span>
          })}
        </div>}
        <div className="ct-catalog-head">
          <strong>套餐模型{models&&" · 共 "+models.length+" 个"}</strong>
          <div className="ct-catalog-tools">
            {models&&!allAssociated&&<button type="button" disabled={locked}
              onClick={()=>perform("set_models",undefined,{tickets:models.map(m=>m.ticket)})}>全选</button>}
            {models&&enabledModels.length>0&&<button type="button" disabled={locked}
              onClick={()=>perform("set_models",undefined,{tickets:[]})}>清空</button>}
            <button type="button" disabled={locked} onClick={()=>perform("configure")}>
              <RefreshCw size={14} className={pending==="configure"?"spinning":""}/>{pending==="configure"?"正在读取…":models?"刷新列表":"读取全部模型"}
            </button>
          </div>
        </div>
        {models?<div className="ct-catalog">
          {missing&&<p role="alert">当前默认模型已不在最新目录中，可点选其他已关联模型。</p>}
          {models.length>6&&<input type="search" value={query} placeholder="按模型名称或标识搜索" aria-label="搜索套餐模型"
            disabled={locked} onChange={e=>search(e.target.value)}/>}
          <div className="ct-catalog-list" role="group" aria-label="可选套餐模型">
            {matches?.map(m=>{
              const checked=enabledSlugs.has(m.slug)
              const isDefault=state?.selected?.slug===m.slug
              return <button key={m.slug} type="button" role="checkbox" aria-checked={checked} disabled={locked}
                onClick={()=>perform("toggle",m.ticket)}>
                <span className={"ct-check"+(checked?" is-on":"")} aria-hidden="true">{checked&&<Check size={12}/>}</span>
                <span className="ct-catalog-label"><bdi>{m.display_name}</bdi><small>{m.slug}</small></span>
                {isDefault&&<em className="ct-default-tag">默认</em>}
              </button>
            })}
            {!matches?.length&&<p role="status">没有匹配的模型</p>}
          </div>
        </div>:<p className="ct-catalog-hint">{state?.catalog?"列表已过期，请重新读取。":"直接从 OpenAI 读取当前账号可用的套餐模型，可多选关联，不发送对话或文件。"}</p>}
      </>}
      {fault?<p role="alert">无法读取本机服务，请重试。</p>:!loading&&notice&&
        <p className="ct-plan-note" role="status">{planNotice(notice)}</p>}
      {!loading&&!fault&&!unavailable&&!waiting&&<div className="ct-plan-actions">
        <button className={canCompose?"ct-save":""} disabled={!!pending} onClick={()=>void launch(canCompose?"work":"history")}>
          {canCompose?"ChatGPT 文本任务":"查看本机文本记录"}</button>
      </div>}
      <div className="ct-plan-actions">
        {loading||(!fault&&!unavailable&&auth==="authorized")?null:fault||unavailable?
          <button disabled={locked} onClick={()=>perform("status")}>重新检查</button>:
          waiting?<button disabled={locked} onClick={()=>perform("cancel")}>取消授权</button>:
          !linked?<button className="ct-signin" disabled={locked} onClick={()=>perform("connect")}>
            {locked?"等待本机确认…":"Continue with ChatGPT"}</button>:
          <button className="ct-save" disabled={locked} onClick={()=>perform("reauthorize")}>
            {auth==="identity_only"?"授权套餐用量":"重新授权"}</button>}
      </div>
      {linked&&!loading&&!fault&&!unavailable&&<div className="ct-plan-secondary">
        <button disabled={locked} onClick={()=>perform("usage")}>管理用量</button>
        {auth==="authorized"&&<button disabled={locked} onClick={()=>perform("reauthorize")}>重新授权</button>}
        <button disabled={locked} onClick={()=>perform("connect")}>切换账号</button>
        <button disabled={locked} onClick={()=>perform("disconnect")}>断开连接</button>
      </div>}
    </section>
    <aside><b>套餐和 API Key 独立计费</b>
      <p>登录和续期凭据由 Windows 加密保存在本机。仅发送你确认的内容。多步执行需单独授权范围和轮数，不读取 ChatGPT 历史。</p>
    </aside>
  </dialog>
}
