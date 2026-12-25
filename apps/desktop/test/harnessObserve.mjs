// Invoked by the isolated Rust peer fixture. Only the test runner and the
// injected line transport use Node. Compile the independent consumer for Web.
import {build} from "esbuild"
import {spawn} from "node:child_process"
import {once} from "node:events"
import {createInterface} from "node:readline"
import {fileURLToPath} from "node:url"
import assert from "node:assert/strict"

const [driver,profile,appRoot,space]=process.argv.slice(2)
assert(driver&&profile&&appRoot&&/^[0-9a-f]{32}$/.test(space))
const bundle=await build({entryPoints:[fileURLToPath(new URL("harnessConsumer.ts",import.meta.url))],
  platform:"browser",bundle:true,format:"esm",write:false})
const {observe,consume}=await import("data:text/javascript;base64,"+Buffer.from(bundle.outputFiles[0].contents).toString("base64"))

// libuv supplements a missing child's Path from its own environment on
// Windows. Remove it in this isolated test runner after loading esbuild.
delete process.env.PATH
const env=Object.fromEntries(Object.entries(process.env).filter(([name])=>
  !["PATH","NODE_OPTIONS","ELECTRON_RUN_AS_NODE"].includes(name.toUpperCase())))
const peer=spawn(driver,["--exact","runtime::protocol::flow_tests::multiple::peer","project-peer-fixture",
  "--nocapture","--test-threads=1"],{env,windowsHide:true,stdio:["pipe","pipe","inherit"]})
const exit=once(peer,"close")
const input=createInterface({input:peer.stdout})[Symbol.asyncIterator]()
const controller=new AbortController()
let notify,client,ended=false
peer.once("exit",()=>notify?.("disconnected"))
const timeout=setTimeout(()=>peer.kill(),20000)
async function read(){
  for(;;){
    const line=await input.next()
    assert(!line.done,"observer EOF")
    const pos=line.value.indexOf("OBSERVE=")
    if(pos!==-1)return JSON.parse(line.value.slice(pos+8))
  }
}
try{
  peer.stdin.write([profile,appRoot,space,"observe",""].join("\n"))
  const ops=[]
  const reader=observe({
    description:await read(),
    onLost(f){notify=f;return ()=>{notify=undefined}},
    async request(request){
      ops.push(request.op)
      peer.stdin.write(JSON.stringify(request)+"\n")
      const reply=await read()
      if(request.op==="events.next"){
        assert(["idle","changed"].includes(reply.status))
        controller.abort()
      }
      if(request.op==="events.cancel")ended=reply.status==="cancelled"
      return reply
    }
  },space)
  const app=await consume(reader,()=>{controller.abort()})
  client=app.client
  assert(app.page.live&&!client.can("task.submit")&&!client.can("task.get"))
  assert((await client.changes(controller.signal).next()).done)
  assert.deepEqual(ops,["project.open","project.snapshot","events.next","events.cancel"])
  assert(ended)
}finally{
  client?.disconnect()
  peer.stdin.end()
  const [status]=await exit
  clearTimeout(timeout)
  assert.equal(status,0)
}
console.log("R2-05 standalone TypeScript observer: scoped snapshot, bounded read and cancel passed")
