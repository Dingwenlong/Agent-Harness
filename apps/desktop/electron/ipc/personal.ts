import { app, BrowserWindow, dialog, shell } from "electron"
import type { DesktopDaemon } from "../runtime/daemon"
import {profileDirectory} from "../runtime/profile"
import {botTools} from "../../shared/bots"
import { createHash, randomUUID } from "node:crypto"
import { join } from "node:path"
import { readFile } from "node:fs/promises"
import { copyWorkAnswer, type WorkspaceSend } from "../tasks/workCopy"
import { copyProjectAnswer, type ProjectBridge, type ProjectScope } from "../tasks/projectCopy"
import type { ConfirmLoop } from "../tasks/projectLoop"
import { retiredTaskMessage } from "../../shared/transition"
import {checkLabels,isReflection,parseReflection,type Reflection} from "../../shared/reflection"
import type { ConfiguredModels, CustomProviderId, PersonalView, PersonalAction, WorkExit, WorkAppearance, WorkSurface } from "../../shared/desktop"
import { projectPlanModels } from "../models/planModels"
import { providerIds, validModel } from "../../shared/provider"

import { customRequest, projectionRecheck } from "../models/customModels"
import { selectTools, SelectionError, textExtensions } from "../native/toolSelection"
import { hasContent } from "../native/library"
import { confirmText, textHost } from "../window/textHost"
import { offerPlain } from "../approval/plainText"
import { homeOffer, homeReply, type HomeRequest } from "../models/homeChat"
import type { ChatResult } from "../../shared/homeChat"
import {isLearnCommand} from "../../shared/learning"
import {historyController,manualRequired,validOptions,type PreparedHistory,type ActiveHistory} from "../models/context"
import {text as tr,uiLocale} from "../../shared/uiLocale"

type Register = (channel: string, handler: (input: any)=>Promise<unknown>)=>void
const actions:PersonalAction[] = ["status","connect","reauthorize","cancel","configure","select","toggle","set_models","activate","remove","disconnect","usage"]
const stopped = "ERR_PLAN_UNAVAILABLE"
const failure = (notice:string):PersonalView => ({
  auth_state:"disconnected", quota_state:"unknown", config_revision:0, configured:false, notice
})
const safe = (e:unknown) => typeof e==="string" && /^ERR_[A-Z_]{1,48}$/.test(e) ? e : stopped
const validTicket = (v:unknown):v is string => typeof v==="string" && /^[a-f0-9]{32}$/.test(v)
const validSlug = (v:unknown):v is string => typeof v==="string" && /^[a-zA-Z0-9._:-]{1,128}$/.test(v)

export function validPersonalAction(value: any) {
  if (!value || typeof value!=="object" || Array.isArray(value) ||
      !actions.includes(value.action) || Object.keys(value).some(k=>!["action","revision","flow","ticket","tickets","slug"].includes(k))) return false
  if(value.action==="select"||value.action==="toggle"){
    if(!validTicket(value.ticket))return false
  }else if(value.ticket!==undefined)return false
  if(value.action==="set_models"){
    if(!Array.isArray(value.tickets)||value.tickets.length>256||value.tickets.some((t:unknown)=>!validTicket(t))||new Set(value.tickets).size!==value.tickets.length)return false
  }else if(value.tickets!==undefined)return false
  if(value.action==="activate"||value.action==="remove"){
    if(!validSlug(value.slug))return false
  }else if(value.slug!==undefined)return false
  if(value.action==="cancel"){
    if(!validTicket(value.flow))return false
  }else if(value.flow!==undefined)return false
  if (value.action==="status" || value.action==="usage") return value.revision===undefined
  return Number.isSafeInteger(value.revision) && value.revision>0
}

// This code runs in main, never in preload. Labels, variants and order come
// exclusively from the paired daemon. Choice 0 always cancels. No renderer
// supplied destinations, confirmation bits, raw provider replies or account IDs.
export async function prompt(win: BrowserWindow, kind: string, d: any, live:()=>boolean): Promise<number> {
  if (!live()) return 0
  if (win.isMinimized()) win.restore()
  win.show()
  win.focus()
  async function show(message:string, detail:string, options:string[]) {
    if(!live()) return 0
    const { response } = await dialog.showMessageBox(win,{
      type:"question",title:kind==="project_access"?"Centaurus · 项目权限":"Centaurus · ChatGPT 账号与模型",message,detail,
      buttons:["取消",...options.map(s=>s.replaceAll("&","&&"))],
      defaultId:0,cancelId:0,noLink:true
    })
    return live() ? response : 0
  }
  if(kind==="project_access"){
    if(typeof d.name!=="string"||!d.name||typeof d.session!=="string"||!/^[a-f0-9]{8}$/.test(d.session))return 0
    return show("允许此项目和当前会话使用云端模型？",
      d.name+" · 会话 "+d.session+"\n\n这会开启此项目的云端模型权限，并授权当前会话。仅发送之后经你核对确认的新输入。本机专用资料和过往记录仍保留在本机。其他会话需单独授权。\n\n可在项目规则中禁止使用模型，撤销后续调用。",
      ["允许并继续核对"])
  }
  if(kind==="connect") return show(d.account ? "继续使用 "+d.account : "连接你的 ChatGPT",
    "将打开 OpenAI 官方页面，请在系统浏览器选择账号和工作区。Centaurus 会请求身份、离线续期和套餐用量权限。\n\n确认保存后，授权凭据只在此 Windows 用户下加密保存。不会发送对话、文件或试用提示词。可随时在此断开。",
    [d.consent?"重新请求套餐权限":"打开系统浏览器"])
  if(kind==="save") return show("确认保存 "+d.account+"？",
    (d.direct?"已获得 ChatGPT 套餐用量权限。尚未选模，也没有发送任务。":"仅登录成功，尚未取得套餐用量权限。")+
    (d.replacing?"\n\n保存将替换原绑定并清除原套餐模型选择。":"")+
    "\n\n请确认刚才由你本人在浏览器中完成了授权。",["保存到本机"])
  if(kind==="catalog") return show("读取可用模型？",d.account+" · ChatGPT 套餐"+
    (d.selection?"\n当前选择  "+d.selection:"")+
    "\n\n仅向 OpenAI 获取此注册的模型目录。必要时将安全续期。不发送任何任务。",["读取目录"])
  if(kind==="disconnect") return show("断开 "+(d.account??"ChatGPT")+"？",
    "立即停用本机授权并尝试撤销远端会话。你的本机资料和订阅不受影响。",["断开连接"])
  if(kind==="accounts"){
    const labels:string[]=[...d.accounts,"添加其他账号或工作区"]
    // Windows native buttons are width constrained. Number the rows instead
    // of making provider-controlled text into action labels.
    for(let start=0;live();){
      const rows=labels.slice(start,start+4)
      const options=rows.map((_,i)=>String(start+i+1))
      const prev=start>0
      if(prev) options.push("上一页")
      if(start+rows.length<labels.length) options.push("下一页")
      const pick=await show("选择要连接的账号",
        rows.map((s,i)=>(start+i+1)+"    "+s).join("\n\n"),options)
      if(!pick) return 0
      if(pick<=rows.length) return start+pick
      start+=prev && pick===rows.length+1 ? -4 : 4
    }
  }
  return 0
}

async function packageBinary() {
  if(process.platform!=="win32")throw "ERR_PLAN_PLATFORM"
  if(!app.isPackaged)throw "ERR_PLAN_DEV_BUILD"
  if(app.commandLine.hasSwitch("user-data-dir"))throw "ERR_ISOLATED_PROFILE"
  const file=join(process.resourcesPath,"agent-daemon.exe")
  try{
    const pair=JSON.parse(await readFile(join(process.resourcesPath,"personal-preview.json"),"utf8"))
    if(pair.text_capability!=="personal_text_v1" || pair.capability!=="plan_connect_v1" || pair.channel!=="personal-local-preview" ||
       pair.daemon!==createHash("sha256").update(await readFile(file)).digest("hex"))throw stopped
  }catch{throw "ERR_PLAN_PACKAGE"}
  return file
}

function attach(win:BrowserWindow, file:string, valid:()=>boolean,textOwner:()=>BrowserWindow|undefined,confirmLoop:ConfirmLoop,daemon:DesktopDaemon,appearance:()=>WorkAppearance){
  let closed=false, opening=true, prompting=false
  let pending:{id:string, method?:string, resolve:(v:any)=>void, reject:(why:string)=>void,permit?:()=>Promise<boolean>,
    recheck?:ReturnType<typeof projectionRecheck>,large?:boolean,plain?:(kind:string,details:unknown)=>boolean}|undefined
  let team:{id:string,step:number,limit:number,permit:()=>Promise<boolean>,automatic?:(kind:string,details:unknown)=>boolean}|undefined
  let notice:string|undefined,flow:string|undefined
  const live=()=>!closed&&valid()&&!win.isDestroyed()
  const write=(value:unknown)=>{
    if(!live())throw stopped
    lease.write(value)
  }
  function close(){
    if(closed)return
    closed=true
    clearTimeout(timer)
    pending?.reject(stopped)
    pending=undefined
    team=undefined
    lease.release()
  }
  // The daemon can ask between RPCs. Bind every review to the original
  // session and current Work surface, never to a concurrent status request.
  async function reviewTurn(d:any,challenge:string){
    const active=team,owner=textOwner()
    if(!active||d?.id!==active.id||d.step!==active.step||d.step>active.limit||!d.review)return 0
    if(active.automatic){
      if(!win.isVisible())return 2
      if(!await active.permit()||!live()||team!==active||!active.automatic("team_send",d))return 0
      active.step++
      return 1
    }
    if(!owner)return 0
    const current=()=>live()&&team===active&&textOwner()===owner&&!owner.isDestroyed()
    if(!current())return 0
    if(!owner.isVisible()||!owner.isFocused()||!owner.isEnabled())return 2
    if(!await active.permit()||!current())return 0
    if(!owner.isVisible()||!owner.isFocused()||!owner.isEnabled())return 2
    const choice=await confirmText(owner,d.review,()=>current()&&owner.isVisible(),appearance(),challenge)
    if(choice!==1||!current()||!await active.permit()||!current()||!owner.isVisible())return 0
    active.step++
    return 1
  }
  const hello=new Promise<void>((resolve,reject)=>{
    pending={id:"",resolve,reject}
  })
  const lease=daemon.lease(file,receive,close)
  let timer=setTimeout(close,15_000)
  function receive(m:any){
    if(!live())return close()
    try{
      const limit=pending?.large?8*1_048_576:1_048_576
      if(Buffer.byteLength(JSON.stringify(m))>limit)return close()
      if(opening){
        if(m.text!=="personal_text_v1"||m.capability!=="plan_connect_v1"||m.catalog!=="plan_catalog_v1"){
          pending?.reject("ERR_PLAN_PACKAGE")
          return close()
        }
        clearTimeout(timer);opening=false;pending?.resolve(null);pending=undefined
      }else if(m.challenge){
        if(prompting || !/^[a-f0-9]{32}$/.test(m.challenge))return close()
        prompting=true
        const request=pending
        const member=request?.method?.startsWith("member.")
        const reviewSend=async()=>{
          const current=()=>live()&&!!request&&pending===request
          if(!current()||!request?.permit||!await request.permit()||!current())return 0
          return confirmText(member?win:textOwner(),m.details,current,appearance(),m.challenge)
        }
        const decision=member?(request?.method==="member.commit"&&m.kind==="api_tool"&&botTools.includes(m.details?.instructions)?
          reviewSend():Promise.resolve(0)):
          request?.plain ? Promise.resolve(request.plain(m.kind,m.details)?1:0) :
          m.kind==="team_send" ? reviewTurn(m.details,m.challenge) :
          m.kind==="loop" ? confirmLoop(m.details) :
          m.kind==="api_recheck" ? request?.recheck?.(m.details,()=>live()&&pending===request)??Promise.resolve(0) :
          m.kind==="send"||m.kind==="api_tool" ? reviewSend() : prompt(win,m.kind,m.details,live)
        decision
          .then(async choice=>{
            if((request?.plain||m.kind==="send"||m.kind==="api_tool")&&choice===1&&(!request?.permit||!await request.permit()))choice=0
            if(live()&&(m.kind==="team_send"||pending===request))write({challenge:m.challenge,choice})
          })
          .catch(close).finally(()=>{prompting=false})
      }else if(m.notice){
        notice=safe(m.notice)
      }else{
        if(!pending||m.request_id!==pending.id)return close()
        clearTimeout(timer)
        const current=pending
        pending=undefined
        if(m.error)current.reject(safe(m.error.code))
        else current.resolve(m.result)
      }
    }catch{close()}
  }
  async function rpc(method:string,params:object={},permit?:()=>Promise<boolean>,plain?:(kind:string,details:unknown)=>boolean):Promise<any>{
    if(pending||!live()) throw stopped
    if(method==="text.stop"&&team&&team.id===(params as {id?:string}).id)team=undefined
    const reply=await new Promise<any>((resolve,reject)=>{
      const id=randomUUID()
      const large=method==="text.loop_run"
      pending={id,method,resolve,reject,permit,large,plain,recheck:projectionRecheck(method,id,params,permit)}
      // Native review (120s) plus the complete model deadline (120s) and IPC.
      // Keep the 1 MiB frame bound for member RPCs even on this longer timer.
      timer=setTimeout(close,method==="member.commit"?255_000:large?850_000:300_000)
      try{write({request_id:id,method,params})}catch{close()}
    })
    if(method==="text.team_start"&&permit&&reply?.run?.id===(params as {id:string}).id)
      team={id:reply.run.id,step:2,limit:3+2*(params as {goal:{max_repairs:number}}).goal.max_repairs,permit,automatic:plain}
    if(method==="text.status"&&!reply?.run&&!reply?.next)team=undefined
    return reply
  }
  async function open(scope?:ProjectScope){
    await hello
    await rpc("profile.personal.open",scope)
  }
  async function act(action:PersonalAction,revision?:number,cancelFlow?:string,ticket?:string,tickets?:string[],slug?:string):Promise<PersonalView>{
    let feedback:string|undefined
    try{
      const expected={expected_config_revision:revision}
      if(action==="connect" || action==="reauthorize"){
        notice=undefined
        flow=(await rpc("plan."+action,expected)).flow_id
      }else if(action==="cancel"){
        if(!flow || flow!==cancelFlow)throw "ERR_POLICY_CHANGED"
        await rpc("plan.cancel",{flow_id:flow})
        flow=undefined
      }else if(action==="configure"){
        await rpc("model.configure",expected)
      }else if(action==="select"){
        await rpc("model.select",{...expected,ticket})
        feedback="MODEL_SAVED"
      }else if(action==="toggle"){
        await rpc("model.toggle",{...expected,ticket})
      }else if(action==="set_models"){
        await rpc("model.set_models",{...expected,tickets})
      }else if(action==="activate"){
        await rpc("model.activate",{...expected,slug})
        feedback="MODEL_SAVED"
      }else if(action==="remove"){
        await rpc("model.remove",{...expected,slug})
      }else if(action==="disconnect"){
        const receipt=await rpc("plan.disconnect",expected)
        feedback=receipt.remote_revocation_confirmed?"REVOKED":"LOCAL_ONLY"
        flow=undefined
      }else if(action==="usage"){
        if(await promptUsage(win)&&live())await shell.openExternal("https://chatgpt.com/settings/usage")
      }
    }catch(e){feedback=safe(e)}
    let s,m
    try{
      s=await rpc("plan.status")
      m=await rpc("model.status")
    }finally{
      // The local disconnect is binding even if its follow-up status read failed.
      if(action==="disconnect"&&(feedback==="LOCAL_ONLY"||feedback==="REVOKED"))await daemon.releaseRuns()
    }
    if(s.auth_state!=="authorizing")flow=undefined
    const plan=projectPlanModels(s,m)
    const result:PersonalView={auth_state:s.auth_state,quota_state:s.quota_state,config_revision:s.config_revision,
      ...plan,flow,account_label:s.account_label,configured:!!plan?.selected,notice:feedback??notice}
    notice=undefined
    return result
  }
  return {open,close,act,live,rpc}
}

async function promptUsage(win:BrowserWindow){
  return (await dialog.showMessageBox(win,{message:"在系统浏览器打开 ChatGPT 用量设置？",
    detail:"https://chatgpt.com/settings/usage",buttons:["取消","打开"],cancelId:0,defaultId:0})).response===1
}

export function registerPersonal(win:BrowserWindow,handle:Register,studio:WorkspaceSend,appearance:()=>WorkAppearance,projects:ProjectBridge,daemon:DesktopDaemon){
  let lastAsset:number|undefined
  let lastProjectPlan:string|undefined
  let reflection:Reflection|undefined
  const foreground=()=>!win.isDestroyed()&&win.isVisible()&&win.isFocused()&&win.isEnabled()
  let generation=0, busy=false, channel:ReturnType<typeof attach>|undefined
  let leaseScope:ProjectScope|undefined
  const sameScope=(scope?:ProjectScope)=>leaseScope?.space===scope?.space&&leaseScope?.session===scope?.session
  let loopConsent:ConfirmLoop|undefined
  let offered:ReturnType<typeof offerPlain>|undefined
  const text=textHost((owner,method,p,mode)=>work(owner,method,p,mode))
  async function work(owner:BrowserWindow,method:string,p:object,mode:WorkSurface,home=false):Promise<any>{
    const owns=()=>home?!text.owner()&&owner===win:text.owner()===owner
    if(!channel?.live())return {error:"ERR_SERVICE_CLOSED"}
    if(busy)return {error:"ERR_PLAN_BUSY"}
    const doc=generation
    busy=true
    try{
      // The workspace could still switch sessions during the asynchronous
      // opening of an embedded view. Never disclose even history on a stale lease.
      if(!sameScope(await projects.scope())||doc!==generation||!channel?.live()||!owns())
        throw "ERR_POLICY_CHANGED"
      if(method.startsWith("custom_")){
        const bound=channel
        const live=()=>doc===generation&&bound.live()&&text.owner()===owner&&owner.isVisible()
        const result=await customRequest(method,p,bound.rpc,live,projects.planningPermit,async options=>{
          try{
            return await selectTools(options,{
              live,permit:projects.planningPermit,target:projects.target,tasks:daemon.tasks,
              privateRoots:[app.getPath("userData"),app.getPath("appData"),app.getPath("sessionData")],
              scope:async()=>{
                const scope=await projects.scope()
                if(!sameScope(scope)||!live())throw "ERR_POLICY_CHANGED"
                return scope
              },
              studio:async<T>(cmd:unknown)=>{
                if(!await hasContent())throw new SelectionError("当前项目没有可用的知识笔记。请先确认知识或取消勾选本机知识检索。")
                return studio<T>(cmd)
              },
              pick:async kind=>{
                if(!live()||!owner.isFocused())throw "ERR_POLICY_CHANGED"
                const files=kind==="files"
                const choice=await dialog.showOpenDialog(owner,{
                  title:files?"选择本次文件 · 最多 8 个，每个限 4 KiB":"选择本次目录 · 仅第一层名称，最多 32 项",
                  properties:files?["openFile","multiSelections","dontAddToRecent","noResolveAliases"]:
                    ["openDirectory","dontAddToRecent","noResolveAliases"],
                  filters:files?[{name:"UTF-8 文本",extensions:textExtensions}]:undefined,
                })
                return choice.canceled?null:choice.filePaths
              },
              choose:async(message,detail,buttons)=>{
                if(!live()||!owner.isFocused())throw "ERR_POLICY_CHANGED"
                const {response}=await dialog.showMessageBox(owner,{type:"question",title:"Centaurus · 本机知识",
                  message,detail,buttons:["取消",...buttons],defaultId:0,cancelId:0,noLink:true})
                return live()?response:0
              },
            })
          }catch(e){
            if(!(e instanceof SelectionError))throw e
            if(live())await dialog.showMessageBox(owner,{type:"warning",message:"本次选择未生效",detail:e.message,buttons:["知道了"]})
            throw "ERR_TOOL_SELECTION"
          }
        })
        if((method==="custom_history"||method==="custom_send")&&(!sameScope(await projects.scope())||!live()))
          throw "ERR_POLICY_CHANGED"
        return result
      }
      if(mode==="reflect"&&(method==="history"||method==="review"||method==="stop"||method==="status")){
        const bound=channel
        const read=async()=>{
          const history=await bound.rpc("text.history")
          if(!leaseScope||!sameScope(await projects.scope())||doc!==generation||!bound.live()||text.owner()!==owner)
            throw "ERR_SCOPE_INVALID"
          return history.items.filter((item:{team?:unknown;text:string})=>!item.team&&isReflection(item.text))
        }
        if(method==="history")return {items:await read()}
        const known=async(id:string)=>(await read()).some((item:{id:string})=>item.id===id)
        if(method!=="status"&&!await known((p as {id:string}).id))throw "ERR_SCOPE_INVALID"
        const state=await bound.rpc("text."+method,p)
        if(state.next||state.run&&!await known(state.run.id))throw "ERR_SCOPE_INVALID"
        return state
      }
      if(method==="adoptReflection"){
        const bound=channel
        const live=()=>doc===generation&&bound.live()&&text.owner()===owner&&owner.isVisible()&&!!leaseScope
        const read=async()=>{
          if(!live()||!sameScope(await projects.scope()))throw "ERR_SCOPE_INVALID"
          const history=await bound.rpc("text.history")
          const rows=history.items.filter((row:{id:string})=>row.id===(p as {id:string}).id)
          const row=rows[0]
          if(!live()||rows.length!==1||row.team||row.status!=="completed"||row.outcome!=="accepted"||
            !isReflection(row.text)||!parseReflection(row.answer))throw "ERR_SCOPE_INVALID"
          return row
        }
        const before=await read()
        const proposal=parseReflection(before.answer)!
        const until=performance.now()+120000
        const {response}=await dialog.showMessageBox(owner,{title:"Centaurus · 复盘建议",
          message:"将这些建议带回当前会话的「记忆与技能」？",
          detail:[proposal.cause,proposal.preference,...proposal.checks.map(k=>checkLabels[k]),
            "仅作待选建议。不会直接修改偏好、发布技能或授权后续发送。"].join("\n\n"),
          buttons:["取消","带回建议"],defaultId:0,cancelId:0,noLink:true})
        if(response!==1||performance.now()>=until||!live())return {cancelled:true}
        const after=await read()
        if(before.answer!==after.answer||before.text!==after.text||!sameScope(await projects.scope())||!live())
          throw "ERR_POLICY_CHANGED"
        reflection=proposal
        return {saved:true}
      }
      if(method==="saveProject"){
        const bound=channel
        const live=()=>generation===doc&&bound.live()&&owns()
        const {id}=p as {id:string}
        const saved=await copyProjectAnswer(()=>bound.rpc("text.project_copy",{id}),projects,live,
          async detail=>{
            if(!live()||!owner.isFocused())return false
            const until=performance.now()+120000
            const {response}=await dialog.showMessageBox(owner,{
              type:"question",title:"Centaurus · 保存计划",message:"保存到当前项目？",detail,
              buttons:["取消","保存计划"],defaultId:0,cancelId:0,noLink:true,
            })
            return response===1&&performance.now()<until&&live()
          })
        if(!saved)return {cancelled:true}
        if(home)return {projectPlan:saved}
        lastProjectPlan=saved
        return {saved:true}
      }
      if(method==="save"){
        const bound=channel
        const live=()=>generation===doc&&bound.live()&&owns()
        const {id}=p as {id:string}
        const target=await projects.target()
        if(!live()||!sameScope(await projects.scope())||leaseScope&&target.space!==leaseScope.space)throw "ERR_POLICY_CHANGED"
        const asset=await copyWorkAnswer(id,async()=>{
          if(!live()||!sameScope(await projects.scope()))throw "ERR_POLICY_CHANGED"
          return bound.rpc("text.history")
        },live,
          async d=>{
            if(!live()||!owner.isFocused())return false
            const {response}=await dialog.showMessageBox(owner,{
              type:"question",title:"Centaurus · 保存到资料库",
              message:d.planned?"仅将旧计划保存为本机资料？":"将已采纳的回答复制到本机资料库？",
              detail:target.name+" · "+d.name+"  ·  "+d.chars+" 字\n\n"+d.excerpt+
                "\n\n仅复制回答正文，不含问题、账号和用量。副本可在本机搜索、引用和导出。断开账号后仍保留。不会联网或执行回答中的指令。\n\nSHA-256  "+d.hash,
              buttons:["取消","保存副本"],defaultId:0,cancelId:0,noLink:true
            })
            return response===1&&live()
          },studio,undefined,target.space===target.home?undefined:target.space)
        if(asset===undefined)return {cancelled:true}
        if(home)return {asset}
        lastAsset=asset
        return {saved:true}
      }
      if(method==="usage"){
        if(await promptUsage(owner)&&channel?.live()&&text.owner()===owner)
          await shell.openExternal("https://chatgpt.com/settings/usage")
        return {}
      }
      if(method==="team_start"){
        const permit=await projects.planningPermit()
        if(!permit||doc!==generation||!channel?.live()||text.owner()!==owner||!owner.isFocused())throw "ERR_POLICY_CHANGED"
        return await channel.rpc("text.team_start",p,async()=>{
          const current=await projects.planningPermit().catch(()=>undefined)
          return current===permit&&doc===generation&&text.owner()===owner&&owner.isVisible()
        })
      }
      if(method==="send_plain"){
        const offer=offered,bound=channel
        offered=undefined
        if(!offer)throw "ERR_POLICY_CHANGED"
        const input=p as {ticket:string;id:string;text:string;expected_config_revision:number}
        const {id,text:body,expected_config_revision}=input
        const decide=offer.begin(input)
        const current=()=>doc===generation&&bound.live()&&text.owner()===owner&&foreground()&&text.focused()
        const permit=async()=>current()&&offer.permit===await projects.planningPermit().catch(()=>undefined)&&
          sameScope(await projects.scope())&&current()
        if(!offer.match(await bound.rpc("text.delivery"))||!await permit())throw "ERR_POLICY_CHANGED"
        return await bound.rpc("text.send",{id,text:body,expected_config_revision},permit,decide)
      }
      if(method==="send"){
        const permit=await projects.planningPermit()
        if(doc!==generation||!channel?.live()||text.owner()!==owner||!owner.isFocused())throw "ERR_POLICY_CHANGED"
        let changed=false
        try{
          return await channel.rpc("text.send",p,async()=>{
            const current=await projects.planningPermit().catch(()=>undefined)
            changed=current!==permit||doc!==generation||text.owner()!==owner
            return !changed
          })
        }catch(error){throw changed?"ERR_POLICY_CHANGED":error}
      }
      const bound=channel
      const result=await bound.rpc("text."+method,p)
      if(mode==="work"&&["status","switch_model","review","stop"].includes(method)){
        offered=undefined
        if(!result.run&&!result.next&&result.auth==="authorized"&&result.model){
          try{
            const disclosure=await bound.rpc("text.delivery")
            if(!sameScope(await projects.scope())||doc!==generation||!bound.live()||text.owner()!==owner)
              throw "ERR_SCOPE_INVALID"
            offered=offerPlain(disclosure,result)
            return {...result,delivery:offered.preview}
          }catch(e){
            // A blocked project may still read its local history.
            if(e==="ERR_SCOPE_INVALID"||!bound.live())throw e
            return {...result,delivery:null,deliveryError:safe(e)}
          }
        }
      }
      return result
    }catch(e){return {error:channel?.live()?safe(e):"ERR_SERVICE_CLOSED"}}
    finally{if(generation===doc)busy=false}
  }
  const history=historyController(()=>projects.contextJournal?.(),async ({name,session,account,choice,recover,revision})=>{
    if(!foreground())return false
    const language=uiLocale()
    const scope=choice??recover
    const detail=scope?[
      tr("ctx.read")+tr("ctx."+scope.read),tr("ctx.future")+tr("ctx."+scope.future),
      recover?tr("ctx.uncertain")+"\n"+tr("ctx.revision")+" · "+revision?.slice(0,12):
        choice?.read==="disable_project"?tr("ctx.allOff"):tr("ctx.disclosure")
    ].join("\n"):tr("ctx.online")
    const result=await dialog.showMessageBox(win,{type:"question",title:tr("ctx.title"),
      buttons:[tr("ctx.cancel"),tr(recover?"ctx.clear":"ctx.confirm")],defaultId:0,cancelId:0,noLink:true,
      message:[name,session,"OpenAI · "+account].join(" · "),detail})
    return result.response===1&&language===uiLocale()&&foreground()
  })
  let homeReady:{bound:ReturnType<typeof attach>;offer:ReturnType<typeof homeOffer>;context:PreparedHistory;body?:string;only:boolean}|undefined
  type Turn={bound:ReturnType<typeof attach>;ticket:string;sent:HomeRequest;running:boolean;accepted?:boolean;context?:ActiveHistory}
  let homeTurn:Turn|undefined
  let recipient=false,recipientGeneration=0
  function discardPreview(){
    recipientGeneration++
    homeReady=undefined
    offered=undefined
    history.reset()
  }
  projects.onContextReset?.(discardPreview)
  handle("personal-recipient",async enabled=>{
    if(typeof enabled!=="boolean")return false
    discardPreview()
    recipient=enabled
    projects.recipient?.(enabled)
    return true
  })
  const reset=()=>{recipientGeneration++;recipient=false;generation++;history.reset();homeReady=homeTurn=undefined;offered=undefined;loopConsent=undefined;text.close();channel?.close();channel=undefined;busy=false}
  handle("work-plan-run",async ()=>{throw Error(retiredTaskMessage)})
  win.webContents.on("did-start-navigation",(_e,_url,_same,main)=>{if(main)reset()})
  win.webContents.on("render-process-gone",reset)
  win.once("closed",reset)
  app.once("will-quit",reset)
  async function connected(doc:number,planScope?:ProjectScope){
    const scope=planScope??await projects.scope()
    if(doc!==generation)throw stopped
    if(!sameScope(scope)){homeReady=homeTurn=undefined;channel?.close()}
    if(!channel?.live()){
      const binary=await packageBinary()
      if(doc!==generation)throw stopped
      leaseScope=scope
      channel=attach(win,binary,()=>doc===generation,text.owner,d=>loopConsent?.(d)??Promise.resolve(0),daemon,appearance)
      const opening=channel
      try{await opening.open(scope)}catch(e){opening.close();throw e}
    }
    if(doc!==generation||!channel?.live())throw stopped
    return channel
  }
  // Scoped, single-use offers are distinct from the isolated history surface.
  // A workspace can never fetch a history list or choose a personal task ID.
  handle("personal-chat",async (input):Promise<ChatResult>=>{
    if(!input||typeof input!=="object"||Array.isArray(input))return {error:"ERR_INVALID_REQUEST"}
    const {action,ticket}=input
    const receiver=recipientGeneration
    const ordinary=()=>!recipient&&receiver===recipientGeneration
    const personal=action==="prepare"||action==="send"||action==="context"
    if(personal&&!ordinary())return {error:"ERR_POLICY_CHANGED"}
    if((action==="prepare"||action==="send")&&isLearnCommand(input.body))return {error:"ERR_INVALID_REQUEST"}
    const keys=Object.keys(input).sort().join(",")
    if(action==="prepare"?!(keys==="action,config,model,session,space"||
      keys==="action,body,config,model,options,session,space"&&typeof input.body==="string"&&validOptions(input.options))||
      !validTicket(input.session)||!validTicket(input.space):
      action==="context"&&["find","locate","sources"].includes(input.op)?false:
      !validTicket(ticket)||(action==="send"?!["action,body,ticket","action,body,fields,ticket","action,body,original,ticket","action,body,fields,original,ticket"].includes(keys)||
        input.original!==undefined&&(typeof input.original!=="string"||input.original.trim()!==input.body):
        action==="context"?!["policy","grant","recover"].includes(input.op):
        action==="review"?keys!=="accept,action,ticket"||typeof input.accept!=="boolean":
        !["poll","stop","save"].includes(action)||keys!=="action,ticket"))return {error:"ERR_INVALID_REQUEST"}
    if(busy||text.owner())return {error:"ERR_PLAN_BUSY"}
    const doc=generation
    const turn=homeTurn
    const current=async(bound:ReturnType<typeof attach>)=>sameScope(await projects.scope())&&
      !!leaseScope&&doc===generation&&bound===channel&&bound.live()&&!text.owner()&&(!personal||ordinary())
    if(action==="save"){
      if(!turn||turn.ticket!==ticket||!turn.accepted||turn.bound!==channel||!foreground())return {error:"ERR_POLICY_CHANGED"}
      return work(win,turn.sent.kind==="plan"?"saveProject":"save",{id:turn.sent.id},"work",true)
    }
    busy=true
    try{
      if(action==="context"){
        if(!foreground())throw "ERR_POLICY_CHANGED"
        if(input.op==="find"||input.op==="locate"||input.op==="sources"){
          const scope=await projects.scope()
          if(!ordinary())throw "ERR_POLICY_CHANGED"
          const bound=await connected(doc,scope)
          if(!ordinary()||!sameScope(scope))throw "ERR_POLICY_CHANGED"
          const items=await history.find(bound,input,scope)
          if(!sameScope(await projects.scope())||!foreground()||doc!==generation||!ordinary()||bound!==channel||!bound.live())throw "ERR_POLICY_CHANGED"
          return {items}
        }
        const ready=homeReady
        if(!ready?.context||ticket!==ready.offer.preview.ticket)throw "ERR_POLICY_CHANGED"
        homeReady=undefined
        const {bound,offer,context}=ready
        if(!await current(bound)||!offer.match(await bound.rpc("text.delivery"))||!ordinary())throw "ERR_POLICY_CHANGED"
        const result=await context.control(input,async()=>await current(bound)&&foreground())
        if(!await current(bound))throw "ERR_POLICY_CHANGED"
        return result
      }
      if(action==="prepare"){
        homeReady=undefined
        const scope=await projects.scope()
        if(!scope||scope.space!==input.space||scope.session!==input.session)throw "ERR_SCOPE_INVALID"
        const bound=await connected(doc,scope)
        if(!ordinary())throw "ERR_POLICY_CHANGED"
        const state=await bound.rpc("text.status")
        if(!ordinary()||state.model!==input.model||state.config!==input.config)throw "ERR_POLICY_CHANGED"
        const delivery=await bound.rpc("text.delivery").catch(async(error:unknown)=>{
          if(error==="ERR_PROJECT_RULE")await history.reconcileBlocked(bound,scope,()=>current(bound))
          throw error
        })
        if(!ordinary())throw "ERR_POLICY_CHANGED"
        const offer=homeOffer(delivery,state)
        const context=await history.prepare(bound,delivery,input)
        if(!await current(bound)||!ordinary()||offer.preview.session!==scope.session.slice(0,8))throw "ERR_POLICY_CHANGED"
        homeReady={bound,offer,context,body:input.body,only:input.options?.mode==="none"}
        return {delivery:{...offer.preview,history:context?.history,instructions:context?.instructions??offer.preview.instructions}}
      }
      if(action==="send"){
        const ready=homeReady
        if(!ready||ticket!==ready.offer.preview.ticket||!foreground())throw "ERR_POLICY_CHANGED"
        homeReady=undefined
        const {bound,offer,context}=ready
        const sent=offer.bind(ticket,input.body,input.fields)
        const original=input.original??input.body
        if(ready.body!==undefined&&ready.body!==original)throw "ERR_POLICY_CHANGED"
        if(!context&&!ready.only&&manualRequired(input.body,{}))throw "ERR_HISTORY_UNAVAILABLE"
        const frozen=context?.bind(original)
        if(frozen){sent.id=frozen.params.id;sent.text=frozen.params.text}
        if(!await current(bound)||!offer.match(await bound.rpc("text.delivery"))||!ordinary())throw "ERR_POLICY_CHANGED"
        const active:Turn={bound,ticket,sent,running:true}
        homeTurn=active
        let started=false
        const permit=async()=>homeTurn===active&&active.running&&await current(bound)&&
          offer.permit===await projects.planningPermit().catch(()=>undefined)&&homeTurn===active&&active.running&&bound.live()&&ordinary()
        try{
          if(!await permit()||!foreground())throw "ERR_POLICY_CHANGED"
          active.context=frozen?.begin()
          const state=await bound.rpc(frozen?"text.context_send":sent.method,frozen?.params??sent.params,async()=>await permit()&&
            (started&&sent.kind==="team"?win.isVisible():foreground()),active.context?.confirm??sent.confirm)
          active.context?.accepted(state)
          if(state.run&&state.run.id!==sent.id||!await current(bound))throw "ERR_POLICY_CHANGED"
          started=true
          return {running:true}
        }catch(e){if(homeTurn===active)homeTurn=undefined;throw e}
      }
      if(!turn||turn.ticket!==ticket||!await current(turn.bound))throw "ERR_POLICY_CHANGED"
      const {sent,bound}=turn
      if(action==="review"){
        if(turn.running||!foreground())throw "ERR_POLICY_CHANGED"
        await bound.rpc("text.review",{id:sent.id,accept:input.accept})
      }else{
        if(!turn.running)throw "ERR_POLICY_CHANGED"
        const state=await bound.rpc(action==="stop"?"text.stop":"text.status",action==="stop"?{id:sent.id}:{})
        if(!await current(bound))throw "ERR_POLICY_CHANGED"
        if(state.run||state.next){
          if((state.run??state.next).id!==sent.id)throw "ERR_POLICY_CHANGED"
          return {running:true,partial:sent.kind==="text"?state.run?.partial:undefined,step:state.next?.step}
        }
        const result=homeReply(sent,(await bound.rpc("text.history")).items,state.teamError)
        const settled=await turn.context?.settled()
        if(!await current(bound))throw "ERR_POLICY_CHANGED"
        turn.running=false
        return {result,...settled}
      }
      const result=homeReply(sent,(await bound.rpc("text.history")).items)
      if(!await current(bound))throw "ERR_POLICY_CHANGED"
      turn.accepted=result.outcome==="accepted"&&result.canSave
      return {result}
    }catch(e){
      if(turn&&turn.ticket===ticket&&(action==="poll"||action==="stop"))turn.running=false
      return {error:e instanceof Error&&e.message==="ERR_SCOPE_INVALID"?"ERR_SCOPE_INVALID":safe(e)}
    }
    finally{if(doc===generation)busy=false}
  })
  // This host callback is not a renderer RPC. The project host already owns
  // the session lock, so it supplies a scoped recheck instead of projects.scope().
  const available=()=>process.platform==="win32"&&app.isPackaged&&!app.commandLine.hasSwitch("user-data-dir")&&
    !!process.env.LOCALAPPDATA&&app.getPath("userData")===profileDirectory(process.env.LOCALAPPDATA,true)
  projects.bindMember?.({available,async run(scope,signal,current,permit,perform){
    const doc=generation,receiver=recipientGeneration
    const active=()=>doc===generation&&receiver===recipientGeneration&&recipient&&!signal.aborted&&current()&&
      !text.owner()&&win.isVisible()
    if(!available()||busy||homeTurn?.running||!foreground()||!active())throw Error("ERR_BOT_MODEL")
    busy=true
    try{
      const bound=await connected(doc,scope)
      const live=()=>active()&&channel===bound&&bound.live()&&sameScope(scope)
      const allowed=async()=>live()&&await permit()&&live()
      if(!live()||!foreground())throw Error("ERR_BOT_CHANGED")
      const stop=()=>bound.close()
      signal.addEventListener("abort",stop,{once:true})
      try{
        return await perform(async(method,params)=>{
          if(method==="member.cancel")return bound.rpc(method,params)
          if(!live()||!foreground())throw Error("ERR_BOT_CHANGED")
          if(method==="member.prepare"){
            if(!await allowed()||!foreground())throw Error("ERR_BOT_CHANGED")
            const intent=await bound.rpc(method,params)
            if(!await allowed()||!foreground()){bound.close();throw Error("ERR_BOT_CHANGED")}
            return intent
          }
          if(method!=="member.commit")throw Error("ERR_BOT_CHANGED")
          return bound.rpc(method,params,allowed)
        })
      }finally{signal.removeEventListener("abort",stop)}
    }catch(e){
      if(e==="ERR_PLAN_CONSENT_REQUIRED")throw Error(e)
      if(e instanceof Error)throw e
      throw Error("ERR_BOT_MODEL")
    }finally{if(doc===generation)busy=false}
  }})
  // Exclusively lease the authenticated channel to one foreground project.
  // This callback is main-process only, outside both renderer method lists.
  projects.bindLoop(async (confirm,signal,execute,scope)=>{
    if(busy||text.owner()||!foreground()||signal.aborted)throw "ERR_PLAN_BUSY"
    const doc=generation
    busy=true
    // Give an in-flight vault operation time to settle. The loop checks the
    // signal before dispatch and asks the daemon to cancel the active turn.
    let watchdog:ReturnType<typeof setTimeout>|undefined
    const cancel=()=>{watchdog=setTimeout(()=>{if(doc===generation)channel?.close()},30_000)}
    signal.addEventListener("abort",cancel,{once:true})
    try{
      const bound=await connected(doc,scope)
      if(signal.aborted||!foreground())throw stopped
      loopConsent=confirm
      return await execute(bound.rpc)
    }finally{
      signal.removeEventListener("abort",cancel)
      clearTimeout(watchdog)
      if(doc===generation){
        loopConsent=undefined
        channel?.close()
        channel=undefined
        busy=false
      }
    }
  })
  handle("personal-work-open",async (mode:unknown):Promise<WorkExit>=>{
    if((mode!=="work"&&mode!=="history"&&mode!=="project"&&mode!=="custom"&&mode!=="reflect")||busy||text.owner()||!win.isFocused()||!win.isEnabled())
      return {status:"unavailable"}
    const doc=generation
    let opening=false
    busy=true
    try{
      const bound=await connected(doc)
      if(mode==="reflect"&&!leaseScope)return {status:"unavailable"}
      if(mode==="custom"){
        if(!bound.live()||!win.isFocused()||!win.isEnabled())return {status:"unavailable"}
        opening=true
        busy=false
        return await text.open(win,mode,appearance())?{status:"closed"}:{status:"unavailable"}
      }
      const state=await bound.act("status")
      if(!bound.live()||!win.isFocused()||!win.isEnabled())return {status:"unavailable"}
      if(state.auth_state==="authorizing"||!state.config_revision||
          (mode!=="history"&&(state.auth_state!=="authorized"||!state.configured)))
        return {status:"setup"}
      lastAsset=undefined
      lastProjectPlan=undefined
      reflection=undefined
      busy=false
      opening=true
      const opened=await text.open(win,mode,appearance())
      if(doc!==generation||!opened)return {status:"unavailable"}
      if(mode==="reflect"){
        if(!sameScope(await projects.scope())||doc!==generation||!bound.live())return {status:"unavailable"}
        return {status:"closed",reflection}
      }
      if(lastProjectPlan)return {status:"closed",projectPlan:lastProjectPlan}
      return {status:"closed",asset:lastAsset}
    }catch{
      return {status:opening?"unavailable":"setup"}
    }finally{
      if(doc===generation){
        if(opening){
          offered=undefined
          reflection=undefined
          // Saved copies carry no tool grant into the workspace.
          generation++
          channel?.close()
          channel=undefined
          busy=false
        }else if(!channel?.live())reset()
        else busy=false
      }
    }
  })
  handle("personal-models",async (input:unknown):Promise<ConfiguredModels>=>{
    const empty:ConfiguredModels={custom:[]}
    if(input!==undefined)return empty
    if(busy||text.owner())return {...empty,busy:true}
    const doc=generation
    busy=true
    try{
      const bound=await connected(doc)
      const s=await bound.rpc("plan.status")
      const m=await bound.rpc("model.status")
      const plan=projectPlanModels(s,m)
      const listed=await bound.rpc("provider.list",{}).catch(()=>undefined)
      const custom:{id:CustomProviderId;model:string}[]=[]
      if(Array.isArray(listed?.profiles)){
        for(const id of providerIds){
          const p=listed.profiles.find((v:any)=>v?.id===id)
          if(!p)continue
          const list=Array.isArray(p.models)?p.models.filter((m:unknown):m is string=>validModel(m)):
            typeof p.model==="string"&&validModel(p.model)?[p.model]:[]
          const seen=new Set<string>()
          for(const model of list){
            if(seen.has(model))continue
            seen.add(model)
            custom.push({id,model})
          }
        }
      }
      return {plan,custom}
    }catch{
      if(doc===generation&&!channel?.live()){channel?.close();channel=undefined}
      return empty
    }finally{if(doc===generation)busy=false}
  })
  handle("personal-plan",async value=>{
    if(!validPersonalAction(value))return failure("ERR_INVALID_REQUEST")
    if(busy||text.owner())return failure("ERR_PLAN_BUSY")
    const doc=generation
    busy=true
    try{
      const bound=await connected(doc)
      if(value.action==="select"&&!foreground())return {...await bound.act("status"),notice:"ERR_POLICY_CHANGED"}
      return await bound.act(value.action,value.revision,value.flow,value.ticket,value.tickets,value.slug)
    }catch(e){
      if(doc===generation){channel?.close();channel=undefined}
      return failure(safe(e))
    }finally{if(doc===generation)busy=false}
  })
  return {syncAppearance:(look:WorkAppearance)=>text.syncAppearance(look)}
}
