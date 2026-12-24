// Private helper used only by isolated Win32 integration tests.
import assert from "node:assert/strict"
import {copyFile,readFile,writeFile} from "node:fs/promises"
import {basename,dirname,join,resolve} from "node:path"
import {isolated,pairedDesktop} from "./runtimeFixture.mjs"

export async function nativeRuntime(base,fresh=false){
  assert(isolated&&process.argv[4],"expected paired isolated binaries")
  const driver=resolve(process.argv[4])
  assert.match(basename(driver),/^agent_daemon-[a-f0-9]+\.exe$/)
  const profile=join(base,fresh?"Centaurus 2.9 Preview":"profile")
  const env={...process.env,...(fresh?{LOCALAPPDATA:base}:{}),CENTAURUS_ATTACH_FIXTURE:profile}
  const fixture=await pairedDesktop(base,profile,fresh)
  const daemon=join(dirname(fixture.app),"agent-daemon.exe")
  const main=join(fixture.app,"dist","main.cjs")
  await copyFile(driver,daemon)
  await writeFile(main,";("+libtestBridge.toString()+")();\n"+await readFile(main,"utf8"))
  await fixture.seal()
  return {...fixture,daemon,env,profile}
}

// Adapt libtest's invocation and status line. No changes to desktop startup,
// pipe authentication, pairing, IPC, rendering or the user's handoff gesture.
function libtestBridge(){
  const childProcess=require("node:child_process")
  const {PassThrough}=require("node:stream")
  const spawn=childProcess.spawn
  childProcess.spawn=function(file,args,options){
    if(args?.[0]!=="desktop-resident")return spawn.apply(this,arguments)
    const first=args.length===3&&args[2]==="--first-profile"
    if((!first&&args.length!==2)||args[1]!==process.env.CENTAURUS_ATTACH_FIXTURE)throw Error("unexpected profile")
    const child=spawn(file,["--exact","runtime::protocol::attach::tests::desktop_helper",
      "isolated-package-flow",...(first?["fresh-package"]:[]),"--nocapture","--test-threads=1"],options)
    const raw=child.stdout,frames=new PassThrough()
    let started=false
    raw.on("data",chunk=>{
      const index=started?0:chunk.indexOf(123)
      if(index>=0){started=true;frames.write(chunk.subarray(index))}
    })
    raw.on("end",()=>frames.end())
    raw.on("error",error=>frames.destroy(error))
    Object.defineProperty(child,"stdout",{value:frames})
    return child
  }
}
