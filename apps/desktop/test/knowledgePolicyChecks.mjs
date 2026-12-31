import assert from "node:assert/strict"
import {build} from "esbuild"

const modules=["shared/projectTasks","shared/knowledgePolicy","shared/knowledgeLocale","shared/uiLocale",
  "electron/extensions/projectExtensions"]
const bundle=await build({stdin:{contents:modules.map(path=>'export * from "./'+path+'"').join("\n"),
  resolveDir:process.cwd(),loader:"ts"},bundle:true,write:false,format:"esm",platform:"node"})
const {validKnowledgeLimit,matchesPlan,knowledgeNotes,knowledgeLocale,applyLocale,text,projectExtensions,canRetireSuperseded}=
  await import("data:text/javascript;base64,"+Buffer.from(bundle.outputFiles[0].text).toString("base64"))
for(const enabled of [false,true])for(const maintenance of [false,true]){
  assert.equal(canRetireSuperseded({enabled,maintenance}),enabled||maintenance)
  assert.equal(canRetireSuperseded({enabled,maintenance,lookupOnly:true}),false)
}
assert.equal(canRetireSuperseded(undefined),false)
assert.equal(canRetireSuperseded({enabled:"true",maintenance:1}),false)
for(const raw of ["0","1","8000"])assert(validKnowledgeLimit(raw))
for(const raw of [""," ","\ufeff","0\r\n","00","-1","1.1","1e3","8001","0".repeat(4096),"1".repeat(4097)])
  assert(!validKnowledgeLimit(raw))
for(const [from,to] of [[0,31],[127,159],[0x61c,0x61c],[0x200e,0x200f],[0x2028,0x202e],[0x2066,0x2069]])
  for(let code=from;code<=to;code++)assert(!validKnowledgeLimit("1"+String.fromCharCode(code)))

const picks=["optional","fixed","optional","current"].map((mode,i)=>({mode,seal:String(i).repeat(64)}))
const knowledge=[1,3].map(n=>({name:"entry"+n,version:n,seal:picks[n].seal,filename:"doc",sourceVersion:2}))
const route={knowledge,knowledgePolicy:["unavailable","used","capacity","used"].map((status,i)=>({status,mode:picks[i].mode}))}
assert(matchesPlan(route,picks))
for(const bad of [{knowledge:knowledge.slice(1)},{knowledge:[...knowledge].reverse()},
  {knowledgeBlocked:true},{knowledgePolicy:route.knowledgePolicy.slice(1)},
  {knowledgePolicy:route.knowledgePolicy.map(p=>({...p,mode:"fixed"}))}])
  assert(!matchesPlan({...route,...bad},picks))
for(const [column,locale] of ["zh-CN","en","zh-TW"].entries()){
  applyLocale(locale)
  for(const [key,values] of Object.entries(knowledgeLocale)){
    const args=key==="kp.which"?{project:"A",index:1,count:2}:{}
    assert.equal(text(key,args),values[column].replace(/\{(\w+)\}/g,(_,name)=>String(args[name])))
  }
  const lines=knowledgeNotes(route)
  assert(lines[0].includes(text("kp.unavailable"))&&lines[2].includes(text("kp.capacity")))
  assert(lines[1].includes("entry1 v1")&&lines[3].includes("entry3 v3"))
  assert.deepEqual(knowledgeNotes({...route,knowledgeBlocked:true}),[text("kp.blocked")])
}

const space="a".repeat(32)
let enabled=false,focused=true,rev=1,writes=0
const host=projectExtensions(async({input})=>{
  if(input.action!=="get")writes++
  return {space,revision:7,knowledgeCapacity:{revision:rev,bytes:8000}}
},()=>assert.fail("unexpected dialog"),()=>focused,()=>enabled)
const get=()=>host.settings({action:"get",space},1)
const set=extra=>host.settings({action:"capacity",space,revision:1,bytes:300,...extra},1)
assert(!(await get()).knowledgeCapacity)
await assert.rejects(set())
enabled=true
await get()
for(const bytes of [-1,1.1,8001,NaN,"5",null])await assert.rejects(set({bytes}))
await assert.rejects(set({settings:{}}))
await assert.rejects(set({space:"b".repeat(32)}))
focused=false
await assert.rejects(set())
focused=true
enabled=false
await assert.rejects(set())
enabled=true
rev++
await assert.rejects(set())
assert.equal(writes,0)
// A late, already-committed response may not retarget a different editor.
// Reopening the same project must also invalidate the original callback.
for(const switchTo of ["other","same","unfocused"]){
  const other=switchTo==="other"?"b".repeat(32):space
  const entered=Promise.withResolvers(),resume=Promise.withResolvers()
  let foreground=true
  const mutations=[]
  const racing=projectExtensions(async({input})=>{
    if(input.action==="get")return {space:input.space,revision:1,knowledgeCapacity:{revision:4,bytes:8000}}
    mutations.push(input.space)
    if(mutations.length===1){entered.resolve();await resume.promise}
    return {space:input.space,revision:1,knowledgeCapacity:{revision:5,bytes:input.bytes}}
  },()=>assert.fail("unexpected dialog"),()=>foreground,()=>true)
  const resize=space=>racing.settings({action:"capacity",space,revision:4,bytes:200},1)
  await racing.settings({action:"get",space},1)
  const pending=resize(space)
  await entered.promise
  if(switchTo==="unfocused")foreground=false
  else await racing.settings({action:"get",space:other},1)
  resume.resolve()
  await assert.rejects(pending,/ERR_APPROVAL_STALE/)
  assert.deepEqual(mutations,[space])
  if(switchTo==="other"){
    assert.equal((await resize(other)).knowledgeCapacity.revision,5)
    assert.deepEqual(mutations,[space,other])
  }
}
console.log("Knowledge: three locales, malformed limits, policy binding, skipped slots, authority loss and CAS guards passed")
