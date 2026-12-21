import React, { useEffect, useRef, useState } from "react"
import { createPortal } from "react-dom"
import type { PersonalAction, PersonalView } from "../shared"
import "./personal.css"

const titles = {
  disconnected:"未连接", authorizing:"等待授权", identity_only:"仅已登录",
  authorized:"套餐已授权", reauth_required:"需要重新授权",
}
const descriptions = {
  disconnected:"使用你的 ChatGPT 账号登录，授权 Centaurus 使用套餐额度。无需填写 API Key。",
  authorizing:"请在系统浏览器中完成登录。返回 Centaurus 后，确认保存这次授权。",
  identity_only:"已验证账号身份。若要使用套餐，请另行授予用量权限。",
  authorized:"选择模型后即可单独发送文本任务。画布内容和附件留在本机。",
  reauth_required:"会话已失效或上一次续期未完成。请使用原账号重新授权。",
}
const messages:Record<string,string>={
  ERR_PLAN_DISABLED:"此安装包已暂停新授权。本机数据仍可查看。",
  ERR_PLAN_CANCELLED:"操作已取消，原配置保持不变。",
  ERR_PLAN_EXPIRED:"授权或确认已超时，请重新开始。",
  ERR_PLAN_CALLBACK:"无法完成浏览器回调。请允许默认浏览器访问本机回环地址，再重试。",
  ERR_PLAN_IDENTITY:"无法核验登录身份。请检查系统时间，并确认选择了原账号和工作区。",
  ERR_PLAN_TEMPORARY:"暂时无法连接 OpenAI。请检查网络，稍后再试。",
  ERR_PLAN_CATALOG:"未能读取可用模型。当前选择保持不变。",
  ERR_PLAN_UNAVAILABLE:"此版本或当前账号暂不可用。请使用 Centaurus 个人试用版，并检查渠道资格。",
  ERR_CREDENTIAL_REQUIRED:"请先连接你的 ChatGPT 账号。",
  ERR_PROFILE_UNBOUND:"无法核对个人区的归属，已停止读取。请保留原数据。",
  ERR_PLAN_BUSY:"另一项授权操作正在进行，请稍候。",
  ERR_PLAN_REAUTH_REQUIRED:"请重新授权后再试。",
  ERR_PLAN_CONSENT_REQUIRED:"请先授予 ChatGPT 套餐用量权限。",
  ERR_PLAN_VAULT:"无法安全读写本机凭据。请关闭其他试用版实例后重试。",
  ERR_PROJECT_ACL:"项目任务库允许其他 Windows 用户或组读取。云模型已暂停，请先检查个人数据目录的访问权限。本机任务仍可使用。",
  ERR_POLICY_CHANGED:"配置已变化，请检查最新状态后再操作。",
  ERR_PLAN_LIMIT:"已达到用量限制。请在 ChatGPT 中管理用量。",
  ERR_MODEL_CAPABILITY:"此账号当前不支持该能力。",
  ERR_ISOLATED_PROFILE:"自定义数据目录与个人凭据隔离。请直接打开 Centaurus 个人试用版。",
  LOCAL_ONLY:"本机已断开，远端撤销未确认。可在 ChatGPT 设置中检查授权。",
  REVOKED:"本机已断开，远端会话已撤销。",
  MODEL_SAVED:"已保存选择。打开文本任务后，核对本次内容再发送。",
}

export type OpenTaskView=(mode:"work"|"history"|"custom")=>Promise<unknown>

export function PersonalSettings({initialOpen,disabled,openTasks}:{
  initialOpen:boolean;disabled:boolean;openTasks:OpenTaskView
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
    <button className="outline" onClick={()=>open(true)} disabled={disabled} aria-haspopup="dialog" title="管理 ChatGPT 授权与模型选择">
      管理 ChatGPT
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
  async function perform(action:PersonalAction){
    if(busy.current)return
    busy.current=true
    setPending(action)
    try{
      const v=await window.harness.personal(action,action==="status"||action==="usage"?undefined:state?.config_revision,action==="cancel"?state?.flow:undefined)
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
  const canCompose=auth==="authorized"&&state?.configured===true
  async function close(){
    if(locked||busy.current)return
    if(waiting)await perform("cancel")
    dismiss()
  }
  const label=loading?"正在读取":fault||unavailable?"连接不可用":titles[auth]
  return <dialog aria-label="ChatGPT 账号与模型" className="ct-plan" ref={ref}
    onCancel={e=>{e.preventDefault();void close()}}>
    <header><h2>ChatGPT 账号与模型</h2><button type="button" aria-label="关闭 ChatGPT 账号与模型" disabled={locked}
      onClick={()=>void close()}>关闭</button></header>
    <section>
      <div className="ct-plan-line">
        <strong>ChatGPT</strong>
        <span role="status" data-active={auth==="authorized"&&!unavailable}>{label}</span>
      </div>
      {!loading&&!fault&&!unavailable&&<>
        {state?.account_label&&<p className="ct-plan-id">{state.account_label}</p>}
        <p>{descriptions[auth]}</p>
        {linked&&<dl>
          <div><dt>计费来源</dt><dd>ChatGPT 套餐</dd></div>
          <div><dt>模型</dt><dd>{state?.configured?"已保存选择":"尚未选择"}</dd></div>
          <div><dt>用量</dt><dd>{state?.quota_state==="limit_reached"?"已达限制":
            state?.quota_state==="unavailable"?"暂不可用":"以 ChatGPT 为准"}</dd></div>
        </dl>}
      </>}
      {fault?<p role="alert">无法读取本机服务，请重试。</p>:!loading&&notice&&
        <p className="ct-plan-note" role="status">{messages[notice]??"请检查当前连接状态后重试。"}</p>}
      {!loading&&!fault&&!unavailable&&!waiting&&<div className="ct-plan-actions">
        <button className={canCompose?"ct-save":""} disabled={!!pending} onClick={()=>void launch(canCompose?"work":"history")}>
          {canCompose?"ChatGPT 文本任务":"查看本机文本记录"}</button>
      </div>}
      <div className="ct-plan-actions">
        {loading?null:fault||unavailable?
          <button disabled={locked} onClick={()=>perform("status")}>重新检查</button>:
          waiting?<button disabled={locked} onClick={()=>perform("cancel")}>取消授权</button>:
          !linked?<button className="ct-signin" disabled={locked} onClick={()=>perform("connect")}>
            {locked?"等待本机确认…":"Continue with ChatGPT"}</button>:<>
            {auth==="authorized"?<button className="ct-save" disabled={locked} onClick={()=>perform("configure")}>
              {pending==="configure"?"正在读取…":state?.configured?"查看或更换模型":"选择模型"}</button>:
              <button className="ct-save" disabled={locked} onClick={()=>perform("reauthorize")}>
                {auth==="identity_only"?"授权套餐用量":"重新授权"}</button>}
            <button disabled={locked} onClick={()=>perform("usage")}>管理用量</button>
          </>}
      </div>
      {linked&&!loading&&!fault&&!unavailable&&<div className="ct-plan-secondary">
        {auth==="authorized"&&<button disabled={locked} onClick={()=>perform("reauthorize")}>重新授权</button>}
        <button disabled={locked} onClick={()=>perform("connect")}>切换账号</button>
        <button disabled={locked} onClick={()=>perform("disconnect")}>断开连接</button>
      </div>}
    </section>
    <aside><b>每次发送都需要确认</b>
      <p>登录和续期凭据由 Windows 加密保存在本机。只向 OpenAI 发送单独确认的文本和固定指令。不读取 ChatGPT 历史，不自动调用模型。</p>
    </aside>
  </dialog>
}
