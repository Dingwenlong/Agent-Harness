// Synthetic main-process handshake and IPC only. No user profile or model.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {mkdtemp,mkdir,stat,writeFile,rm} from "node:fs/promises"
import {tmpdir} from "node:os"
import {join} from "node:path"
import {DatabaseSync} from "node:sqlite"
import {build} from "esbuild"

const root=await mkdtemp(join(tmpdir(),"centaurus-dir-gateway-"))
const dir=join(root,"project-tasks"),file=join(dir,"extension-directory.sqlite3")
const space="a".repeat(32),owner="b".repeat(32),session="c".repeat(32)
const digest="1".repeat(64),library="2".repeat(64),identity="3".repeat(64)
const capabilities=["extension_directory_v1","extension_distribution_v1"]
const managed=["directory_gateway_v1","learning_maintenance_v1"],legacy=["directory_legacy_v1"]
const maintenance=["directory_maintenance_v1","learning_maintenance_v1"],absent=["directory_absent_v1"]
const pack={folder:"review",kind:"skills",hash:digest,entries:{"SKILL.md":"# Example\nRead only."}}
const trace=[],prompts=[]
let revision=0,pending,grant,draft,layout={revision:0,cards:[],folded:[]},cancel=false,lost=false
let roots=[],scans=0,targets=0,published=0,changed=false,discover=true
const sha=value=>createHash("sha256").update(value).digest("hex")

async function load(){
  const {outputFiles:[bundle]}=await build({entryPoints:["electron/ipc/projectTasks.ts"],platform:"node",bundle:true,
    format:"esm",write:false,plugins:[{name:"gateway",setup(builder){
      builder.onResolve({filter:/^electron$/},()=>({path:"electron",namespace:"fixture"}))
      builder.onLoad({filter:/.*/,namespace:"fixture"},()=>({contents:
        "export const app={getPath:()=>"+JSON.stringify(root)+"},dialog={showMessageBox:(_,options)=>globalThis.confirmDirectory(options)}"}))
    }}]})
  return import("data:text/javascript;base64,"+Buffer.from(bundle.contents).toString("base64"))
}
function gateway(input){
  trace.push(structuredClone(input))
  const {action,operation}=input
  if(action==="state")return {revision,discover,roots,pending}
  if(action==="reconcile"){
    assert.equal(operation,pending);pending=undefined;return {ok:true}
  }
  assert.equal(input.revision,revision)
  if(action==="audit"){
    assert.deepEqual(input,{action:"audit",revision})
    return {revision,conflicts:[],grants:grant?[grant]:[],log:[],drafts:[]}
  }
  if(!["snapshot","layout","draft"].includes(action))assert.match(operation,/^[a-f0-9]{32}$/)
  switch(action){
    case "inspect":{
      assert.equal(input.items.length,1)
      assert.equal(input.items[0].key,sha(JSON.stringify([sha(JSON.stringify(["personal",identity])),
        sha(JSON.stringify(["skills",null,"review"])),null,digest.slice(0,12)])))
      assert.equal(input.items[0].body,undefined)
      return {revision,conflicts:[],grants:grant?[grant]:[],log:[],drafts:draft?[draft]:[]}
    }
    case "enable":
      assert.equal(input.item.body,pack.entries["SKILL.md"])
      grant={...input.item,access:input.access,revision:++revision,stale:0};break
    case "disable":assert.equal(input.key,grant.key);grant=undefined;revision++;break
    case "remove":assert.equal(input.source,roots[0].source);roots=[];revision++;break
    case "switch":assert.equal(input.on,false);discover=false;revision++;break
    case "snapshot":assert.equal(input.key,grant.key);return {body:grant.body}
    case "retain":draft=input;break
    case "draft":assert.equal(input.id,draft.id);return {content:draft.content}
    case "discard":assert.equal(input.id,draft.id);draft=undefined;break
    case "layout":return structuredClone(layout)
    case "saveLayout":
      assert.equal(input.layout.revision,layout.revision)
      layout={...input.layout,revision:layout.revision+1};break
    case "board.begin":case "board.finish":assert.equal(input.library,library);break
    default:assert.fail(action)
  }
  return {ok:true}
}

async function start(register,flags){
  const channels=new Map()
  const win={webContents:{on(){}},once(){},isDestroyed:()=>false,contentView:{children:[]}}
  const send=async frame=>{
    switch(frame.op){
      case "profile.prepare":return {ready:true}
      case "task_space_v1":return {capability:frame.op,capabilities:[...flags===maintenance||flags===absent?capabilities.slice(0,1):capabilities,...flags]}
      case "directory.scope":return {space,session,name:"Test project",enabled:true,revision:1,generation:1}
      case "directory.scan":
        scans++
        if(frame.mode==="project")return {identity:changed?digest:identity,issues:[],packages:[]}
        return {identity,issues:[],packages:[pack]}
      case "directory.target":targets++;changed=true;return {identity,stamp:digest,exists:false}
      case "directory.publish":published++;assert.fail("lost project source")
      case "directory.portable":scans++;return {rows:[],rejected:false}
      case "directory.board":return {library,revision:7}
      case "session.learning":scans++;return {items:[]}
      case "directory.gateway":assert.equal(frame.space,space);return gateway(frame.input)
      default:assert.fail(frame.op)
    }
  }
  const studio=async frame=>{
    if(frame.op==="state")return {boards:[{id:4,space,revision:7}]}
    assert.equal(frame.op,"delete_board");trace.push({action:"delete"})
    if(lost)throw Error("unknown")
    return "removed"
  }
  const bridge=register(win,(key,fn)=>channels.set(key,fn),send,studio)
  const op=(op="list",fields={})=>channels.get("project-directory")({space,op,...fields})
  return {op,remove:()=>bridge.deleteBoard(4,7)}
}

try{
  globalThis.confirmDirectory=options=>{prompts.push(options);return {response:cancel?0:1}}
  const {registerProjectTasks:register}=await load()
  await mkdir(dir);await writeFile(join(dir,"owner"),owner)
  const task=join(dir,"tasks.sqlite3")
  await writeFile(task,"")
  const {ino,dev}=await stat(task,{bigint:true})
  await writeFile(join(dir,"binding"),sha(owner+":"+dev+"-"+ino))
  for(const bad of [[],[...managed,...legacy],["learning_maintenance_v1",...legacy],[...managed,...maintenance],
    [...absent,...legacy],[...maintenance,...absent],[...maintenance,...legacy]]){
    const {op,remove}=await start(register,bad)
    assert.equal(await op(),null)
    await assert.rejects(remove())
  }
  const {op,remove}=await start(register,managed)
  const list=async()=> (await op()).page
  pending="0".repeat(32)
  assert.equal((await list()).pending,true)
  assert.equal((await list()).pending,true)
  assert.deepEqual(trace.map(x=>x.action),["state","state"])
  await assert.rejects(op("reconcile",{operation:pending}))
  cancel=true
  assert.equal((await op("reconcile")).page.pending,true)
  assert.equal(trace.some(x=>x.action==="reconcile"),false)
  cancel=false
  const {page}=await op("reconcile")
  assert.match(prompts.at(-1).detail,/不会重发授权/)
  assert.equal(page.items.length,1)
  const original=page.items[0]
  const {page:enabled}=await op("enable",{ref:original.ref,access:"read"})
  assert.equal(enabled.items[0].access,"read")
  assert.doesNotMatch(JSON.stringify(enabled),/Example|Read only|operation/)
  assert.equal((await op("read",{ref:enabled.items[0].ref})).note,grant.body)
  const transfer=request=>op("transfer",{request})
  const text={kind:"skills",slug:"sample",version:"1",body:"A test draft"}
  const kept=await transfer({action:"retain",draft:text})
  assert.equal(kept.page.drafts[0].id,draft.id)
  assert.doesNotMatch(JSON.stringify(kept),/A test draft/)
  assert.equal((await transfer({action:"resume",id:draft.id})).editor.draft.body,text.body)
  await transfer({action:"discard",id:draft.id})
  assert.equal(draft,undefined)
  const canvas=change=>op("canvas",{board:4,revision:7,change})
  const ref=(await canvas({action:"list"})).page.items[0].ref
  assert.equal((await canvas({action:"add",ref})).page.canvas.cards.length,1)
  assert.equal(layout.cards[0].grant,grant.revision)
  lost=true
  await assert.rejects(remove(),/unknown/)
  assert.deepEqual(trace.slice(-2).map(x=>x.action),["board.begin","delete"])
  lost=false
  assert.equal(await remove(),"removed")
  assert.deepEqual(trace.slice(-3).map(x=>x.action),["board.begin","delete","board.finish"])
  assert.equal(trace.at(-1).operation,trace.at(-3).operation)
  const registered={identity,label:"test",source:space,path:root+"-synthetic"}
  const save=ref=>transfer({action:"save",draft:text,to:"project",format:"standard",root:ref,pluginVersion:""})
  roots=[registered]
  const missing=(await list()).roots[0]
  assert.equal(missing.lost,true)
  await assert.rejects(save(missing.ref))
  assert.equal(targets,0,"a DIR2 source cannot reach the target probe")
  roots=[{...registered,source:digest}]
  const found=(await list()).roots[0]
  assert.equal(found.lost,false)
  await assert.rejects(save(found.ref))
  assert.equal(targets,1)
  assert.equal(published,0,"after confirmation the source must still be available")
  roots=[]
  assert.equal((await op("disable",{ref:(await list()).items[0].ref})).page.items[0].access,undefined)
  await op("enable",{ref:(await list()).items[0].ref,access:"read"})
  const before=scans
  const safe=await start(register,maintenance)
  roots=[registered]
  pending="7".repeat(32)
  assert.equal((await safe.op()).page.pending,true)
  const audit=(await safe.op("reconcile")).page
  assert.equal(audit.maintenance,true)
  assert.equal(audit.enabled,false)
  assert.equal(audit.lost.length,1)
  assert.equal(audit.lost[0].access,"read")
  assert.doesNotMatch(JSON.stringify(audit),/Read only|Example|synthetic/)
  const revoke=audit.lost[0].ref
  for(const [action,args] of [["enable",{ref:revoke,access:"read"}],["bind"],["start"],["read",{ref:revoke}],
    ["transfer",{request:{action:"retain",draft:text}}]])await assert.rejects(safe.op(action,args))
  assert.equal(await safe.op("canvas",{board:4,revision:7,change:{action:"list"}}),null)
  const reduced=(await safe.op("disable",{ref:revoke})).page
  assert.deepEqual(reduced.lost,[])
  assert.deepEqual((await safe.op("remove",{ref:reduced.roots[0].ref})).page.roots,[])
  assert.equal((await safe.op("stop")).page.discover,false)
  assert.equal(scans,before,"no package scan or content reads during rollback")
  assert.equal(await safe.remove(),"removed")
  assert.deepEqual(trace.slice(-3).map(x=>x.action),["board.begin","delete","board.finish"])
  await assert.rejects(stat(file),{code:"ENOENT"})
  const blank=await start(register,absent)
  assert.equal(await blank.op(),null)
  assert.equal(await blank.remove(),"removed")
  const prior=await start(register,legacy)
  assert.equal((await prior.op()).page.items.length,1)
  await assert.rejects(blank.remove(),"an index that appeared after the handshake needs a coordinator")
  const old=new DatabaseSync(file)
  try{old.exec("PRAGMA user_version=3")}finally{old.close()}
  await assert.rejects(prior.op())
  console.log("Directory IPC passed: negotiated writer, maintenance audit and revoke, absent index, lost project roots and board quarantine")
}finally{
  delete globalThis.confirmDirectory
  await rm(root,{recursive:true,force:true,maxRetries:3,retryDelay:200})
}
