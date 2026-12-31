// Test host only. Each Electron process keeps the real per-registration
// single-flight guard and native DPAPI journal. The Rust driver owns the DB.
import assert from "node:assert/strict"
import {realpath} from "node:fs/promises"
import {tmpdir} from "node:os"
import {basename,dirname,join} from "node:path"
import {pathToFileURL} from "node:url"
import {app,BrowserWindow,dialog,safeStorage,screen,session} from "electron"
import {registerProjectTasks} from "../electron/ipc/projectTasks"

async function boot(){
  const root=await realpath(process.env.CENTAURUS_RACE_PROFILE)
  const scratch=await realpath(__dirname)
  for(const dir of [root,scratch]){
    assert.match(basename(dir),/^r11-[a-f0-9]{32}$/)
    assert.equal(dirname(dir),await realpath(tmpdir()))
  }
  assert.notEqual(root,scratch)
  const browser=await realpath(app.getPath("userData"))
  assert.equal(dirname(browser),scratch)
  assert.match(basename(browser),/^browser-[01]$/)
  assert(app.commandLine.hasSwitch("user-data-dir")&&safeStorage.isEncryptionAvailable())
  app.setPath("home",scratch)
  // Separate Chromium sessions, same host-owned CTSK 11 and issuer.
  app.setPath("userData",root)
  const url=pathToFileURL(join(scratch,"window.html")).href
  session.defaultSession.webRequest.onBeforeRequest(({url:target},done)=>done({cancel:target!==url}))
  session.defaultSession.setPermissionRequestHandler((_wc,_permission,done)=>done(false))
  const x=Math.min(...screen.getAllDisplays().map(d=>d.bounds.x))-2000
  const win=new BrowserWindow({x,y:0,show:false,webPreferences:{preload:join(scratch,"preload.cjs"),
    sandbox:true,contextIsolation:true,nodeIntegration:false,webviewTag:false,webSecurity:true}})
  win.webContents.setWindowOpenHandler(()=>({action:"deny"}))
  win.webContents.on("will-navigate",event=>event.preventDefault())
  const questions=app.raceQuestions=[]
  dialog.showMessageBox=async(owner,options)=>{
    assert.equal(owner,win)
    assert.equal(options.defaultId,0)
    assert.equal(options.cancelId,0)
    const action=options.buttons[1]
    assert(["确认发布","撤回验收","加载"].includes(action))
    if(action!=="加载")assert.match(options.detail,/[a-f0-9]{64}/)
    questions.push(action)
    return {response:1}
  }
  // Playwright transports complete command frames over its private test
  // connection. No renderer has direct access to this queue.
  const queued=[]
  let wake,active
  app.raceNext=async()=>{
    if(!queued.length)await new Promise(resolve=>{wake=resolve})
    assert(!active)
    active=queued.shift()
    return active.command
  }
  app.raceReply=reply=>{
    const {resolve,reject}=active
    active=undefined
    if(reply.error)reject(Error(reply.error))
    else resolve(reply.ok)
  }
  const send=command=>new Promise((resolve,reject)=>{
    queued.push({command,resolve,reject})
    wake?.()
    wake=undefined
  })
  registerProjectTasks(win,(channel,handler)=>{
    if(!["learning-available","learning-read","learning-apply","learning-recover","open-session","learning","outcome"]
      .some(name=>channel==="project-"+name))return
    win.webContents.ipc.handle(channel,(event,input)=>{
      assert(event.sender===win.webContents&&event.senderFrame===win.webContents.mainFrame)
      assert.equal(event.senderFrame.url,url)
      return handler(input)
    })
  },send,undefined,undefined,undefined,{storage:safeStorage,releaseRuns:async()=>{}})
  await win.loadURL(url)
  win.showInactive()
  app.raceReady=true
}
app.setPath("sessionData",app.getPath("userData"))
app.whenReady().then(boot).catch(e=>{app.raceError=String(e)})
