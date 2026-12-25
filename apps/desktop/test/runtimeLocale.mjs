import assert from "node:assert/strict"
import {build} from "esbuild"
import {bundle} from "./daemonFixture.mjs"

const {outputFiles}=await build({stdin:{contents:[
  'export * from "./shared/uiLocale"','export * from "./shared/desktopCopy"','export * from "./shared/historyLocale"',
  'export * from "./shared/workspaceLocale"','export * from "./shared/textSurfaceLocale"',
  'export * from "./shared/homeChatLocale"','export * from "./shared/homeChat"',
  'export {homeReply} from "./electron/models/homeChat"',
  'export * from "./electron/runtime/applicationLocale"'].join("\n"),resolveDir:process.cwd(),loader:"ts"},
  platform:"node",bundle:true,write:false,format:"esm"})
const {applicationLocale,desktopCopy,historyLocale,workspaceLocale,textSurfaceLocale,homeChatLocale,
  text,applyLocale,uiLocale,uiStatus,loadCopy,listenLocale,uiNumber,kindLabel,chatKind,chatError,homeReply}=
  await import("data:text/javascript;base64,"+Buffer.from(outputFiles[0].contents).toString("base64"))
const lines={...desktopCopy,...historyLocale,...workspaceLocale,...textSurfaceLocale,...homeChatLocale}
assert.equal(Object.keys(lines).length,[desktopCopy,historyLocale,workspaceLocale,textSurfaceLocale,homeChatLocale]
  .reduce((count,part)=>count+Object.keys(part).length,0),"duplicate language keys")
const flush=()=>new Promise(resolve=>setImmediate(resolve))
const exchanges=[]
let mode,rev=1,locale="zh-CN",listener,delay,pending=0,closed
const states=[]
let confirm=false
const confirmations=[]
const host=applicationLocale(next=>states.push(next),async(language,revision)=>{
  confirmations.push({language,revision})
  return confirm
})
const current=()=>host.invoke({action:"current"})
const choose=language=>host.invoke({action:"choose",language})
const count=op=>exchanges.filter(e=>e.op==="settings.locale."+op).length
const bridge={
  closed:new Promise(resolve=>{closed=resolve}),
  onLocaleChanged(fn){listener=fn;return ()=>{listener=undefined}},
  async locale(q){
    exchanges.push(q)
    switch(q.op){
      case "settings.locale.get":
        assert.deepEqual(Object.keys(q),["op"])
        if(["pairing_required","restore_required","other_session","offline"].includes(mode))throw Error(mode)
        return {uiLocale:mode==="invalid"?"en-US":locale,revision:rev}
      case "settings.locale.pair":case "settings.locale.restore":mode=undefined;return {uiLocale:locale,revision:rev}
      case "settings.locale.revoke":mode="pairing_required";return {revoked:true}
      case "settings.locale.recover":return {pending,receipts:[],
        ...(pending&&{unknown:{slot:"c".repeat(64),current:{uiLocale:locale,revision:rev}}})}
      case "settings.locale.resolve_unknown":
        assert.deepEqual(q,{op:"settings.locale.resolve_unknown",slot:"c".repeat(64)})
        pending=0
        return {status:"unknown",cleared:true}
      case "settings.locale.set":{
        assert.deepEqual(Object.keys(q).sort(),["expected_revision","op","uiLocale"])
        if(mode==="blocked")throw Error("pending_unwritable")
        if(mode==="readonly")throw Error("not_committed")
        if(mode==="unknown"){pending=1;throw Error("lost")}
        if(mode==="conflict"){locale="en";rev++;return {status:"conflict"}}
        assert.equal(q.expected_revision,rev)
        if(delay)await delay
        locale=q.uiLocale
        return {status:"committed",result_revision:++rev,result_locale:locale,op_ref:"a".repeat(32)}
      }
      default:assert.fail(q.op)
    }
  }
}
assert.equal(uiLocale(),"zh-CN")
assert.match(text("exit.pending",{},"en"),/handoff/)
assert.match(text("exit.pending",{},"zh-TW"),/背景接手/)
for(const [key,values] of Object.entries(lines)){
  assert.match(key,/^[A-Za-z0-9._]+$/)
  assert.equal(values.length,3)
  const tokens=line=>(line.match(/\{[A-Za-z][a-zA-Z0-9]*\}/g)??[]).sort()
  for(const [index,line] of values.entries()){
    assert(line.trim(),key)
    assert.deepEqual(tokens(line),tokens(values[0]),key)
    const args=Object.fromEntries(tokens(line).map(name=>[name.slice(1,-1),name]))
    assert.equal(text(key,args,["zh-CN","en","zh-TW"][index]),line,key)
  }
}
const fallback=loadCopy(1,{"nav.settings":["设置","","設定"],"chat.turns":["{count} 轮对话","broken {other}","{count} 輪對話"]})
for(const key of ["nav.console","console.project","console.mode","bot.page"])assert.match(lines[key][2],/主控台/,key)
for(const key of ["locale.conflict","locale.resolveDetail","dispatch.revisions","ctx.revision"])assert.match(lines[key][2],/版本/,key)
for(const [key,[cn,,tw]] of Object.entries(lines)){
  if(cn.includes("请求"))assert.match(tw,/請求/,key)
}
const sent={id:"synthetic",text:"原文 / Original",kind:"text"}
const failed={...sent,model:"example",status:"failed",error:"ERR_PLAN_LIMIT"}
const original=homeReply(sent,[failed])
for(const [lang,kind,rule] of [["en","Planning","project rules"],["zh-TW","規劃","專案規則"],["zh-CN","规划","项目规则"]]){
  applyLocale(lang)
  assert.equal(kindLabel(chatKind("列出准备步骤")),kind)
  assert(chatError("ERR_PROJECT_RULE").includes(rule))
  assert.equal(chatError("ERR_APPROVAL_STALE"),chatError("ERR_POLICY_CHANGED"))
  for(const key of Object.keys(homeChatLocale).filter(k=>k.startsWith("home.error."))){
    assert.equal(chatError(key.slice("home.error.".length)),text(key))
  }
  assert.equal(chatError("ERR_UNKNOWN"),text("home.failed"))
  assert.deepEqual(homeReply(sent,[failed]),original,"display language must not change the saved transcript")
}
assert.equal(fallback("nav.settings",{},"en"),"设置")
for(const broken of ["Settings {bad_name}","Settings }","Settings\0hidden","   "]){
  assert.equal(loadCopy(1,{"nav.settings":["设置",broken,"設定"]})("nav.settings",{},"en"),"设置")
}
assert.equal(fallback("chat.turns",{count:3},"en"),"3 轮对话")
assert.equal(fallback("nav.tasks",{},"en"),"任务记录")
assert.equal(fallback("future.key",{},"en"),"Unavailable")
assert.equal(loadCopy(0,lines)("nav.settings",{},"en"),"设置")
assert.equal(text("nav.configure",{name:"$& {name} 中文"},"en"),"Rules and privacy for $& {name} 中文")
applyLocale("en")
assert.equal(uiNumber(12345),"12,345")
assert.equal(uiStatus("排队中"),"Queued")
applyLocale("zh-CN")

mode="pairing_required"
await host.attach(bridge)
assert.equal((await current()).issue,mode)
assert.equal(count("pair"),0)
for(const command of [{action:"choose",language:"en-US"},{action:"choose",language:"en",expected_revision:1},
  {action:"pair",scope:"user"},{action:"choose",language:{}}])await assert.rejects(host.invoke(command))
assert.equal(count("set"),0)
await choose("en")
assert.equal((await current()).temporary,true)
await host.invoke({action:"pair"})
assert.equal(count("set"),0)
assert.equal((await current()).language,"en")
await host.invoke({action:"retry"})
await flush()
assert.equal(locale,"en")
assert.equal((await current()).temporary,false)
assert.equal(text("settings.appearance"),"Appearance")
let changed=0
const off=listenLocale(()=>{changed++})
// Unsent changes coalesce. A late reply cannot roll back a newer screen.
let unblock
delay=new Promise(resolve=>{unblock=resolve})
await choose("zh-TW")
await flush()
const at=count("set")
const index=states.length
await choose("zh-CN")
await choose("zh-TW")
await choose("zh-CN")
assert.equal(count("set"),at)
delay=undefined
unblock()
await flush()
assert.equal(count("set"),at+1)
assert.equal(locale,"zh-CN")
assert.equal(states.at(-1).temporary,false)
assert.equal(states.slice(index+3).some(s=>s.language==="zh-TW"),false)
assert(changed>=3)
off()

const reads=count("get")
listener(rev);listener(rev-1)
await flush()
assert.equal(count("get"),reads)
locale="zh-TW";rev+=4;listener(rev)
await flush()
assert.equal(uiLocale(),"zh-TW")
assert.equal(text("locale.title"),"軟體語言")
assert.equal(text("nav.settings"),"設定")
locale="en";rev++
host.refresh()
await flush()
assert.equal(uiLocale(),"en")

mode="conflict"
await choose("zh-CN")
await flush()
const afterConflict=count("set")
assert.equal((await current()).issue,"conflict")
assert.equal(uiLocale(),"zh-CN")
mode=undefined
host.refresh()
await flush()
assert.equal(count("set"),afterConflict)
await host.invoke({action:"retry"})
await flush()
assert.equal(count("set"),afterConflict+1)
assert.equal(locale,"zh-CN")
mode="unknown"
await choose("en");await flush()
const unknown=count("set")
assert.equal((await current()).issue,"unknown")
assert.equal("slot" in (await current()),false)
await assert.rejects(host.invoke({action:"resolveUnknown",slot:"c".repeat(64)}))
await host.invoke({action:"resolveUnknown"})
assert.deepEqual(confirmations,[{language:"zh-CN",revision:rev}])
assert.equal(count("resolve_unknown"),0)
assert.equal((await current()).issue,"unknown")
await choose("zh-TW")
await host.invoke({action:"recover"})
assert.equal(count("set"),unknown)
confirm=true
await host.invoke({action:"resolveUnknown"})
assert.equal(count("resolve_unknown"),1)
assert.equal((await current()).issue,"temporary")
assert.equal(pending,0)
mode=undefined
await host.invoke({action:"recover"})
assert.equal(count("set"),unknown)
assert((await current()).temporary)
mode="blocked"
await host.invoke({action:"retry"});await flush()
assert.equal(locale,"zh-CN")
assert((await current()).temporary)
const blocked=count("set")
for(const status of ["other_session","restore_required","invalid","offline"]){
  mode=status
  host.refresh();await flush()
  assert.equal((await current()).connected,false)
  await choose("zh-TW")
  assert.equal(count("set"),blocked)
  if(status==="other_session")assert.equal((await current()).issue,status)
  if(status==="restore_required"){
    await host.invoke({action:"restore"})
    assert.equal(count("set"),blocked)
  }
}
mode=undefined;host.refresh();await flush()
assert.equal(count("set"),blocked)
await host.invoke({action:"revoke"})
assert.equal((await current()).issue,"revoked")
const pairs=count("pair")
await host.invoke({action:"pair"})
assert.equal(count("pair"),pairs+1)
assert.equal((await current()).connected,true)
assert.equal(count("set"),blocked)
mode="readonly"
await choose("en");await flush()
assert.equal((await current()).issue,"temporary")
const refused=count("set")
mode=undefined;host.refresh();await flush()
assert.equal(count("set"),refused)
await host.invoke({action:"retry"});await flush()
assert.equal(count("set"),refused+1)
assert.equal(locale,"en")
assert.equal((await current()).temporary,false)
closed();await flush()
assert.equal(listener,undefined)
await choose("en");await flush()
assert.equal(count("set"),refused+1)
for(mode of ["invalid","offline","other_session"]){
  const blank=applicationLocale(()=>{})
  const writes=count("set")
  await blank.attach({...bridge,closed:new Promise(()=>{})})
  assert.deepEqual(await blank.invoke({action:"current"}),{language:"zh-CN",issue:mode==="other_session"?"other_session":"unavailable",
    temporary:false,saving:false,connected:false})
  const temp=await blank.invoke({action:"choose",language:"zh-TW"})
  assert.equal(temp.language,"zh-TW")
  assert(temp.temporary)
  assert.equal(count("set"),writes)
  blank.dispose()
}

// The private lane must deliver revision notices without leaking any value or
// confusing an in-flight task response with a settings response.
const wire=globalThis.transportTest={calls:[],frames:[],packaged:false}
const {startDaemon}=await bundle(false)
const daemon=startDaemon()
const revisions=[]
daemon.onLocaleChanged(value=>revisions.push(value))
const message=daemon.locale({op:"settings.locale.get"})
const call=wire.frames.at(-1)
assert.equal(call.lane,"locale")
const send=frame=>wire.child.stdout.write(JSON.stringify(frame)+"\n")
const event={id:"locale",lane:"locale",payload:{event:"settings.locale.changed",revision:5}}
send(event)
send({...call,payload:{ok:{revision:5,uiLocale:"en"}}})
assert.deepEqual(await message,{revision:5,uiLocale:"en"})
assert.deepEqual(revisions,[5])
send({...event,payload:{...event.payload,uiLocale:"en"}})
await daemon.closed
assert.deepEqual(revisions,[5])
console.log("Desktop language: 3 locales, "+Object.keys(lines).length+" keys, enum-only IPC, coalescing, conflict, recovery, isolation and revision-only notifications passed")
