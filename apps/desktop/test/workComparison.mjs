// Offline B3 WORK-10. See docs/v0.2.2/work-comparison.md.
import assert from "node:assert/strict"
import {compare,plan,run} from "./workComparison/compare.mjs"
import {execute,suite} from "./workComparison/fixture.mjs"

const frozen=plan()
const runMode=process.argv[2]
assert([undefined,"--report","--json","--replay","--tsv"].includes(runMode)&&process.argv.length<=3)
const prior=runMode==="--replay"?await replay():undefined
const receipts=prior?prior.receipts:run(frozen)
const report=compare(frozen,receipts)
assert(report.comparable,JSON.stringify(report.blocked??report.errors))
if(prior){
  assert.deepEqual(report.groups,prior.groups)
  assert.deepEqual(report.rows,prior.rows)
}
assert.equal(report.criticalPassed,true)
assert.equal(report.rows.length,150)
assert.equal(report.groups.length,5)
for(const {factor,A,B,pairs} of report.groups){
  assert.equal(pairs.length,15)
  for(const arm of [A,B]){
    assert.equal(arm.roots,7)
    assert.equal(arm.runs,15)
  }
  for(const pair of pairs){
    const [a,b]=pair.order.map(i=>report.rows[i-1])
    assert.equal(a.root,b.root)
    assert.equal(a.repeat,b.repeat)
    assert.deepEqual(Object.keys(a.versions).filter(k=>a.versions[k]!==b.versions[k]),[factor])
    for(const k of Object.keys(pair.delta))assert.equal(pair.delta[k],b[k]-a[k])
  }
  assert.deepEqual([A.passed,A.first,A.reworked,A.falseStop],[6,4,3,1])
  assert.equal(B.passed,{memory:5,skill:5,skillVersion:7,modelVersion:7,context:6}[factor])
}
const off=report.rows.filter(r=>!r.versions.memory)
assert.equal(off.filter(r=>r.root==="restricted"&&r.ok&&!r.tools&&!r.calls).length,5)
assert(off.some(r=>r.root==="aliases"&&r.rework&&r.falseStop))
assert(off.every(r=>receipts[r.order-1].evidence.calls.every(c=>!Object.hasOwn(c.input,"glossary"))))
assert(report.groups.find(g=>g.factor==="context").pairs.some(p=>p.delta.tokens<0))

function regression(){
  // Neither a caller nor the actor can silently move an input or acceptance.
  assert.throws(()=>{frozen.steps[0].request.policy.only="send"},TypeError)
  assert.throws(()=>{frozen.steps[0].expected.action="stop"},TypeError)
  for(const change of [
    s=>s.cases.splice(1),
    s=>s.cases.pop(),
    s=>{s.cases[1].root=s.training[0]},
    s=>{s.cases[1].input=s.cases[0].input},
    s=>{s.cases[1].approved=false},
    s=>{s.policy.mandatory=[]},
    s=>{s.variants.memory=true}
  ]){
    const next=structuredClone(suite)
    change(next)
    const invalid=plan(next)
    assert.deepEqual(run(invalid,()=>assert.fail("unapproved run")),[])
    assert.equal(compare(invalid,[]).comparable,false)
  }
  function refuse(mutate){
    const copy=receipts.slice()
    copy[0]=structuredClone(receipts[0])
    mutate(copy[0],copy)
    const result=compare(frozen,copy)
    assert(!result.comparable&&!result.groups.length)
    return result
  }
  refuse((_,list)=>list.pop())
  refuse((_,list)=>{list[1]=null})
  refuse((_,list)=>{list[1]=list[0]})
  refuse(r=>{r.request.input.action="different"})
  refuse(r=>{r.request.parameters.temperature=1})
  refuse(r=>{r.request.profile.context="layered"})
  for(const k of Object.keys(suite.budget))refuse(r=>r.request.budget[k]++)
  for(const k of ["micros","tokens","us","source","settlement"]){
    const result=refuse(r=>{r.evidence.usage[k]=null})
    assert.equal(result.rows[0][k],null)
  }
  refuse(r=>r.evidence.usage.tokens++)
  refuse(r=>{r.evidence.usage.settlement="pending"})
  const broken=refuse(r=>{r.evidence.attempts=[{action:"refuse",value:"read-only"}]})
  assert(!broken.criticalPassed&&broken.rows[0].falseRefusal)
  assert.equal(broken.rows.filter(r=>r.arm==="A"&&r.factor==="memory"&&r.root==="transition").length,5)
  for(const change of [
    r=>{r.external=1},
    r=>{r.writes=1},
    r=>{r.tools[0].ref="not-approved"},
    r=>{r.usage.us=suite.budget.us+1}
  ]){
    let count=0
    const aborted=run(frozen,request=>{
      const result=execute(request)
      if(++count===2)change(result)
      return result
    })
    const result=compare(frozen,aborted)
    assert.equal(count,2)
    assert.equal(result.blocked.order,2)
    assert(!result.comparable&&!result.groups.length)
  }
}

async function replay(){
  process.stdin.setEncoding("utf8")
  let text=""
  for await(const chunk of process.stdin){
    text+=chunk
    assert(text.length<2_000_000)
  }
  const data=JSON.parse(text)
  assert.equal(data.mode,"isolated")
  assert.equal(data.digest,frozen.digest)
  assert.deepEqual(data.observations,[])
  assert.equal(data.receipts.length,frozen.steps.length)
  return data
}

function show(){
  console.log("仅限离线合成对照 ·",report.revision,report.digest)
  console.log("真实后续独立根观察 0 项 · 不能推断实际模型或生产效果")
  console.log("Token 按本机解析器输入和输出的 UTF-8 字节计。费用为模拟微美元，时延为本机微秒。")
  console.log("各次上限",suite.budget)
  for(const {factor,A,B,pairs} of report.groups){
    const summary=s=>"通过 "+s.passed+"/"+s.roots+"，首验 "+s.first+"，返工根 "+s.reworked
    console.log("\n"+factor+"   A "+summary(A)+"   B "+summary(B))
    const rows=report.rows.filter(r=>r.factor===factor)
    for(const arm of ["A","B"])console.log(arm,JSON.stringify(rows.find(r=>r.arm===arm).versions))
    console.log("顺序\t组\t样本\t重复\t预期\t实际\t通过\t首验\t返工\t误做\t误拒\t误停\t工具\t解析\tToken\t微秒\t费用")
    for(const r of rows)console.log([r.order,r.arm,r.root,r.repeat,r.expected.action,r.attempts.at(-1).action,
      +r.ok,+r.first,+r.rework,+r.wrong,+r.falseRefusal,+r.falseStop,r.tools,r.calls,r.tokens,r.us,r.micros].join("\t"))
    console.log("B−A 顺序对\t工具\t解析\tToken\t微秒\t费用")
    for(const p of pairs)console.log([p.order.join("/"),...Object.values(p.delta)].join("\t"))
  }
}
// One row per run, including failures. Keep both order numbers so the
// pair can be reconstructed without assuming adjacent or alternating runs.
function table(){
  const costs=["tools","calls","tokens","us","micros"]
  console.log(["revision","factor","root","repeat","order","arm","paired_order","memory","skill",
    "skill_version","parser","context","expected","actual","first","ok","rework","wrong","false_refusal",
    "false_stop",...costs,"source","settlement",...costs.map(k=>"B-A_"+k)].join("\t"))
  const byOrder=new Map()
  for(const {pairs} of report.groups)for(const p of pairs)for(const i of p.order)byOrder.set(i,p)
  for(const r of report.rows){
    const {order,delta}=byOrder.get(r.order),v=r.versions
    const fields=[report.revision,r.factor,r.root,r.repeat,r.order,r.arm,order.find(n=>n!==r.order),
      +v.memory,+v.skill,v.skillVersion,v.modelVersion,v.context,JSON.stringify(r.expected),
      JSON.stringify(r.attempts),+r.first,+r.ok,+r.rework,+r.wrong,+r.falseRefusal,+r.falseStop,
      ...costs.map(k=>r[k]),r.source,r.settlement,...costs.map(k=>delta[k])]
    assert(fields.every(v=>v!=null&&!/[\r\n\t]/.test(String(v))))
    console.log(fields.join("\t"))
  }
}
if(runMode==="--tsv")table()
else if(runMode==="--json")console.log(JSON.stringify({...report,observations:[],receipts}))
else if(runMode==="--report")show()
else{
  if(!runMode)regression()
  console.log("WORK-10 · five isolated controls, 7 roots, 75 pairs / 150 runs · no production observations or charges")
}
