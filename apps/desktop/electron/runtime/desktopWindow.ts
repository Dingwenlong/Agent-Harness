import type {BrowserWindow} from "electron"
import type {RuntimeReview} from "../../shared/projectTasks"
import type {RuntimeMode,RuntimeResult} from "../../shared/runtime"
import {startDaemon,type DesktopDaemon} from "./daemon"
import {desktopBrowser} from "./desktopBrowser"
import {exact} from "./desktopChannel"

type Register=(channel:string,fn:(input:any)=>Promise<unknown>)=>void
type Switch={review?:RuntimeReview;finish:(result:RuntimeResult)=>void}
type Host={daemon:DesktopDaemon;ready:()=>Promise<void>}
declare const __LAUNCH__:boolean
let firstWindow=true

// No legacy handler is registered until the caller owns the profile or has
// passed resident handoff. Switching requires an explicit one-shot gesture.
export async function desktopWindow(win:BrowserWindow,daemon:DesktopDaemon,register:Register,load:()=>Promise<void>):Promise<Host|undefined>{
  let mode:RuntimeMode=await daemon.mode
  // Take the original handshake once, before a handoff can change mode.
  let cold=firstWindow&&mode==="owned"&&typeof __LAUNCH__!=="undefined"&&__LAUNCH__
  firstWindow=false
  let browser:ReturnType<typeof desktopBrowser>|undefined
  register("runtime",async input=>{
    if(exact(input,["action"])&&input.action==="mode"){
      const coldStart=cold
      cold=false
      return coldStart?{mode,coldStart}:{mode}
    }
    if(mode!=="runtime_attached"||!browser)return {error:"unavailable"}
    return browser.invoke(input)
  })
  if(mode==="owned"||mode==="reattached")return {daemon,ready:load}
  const channel=daemon.independent()
  if(mode==="unavailable"||!channel){mode="unavailable";await load();return}
  let begin!:(target:Switch|undefined)=>void
  const selected=new Promise<Switch|undefined>(resolve=>{begin=resolve})
  let switching=false
  const active=()=>!win.isDestroyed()&&win.isVisible()&&win.isFocused()&&win.isEnabled()&&!win.contentView.children.length
  browser=desktopBrowser(channel,active,review=>new Promise(finish=>{
    switching=true
    mode="unavailable"
    begin({review,finish})
  }))
  const lost=()=>{
    if(switching)return
    browser?.clear()
    browser=undefined
    mode="unavailable"
    if(!win.isDestroyed())win.webContents.send("runtime-closed")
    begin(undefined)
  }
  void daemon.closed.then(lost)
  const clear=()=>browser?.clear()
  const close=()=>{clear();daemon.shutdown();begin(undefined)}
  win.on("closed",close)
  win.webContents.on("render-process-gone",close)
  win.webContents.on("did-start-navigation",clear)
  await load()
  const change=await selected
  if(!change||win.isDestroyed())return
  browser=undefined
  // A handoff-ready response is not evidence of lock acquisition. Only a
  // newly verified owned child may make the original workspace available.
  const owned=startDaemon(undefined,true)
  if(await owned.mode!=="owned"||win.isDestroyed()){
    owned.shutdown()
    change.finish({error:"unavailable"})
    return
  }
  win.removeListener("closed",close)
  win.webContents.removeListener("render-process-gone",close)
  win.webContents.removeListener("did-start-navigation",clear)
  return {daemon:owned,async ready(){
    mode="owned"
    change.finish({ready:true,...(change.review?{review:change.review}:{})})
  }}
}
