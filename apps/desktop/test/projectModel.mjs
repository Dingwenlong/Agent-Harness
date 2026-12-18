// Optional offline acceptance. Pass a packaged daemon with a pinned bundled
// model directory beside it. No Studio, account, user profile or network.
import {spawn} from "node:child_process"
import assert from "node:assert/strict"
import {mkdtemp,rm,readdir} from "node:fs/promises"
import {tmpdir} from "node:os"
import {join,resolve} from "node:path"
import {createInterface} from "node:readline"
import {once} from "node:events"

const path=resolve(process.argv[2])
const dir=await mkdtemp(join(tmpdir(),"ct-project-model-"))
const child=spawn(path,["local-tasks",join(dir,"tasks.sqlite3")],{windowsHide:true,stdio:["pipe","pipe","inherit"]})
const exit=once(child,"exit")
const replies=createInterface({input:child.stdout})[Symbol.asyncIterator]()
async function send(op,fields={}){
  child.stdin.write(JSON.stringify({op,...fields})+"\n")
  const {value}=await replies.next()
  assert.ok(value,"daemon closed")
  const result=JSON.parse(value)
  assert.ok(!result.error,op+" "+result.error)
  return result.ok
}
try{
  await send("task_space_v1",{owner:"a".repeat(32),create:true})
  const {home:space,spaces:[{session,revision}]}=await send("space.list")
  const {settings}=await send("context.command",{input:{space,action:"get"}})
  const profile=await send("context.command",{input:{space,action:"set",revision:1,settings:{...settings,model:"bundled"}}})
  const goal="请用一句中文写一条明天上午九点开会的通知。"
  const id="b".repeat(32)
  const generation=await send("session.save",{input:{id:session,space,generation:1,goal:"",model:"local",kind:"",sources:[],
    message:{goal,response:"本机处理",edit:false}}})
  const draft={id,space,session,revision,generation,action:"checklist",mode:"work",goal,sources:[],policy:profile.revision,executor:"write"}
  const preview=await send("task.mode.preview",{draft})
  assert.equal(preview.routing.network,false)
  assert.equal(preview.routing.billing,"device")
  assert.equal(preview.routing.maxModelCalls,3)
  const item=await send("task.mode.submit",{draft,digest:preview.digest})
  const input={id,space,action:"advance",op_key:"c".repeat(32),revision:item.revision}
  const task=await send("task.control",{input})
  assert.equal(task.state,"completed",JSON.stringify({reason:task.reason,units:task.units}))
  assert.equal(task.outcome,"pending")
  assert.equal(task.spent,1)
  assert.equal(task.modelSpent,3)
  assert.equal(task.modelLimit,12)
  assert.deepEqual(task.units.map(u=>[u.state,u.used]),[["completed",1],["completed",1],["completed",1]])
  assert.equal(task.units[1].inputHash,task.units[0].outputHash)
  assert.equal(task.units[2].inputHash,task.units[1].outputHash)
  assert.ok(task.output.length>0)
  assert.deepEqual(await send("task.receipt",{input}),task)
  assert.ok(!(await readdir(dir)).some(n=>n.startsWith("studio")))
  console.log("Pinned Qwen local planning, generation, independent review and receipt passed")
}finally{
  child.stdin.end()
  await exit
  await rm(dir,{recursive:true,force:true,maxRetries:5})
}
