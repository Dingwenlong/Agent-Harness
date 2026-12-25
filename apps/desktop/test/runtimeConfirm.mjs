// Unit-only. Use bundled application code with an in-memory DOM / IPC driver.
// This process never opens a real account, sends a request or starts a worker.
import assert from "node:assert/strict"
import {createHash,webcrypto} from "node:crypto"
import {build} from "esbuild"
import {EventEmitter} from "node:events"
import vm from "node:vm"
import {setTimeout as delay} from "node:timers/promises"

const {outputFiles}=await build({stdin:{contents:[
  'export * from "./shared/uiLocale"','export * from "./shared/reviewLanguage"',
  'export * from "./electron/runtime/applicationLocale"',
  'export * from "./electron/tasks/dispatch"'].join("\n"),resolveDir:process.cwd(),loader:"ts"},
  platform:"node",bundle:true,write:false,format:"esm"})
const {requestReview,renderReview,reviewBytes,packs,approved,applyLocale,uiLocale,applicationLocale,dispatchController}=
  await import("data:text/javascript;base64,"+Buffer.from(outputFiles[0].contents).toString("base64"))
const hash=(request,presentation)=>createHash("sha256").update(reviewBytes(request,presentation)).digest("hex")
const original="<b>不要变更</b>\nEnglish and 繁體中文 · 原文"
const base={account:"example",model:"model-A",text:original,instructions:"Policy: {authority}",seconds:120,maxBytes:65536}
const api={...base,vendor:"Gemini",account:"Gemini",instructions:"https://example.invalid"}
const tools={...api,tools:true,toolPolicy:"ask",guidance:"批准的提示",selection:{files:["x.md"],directory:[],knowledgeLocal:true}}
const step={...api,step:2,instructions:"file_excerpt"}
const expires=Date.now()+90_000
const issue=(lang,body=base)=>requestReview("f".repeat(32),expires,lang,body)
for(const locale of ["en","zh-CN","zh-TW"])for(const details of [base,api,tools,step]){
  const request=issue(locale,details)
  const shown=renderReview(request)
  assert.equal(shown.locale,locale)
  assert.equal(shown.fields.text,original)
  assert.equal(shown.fields.model,base.model)
  assert.equal(shown.fields.instructions,details.instructions)
  if(details===tools)assert(shown.fields.scope.includes("x.md"))
  const digest=hash(request,shown)
  const proof={id:request.id,presentation_digest:digest}
  applyLocale(locale==="en"?"zh-CN":"en")
  assert.deepEqual(renderReview(request),shown)
  assert(approved(proof,request,digest))
  assert(!approved(true,request,digest))
  assert(!approved({...proof,approved:true},request,digest))
  assert(!approved({...proof,id:"0".repeat(32)},request,digest))
  assert(!approved(proof,request,digest,expires))
  const changed={...shown,fields:{...shown.fields,meter:""}}
  assert(!approved(proof,request,hash(request,changed)))
  assert.notEqual(hash({...request,details:{...details,text:"other"}},shown),digest)
}
const request=issue("en")
const fallback=structuredClone(packs)
fallback.en.strings.meter=" \t "
assert.deepEqual(renderReview(request,fallback),renderReview(issue("zh-CN")))
delete fallback.en.strings.meter
assert.deepEqual(renderReview(request,fallback),renderReview(issue("zh-CN")))
delete fallback["zh-CN"].strings.meter
assert.throws(()=>renderReview(request,fallback))
for(const incompatible of [{explanation:0},{resource:0},{required:[...request.required,"extra_fee"]},
  {required:request.required.slice(1)},{expiresAt:Date.now()},{expiresAt:Date.now()+130_000},
  {details:{...base,quota:3}},{details:{...base,seconds:121}},{details:{...base,maxBytes:999}},
  {details:{...tools,toolPolicy:"silent"}},{details:{...step,step:6}},{details:{...step,instructions:"unrecognized"}}]){
  assert.throws(()=>renderReview({...request,...incompatible}))
}
for(const bad of [p=>p.en.version++,p=>p.en.explanation--,p=>p.en.strings.heading="Send to {other}",
  p=>p.en.strings.meter+=" {cost_v2}",p=>p.en.strings.heading+="}",p=>p.en.strings.yes+="\0hidden"]){
  const replacement=structuredClone(packs)
  bad(replacement)
  assert.throws(()=>renderReview(request,replacement))
}

const preload=await build({entryPoints:["electron/window/reviewPreload.ts"],bundle:true,write:false,
  format:"cjs",platform:"node",external:["electron"]})
class Node extends EventEmitter{
  hidden=false
  disabled=false
  clientHeight=120
  scrollTop=0
  scrollHeight=120
  clientWidth=500
  scrollWidth=500
  addEventListener(name,fn){this.on(name,fn)}
  focus(){}
  setAttribute(key,value){this[key]=value}
  getAttribute(key){return this[key]}
  getClientRects(){return this.hidden?[]:[{}]}
}
function show(req){
  const ipcRenderer=new EventEmitter(),window=new Node(),events=[]
  ipcRenderer.send=(channel,value)=>events.push({channel,value})
  const ids=new Map()
  const get=id=>{
    if(!ids.has(id))ids.set(id,new Node())
    return ids.get(id)
  }
  const document={getElementById:get,documentElement:{dataset:{}}}
  get("disclosure").scrollHeight=480
  get("yes").disabled=true
  vm.runInNewContext(preload.outputFiles[0].text,{window,document,process:{argv:[]},TextEncoder,
    crypto:webcrypto,require:()=>({ipcRenderer})})
  window.emit("DOMContentLoaded")
  ipcRenderer.emit("personal-text-details",{},req)
  const click=(trusted=true)=>get("yes").emit("click",{isTrusted:trusted})
  const bottom=()=>{get("disclosure").scrollTop=360;get("disclosure").emit("scroll")}
  return {get,events,click,bottom,document}
}
{
  const {get,events,click,bottom,document}=show(request)
  assert.equal(document.documentElement.lang,"en")
  assert.equal(get("text").textContent,original)
  assert.equal(get("yes").disabled,true)
  click()
  bottom()
  assert.equal(get("yes").disabled,false)
  click(false)
  assert.deepEqual(events,[])
  click();click()
  for(let i=0;i<20&&!events.length;i++)await delay(5)
  assert.equal(events.length,1)
  assert(approved(events[0].value,request,hash(request,renderReview(request))))
}
for(const mutate of [view=>view.get("meter").hidden=true,view=>view.get("text").textContent="different",
  view=>view.document.documentElement.lang="zh-TW",view=>view.get("scope").scrollWidth=800]){
  const view=show(request)
  view.bottom()
  mutate(view)
  view.click()
  assert.equal(view.events.length,0)
}
{
  const view=show({...request,resource:0})
  view.bottom()
  assert(view.get("yes").disabled)
  view.click()
  view.get("no").emit("click")
  assert.equal(view.events.length,1)
  assert.equal(view.events[0].value,false)
}

// LANG-09. A notification from a second client refreshes ordinary UI during
// review, without replacing the disclosure, extending its TTL or granting it.
{
  let changed,saved={uiLocale:"zh-CN",revision:1}
  const host=applicationLocale(()=>{},async()=>assert.fail("unexpected pending operation"))
  await host.attach({
    closed:new Promise(()=>{}),
    onLocaleChanged(fn){changed=fn;return ()=>{changed=undefined}},
    async locale({op}){
      if(op==="settings.locale.recover")return {pending:0,receipts:[]}
      assert.equal(op,"settings.locale.get")
      return saved
    }
  })
  for(const next of ["en","zh-TW","zh-CN"]){
    const current=saved.uiLocale
    assert.equal(uiLocale(),current)
    const req=requestReview(String(saved.revision).repeat(32),expires,uiLocale(),{...tools,text:(original+"\n").repeat(48)})
    const shown=renderReview(req),digest=hash(req,shown)
    const view=show(req),scroll=view.get("disclosure")
    scroll.scrollTop=180
    scroll.emit("scroll")
    saved={uiLocale:next,revision:saved.revision+1}
    changed(saved.revision)
    await new Promise(resolve=>setImmediate(resolve))
    assert.equal(uiLocale(),next)
    assert.equal(view.document.documentElement.lang,current)
    assert.equal(view.document.title,shown.title)
    for(const [id,text] of Object.entries(shown.fields))assert.equal(view.get(id).textContent,text)
    assert.equal(scroll.scrollTop,180)
    assert.equal(view.get("yes").disabled,true)
    view.click()
    assert.deepEqual(view.events,[])
    view.bottom()
    view.click()
    for(let i=0;i<20&&!view.events.length;i++)await delay(5)
    assert.equal(view.events.length,1)
    const proof=view.events[0].value
    const alternate=hash(req,renderReview({...req,locale:next}))
    assert(!approved({...proof,presentation_digest:alternate},req,digest))
    assert(approved(proof,req,digest))
    assert(!approved(proof,req,digest,expires))
    assert.equal(show(issue(uiLocale())).document.documentElement.lang,next)
  }
  host.dispose()
}

// The original Rust desktop-dispatch v1 transcript accepts no unrecognized
// field and is invalidated even if a native dialog remains open across lock.
const gate={action:"hold",run_id:"1".repeat(64),expected_revision:1,expected_gate_revision:1,guard:"2".repeat(64)}
const store={record(){return true},clear(){},list(){return []}}
for(const override of [{explanation_version:0},{fee:"new"},{detail:""},null]){
  let prompted=0
  const calls=[]
  const controller=dispatchController(async command=>{
    calls.push(command.op)
    if(command.op==="dispatch.cancel")return true
    assert.equal(command.op,"dispatch.prepare")
    return {title:"原单",dispatch:gate,explanation_version:1,detail:"风险披露",operation_id:"3".repeat(32),
      scope_id:"4".repeat(64),request_digest:"5".repeat(64),challenge_id:"6".repeat(32),expires_at:Date.now()+100000,...override}
  },()=>true,async()=>{prompted++;controller.clear();return true},()=>store)
  const {token}=controller.issue(gate,"a".repeat(32),"b".repeat(32),()=>true)
  await assert.rejects(controller.act(token),/ERR_APPROVAL_STALE/)
  assert.equal(prompted,override?0:1)
  assert(!calls.includes("dispatch.hold"))
}
console.log("Desktop approvals: frozen 3-language groups, required risks, immutable originals, read-to-end, one trusted click and C2 invalidation passed")
