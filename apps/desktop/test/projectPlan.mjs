import assert from "node:assert/strict"
import { createHash } from "node:crypto"
import { build } from "esbuild"

// Test the same parser used by the isolated UI and the main process, without
// opening a model session or touching a personal library.
const {outputFiles}=await build({
  stdin:{resolveDir:process.cwd(),contents:'export * from "./shared/projectPlan"; export * from "./shared/workPlan"; export * from "./electron/tasks/projectCopy"; export * from "./electron/tasks/workCopy"; export * from "./electron/tasks/projectLoop"'},
  bundle:true,format:"esm",platform:"node",write:false
})
const {projectInput,projectGoal,isProjectInput,parseProjectPlan:parse,planningInput,planningGoal,parseWorkPlan,
  copyProjectAnswer,copyWorkAnswer,ProjectLoop,prepareLoopExit,projectExitGuard}=
  await import("data:text/javascript;base64,"+Buffer.from(outputFiles[0].contents).toString("base64"))

const goal="帮我准备周五的例会\n列一份有先后顺序的清单。"
const input=projectInput(goal)
// Paired with the Rust parser's independent v1 prefix fixture.
assert.equal(Buffer.byteLength(projectInput("")),1230)
assert.equal(createHash("sha256").update(projectInput("")).digest("hex"),
  "ebc9f899a645a0bd975b2d2d180ded9018989e2fbc2299f9eef4b9db050a46bc")
assert(input.startsWith("Centaurus Project Plan v1\n"))
assert.equal(input,projectInput("")+goal)
assert.equal(projectGoal(input),goal)
assert.equal(projectGoal(input.replace("本机工具","外部工具")),undefined)
assert.equal(isProjectInput(input),true)
assert.equal(isProjectInput(goal),false)
assert.equal(projectGoal(null),undefined)
assert.equal(projectGoal(projectInput("🌱".repeat(500))),"🌱".repeat(500))
for(const invalid of [""," "," start","end\n","a\tb","a\rb","\u2065a","a\u200bb","\ud800","🌱".repeat(501)]){
  const bad=projectInput(invalid)
  assert(isProjectInput(bad))
  assert.equal(projectGoal(bad),undefined)
}

const tools=(action,title="资料")=>JSON.stringify([["materials","*"],[action,title]])
const list=(items,title="准备工作")=>JSON.stringify([["checklist",title,items]])
const items=["确定时间","向参会人征集议题","整理议程 🌱"]
assert.deepEqual(parse(list(items)),{action:"checklist",title:"准备工作",items})
for(const action of ["report","patch","review"]){
  assert.deepEqual(parse(tools(action)),{action,title:"资料"})
}
for(const version of [1,2]){
  const old=planningInput(goal,version)
  assert.equal(projectGoal(old),undefined)
  assert.equal(isProjectInput(old),false)
  assert.equal(planningGoal(input),undefined)
  // Both formats can contain report. The verified request selects the grammar.
  assert(parseWorkPlan(tools("report"),old))
  assert.equal(parseWorkPlan(tools("report"),input),undefined)
}

const twelve=Array.from({length:12},(_,i)=>String(i))
assert.equal(parse(list(twelve)).items.length,12)
const full=Array.from({length:6},(_,i)=>String(i)+"a".repeat(79))
assert.equal(parse(list([...full,"b".repeat(14)])).items.length,7)
assert.equal(parse(list(["🌱".repeat(80)],"🌱".repeat(60))).title,"🌱".repeat(60))
const boundary=tools("report")+" ".repeat(4096-Buffer.byteLength(tools("report")))
assert.equal(parse(boundary).action,"report")
for(const malformed of [
  null,{},[],42,"","[]","{}","not json",boundary+" ",tools("review")+"解释",
  "~~~"+tools("report")+"~~~",tools("inspect"),tools("shell"),tools("draft"),
  '[["materials","*"],["knowledge","*"],["report","知识"]]',
  '[["materials","*"],["report","标题"],["draft","补充"]]',
  '[["materials","path"],["review","检查"]]',
  '[["materials","*",1],["patch","补丁"]]',
  '[["materials","*"],["report","标题",{"approved":true}]]',
  '[["materials","*"],["checklist","清单"]]',
  '[["checklist","清单",["一"],"extra"]]',
  '[["report","标题"]]',"[[1,2,3]]","[null]","[[],[]]",
  list("only"),list([]),list([1]),list(["重复","重复"]),list([...twelve,"13"]),
  list([...full,"b".repeat(15)]),list(["🌱".repeat(81)]),list(["A;B"]),list(["A；B"]),
  tools("review","🌱".repeat(61)),tools("report",null),list(items,["array"]),
]){
  assert.equal(parse(malformed),undefined)
}
for(const invalid of [""," "," leading","trailing ","a\nb","a\tb","a\u202eb","a\u2066b","a\u2029b","\udfff"]){
  assert.equal(parse(list([invalid])),undefined)
  assert.equal(parse(list(items,invalid)),undefined)
  assert.equal(parse(tools("review",invalid)),undefined)
}
// A local grant is specific to the approved answer and profile. It must not
// survive an evidence change during the native confirmation.
const origin="a".repeat(64), answer=tools("report"), home="b".repeat(32), id="c".repeat(32)
const original={origin,text:input,answer}
const hash=createHash("sha256").update(answer).digest("hex")
let writes=0
const bridge={target:async()=>({space:home,name:"测试项目"}),save:async(space,copy,live)=>{
  assert(live())
  assert.equal(space,home)
  assert.deepEqual(copy,{origin,goal,answer})
  writes++
  return {...copy,id,space,hash,action:"report",title:"资料",delivered:false}
}}
const yes=()=>true
assert.equal(await copyProjectAnswer(async()=>original,bridge,yes,()=>false),undefined)
for(const change of [{origin:"d".repeat(64)},{text:input+"!"},{answer:tools("review")}]){
  let approved=false
  const read=async()=>approved?{...original,...change}:original
  await assert.rejects(copyProjectAnswer(read,bridge,yes,()=>{approved=true;return true}))
}
for(const invalid of [{text:planningInput(goal)},{text:goal},{answer:"[]"},{origin:"invalid"}]){
  await assert.rejects(copyProjectAnswer(async()=>({...original,...invalid}),bridge,yes,yes))
}
let live=true
await assert.rejects(copyProjectAnswer(async()=>original,bridge,()=>live,()=>{live=false;return true}))
await assert.rejects(copyWorkAnswer(id,async()=>({items:[{id,text:input,answer,status:"completed",outcome:"accepted"}]}),
  yes,yes,()=>{writes++;throw Error("unexpected Studio operation")}))
assert.equal(writes,0)
assert.equal(await copyProjectAnswer(async()=>original,bridge,yes,summary=>summary.includes(hash)),id)
assert.equal(writes,1)
console.log("Project plan grammar, isolated request, copy, evidence changes and legacy route rejection passed")

// The trusted host now approves one immutable run, never a sequence of
// model decisions. A forged or partial reply must never become a delivery.
const session="e".repeat(32)
const output="本机结果"
const plan={id,space:home,session,hash,goal,action:"report",title:"资料"}
const ref={id,space:home}
for(const mode of ["forged","wrong-goal","early-finish","overflow","quota","stop","paused","scope","hash","complete"]){
  const events=[]
  const send=async cmd=>{
    events.push(cmd)
    if(cmd.op==="agent.progress")return {stage:"paused",facts:[]}
    if(["agent.hold","agent.stop"].includes(cmd.op))return true
    assert.fail("Unexpected task operation "+cmd.op)
  }
  const loop=new ProjectLoop(id,home,send)
  let claimed=0,calls=0
  const channel=(confirm,signal,invoke,scope)=>{
    assert.deepEqual(scope,{space:home,session})
    return invoke(async(method,p)=>{
      calls++
      assert.equal(method,"text.loop_run")
      assert.deepEqual(p,{...ref,session,hash,sources:[]})
      const prompt={goal:mode==="wrong-goal"?"changed":goal,account:"ChatGPT 0001",model:"example",
        action:"report",maxCalls:6,seconds:600}
      if(mode!=="forged"){
        assert.equal(await confirm(prompt),1)
        assert.equal(await confirm(prompt),0)
      }
      if(mode==="quota")throw "ERR_PLAN_LIMIT"
      if(mode==="stop")return null
      if(mode==="paused"){
        assert.equal(await loop.hold(true),true)
        assert.equal((await loop.progress()).stage,"paused")
        assert.equal(await loop.hold(false),true)
        assert.equal(await loop.stop(),true)
        assert.equal(await loop.stop(),false)
        assert(signal.aborted)
        return null
      }
      if(mode==="early-finish")return {status:"done",action:"finish"}
      if(mode==="overflow")return {status:"done",facts:[{action:"inspect",count:1048577,extra:0}]}
      return {...ref,session:mode==="scope"?id:session,plan:{hash},outcome:"pending",output,
        hash:mode==="hash"?hash:createHash("sha256").update(output).digest("hex")}
    })
  }
  let front=true
  const promise=loop.run(plan,[],channel,yes,()=>front,()=>{claimed++;front=false})
  if(mode==="complete")assert.equal((await promise).output,output)
  else if(["stop","paused"].includes(mode))assert.equal(await promise,null)
  else await assert.rejects(promise,mode==="quota"?/ERR_PLAN_LIMIT/:/ERR_LOOP_INVALID/)
  assert.equal(calls,1)
  assert.equal(claimed,["forged","wrong-goal"].includes(mode)?0:1)
  assert.deepEqual(events,mode==="paused"?[
    {op:"agent.hold",...ref,paused:true},{op:"agent.progress",...ref},
    {op:"agent.hold",...ref,paused:false},{op:"agent.stop",...ref},
  ]:[])
}
// The Windows exit choice belongs to the exact run shown in the native
// dialog. Delayed Rust admission must not be interpreted as a handoff.
{
  const reads=[]
  let stage="authorizing"
  const job=ProjectLoop.attached(id,home,async cmd=>{
    reads.push(cmd)
    assert.deepEqual(cmd,{op:"agent.progress",...ref})
    return {stage,facts:[]}
  })
  const current=()=>job
  const pending=prepareLoopExit(job,current,false)
  assert.equal(reads.length,1)
  stage="planning"
  assert.equal(await pending,true)
  assert.equal(reads.length,2)
  for(stage of ["paused","executing","saving","stopping","unknown","authorizing"]){
    assert.equal(await prepareLoopExit(job,current,false,25),["paused","executing","saving"].includes(stage))
  }
  const stale=ProjectLoop.attached(id,home,async()=>assert.fail("wrong job"))
  assert.equal(await prepareLoopExit(job,()=>stale,true),false)
  assert.equal(await prepareLoopExit(job,()=>undefined,false),true)
  const blocked=ProjectLoop.attached(id,home,()=>new Promise(()=>{}))
  assert.equal(await prepareLoopExit(blocked,()=>blocked,false,25),false)
  const ended=ProjectLoop.attached(id,home,async()=>null)
  assert.equal(await prepareLoopExit(ended,()=>ended,false),true)
  const bad=ProjectLoop.attached(id,home,async()=>undefined)
  assert.equal(await prepareLoopExit(bad,()=>bad,false),false)
  let active
  const changed=active=ProjectLoop.attached(id,home,async()=>{
    active=stale
    return {stage:"executing",facts:[]}
  })
  assert.equal(await prepareLoopExit(changed,()=>active,false),false)
  const slowStop=ProjectLoop.attached(id,home,()=>new Promise(()=>{}))
  assert.equal(await prepareLoopExit(slowStop,()=>slowStop,true,25),false)
  const inactive=new ProjectLoop(id,home,()=>assert.fail("not approved"))
  assert.equal(await prepareLoopExit(inactive,()=>inactive,false),false)
  const stopping=ProjectLoop.attached(id,home,async cmd=>{
    assert.deepEqual(cmd,{op:"agent.stop",...ref})
    return true
  })
  assert.equal(await prepareLoopExit(stopping,()=>stopping,true),true)
  assert.equal(stopping.stopped(),true)
  const saving=ProjectLoop.attached(id,home,async cmd=>cmd.op==="agent.stop"?false:{stage:"saving",facts:[]})
  assert.equal(await prepareLoopExit(saving,()=>saving,true),false)
}
// Use the packaged handler with a deterministic offline dialog. Close and
// before-quit must share one choice. Re-entering quit cannot show it twice.
for(const response of [0,1,2,"lost","blocked"]){
  const job=ProjectLoop.attached(id,home,async()=>assert.fail("unexpected RPC"))
  let prompts=0,prevented=0,quit=0,errors=0,choice
  const event={preventDefault:()=>prevented++}
  const decisions=[]
  const close=projectExitGuard({
    background:()=>job,
    leave:async(run,stop)=>{
      decisions.push([run,stop])
      if(response==="lost")throw Error("pipe closed")
      return response!=="blocked"
    }
  },{
    closed:()=>false,
    choose:()=>new Promise(resolve=>{prompts++;choice=resolve}),
    quit:()=>{quit++;void close(event)},
    pending:()=>errors++,
  })
  const first=close(event)
  await close(event)
  assert.equal(prompts,1)
  choice(typeof response==="number"?response:1)
  await first
  assert.equal(prevented,2)
  assert.deepEqual(decisions,response===0?[]:[[job,response===2]])
  assert.equal(quit,Number(response===1||response===2))
  assert.equal(errors,Number(typeof response==="string"))
}
console.log("Single project grant, scope-bound replies, offline control and human handoff passed")
