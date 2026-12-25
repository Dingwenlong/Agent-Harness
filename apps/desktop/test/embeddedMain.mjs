// Run the shipping desktop entry, renderer, preload and task host on a private
// profile. Only the embedded RPC backend is synthetic. Never ship a test switch.
import assert from "node:assert/strict"
import {appendFile,copyFile,cp,mkdir,readFile,writeFile} from "node:fs/promises"
import {createRequire} from "node:module"
import {join,resolve} from "node:path"
import {build} from "esbuild"
import {_electron} from "playwright-core"
import {isolated,pairedDesktop} from "./runtimeFixture.mjs"

export async function launchMain(scratch,backend,data={},probe=false){
  const profile=join(scratch,"profile")
  const pair=isolated?await pairedDesktop(scratch,profile):undefined
  const dir=pair?.app??join(scratch,"apps","desktop")
  const dist=join(dir,"dist")
  if(!pair){
    const release=join(scratch,"target","release")
    const bin=process.platform==="win32"?"agent-daemon.exe":"agent-daemon"
    await mkdir(profile)
    await mkdir(release,{recursive:true})
    await copyFile(resolve("../../target/release",bin),join(release,bin))
    await cp("dist",dist,{recursive:true})
    const {name,version,main}=JSON.parse(await readFile("package.json","utf8"))
    await writeFile(join(dir,"package.json"),JSON.stringify({name,version,main,productName:"Centaurus"}))
  }
  if(probe){
    // Exercise wrong-sender rejection from the actual workspace's webContents.
    await appendFile(join(dist,"preload.cjs"),`
      ;(()=>{const {contextBridge,ipcRenderer}=require("electron")
        contextBridge.exposeInMainWorld("wrongSenderProbe",(method,p)=>ipcRenderer.invoke("personal-text-rpc",method,p))
      })()
    `)
  }
  await build({entryPoints:["electron/main.ts"],outfile:join(dist,"main.cjs"),
    bundle:true,platform:"node",external:["electron"],plugins:[{
      name:"offline-text-backend",setup(builder){
        builder.onResolve({filter:/^\.\.\/window\/textHost$/},({importer})=>{
          if(importer.endsWith("personal.ts"))return {path:"host",namespace:"test-text"}
        })
        builder.onLoad({filter:/^host$/,namespace:"test-text"},()=>{
          return {loader:"ts",resolveDir:resolve("electron"),contents:`
            import {textHost as createTextHost,confirmText} from "./window/textHost"
            export {confirmText}
            import {app} from "electron"
            import {planningInput} from "../shared/workPlan"
            import {applyLocale} from "../shared/uiLocale"
            export function textHost(){
              if(app.isPackaged!==${!!pair}||!app.commandLine.hasSwitch("user-data-dir")||
                app.getPath("userData")!==${JSON.stringify(profile)})throw Error("isolated profile required")
              let receive
              const host=createTextHost((...args)=>receive(...args))
              app.setupEmbedded=(parent,data)=>{
                if(receive)throw Error("duplicate backend")
                const attach=handler=>{receive=handler;return host}
                const configure=${backend.toString()}
                configure(app,parent,attach,confirmText,planningInput,data,applyLocale)
                if(app.fixture.host!==host||app.fixture.parent!==parent)throw Error("fixture must use the main window")
              }
              return host
            }
          `}
        })
      }
    }]})
  await pair?.seal()
  const app=await _electron.launch({executablePath:pair?.exe??createRequire(import.meta.url)("electron"),
    args:[...(pair?[]:[dir]),"--user-data-dir="+profile,"--disable-gpu"],timeout:30000})
  try{
    const page=await app.firstWindow()
    await page.getByRole("banner").waitFor()
    await app.evaluate(({app,BrowserWindow,screen},{profile,data})=>{
      const [parent]=BrowserWindow.getAllWindows()
      if(app.getPath("userData")!==profile||!parent||BrowserWindow.getAllWindows().length!==1)
        throw Error("expected a single isolated main window")
      const secondary=screen.getAllDisplays().find(d=>d.id!==screen.getPrimaryDisplay().id&&
        d.workArea.width>=1140&&d.workArea.height>=860)
      parent.setBounds({x:secondary?secondary.workArea.x+10:Math.min(...screen.getAllDisplays().map(d=>d.bounds.x))-1300,
        y:secondary?secondary.workArea.y+10:20,width:1140,height:860})
      parent.focus()
      app.setupEmbedded(parent,data)
    },{profile,data})
    await page.getByLabel("任务目标",{exact:true}).waitFor()
    assert.equal(new URL(page.url()).pathname.split("/").at(-1),"index.html")
    assert.equal(await page.evaluate(()=>typeof window.personalText),"undefined")
    return app
  }catch(error){
    await app.close()
    throw error
  }
}

// Provide a native gesture to the real preload. A DOM click cannot authorize
// this action.
export async function sendPlain(app){
  await app.evaluate(async({app,BrowserWindow})=>{
    const {parent}=app.fixture
    const view=parent.contentView.children[0].webContents
    if(BrowserWindow.getAllWindows().length!==1||!view.isFocused())throw Error("expected embedded text input")
    const target=await view.executeJavaScript(`(()=>{
      const button=document.querySelector("button[data-plain-ticket]:enabled")
      if(!button||button.innerText!=="发送")throw Error("missing direct send")
      button.scrollIntoView({block:"center"})
      const r=button.getBoundingClientRect()
      return {x:Math.floor(r.x+r.width/2),y:Math.floor(r.y+r.height/2)}
    })()`)
    for(const type of ["mouseDown","mouseUp"])view.sendInputEvent({...target,type,button:"left",clickCount:1})
  })
}
