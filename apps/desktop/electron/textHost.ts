import { BrowserWindow, ipcMain, type IpcMainEvent, type IpcMainInvokeEvent } from "electron"
import { randomUUID } from "node:crypto"
import { join } from "node:path"
import { pathToFileURL } from "node:url"

type Page = "text" | "review"
const file = (name:Page) => join(__dirname, name+".html")

// Neither document shares cookies, preload APIs or a renderer with Studio.
// The disclosure page has no script in the main world and no exported bridge.
function child(parent:BrowserWindow, name:Page) {
  const review=name==="review"
  const win=new BrowserWindow({
    parent,modal:true,show:false,autoHideMenuBar:true,
    width:review?690:1050,height:review?735:760,minWidth:review?520:780,minHeight:540,
    icon:join(__dirname,"centaurus.ico"),backgroundColor:"#faf9f7",
    webPreferences:{
      partition:"centaurus-"+randomUUID(),preload:join(__dirname,name+"Preload.cjs"),
      sandbox:true,contextIsolation:true,nodeIntegration:false,webSecurity:true,
      webviewTag:false,devTools:false,spellcheck:false,disableDialogs:true,
    }
  })
  const wc=win.webContents
  wc.session.setPermissionCheckHandler(()=>false)
  wc.session.setPermissionRequestHandler((_wc,_p,cb)=>cb(false))
  const allow=new Set([name+".html",name+".css",...(review?[]:["text.js"])].map(n=>pathToFileURL(join(__dirname,n)).href))
  wc.session.webRequest.onBeforeRequest((r,cb)=>cb({cancel:!allow.has(r.url)}))
  wc.setWindowOpenHandler(()=>({action:"deny"}))
  wc.on("will-navigate",e=>e.preventDefault())
  wc.on("render-process-gone",()=>{if(!win.isDestroyed())win.destroy()})
  wc.once("did-finish-load",()=>{
    wc.on("did-start-navigation",()=>{if(!win.isDestroyed())win.destroy()})
  })
  return win
}

function trusted(win:BrowserWindow, name:Page, e:IpcMainEvent|IpcMainInvokeEvent){
  return !win.isDestroyed() && e.sender===win.webContents && e.senderFrame===win.webContents.mainFrame
    && e.senderFrame.url===pathToFileURL(file(name)).href
}

export function confirmText(owner:BrowserWindow|undefined, details:unknown, live:()=>boolean):Promise<number>{
  if(!owner||owner.isDestroyed()||!owner.isVisible()||!live())return Promise.resolve(0)
  const win=child(owner,"review")
  return new Promise(resolve=>{
    let accepted=false
    const expire=setTimeout(()=>{if(!win.isDestroyed())win.destroy()},115_000)
    function choose(e:IpcMainEvent, send:unknown){
      if(!trusted(win,"review",e))return
      accepted=send===true&&live()&&win.isVisible()&&win.isFocused()
      win.destroy()
    }
    ipcMain.on("personal-text-decision",choose)
    win.once("closed",()=>{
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
  if(["status","history","usage"].includes(method))return !Object.keys(p).length
  if(typeof p.id!=="string"||!/^[a-f0-9]{32}$/.test(p.id))return false
  if(method==="stop")return keys==="id"
  if(method==="review")return keys==="accept,id"&&typeof p.accept==="boolean"
  return method==="send"&&keys==="expected_config_revision,id,text"&&Number.isSafeInteger(p.expected_config_revision)
    &&p.expected_config_revision>0&&typeof p.text==="string"&&Buffer.byteLength(p.text)<=16384
}

export function textHost(call:(win:BrowserWindow,method:string,p:object)=>Promise<unknown>){
  let current:BrowserWindow|undefined
  ipcMain.handle("personal-text-rpc",async (e,method,p)=>{
    const win=current
    if(!win||!trusted(win,"text",e)||typeof method!=="string"||!allowed(method,p))
      return {error:"ERR_INVALID_REQUEST"}
    if(["send","review","usage"].includes(method)&&(!win.isVisible()||!win.isFocused()))
      return {error:"ERR_POLICY_CHANGED"}
    return call(win,method,p)
  })
  function open(parent:BrowserWindow) {
    const win=child(parent,"text")
    current=win
    return new Promise<boolean>(resolve=>{
      let loaded=false
      win.once("closed",()=>{
        if(current===win)current=undefined
        resolve(loaded)
      })
      void win.loadFile(file("text")).then(()=>{
        if(!win.isDestroyed()){loaded=true;win.show()}
      }).catch(()=>{if(!win.isDestroyed())win.destroy()})
    })
  }
  return {open,owner:()=>current,close:()=>{if(current&&!current.isDestroyed())current.destroy()}}
}
