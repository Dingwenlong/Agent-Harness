// A clean project cannot reactivate a retired local model source.
// No Studio, model package, account or network access is needed.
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
  const {home:space}=await send("space.list")
  const {settings}=await send("context.command",{input:{space,action:"get"}})
  assert.equal(settings.model,"off")
  for(const model of ["installed","bundled"]){
    await assert.rejects(send("context.command",{input:{space,action:"set",revision:1,settings:{...settings,model}}}),/ERR_INVALID/)
  }
  assert.equal((await send("context.command",{input:{space,action:"get"}})).revision,1)
  assert.ok(!(await readdir(dir)).some(n=>n.startsWith("studio")))
  console.log("Retired model sources cannot activate inference or change project policy")
}finally{
  child.stdin.end()
  await exit
  await rm(dir,{recursive:true,force:true,maxRetries:5})
}
