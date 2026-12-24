// Offline native-picker host. No Electron, account, cloud or user files.
import assert from "node:assert/strict"
import {link,mkdir,mkdtemp,rm,symlink,writeFile} from "node:fs/promises"
import {basename,dirname,join,resolve} from "node:path"
import {build} from "esbuild"

const desktop=resolve(import.meta.dirname,"..")
const {outputFiles}=await build({
  stdin:{contents:'export {selectTools,SelectionError} from "./electron/native/toolSelection"; export {customRequest} from "./electron/models/customModels"',
    resolveDir:desktop},platform:"node",format:"esm",bundle:true,write:false,
})
const {selectTools,SelectionError,customRequest}=await import("data:text/javascript;base64,"+Buffer.from(outputFiles[0].contents).toString("base64"))
const root=await mkdtemp(join(desktop,"tool-selection-"))
const project="1".repeat(32),session="2".repeat(32),permit="3".repeat(64)
const only={policy:"ask",files:false,directory:false,knowledge:false}
const atom={id:1,version:1,sourceVersion:2,sourceHash:"4".repeat(64),scope:project,seal:"5".repeat(64),
  name:"本机知识",body:"私有正文",fresh:1,state:"active"}
try{
  const dir=join(root,"docs"),privateDir=join(root,"profile"),source=join(root,"input.md")
  await mkdir(dir)
  await mkdir(privateDir)
  await writeFile(source,"文本🙂")
  await writeFile(join(dir,"a.txt"),"not selected")
  await mkdir(join(dir,"child"))
  await writeFile(join(dir,"child","nested.md"),"no recursion")
  let files=[source],active=session,stamp="6".repeat(64),projectItems=[atom]
  let choices=[],currentPermit=permit
  const host={
    live:()=>true,scope:async()=>({space:project,session:active}),
    target:async()=>({space:project,name:"当前项目",session:active}),
    permit:async()=>currentPermit,privateRoots:[privateDir],
    tasks:async request=>{
      assert.equal(request.op,"selection.guard")
      assert.equal(request.space,project)
      assert.equal(request.session,session)
      assert.equal(request.permit,permit)
      return stamp
    },
    studio:async request=>{
      assert.deepEqual(request,{op:"library_list",scope:project})
      return structuredClone(projectItems)
    },
    pick:async kind=>kind==="files"?files:[dir],
    choose:async(_message,detail,buttons)=>{
      assert(!detail.includes(atom.body))
      const choice=buttons.indexOf(choices.shift())
      assert(choice>=0)
      return choice+1
    },
  }
  const select=(settings,custom={})=>selectTools({...only,...settings},{...host,...custom})
  const stale=e=>e==="ERR_POLICY_CHANGED"
  const file=()=>select({files:true})
  assert.equal(await select({files:true},{pick:async()=>null}),null)
  let picked=await file()
  assert.deepEqual(picked.projection.files,[{name:"input.md",text:"文本🙂"}])
  assert(!JSON.stringify(picked.projection).includes(root))
  assert(await picked.recheck())
  await writeFile(source,"替换文本")
  assert(!await picked.recheck())
  await writeFile(source,"文本🙂")
  assert(!await picked.recheck())
  picked=await file()
  stamp="7".repeat(64)
  assert(!await picked.recheck())
  picked=await file()
  active="8".repeat(32)
  assert(!await picked.recheck())
  active=session
  picked=await file()
  currentPermit="9".repeat(64)
  assert(!await picked.recheck())
  currentPermit=permit
  picked=await select({directory:true})
  assert.deepEqual(picked.projection.directory,["a.txt","child"])
  assert(!JSON.stringify(picked.projection).includes("nested"))
  await writeFile(join(dir,"added.txt"),"new")
  assert(!await picked.recheck())
  for(const path of [join(privateDir,"a.md"),join(root,".ssh","id.txt"),join(root,"credentials","notes.md"),
    join(root,"AppData","file.md"),join(root,"api-key.txt"),join(root,"x.exe"),"relative.txt",
    "\\\\server\\share\\file.md","\\\\?\\C:\\x.md","\\\\.\\pipe\\x.md","C:\\x.md:stream"]){
    files=[path]
    let contacted=false
    await assert.rejects(select({files:true},{tasks:async()=>{contacted=true}}),SelectionError)
    assert(!contacted)
  }
  files=[source]
  await assert.rejects(select({files:true},{tasks:async()=>{throw Error("blocked")}}),SelectionError)
  files=[join(root,"invalid.csv")]
  await writeFile(files[0],Buffer.from([0xff,0xfe]))
  await assert.rejects(file(),SelectionError)
  await writeFile(files[0],"a".repeat(4097))
  await assert.rejects(file(),SelectionError)
  await link(source,join(root,"hard.md"))
  files=[source]
  await assert.rejects(file(),SelectionError)
  const alias=join(root,"alias")
  await symlink(dir,alias,process.platform==="win32"?"junction":"dir")
  files=[join(alias,"a.txt")]
  await assert.rejects(file(),SelectionError)
  files=Array.from({length:9},(_,i)=>join(root,"doc"+i+".txt"))
  await assert.rejects(file(),SelectionError)
  files=files.slice(0,4)
  for(const path of files)await writeFile(path,"a".repeat(4096))
  await assert.rejects(file(),/16 KiB/)
  projectItems=[atom,{...atom,id:2,state:"candidate"},{...atom,id:3,fresh:0}]
  choices=["1","确认选择"]
  picked=await select({knowledge:true})
  assert.equal(picked.projection.knowledgeLocal,true)
  assert.deepEqual(picked.projection.knowledge,[{name:atom.name,text:atom.body}])
  assert(await picked.recheck())
  projectItems.push({...atom,id:4,name:"新知识"})
  assert(await picked.recheck()) // No auto-expansion.
  assert.equal(picked.projection.knowledge.length,1)
  projectItems[0]={...atom,version:2,seal:"e".repeat(64)}
  assert(!await picked.recheck())
  projectItems=[{...atom,scope:"personal"}]
  await assert.rejects(select({knowledge:true}),stale)
  projectItems=[{...atom,state:"retired"}]
  await assert.rejects(select({knowledge:true}),SelectionError)
  const request={provider:"Claude",model:"current",expected_config_revision:1,text:"review",
    tools:{...only,files:true}}
  for(const key of ["path","projection","source","permit","decision"]){
    await assert.rejects(customRequest("custom_send",{...request,tools:{...request.tools,[key]:source}},
      assert.fail,()=>true,host.permit,assert.fail),e=>e==="ERR_INVALID_REQUEST")
  }
  files=[join(dir,"a.txt")]
  let checks=0
  await assert.rejects(customRequest("custom_send",request,async(method,p,recheck)=>{
    assert.equal(method,"provider.send")
    assert(!JSON.stringify(p).includes(root))
    assert(await recheck());checks++
    await writeFile(files[0],"replaced")
    assert(!await recheck());checks++
    return {answer:"stale",id:project}
  },()=>true,host.permit,options=>select(options)),stale)
  assert.equal(checks,2)
  console.log("Native tool scope, file identity, local knowledge and approval rechecks passed")
}finally{
  if(dirname(root)===desktop&&basename(root).startsWith("tool-selection-"))await rm(root,{recursive:true,force:true,maxRetries:4})
}
