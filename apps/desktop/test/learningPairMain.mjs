// Test-only shell. Production has one trusted main window. Give each real
// renderer its own directory handler and refs, with a single writer below.
import assert from "node:assert/strict"
import {realpath} from "node:fs/promises"
import {tmpdir} from "node:os"
import {basename,dirname,join} from "node:path"
import {pathToFileURL} from "node:url"
import {app,BrowserWindow,dialog,session} from "electron"
import {registerProjectTasks} from "../electron/ipc/projectTasks"
import {startDaemon} from "../electron/runtime/daemon"

async function boot(){
  const root=await realpath(process.env.CENTAURUS_PAIR_ROOT)
  assert.match(basename(root),/^centaurus-b3-pair-[a-zA-Z0-9]{6}$/)
  assert.equal(dirname(root),await realpath(tmpdir()))
  assert.equal(await realpath(app.getPath("userData")),join(root,"profile"))
  assert(app.isPackaged&&app.commandLine.hasSwitch("user-data-dir"))
  app.setPath("home",join(root,"home"))
  const url=pathToFileURL(join(__dirname,"pair.html")).href
  session.defaultSession.webRequest.onBeforeRequest(({url:target},done)=>done({cancel:target!==url}))
  session.defaultSession.setPermissionRequestHandler((_wc,_permission,done)=>done(false))
  const daemon=startDaemon(undefined,true)
  app.on("before-quit",daemon.shutdown)
  assert.equal(await daemon.mode,"owned")
  const hello=new Map(),windows=app.pairWindows=[]
  const approvals=new Set()
  dialog.showMessageBox=async(owner,options)=>{
    assert(windows.includes(owner)&&!approvals.has(owner))
    assert.equal(options.defaultId,0)
    assert.equal(options.cancelId,0)
    assert.equal(options.buttons[1],"确认授权")
    assert.match(options.detail,/将替换原绑定/)
    approvals.add(owner)
    return {response:1}
  }
  // Stop both independent commands at the last boundary before daemon I/O.
  // The second request must reach the writer before awaiting the first one.
  const intents=app.pairIntents=[]
  let release
  const barrier=new Promise(resolve=>{release=resolve})
  function gateway(win){
    return async(command,...args)=>{
      const {op,space,input}=command
      if(op==="profile.prepare"||op==="task_space_v1"){
        // One daemon connection, one handshake. No directory reads or writes cached.
        if(!hello.has(op))hello.set(op,{command,reply:daemon.tasks(command,...args)})
        assert.deepEqual(command,hello.get(op).command)
        return hello.get(op).reply
      }
      if(op!=="directory.gateway"||input.action!=="enable")return daemon.tasks(command,...args)
      assert(approvals.has(win)&&intents.length<2)
      assert.equal(input.item.version,"2.0")
      assert.equal(input.item.kind,"plugins")
      const intent={window:win.id,revision:input.revision,space,operation:input.operation,key:input.item.key}
      intents.push(intent)
      if(intents.length===2)release()
      let timer
      try{
        await Promise.race([barrier,new Promise((_,reject)=>{
          timer=setTimeout(()=>reject(Error("second window did not reach the barrier")),20000)
        })])
      }finally{clearTimeout(timer)}
      try{
        const reply=await daemon.tasks(command,...args)
        intent.ok=reply.ok
        return reply
      }catch(error){
        intent.error=error.message
        throw error
      }
    }
  }
  for(let index=0;index<2;index++){
    const win=new BrowserWindow({show:false,webPreferences:{preload:join(__dirname,"preload.cjs"),
      sandbox:true,contextIsolation:true,nodeIntegration:false,webviewTag:false,webSecurity:true}})
    windows.push(win)
    win.webContents.setWindowOpenHandler(()=>({action:"deny"}))
    win.webContents.on("will-navigate",event=>event.preventDefault())
    registerProjectTasks(win,(channel,handler)=>{
      if(channel!=="project-directory")return
      win.webContents.ipc.handle(channel,(event,input)=>{
        assert(event.sender===win.webContents&&event.senderFrame===win.webContents.mainFrame)
        assert.equal(event.senderFrame.url,url)
        return handler(input)
      })
    },gateway(win),undefined,daemon.closed)
    await win.loadURL(url)
  }
  app.pairReady=true
}
app.whenReady().then(boot).catch(e=>{app.pairError=e.message})
