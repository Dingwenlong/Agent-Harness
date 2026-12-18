import { BrowserWindow, ipcMain, WebContentsView, type WebContents, type WebPreferences, type IpcMainEvent, type IpcMainInvokeEvent } from "electron"
import { randomUUID } from "node:crypto"
import { join } from "node:path"
import { pathToFileURL } from "node:url"
import type { WorkSurface, WorkAppearance } from "../shared"
import {isProjectInput,projectGoal} from "../projectPlan"

type Page = "text" | "review"
const file = (name:Page) => join(__dirname, name+".html")
export const captionHeight = 46

// An embedded Work surface gets the same fresh, memory-only partition as a
// standalone task. No draft, board, identity or path is supplied at startup.
function isolated(name:Page,surface:WorkSurface|"window"="window",look?:WorkAppearance):WebPreferences{
  return {
    partition:"centaurus-"+randomUUID(),preload:join(__dirname,name+"Preload.cjs"),
    sandbox:true,contextIsolation:true,nodeIntegration:false,webSecurity:true,
    webviewTag:false,devTools:false,spellcheck:false,disableDialogs:true,
    additionalArguments:name==="text"?["--centaurus-surface="+surface,
      ...(look?["--centaurus-theme="+look.theme,"--centaurus-reading="+look.size]:[])]:[],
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

function child(parent:BrowserWindow, name:Page) {
  const review=name==="review"
  const win=new BrowserWindow({
    parent,modal:true,show:false,autoHideMenuBar:true,
    width:review?690:1050,height:review?735:760,minWidth:review?520:780,minHeight:540,
    icon:join(__dirname,"centaurus.ico"),backgroundColor:"#faf9f7",
    webPreferences:isolated(name)
  })
  protect(win.webContents,name,()=>{if(!win.isDestroyed())win.destroy()})
  return win
}

function trusted(wc:WebContents, name:Page, e:IpcMainEvent|IpcMainInvokeEvent){
  return !wc.isDestroyed() && e.sender===wc && e.senderFrame===wc.mainFrame
    && e.senderFrame.url===pathToFileURL(file(name)).href
}

export function confirmText(owner:BrowserWindow|undefined, details:unknown, live:()=>boolean):Promise<number>{
  if(!owner||owner.isDestroyed()||!owner.isVisible()||!live())return Promise.resolve(0)
  const win=child(owner,"review")
  return new Promise(resolve=>{
    let accepted=false
    // An embedded renderer can disappear while its native owner survives.
    const guard=setInterval(()=>{if(!live()&&!win.isDestroyed())win.destroy()},250)
    const expire=setTimeout(()=>{if(!win.isDestroyed())win.destroy()},115_000)
    function choose(e:IpcMainEvent, send:unknown){
      if(!trusted(win.webContents,"review",e))return
      accepted=send===true&&live()&&win.isVisible()&&win.isFocused()
      win.destroy()
    }
    ipcMain.on("personal-text-decision",choose)
    win.once("closed",()=>{
      clearInterval(guard)
      clearTimeout(expire)
      ipcMain.off("personal-text-decision",choose)
      resolve(accepted&&live()&&!owner.isDestroyed()?1:0)
    })
    void win.loadFile(file("review")).then(()=>{
      if(win.isDestroyed())return
      if(!live())return win.destroy()
      win.webContents.send("personal-text-details",details)
      win.show()
    }).catch(()=>{if(!win.isDestroyed())win.destroy()})
  })
}

function allowed(method:string,p:any) {
  if(!p || typeof p!=="object" || Array.isArray(p))return false
  const keys=Object.keys(p).sort().join(",")
  if(["status","history","usage","back"].includes(method))return !Object.keys(p).length
  if(typeof p.id!=="string"||!/^[a-f0-9]{32}$/.test(p.id))return false
  if(method==="stop"||method==="save"||method==="saveProject")return keys==="id"
  if(method==="review")return keys==="accept,id"&&typeof p.accept==="boolean"
  return method==="send"&&keys==="expected_config_revision,id,text"&&Number.isSafeInteger(p.expected_config_revision)
    &&p.expected_config_revision>0&&typeof p.text==="string"&&Buffer.byteLength(p.text)<=16384
}

type Surface = {owner:BrowserWindow; contents:WebContents; embedded:boolean; mode:WorkSurface|"window"; close:()=>void}

export function textHost(call:(win:BrowserWindow,method:string,p:object)=>Promise<unknown>){
  let current:Surface|undefined
  ipcMain.handle("personal-text-rpc",async (e,method,p)=>{
    const view=current
    if(!view||view.owner.isDestroyed()||!trusted(view.contents,"text",e)||typeof method!=="string"||!allowed(method,p))
      return {error:"ERR_INVALID_REQUEST"}
    if(!view.embedded&&["back","save","saveProject"].includes(method))return {error:"ERR_INVALID_REQUEST"}
    if(view.mode==="project"&&method==="save")return {error:"ERR_INVALID_REQUEST"}
    if(method==="send"&&(view.mode==="project"?!projectGoal(p.text):isProjectInput(p.text)))
      return {error:"ERR_INVALID_REQUEST"}
    if(["send","review","usage","save","saveProject","back"].includes(method)&&
        (!view.owner.isVisible()||!view.owner.isFocused()||(view.embedded&&!view.contents.isFocused())))
      return {error:"ERR_POLICY_CHANGED"}
    if(method==="back"){view.close();return {}}
    return call(view.owner,method,p)
  })

  function open(parent:BrowserWindow,mode:WorkSurface|"window"="window",look?:WorkAppearance){
    if(current||parent.isDestroyed())return Promise.resolve(false)
    if(mode==="window"){
      const win=child(parent,"text")
      const surface:Surface={owner:win,contents:win.webContents,embedded:false,mode,close:()=>{if(!win.isDestroyed())win.destroy()}}
      current=surface
      return new Promise<boolean>(resolve=>{
        let loaded=false
        win.once("closed",()=>{
          if(current===surface)current=undefined
          resolve(loaded)
        })
        void win.loadFile(file("text")).then(()=>{
          if(!win.isDestroyed()){loaded=true;win.show()}
        }).catch(surface.close)
      })
    }

    // The parent is only the native owner for dialogs. Sender identity is
    // pinned to the child WebContents, never the parent BrowserWindow.
    const view=new WebContentsView({webPreferences:isolated("text",mode,look)})
    const wc=view.webContents
    return new Promise<boolean>(resolve=>{
      let attached=false,closed=false
      function layout(){
        if(closed||parent.isDestroyed())return
        const [width,height]=parent.getContentSize()
        view.setBounds({x:0,y:captionHeight,width,height:Math.max(0,height-captionHeight)})
      }
      function close(){
        if(closed)return
        closed=true
        if(current===surface)current=undefined
        parent.off("resize",layout)
        parent.off("closed",close)
        if(attached&&!parent.isDestroyed())parent.contentView.removeChildView(view)
        if(!wc.isDestroyed())wc.close()
        if(!parent.isDestroyed()&&!parent.webContents.isDestroyed())parent.webContents.focus()
        resolve(attached)
      }
      const surface={owner:parent,contents:wc,embedded:true,mode,close}
      current=surface
      parent.once("closed",close)
      wc.once("destroyed",close)
      protect(wc,"text",close)
      void wc.loadFile(file("text")).then(()=>{
        if(closed||parent.isDestroyed())return close()
        layout()
        parent.contentView.addChildView(view)
        attached=true
        parent.on("resize",layout)
        wc.focus()
      }).catch(close)
    })
  }
  return {open,owner:()=>current?.owner,close:()=>current?.close()}
}
