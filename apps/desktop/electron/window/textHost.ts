import { BrowserWindow, powerMonitor, ipcMain, screen, WebContentsView, type WebContents, type WebPreferences, type IpcMainEvent, type IpcMainInvokeEvent } from "electron"
import {listenLocale,uiLocale} from "../../shared/uiLocale"
import {approved,renderReview,requestReview,reviewBytes} from "../../shared/reviewLanguage"
import { createHash, randomUUID } from "node:crypto"
import { join } from "node:path"
import { pathToFileURL } from "node:url"
import { isReflection,validReflectionInput } from "../../shared/reflection"
import { captionHeight, type WorkSurface, type WorkAppearance } from "../../shared/desktop"
import {isProjectInput,projectGoal} from "../../shared/projectPlan"
import {providerRequest} from "../../shared/provider"
import {isLearnCommand} from "../../shared/learning"

type Page = "text" | "review"
const file = (name:Page) => join(__dirname, name+".html")

const safeHex=(value:unknown)=>typeof value==="string"&&/^#[0-9a-f]{6}$/i.test(value)?value.toUpperCase():undefined

// Each task and its confirmation get separate, temporary sessions.
// Only the task view receives its mode and appearance, never workspace data.
function isolated(name:"review",look?:WorkAppearance):WebPreferences
function isolated(name:"text",surface:WorkSurface,look?:WorkAppearance):WebPreferences
function isolated(name:Page,surfaceOrLook?:WorkSurface|WorkAppearance,maybeLook?:WorkAppearance):WebPreferences{
  const surface=name==="text"?surfaceOrLook as WorkSurface:undefined
  const look=name==="text"?maybeLook:surfaceOrLook as WorkAppearance|undefined
  const accent=safeHex(look?.colors?.accent)
  const fill=safeHex(look?.colors?.fill)
  const paper=safeHex(look?.colors?.paper)
  const ink=safeHex(look?.colors?.ink)
  const colorArgs=accent&&fill&&paper&&ink?[
    "--centaurus-accent="+accent,"--centaurus-fill="+fill,
    "--centaurus-paper="+paper,"--centaurus-ink="+ink,
  ]:[]
  const args=name==="text"?[
    "--centaurus-surface="+surface,
    "--centaurus-locale="+uiLocale(),
    ...(look?["--centaurus-theme="+look.theme,"--centaurus-reading="+look.size,...colorArgs]:[]),
  ]:[
    ...(look?["--centaurus-theme="+look.theme,...(fill?["--centaurus-fill="+fill]:[])]:[]),
  ]
  return {
    partition:"centaurus-"+randomUUID(),preload:join(__dirname,name+"Preload.cjs"),
    sandbox:true,contextIsolation:true,nodeIntegration:false,webSecurity:true,
    webviewTag:false,devTools:false,spellcheck:false,disableDialogs:true,
    additionalArguments:args,
  }
}

function protect(wc:WebContents,name:Page,close:()=>void){
  wc.session.setPermissionCheckHandler(()=>false)
  wc.session.setPermissionRequestHandler((_wc,_p,cb)=>cb(false))
  const allow=new Set([name+".html",name+".css",...(name==="text"?["text.js"]:[])].map(n=>pathToFileURL(join(__dirname,n)).href))
  wc.session.webRequest.onBeforeRequest((r,cb)=>cb({cancel:!allow.has(r.url)}))
  wc.setWindowOpenHandler(()=>({action:"deny"}))
  wc.on("will-navigate",e=>e.preventDefault())
  wc.once("render-process-gone",close)
  wc.once("did-finish-load",()=>wc.on("did-start-navigation",close))
}

function confirmationWindow(parent:BrowserWindow,look?:WorkAppearance) {
  const win=new BrowserWindow({
    parent,modal:true,show:false,autoHideMenuBar:true,
    width:690,height:735,minWidth:520,minHeight:540,
    icon:join(__dirname,"centaurus.ico"),backgroundColor:look?.theme==="dark"?"#16181d":"#ffffff",
    webPreferences:isolated("review",look)
  })
  protect(win.webContents,"review",()=>{if(!win.isDestroyed())win.destroy()})
  return win
}

function trusted(wc:WebContents, name:Page, e:IpcMainEvent|IpcMainInvokeEvent){
  return !wc.isDestroyed() && e.sender===wc && e.senderFrame===wc.mainFrame
    && e.senderFrame.url===pathToFileURL(file(name)).href
}

export function confirmText(owner:BrowserWindow|undefined, details:unknown, live:()=>boolean, look?:WorkAppearance,challenge?:string):Promise<number>{
  if(!owner||owner.isDestroyed()||!owner.isVisible()||!live())return Promise.resolve(0)
  const request=requestReview(challenge??randomUUID().replaceAll("-",""),Date.now()+115_000,uiLocale(),details)
  let digest:string|undefined
  try{digest=createHash("sha256").update(reviewBytes(request,renderReview(request))).digest("hex")}catch{/* cancellation only */}
  const win=confirmationWindow(owner,look)
  return new Promise(resolve=>{
    let accepted=false
    // An embedded renderer can disappear while its native owner survives.
    const guard=setInterval(()=>{if(!live()&&!win.isDestroyed())win.destroy()},250)
    const expire=setTimeout(()=>{if(!win.isDestroyed())win.destroy()},115_000)
    function choose(e:IpcMainEvent, send:unknown){
      if(!trusted(win.webContents,"review",e))return
      accepted=!!digest&&approved(send,request,digest)&&live()&&win.isVisible()&&win.isFocused()
      win.destroy()
    }
    const invalidate=()=>{accepted=false;if(!win.isDestroyed())win.destroy()}
    powerMonitor.on("lock-screen",invalidate)
    powerMonitor.on("suspend",invalidate)
    ipcMain.on("personal-text-decision",choose)
    win.once("closed",()=>{
      powerMonitor.off("lock-screen",invalidate)
      powerMonitor.off("suspend",invalidate)
      clearInterval(guard)
      clearTimeout(expire)
      ipcMain.off("personal-text-decision",choose)
      resolve(accepted&&live()&&!owner.isDestroyed()?1:0)
    })
    void win.loadFile(file("review")).then(()=>{
      if(win.isDestroyed())return
      if(!live())return win.destroy()
      // A modal without explicit coordinates can open on the primary
      // monitor. Use the owner's current display, including negative origins.
      if(owner.isDestroyed())return win.destroy()
      const bounds=owner.getBounds()
      const area=screen.getDisplayMatching(bounds).workArea
      const [width,height]=win.getSize()
      const center=(at:number,size:number,start:number,span:number,length:number)=>
        Math.max(start,Math.min(Math.round(at+(size-length)/2),start+span-length))
      win.setPosition(center(bounds.x,bounds.width,area.x,area.width,width),
        center(bounds.y,bounds.height,area.y,area.height,height))
      win.webContents.send("personal-text-details",request)
      win.show()
    }).catch(()=>{if(!win.isDestroyed())win.destroy()})
  })
}

function allowed(method:string,p:any) {
  if(!p || typeof p!=="object" || Array.isArray(p))return false
  if(isLearnCommand(p.text)||isLearnCommand(p.goal?.text))return false
  const keys=Object.keys(p).sort().join(",")
  if(method.startsWith("custom_"))return providerRequest(method,p)
  if(["status","history","usage","back"].includes(method))return !Object.keys(p).length
  if(method==="switch_model")return keys==="expected_config_revision,slug"&&Number.isSafeInteger(p.expected_config_revision)&&p.expected_config_revision>0&&typeof p.slug==="string"&&/^[a-zA-Z0-9._:-]{1,128}$/.test(p.slug)
  if(typeof p.id!=="string"||!/^[a-f0-9]{32}$/.test(p.id))return false
  if(method==="team_start")return keys==="expected_config_revision,goal,id"&&Number.isSafeInteger(p.expected_config_revision)&&p.expected_config_revision>0&&
    p.goal&&typeof p.goal==="object"&&Object.keys(p.goal).sort().join(",")==="cases,max_repairs,required,source,text"&&
    [0,1,2].includes(p.goal.max_repairs)&&
    ["text","required","source"].every(k=>typeof p.goal[k]==="string")&&Array.isArray(p.goal.cases)&&p.goal.cases.length<=4&&
    Buffer.byteLength(JSON.stringify(p.goal))<=12000
  if(method==="adoptReflection"||method==="stop"||method==="save"||method==="saveProject")return keys==="id"
  if(method==="review")return keys==="accept,id"&&typeof p.accept==="boolean"
  if(method==="send_plain")return keys==="expected_config_revision,id,text,ticket"&&typeof p.ticket==="string"&&
    /^[a-f0-9]{32}$/.test(p.ticket)&&Number.isSafeInteger(p.expected_config_revision)&&p.expected_config_revision>0&&
    typeof p.text==="string"&&!!p.text.trim()&&Buffer.byteLength(p.text)<=16384&&
    !isReflection(p.text)&&!/^Centaurus (Work|Project) Plan /.test(p.text)
  return method==="send"&&keys==="expected_config_revision,id,text"&&Number.isSafeInteger(p.expected_config_revision)
    &&p.expected_config_revision>0&&typeof p.text==="string"&&Buffer.byteLength(p.text)<=16384
}

type Surface = {owner:BrowserWindow; contents:WebContents; mode:WorkSurface; close:()=>void}

export function textHost(call:(win:BrowserWindow,method:string,p:object,mode:WorkSurface)=>Promise<unknown>){
  let current:Surface|undefined
  ipcMain.handle("personal-text-rpc",async (e,method,p)=>{
    const view=current
    if(!view||view.owner.isDestroyed()||!trusted(view.contents,"text",e)||typeof method!=="string"||!allowed(method,p))
      return {error:"ERR_INVALID_REQUEST"}
    if(method!=="back"&&method.startsWith("custom_")!==(view.mode==="custom"))return {error:"ERR_INVALID_REQUEST"}
    if(method.startsWith("team_")&&view.mode!=="work")return {error:"ERR_INVALID_REQUEST"}
    if(method==="send_plain"&&view.mode!=="work"||method==="send"&&view.mode==="history")return {error:"ERR_INVALID_REQUEST"}
    if(method==="adoptReflection"&&view.mode!=="reflect")return {error:"ERR_INVALID_REQUEST"}
    if(method==="send"&&(view.mode==="reflect"?!validReflectionInput(p.text):isReflection(p.text)))return {error:"ERR_INVALID_REQUEST"}
    if(view.mode==="reflect"&&(method==="save"||method==="saveProject"))
      return {error:"ERR_INVALID_REQUEST"}
    if(view.mode==="project"&&method==="save")return {error:"ERR_INVALID_REQUEST"}
    if(method==="send"&&(view.mode==="project"?!projectGoal(p.text):isProjectInput(p.text)))
      return {error:"ERR_INVALID_REQUEST"}
    if(["adoptReflection","custom_save","custom_models","custom_remove","custom_send","custom_review","send","send_plain","team_start","switch_model","review","usage","save","saveProject","back"].includes(method)&&
        (!view.owner.isVisible()||!view.owner.isFocused()||!view.contents.isFocused()))
      return {error:"ERR_POLICY_CHANGED"}
    if(method==="back"){view.close();return {}}
    const result=await call(view.owner,method,p,view.mode)
    // The original foreground gesture and native review authorize this return.
    // A second IPC after the modal closes races Windows focus restoration.
    if((method==="saveProject"||method==="adoptReflection")&&current===view&&
        result&&typeof result==="object"&&"saved" in result&&result.saved===true)view.close()
    return result
  })

  function open(parent:BrowserWindow,mode:WorkSurface,look?:WorkAppearance){
    if(current||parent.isDestroyed()||(mode!=="work"&&mode!=="history"&&mode!=="project"&&mode!=="custom"&&mode!=="reflect"))
      return Promise.resolve(false)

    // The parent is only the native owner for dialogs. Sender identity is
    // pinned to the child WebContents, never the parent BrowserWindow.
    const view=new WebContentsView({webPreferences:isolated("text",mode,look)})
    view.setBackgroundColor("#00000000")
    const wc=view.webContents
    return new Promise<boolean>(resolve=>{
      let attached=false,closed=false
      const sendLocale=()=>{if(attached&&!closed&&!wc.isDestroyed())wc.send("personal-text-locale",uiLocale())}
      const unsubscribe=listenLocale(sendLocale)
      function layout(){
        if(closed||parent.isDestroyed())return
        const [width,height]=parent.getContentSize()
        view.setBounds({x:0,y:captionHeight,width,height:Math.max(0,height-captionHeight)})
      }
      function close(){
        if(closed)return
        closed=true
        unsubscribe()
        if(current===surface)current=undefined
        parent.off("resize",layout)
        parent.off("closed",close)
        if(attached&&!parent.isDestroyed()){
          parent.contentView.removeChildView(view)
          if(!parent.webContents.isDestroyed())parent.webContents.send("work-surface-visible",false)
        }
        if(!wc.isDestroyed())wc.close()
        if(!parent.isDestroyed()&&!parent.webContents.isDestroyed())parent.webContents.focus()
        resolve(attached)
      }
      const surface={owner:parent,contents:wc,mode,close}
      current=surface
      parent.once("closed",close)
      wc.once("destroyed",close)
      protect(wc,"text",close)
      void wc.loadFile(file("text")).then(()=>{
        if(closed||parent.isDestroyed())return close()
        layout()
        parent.contentView.addChildView(view)
        attached=true
        sendLocale()
        parent.webContents.send("work-surface-visible",true)
        parent.on("resize",layout)
        wc.focus()
      }).catch(close)
    })
  }
  function syncAppearance(look:WorkAppearance){
    const view=current
    if(!view||view.contents.isDestroyed())return
    const accent=safeHex(look.colors?.accent)
    const fill=safeHex(look.colors?.fill)
    const paper=safeHex(look.colors?.paper)
    const ink=safeHex(look.colors?.ink)
    view.contents.send("personal-text-appearance",{
      theme:look.theme,
      size:look.size,
      ...(accent&&fill&&paper&&ink?{colors:{accent,fill,paper,ink}}:{}),
    })
  }
  const focused=()=>!!current&&!current.contents.isDestroyed()&&current.contents.isFocused()
  return {open,owner:()=>current?.owner,close:()=>current?.close(),focused,syncAppearance}
}
