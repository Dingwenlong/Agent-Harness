// Synthetic records only. Exercise the real Electron hosts and file checks.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {mkdtemp,rm,readFile,writeFile} from "node:fs/promises"
import {tmpdir} from "node:os"
import {basename,dirname,join,resolve} from "node:path"
import {build} from "esbuild"

const bundle=await build({stdin:{resolveDir:process.cwd(),loader:"ts",contents:
  ["learningHost","botHost","roleTemplate","methodDiff"].map(n=>'export * from "./electron/tasks/'+n+'"').join("\n")},
  bundle:true,platform:"node",format:"esm",write:false})
const {botHost,learningHost,exchangeTemplate,validateTemplate,methodDiff}=await import(
  "data:text/javascript;base64,"+Buffer.from(bundle.outputFiles[0].contents).toString("base64"))
const sha=s=>createHash("sha256").update(s).digest("hex")
const space="1".repeat(32),other="2".repeat(32),member="3".repeat(32),second="4".repeat(32)
const source=sha("source"),target=sha("target"),task="5".repeat(32),use="6".repeat(32),method=sha("guide")
const guide={kind:"directory",id:method,version:"1.0.0",digest:sha("one"),checks:[],name:"Guide",body:"Inspect scope",
  scope:"shared",recipient:null,granted:true,disabled:false}
const check={...guide,kind:"skill",id:"8".repeat(32),name:"Checklist",version:2,digest:sha("two"),checks:["coverage"]}
const ops=[],prepared=[]
const workflow={task,revision:0,name:"Workflow",version:1,title:"Scoped request",changed:false,checks:["coverage"],
  state:"active",failures:0,scenarios:1,candidate:false,gate:"examples",stamp:sha("observed")}
let evidence=1
const key={kind:guide.kind,id:guide.id,version:guide.version,digest:guide.digest}
const permission={method:key,name:"#"+key.digest.slice(0,12),usage:"shared"}
let grantLabel="Alice"
const journal={workspace:sha("workspace"),registration_ref:sha("reg"),client_id:sha("client"),
  list:()=>ops,record:p=>ops.push(p),clear:p=>assert.equal(ops.shift(),p)}
const caps=["memory_read_v1","memory_decision_v1","learning_read_v1","learning_decision_v1","learning_maintenance_v1"]
const actions=["operation.get","learning.status","memory.list","memory.correct","memory.revoke","learning.preview",
  "learning.propose","learning.withdraw","learning.list"]
const current=()=>true
const digest=sha("request")
const send=async m=>{
  const q=m.request
  if(m.op==="bot.read"){
    if(q.action==="bot.list"||q.action==="bot.binding.list")return {items:[member,second].map(bot_id=>({bot_id}))}
    if(q.action==="learning.authorizations"){
      assert.equal(m.space,space)
      return q.page===64?{items:[permission]}:{items:[{...permission,recipient:member,label:grantLabel,body:"redacted"}],next:64}
    }
    if(q.action==="bot.binding.get")return {bot_id:member,available:true,binding:{binding_rev:2},skills:[
      {name:guide.name,body:guide.body,digest:guide.digest,version:guide.version,slug:guide.id,private:"secret"}]}
    if(q.action==="learning.list"){
      assert.equal(m.space,space)
      if(q.kind==="workflow")return {items:[workflow]}
      if(q.page===4||q.page===5)return {methods:[{...check,retired:true,...q.page===5&&{gate:"eligible",source_task:task}}],history:[{task,bot_id:q.recipient,ordinal:1,
        action:"check",use_id:use,retired:true,name:check.name,version:check.version,digest:check.digest}]}
      const row={task,bot_id:q.recipient,ordinal:1,action:"adopt",use_id:use,
        name:guide.name,version:guide.version,digest:guide.digest}
      return {methods:[{...check,source_task:task},guide],next:4,history:[row,
        {...row,ordinal:2,action:"view",use_id:"7".repeat(32)},{...row,task:other,action:"view",use_id:"9".repeat(32)}]}
    }
    if(q.action==="memory.list")return {items:[
      {kind:"new_member",target,revision:1,usage:"note",content:"draft",source,source_rev:2},
      {kind:"attribution",target:source,revision:2,usage:"note",content:"confirmed"}]}
    if(q.action==="learning.preview")return {target:source,root:task,evidence,use_id:q.use_id??null,title:"Synthetic",
      count:3,kind:q.use_id?"method":"task",expected:q.use_id?0:2}
  }
  if(m.op==="bot.prepare"){prepared.push(q);return {intent_ref:"9".repeat(32),request_digest:digest,expires_ms:Date.now()+10000}}
  if(m.op==="bot.commit")return {action:m.action,status:"accepted",request_digest:digest,target,accepted_ms:1,
    revision:1,result_digest:sha("done"),bot_id:member,op_ref:sha("op"),target_id:"a".repeat(32)}
  assert.fail("unexpected request")
}
const bots=botHost(send,journal.workspace,[...caps,"bot_trial_v1","bot_receipt_v1","bot_read_v1","assignment_request_v1"],
  ["operation.get","bot.list","bot.binding.list","bot.trial","bot.binding.get","assignment.request"],journal,true)
const learning=learningHost(send,caps,actions,journal,true,bots)
const read=request=>learning.invoke(false,space,{domain:"project",...request},current)
const apply=request=>learning.invoke(true,space,{domain:"project",action:"learning.propose",expected:0,...request},current)
const roster=await bots.invoke(false,space,{action:"bot.binding.list"},current)
const [recipient,another]=roster.items.map(r=>r.bot_id)
const menu=()=>read({action:"learning.list",recipient})
const grant=(token,usage,bot=recipient)=>apply({kind:"method",method:token,usage,recipient:bot})
const first=await menu()
await assert.rejects(read({action:"learning.list"}))
await assert.rejects(read({action:"learning.list",recipient,page:-1}))
assert.equal((await read({action:"learning.list",recipient,origin:task})).methods[0].fromTask,true)
await assert.rejects(read({action:"learning.list",recipient,origin:space}))
assert.equal(first.next,4)
assert.equal(first.methods.length,2)
assert.deepEqual(first.history.map(h=>h.group),[1,1,2])
for(const raw of [member,task,use,method,check.id])assert(!JSON.stringify(first).includes(raw))
const token=first.methods[1].token
guide.scope="private";guide.recipient=second
await assert.rejects(menu())
guide.scope="shared";guide.recipient=null
await assert.rejects(grant(token,"remove",another))
await assert.rejects(grant(method,"remove"))
await assert.rejects(grant(token,"private"))
await assert.rejects(grant(token,"shared"))
await assert.rejects(learning.invoke(false,other,{action:"learning.list",recipient,domain:"project"},current))
guide.body="changed"
await assert.rejects(grant(token,"disable"))
guide.body="Inspect scope"
assert.equal(prepared.length,0)
await grant(token,"remove")
assert.deepEqual(prepared.at(-1),{domain:"project",action:"learning.propose",expected:0,kind:"method",
  method:{kind:"directory",id:method,version:guide.version,digest:guide.digest},usage:"remove",recipient:member})
await assert.rejects(grant(token,"remove"))
await grant((await menu()).methods[1].token,"disable")
assert(!("recipient" in prepared.at(-1)))
const retired=await read({action:"learning.list",recipient,page:first.next})
assert.equal(retired.methods[0].retired,true)
assert.equal(retired.methods[0].body,"")
await assert.rejects(read({domain:"bot",bot_id:recipient,action:"learning.preview",use:retired.history[0].use}))
await assert.rejects(grant(retired.methods[0].token,"shared"))
await grant(retired.methods[0].token,"remove")
assert.equal(prepared.at(-1).method.id,check.id)
// Legacy grant, no matching proof. Even a newly eligible gate cannot make
// the old grant usable or disclose stale source / checks to the renderer.
const missingProof=()=>read({action:"learning.list",recipient,page:5,origin:task})
const old=await missingProof()
const [card]=old.methods
assert.equal(card.gate,"eligible")
assert.equal(card.retired,true)
assert.equal(card.body,"")
assert.deepEqual(card.checks,[])
assert(!("fromTask" in card))
assert.equal(card.slug,card.token)
const oldSkill={slug:card.slug,version:card.version,digest:card.digest}
await assert.rejects(bots.invoke(true,space,{action:"bot.trial",bot_id:recipient,skills:[oldSkill]},current))
await assert.rejects(read({domain:"bot",bot_id:recipient,action:"learning.preview",use:old.history[0].use}))
await assert.rejects(grant(card.token,"shared"))
await grant(card.token,"remove")
assert.equal(prepared.at(-1).recipient,member)
await grant((await missingProof()).methods[0].token,"disable")
assert.equal(prepared.at(-1).usage,"disable")
assert(!("recipient" in prepared.at(-1)))
guide.scope="none";guide.granted=false
for(const choice of ["private","shared"]){
  await grant((await menu()).methods[1].token,choice)
  assert.equal(prepared.at(-1).usage,choice)
}
guide.scope="shared";guide.granted=true
const {methods,history}=await menu()
const route={domain:"bot",bot_id:recipient}
const preview={action:"learning.preview",use:history[0].use}
await assert.rejects(read(preview))
await assert.rejects(read({...preview,...route,bot_id:another}))
const observed=await read({...preview,...route})
await apply({...route,preview:observed.preview})
assert.equal(prepared.at(-1).use_id,use)
assert.equal(prepared.at(-1).task,task)
const skills=methods.map(({slug,version,digest})=>({slug,version,digest}))
const trial=bot_id=>bots.invoke(true,space,{action:"bot.trial",bot_id,skills},current)
await assert.rejects(trial(another))
await trial(recipient)
assert.deepEqual(prepared.at(-1).skills.map(s=>s.slug),[check.id,method])
const assignment=(token,expected=2)=>bots.invoke(true,space,
  {action:"assignment.request",expected,bot_id:recipient,adopt:[token]},current)
await assert.rejects(assignment(method))
await assert.rejects(assignment(skills[1].slug))
const bound=await bots.invoke(false,space,{action:"bot.binding.get",bot_id:recipient},current)
assert(!JSON.stringify(bound).includes("secret"))
await assert.rejects(assignment(bound.skills[0].slug,1))
await assignment(bound.skills[0].slug)
assert.deepEqual(prepared.at(-1).adopt,[guide.digest])

const list=()=>read({action:"memory.list"})
const [draft,item]=(await list()).items
assert.notEqual(draft.source,source)
assert.equal(draft.source,item.target)
assert.equal((await read({action:"learning.preview",task})).source,item.target)
const candidate={source:item.target,source_rev:2,kind:"new_member",content:"draft"}
await assert.rejects(apply({...candidate,source_rev:1}))
await assert.rejects(apply({...candidate,source}))
await assert.rejects(apply({...candidate,kind:"role"}))
await apply({...candidate,target:draft.target,expected:1})
assert.equal(prepared.at(-1).target,target)
assert.equal(prepared.at(-1).source,source)
await apply({...candidate,kind:"routine",source:(await list()).items[1].target})
assert.equal(prepared.at(-1).kind,"routine")
await apply({kind:"role",content:"template draft"})
assert.equal(prepared.at(-1).kind,"role")
const capture=async()=>({kind:"count",slot:"Total",receipt:(await read({action:"learning.preview",task,step:"count"})).preview})
const checks=["Inputs","Success","Exception","Failure"]
const demo={steps:[await capture()],checks,verify:true}
const teach=(example,verify=async()=>true)=>learning.teach(space,task,example,current,verify)
const before=prepared.length
await assert.rejects(teach({...demo,steps:[{...demo.steps[0],kind:"inspect"}]}))
await assert.rejects(teach({...demo,checks:[...checks.slice(0,3),""]}))
assert.match(await teach({...demo,checks:[...checks.slice(0,3),""],verify:false},assert.fail),/Total/)
await assert.rejects(learning.teach(other,task,demo,current,assert.fail))
await assert.rejects(learning.teach(space,other,demo,current,assert.fail))
for(const content of ["password=demo","sk-1234567890","密钥：demo","C:\\secret","/tmp/private"]){
  await assert.rejects(apply({kind:"role",content}))
  await assert.rejects(teach({...demo,steps:[{...demo.steps[0],slot:content}]}))
}
assert.equal(await teach(demo,async()=>false),undefined)
assert.equal(await teach(demo),"Total · 2")
await assert.rejects(teach(demo,async()=>{evidence++;return true}))
await assert.rejects(teach({...demo,verify:false},assert.fail))
const refreshed={...demo,steps:[await capture()]}
learning.discardTeaching()
await assert.rejects(teach(refreshed,assert.fail))
assert.equal(prepared.length,before)
const maintenance=learningHost(send,caps,actions,journal,false,bots)
const hidden=(await maintenance.invoke(false,space,{domain:"project",action:"memory.list"},current)).items[0]
assert.equal(hidden.content,"")
assert(!("source" in hidden))
await maintenance.invoke(true,space,{domain:"project",action:"learning.withdraw",kind:"new_member",
  target:hidden.target,expected:1},current)
assert.deepEqual(prepared.at(-1),{action:"learning.withdraw",domain:"project",target,expected:1})
// No Bot chooser, method body, or reusable member handles needed to revoke.
for(const requested of [false,true]){
  const only=learningHost(send,requested?caps:["learning_maintenance_v1"],
    [...actions.filter(a=>a!=="learning.list"),"learning.authorizations"],journal,requested)
  assert.equal(only.available.bots,false)
  assert.equal(only.available.authorizations,true)
  const access=(page=0)=>only.invoke(false,space,{domain:"project",action:"learning.authorizations",page},current)
  const change=(authorization,usage,extra={},project=space)=>only.invoke(true,project,
    {action:"learning.propose",domain:"project",kind:"method",authorization,expected:0,usage,...extra},current)
  const first=await access()
  const token=first.items[0].token
  assert.equal(first.next,64)
  assert.doesNotMatch(JSON.stringify(first),new RegExp([key.digest,key.id,member,"redacted"].join("|")))
  await assert.rejects(access(-1))
  for(const choice of ["private","shared","disable"])await assert.rejects(change(token,choice))
  await assert.rejects(change(token,"remove",{recipient:second}))
  await assert.rejects(change(token,"remove",{},other))
  grantLabel="Bob"
  await assert.rejects(change(token,"remove"))
  grantLabel="Alice"
  await change(token,"remove")
  const expected={action:"learning.propose",domain:"project",kind:"method",expected:0,method:key}
  assert.deepEqual(prepared.at(-1),{...expected,usage:"remove",recipient:member})
  await assert.rejects(change(token,"remove"))
  const version=(await access(first.next)).items[0].token
  await assert.rejects(change(version,"remove"))
  await change(version,"disable")
  assert.deepEqual(prepared.at(-1),{...expected,usage:"disable"})
}
const expired=(await menu()).methods[0].token
bots.clear()
await assert.rejects(grant(expired,"remove"))
assert.equal(ops.length,0)

const prior={version:1,body:"a\nb\nc",digest:sha("a\nb\nc")}
assert.match(methodDiff("a\nd\nc",2,prior),/− b\n\+ d$/)
assert.throws(()=>methodDiff("a",1,prior))
assert.throws(()=>methodDiff("a",2,{...prior,digest:sha("changed")}))
const template={format:"centaurus.role.v1",role:"Review",inputs:"Checklist",deliverable:"Notes",limits:"Local only",
  methods:["Review order"],tools:["Unavailable tool"]}
assert.deepEqual(validateTemplate(template),template)
for(const extra of [{unexpected:1},{methods:["/tmp/file"]},{inputs:"C:\\secret"},{format:"v2"},
  {limits:"sk-1234567890123456789"},{deliverable:"<script>"},{role:"alert(1)"},{inputs:"node file.js"}])
    assert.throws(()=>validateTemplate({...template,...extra}))
const root=await mkdtemp(join(tmpdir(),"centaurus-handoff-"))
try{
  const path=join(root,"role.json")
  const approve=async(p,text)=>{assert.equal(p,path);assert.deepEqual(JSON.parse(text),template);return true}
  const exchange=(write,confirm=approve)=>exchangeTemplate(path,write,template,confirm,current)
  assert.equal(await exchange(true,async()=>false),undefined)
  await assert.rejects(readFile(path))
  assert.deepEqual(await exchange(true),template)
  const saved=await readFile(path)
  await assert.rejects(exchange(true))
  assert.deepEqual(await exchange(false),template)
  assert.deepEqual(await readFile(path),saved)
  await assert.rejects(exchange(false,async()=>{await writeFile(path,'{"extra":"changed"}');return true}))
  await writeFile(path,'{"role":"one","role":"two"}')
  await assert.rejects(exchange(false,assert.fail))
}finally{
  assert.equal(dirname(root),resolve(tmpdir()))
  assert.ok(basename(root).startsWith("centaurus-handoff-"))
  await rm(root,{recursive:true,force:true})
}
{
  const list=async()=> (await read({action:"learning.list",kind:"workflow"})).items[0]
  const row=await list()
  assert(!JSON.stringify(row).includes(task)&&!JSON.stringify(row).includes(workflow.stamp))
  const request={kind:"workflow",usage:"failure",content:"coverage",token:row.token,expected:0}
  const original=prepared.length
  for(const content of ["coverage\r\n","\u0000","\u007f","\u0085","\u061c","\u200e","\u200f","\u2028","\u202e","\u2066",
      "\u2069","\ufeff"," ","a".repeat(4096),"a".repeat(4097),"order"]){
    await assert.rejects(apply({...request,content}))
  }
  await assert.rejects(apply({...request,task}))
  await assert.rejects(apply({...request,usage:"automatic"}))
  await assert.rejects(apply({...request,token:task}))
  await assert.rejects(learning.invoke(true,other,{domain:"project",action:"learning.propose",...request},current))
  workflow.stamp=sha("changed")
  await assert.rejects(apply(request))
  assert.equal(prepared.length,original)
  const renewed={...request,token:(await list()).token}
  await apply(renewed)
  assert.deepEqual(prepared.at(-1),{domain:"project",action:"learning.propose",kind:"workflow",expected:0,task,usage:"failure",content:"coverage"})
  await assert.rejects(apply(renewed))
  Object.assign(workflow,{verdict:"failure",reason:"coverage",revision:1,changed:true})
  const stale=(await list()).token
  await assert.rejects(apply({...request,expected:1,token:stale}))
  await apply({action:"learning.withdraw",expected:1,kind:"workflow",token:stale})
  assert.equal(prepared.at(-1).task,task)
  const maintenance=learningHost(send,caps,actions,journal,false,bots)
  await assert.rejects(maintenance.invoke(false,space,{action:"learning.list",domain:"project",kind:"workflow"},current))
}
console.log("B3 method grants, workflow decisions, adoption, draft lifecycle, stale claims, proposal diff and role exchange passed")
