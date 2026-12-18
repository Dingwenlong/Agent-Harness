// A synthetic personal receipt is the only model input. The real Rust workspace
// uses a private database and is restarted before recovering each result.
import assert from "node:assert/strict"
import { spawn } from "node:child_process"
import { createInterface } from "node:readline"
import { createHash } from "node:crypto"
import { mkdtemp, readFile, readdir, rm } from "node:fs/promises"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import { pathToFileURL } from "node:url"
import { build } from "esbuild"

const profile=await mkdtemp(join(tmpdir(),"centaurus-plan-"))
const daemon=resolve("../../target/release",process.platform==="win32"?"agent-daemon.exe":"agent-daemon")
const sha=body=>createHash("sha256").update(body).digest("hex")
const log=[]
let session
async function close() {
  if(!session)return
  const {child,closed}=session
  session=undefined
  child.stdin.end()
  assert.equal(await closed,0)
}
async function studio(command) {
  if(!session){
    const child=spawn(daemon,["workspace",join(profile,"studio.sqlite3")],{
      stdio:["pipe","pipe","inherit"],windowsHide:true,timeout:30000
    })
    const closed=new Promise(resolve=>child.once("close",resolve))
    const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]()
    session={child,closed,lines}
  }
  log.push(command)
  session.child.stdin.write(JSON.stringify(command)+"\n")
  const line=await session.lines.next()
  assert(!line.done,"Rust workspace ended unexpectedly")
  const {ok,error}=JSON.parse(line.value)
  assert(!error,error)
  return ok
}
const state=()=>studio({op:"state"})
const writes=()=>log.filter(c=>c.op==="mode_submit"||c.op==="inspect_selection")
const bytes=async id=>Buffer.from((await studio({op:"read",id})).data,"base64")
const live=()=>true
try {
  const file=join(profile,"gate.mjs")
  await build({platform:"node",format:"esm",bundle:true,outfile:file,stdin:{
    resolveDir:process.cwd(),
    contents:'export * from "./workPlan"; export * from "./electron/workCopy"; export * from "./electron/planGate"'
  }})
  const {parseWorkPlan:parse,planningInput,planningGoal,isPlanningInput,candidates,copyWorkAnswer,createPlanGate,reservedPlanKey}=
    await import(pathToFileURL(file).href)
  const report='[["materials","创意"],["knowledge","会议"],["report","准备简报"]]'
  const inspect='[["materials","*"],["inspect","版本核对"]]'
  const text=planningInput("请按确认过的要求做一份简报。")
  assert(isPlanningInput(text))
  assert(!isPlanningInput(planningInput(" ")))
  assert.deepEqual(parse(report),{materials:"创意",knowledge:"会议",action:"report",title:"准备简报"})
  assert.deepEqual(parse(inspect),{materials:"*",knowledge:null,action:"inspect",title:"版本核对"})
  const draftGoal="根据会议简报写一份发言稿"
  const draftText=planningInput("准备简报，再"+draftGoal)
  const legacy=planningInput("准备简报，再"+draftGoal,1)
  const altered=draftText.replace("Plan v2","Plan v1")
  const addDraft=(plan,goal)=>JSON.stringify([...JSON.parse(plan),["draft",goal]])
  const draftReport=addDraft(report,draftGoal)
  const metadataGoal="根据资料检查统计写一份核查说明"
  const draftInspect=addDraft(inspect,metadataGoal)
  const inspectText=planningInput("检查版本，再"+metadataGoal)
  assert(isPlanningInput(legacy)&&isPlanningInput(draftText))
  assert.equal(planningGoal(legacy),"准备简报，再"+draftGoal)
  assert.equal(planningGoal(draftText),planningGoal(legacy))
  assert(!isPlanningInput(altered))
  assert.equal(planningGoal(altered),undefined)
  assert.deepEqual(parse(report,legacy),parse(report))
  assert.deepEqual(parse(inspect,legacy),parse(inspect))
  assert.deepEqual(parse(draftReport,draftText),{...parse(report),draft:draftGoal})
  assert.deepEqual(parse(draftInspect,inspectText),{...parse(inspect),draft:metadataGoal})
  assert.equal(parse(addDraft(report,"稿".repeat(100)),draftText)?.draft,"稿".repeat(100))
  for(const input of [legacy,altered,"普通对话",planningInput("  ")]){
    assert.equal(parse(draftReport,input),undefined)
    assert.equal(parse(draftInspect,input),undefined)
  }
  for(const invalid of [""," "," 写稿","写稿 ","稿".repeat(101),"写稿\n指令","写稿\u0000","写\u202e稿",
    "../private","C:\\docs\\note","https://example.org","www.example.org","<script>alert(1)</script>",
    "javascript:alert(1)","$(echo test)",null,{},42])
    assert.equal(parse(addDraft(report,invalid),draftText),undefined)
  for(const invalid of [addDraft(draftReport,draftGoal),addDraft(draftInspect,metadataGoal),
    addDraft(inspect,"读取全部文件正文写一份核查说明"),addDraft(inspect,metadataGoal+"。"),
    '[["materials","*"],["draft","写稿"]]',
    '[["materials","*"],["draft","写稿"],["report","简报"]]',
    '[["materials","*"],["knowledge","会议"],["inspect","版本核对"],["draft","根据资料检查统计写一份核查说明"]]',
    '[["materials","*"],["report","简报"],["draft","写稿",true]]'])
    assert.equal(parse(invalid,draftText),undefined)
  for(const invalid of [null,{},'[]',report+" OK",'~~~'+inspect+'~~~',report+" ".repeat(2048),
    '{"op":"run","approved":true}', '[["materials","*"],["shell","run"]]',
    '[["materials","*"],["knowledge","*"],["inspect","核对"]]',
    '[["report","a"],["materials","*"]]', '[["materials","*"],["report","a",true]]',
    '[["materials",4],["report","a"]]', '[["materials","*"],["report","a"],["report","b"]]',
    report.replace("创意","../private"),report.replace("创意","a".repeat(25)),
    report.replace("会议",""),report.replace("准备简报","a".repeat(41)),
    report.replace("准备简报","核对\u202e标题"),report.replace("准备简报","<script>")])
    assert.equal(parse(invalid),undefined)
  for(const cmd of [{key:"wp1_any"},{task:{key:"wp1_any"}},{draft:{key:"wp1_any"}},{key:new String("wp1_wrapped")}])
    assert(reservedPlanKey(cmd))
  for(const key of ["wp2-r1-b2-o3","wp2-i4-b5-o6"]){
    for(const cmd of [{op:"run",key},{op:"inspect_selection",key},{op:"chief_start",task:{key}},
      {op:"mode_submit",draft:{key}},{op:"code_start",task:{key}},{op:"project_start",task:{key}}])
      assert(reservedPlanKey(cmd))
    assert(!reservedPlanKey({op:"chief_cancel",key}))
  }
  assert(!reservedPlanKey({op:"mode_submit",draft:{key:"manual-task"}}))

  const receipt={id:"a".repeat(32),status:"completed",outcome:"accepted",text,answer:report}
  const save=async (source,confirm=live)=>{
    let details,proof
    const asset=await copyWorkAnswer(source.id,async()=>({items:[source]}),live,
      async d=>{details=d;return confirm(d)},studio,
      (id,digest,plan)=>{proof={id:source.id,asset:id,digest,plan}})
    assert.equal(asset,proof?.asset)
    if(proof){
      assert.equal(details.planned,!!proof.plan)
      assert.equal(proof.digest,sha(source.answer))
    }
    return proof
  }
  assert.equal(await save(receipt,()=>false),undefined)
  await assert.rejects(()=>save({...receipt,outcome:"pending"}),e=>e==="ERR_POLICY_CHANGED")
  const changing={...receipt}
  await assert.rejects(()=>save(changing,()=>{changing.text="普通回答";return true}),e=>e==="ERR_POLICY_CHANGED")
  assert.equal(log.length,0)
  const prompts=[]
  let approve=()=>true,focused=true
  const make=(send=studio)=>createPlanGate(send,async(message,detail)=>{
    prompts.push({message,detail})
    return approve()
  },()=>focused,profile)
  const offer=(gate,proof)=>gate.offer(proof.id,proof.asset,proof.digest,proof.plan)
  const gate=make()
  for(const source of [{...receipt,id:"b".repeat(32),text:"普通对话，即使回答恰好符合格式"},
                       {...receipt,id:"c".repeat(32),answer:"[]"},
                       {...receipt,id:"1".repeat(32),text:legacy,answer:draftReport}]){
    const proof=await save(source)
    assert.equal(proof.plan,undefined)
    assert.equal(offer(gate,proof),undefined)
  }
  const drafted=await save({...receipt,id:"2".repeat(32),text:draftText,answer:draftReport})
  assert.deepEqual(drafted.plan,parse(draftReport,draftText))
  assert.equal(offer(gate,drafted).plan.draft,draftGoal)
  assert.equal(writes().length,0)
  const proof=await save(receipt)
  const offered=offer(gate,proof)
  const initial=await state()
  const home=initial.boards[0],board=home.id
  const fileId=initial.assets.find(a=>a.name.includes("创意")).id
  const other=(await studio({op:"board",name:"另一个画布"})).result
  const note=(await studio({op:"note",name:"创意补充.md",text:"日期由组长核实。"})).result
  const rule=async (board,name,active=true,requires=null)=>{
    const id=(await studio({op:"propose",board,draft:{name,kind:"rule",source:note,quote:"组长",
      body:"请先核对日期。",aliases:["会议规范"],previous:null,requires}})).result
    if(active)await studio({op:"review_atom",board,id,decision:"approve"})
    return id
  }
  const atom=await rule(board,"时间要求")
  const sub=await rule(board,"时间复核",true,atom)
  const pending=await rule(board,"草案",false)
  const foreign=await rule(other,"外部规则")
  const local=candidates(await state(),board,offered.plan)
  assert.deepEqual(local.files.map(a=>a.id),[fileId])
  assert.deepEqual(local.knowledge.map(a=>a.id).sort(),[atom,sub].sort())
  const choice={token:offered.token,board,revision:home.revision,inputs:[fileId],atoms:[atom]}
  const status=async (gate,selection,want)=>assert.equal((await gate.run(selection)).status,want)
  for(const bad of [{approved:true},{op:"run"},{token:"fake"},{revision:0},{inputs:[fileId,fileId]},
    {inputs:[]},{atoms:[atom,atom]},{board:"1"},{inputs:[-1]}])
    await status(gate,{...choice,...bad},"expired")
  for(const bad of [{inputs:[note]},{atoms:[]},{atoms:[pending]},{atoms:[sub]},{atoms:[foreign]},{board:other}])
    await status(gate,{...choice,...bad},"changed")
  assert.equal(prompts.length,0)
  const before=await state()
  approve=()=>false
  await status(gate,choice,"cancelled")
  assert.deepEqual(await state(),before)
  assert.match(prompts.at(-1).detail,/时间要求/)
  assert(!prompts.at(-1).detail.includes("外部规则"))
  approve=async()=>{await studio({op:"rename",board,name:"已改名"});return true}
  await status(gate,choice,"changed")
  approve=async()=>{await studio({op:"save",board,revision:choice.revision,scene:home.scene});return true}
  await status(gate,choice,"changed")
  choice.revision=(await state()).boards.find(b=>b.id===board).revision
  approve=async()=>{await studio({op:"review_atom",board,id:sub,decision:"retire"});return true}
  await status(gate,{...choice,atoms:[atom,sub]},"changed")
  approve=()=>{focused=false;return true}
  await status(gate,choice,"expired")
  focused=true
  assert.equal(writes().length,0)

  approve=live
  const creating=gate.run(choice)
  await status(gate,choice,"busy")
  const result=await creating
  assert.equal(result.status,"created")
  const after=await state()
  assert.equal(after.mode_tasks.length,1)
  const [task]=after.mode_tasks
  assert.equal(result.row,"mode:"+task.id)
  assert.equal(task.outcome,"pending")
  assert.deepEqual(task.atoms,[atom])
  assert.equal(task.covered,1)
  const body=await bytes(task.output)
  assert.equal(sha(body),task.hash)
  assert.match(body.toString(),/请先核对日期/)
  assert.match(body.toString(),/海岸线/)
  assert(prompts.at(-1).detail.includes(task.hash))
  assert(reservedPlanKey(writes()[0]))
  const count=prompts.length
  gate.reset()
  await status(gate,choice,"expired")
  await close()
  const restored=make()
  const retry={...choice,token:offer(restored,await save(receipt)).token}
  await status(restored,{...retry,board:other},"elsewhere")
  const badBody=make(async cmd=>cmd.op==="read"?{data:"YWJj"}:studio(cmd))
  await status(badBody,{...retry,token:offer(badBody,proof).token},"changed")
  assert.deepEqual(await restored.run(retry),{...result,status:"existing"})
  assert.equal(prompts.length,count)
  assert.equal(writes().length,1)

  const inspectProof=await save({...receipt,id:"d".repeat(32),answer:inspect,text:planningInput("核对版本")})
  const checking={...choice,token:offer(gate,inspectProof).token,atoms:[],inputs:[fileId,home.scene.nodes[0].id]}
  const toggle=async enabled=>studio({op:"plugin_configure",id:"asset-inspector",enabled,
    expected_revision:(await state()).plugins.revision})
  approve=async()=>{await toggle(false);return true}
  await status(gate,checking,"disabled")
  await status(gate,checking,"disabled")
  assert.equal(writes().length,1)
  await toggle(true)
  const untrusted=make(async command=>{
    const value=await studio(command)
    if(command.op==="tool_describe")value.permissions.push("network")
    return value
  })
  const dialogs=prompts.length
  await status(untrusted,{...checking,token:offer(untrusted,inspectProof).token},"disabled")
  assert.equal(prompts.length,dialogs)
  approve=live
  const checked=await gate.run(checking)
  assert.equal(checked.status,"created")
  const inspected=await state()
  assert.equal(inspected.jobs.length,1)
  const [job]=inspected.jobs
  assert.equal(job.plugin.tool,"harness.asset-inspector.inspect")
  assert.equal(job.state,"pending")
  assert.equal(checked.row,"job:"+job.id)
  assert.deepEqual(job.inputs,checking.inputs)
  assert.equal(sha(await bytes(job.output)),inspected.assets.find(a=>a.id===job.output).hash)
  assert.match(prompts.at(-1).detail,/harness\.asset-inspector\.inspect/)
  assert.equal(writes().length,2)
  const hints=join(profile,"work-receipts")
  const names=await readdir(hints)
  assert.equal(names.length,1)
  const hint=JSON.parse(await readFile(join(hints,names[0]),"utf8"))
  assert.deepEqual(Object.keys(hint).sort(),["digest","id"])
  assert.equal(hint.id,job.id)
  assert.match(hint.digest,/^[a-f0-9]{64}$/)
  await close()
  const reopened=make()
  const next={...checking,token:offer(reopened,inspectProof).token}
  await status(reopened,{...next,board:other},"elsewhere")
  assert.deepEqual(await reopened.run(next),{...checked,status:"existing"})
  assert.equal(writes().length,2)

  // Interrupt after SQLite has committed. Never auto-submit again; a new
  // foreground session identifies the original row by its operation key.
  const another=await save({...receipt,id:"e".repeat(32)})
  const lost=make(async cmd=>{
    const response=await studio(cmd)
    if(cmd.op==="mode_submit")throw Error("lost response")
    return response
  })
  const request={...choice,token:offer(lost,another).token,
    revision:inspected.boards.find(b=>b.id===board).revision}
  await status(lost,request,"unknown")
  assert.equal(writes().length,3)
  await close()
  const recovered=make()
  await status(recovered,{...request,token:offer(recovered,another).token},"existing")
  assert.equal((await state()).mode_tasks.length,2)
  assert.equal(writes().length,3)
  // A bad read-back of a committed artifact is not a successful delivery
  // and must not cause a second plugin dispatch or a false recovery hint.
  const secondCheck=await save({...receipt,id:"f".repeat(32),answer:inspect})
  const mismatch=make(async command=>{
    const response=await studio(command)
    return command.op==="read"?{data:"YWJj"}:response
  })
  await status(mismatch,{...checking,revision:request.revision,token:offer(mismatch,secondCheck).token},"unknown")
  assert.equal(writes().length,4)
  assert.equal((await state()).jobs.length,2)
  assert.deepEqual(await readdir(hints),names)
  assert(!log.some(c=>["search","mode_decide","decide","run","chief_start"].includes(c.op)))
  assert(!JSON.stringify(log).includes(text))
  console.log("Plan grammar, local scope, approvals, report, plugin evidence, replay and recovery passed")
}finally{
  try{await close()}finally{await rm(profile,{recursive:true,maxRetries:5})}
}
