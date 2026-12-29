// Isolated home, project roots, Studio and system-picker responses.
import {isolated,isolatedDesktop} from "./runtimeFixture.mjs"
import {_electron} from "playwright-core"
import {build} from "esbuild"
import {createRequire} from "node:module"
import {join,resolve,dirname,basename} from "node:path"
import {tmpdir} from "node:os"
import {mkdtemp,mkdir,writeFile,readFile,rm,readdir,symlink,chmod} from "node:fs/promises"
import {DatabaseSync} from "node:sqlite"
import assert from "node:assert/strict"
import {openCurrentBoard} from "./boardNavigation.mjs"

if(process.platform!=="win32")process.exit(0)
const root=await mkdtemp(join(tmpdir(),"centaurus-share-"))
const home=join(root,"home"),profile=join(root,"profile"),first=join(root,"repo"),second=join(root,"other")
const out=join(root,"out"),plugin=join(root,"review-kit"),toolPath=join(root,"count"),skill=join(root,"method")
const put=async(path,data)=>{
  await mkdir(dirname(path),{recursive:true})
  await writeFile(path,typeof data==="string"?data:JSON.stringify(data))
}
const read=path=>readFile(path,"utf8")
const original={id:"review-kit",name:"复核包",version:"1",skills:[]}
const task={id:"count",name:"清点",version:"1",description:"核对行数",permissions:["read"],effects:["none"]}
const draft={kind:"skills",slug:"review",version:"1.0.0",body:"核对输入，列出差异。\n依赖：无"}
let one,two,board1,board2,appDir
// Run deletion as the first call into a new project bridge. A real renderer
// usually sends a project list first, which would hide a missing handshake.
async function coldDelete(){
  const {outputFiles}=await build({
    entryPoints:["electron/ipc/projectTasks.ts"],bundle:true,format:"esm",platform:"node",write:false,
    plugins:[{name:"isolated-profile",setup(builder){
      builder.onResolve({filter:/^electron$/},()=>({path:"electron",namespace:"fixture"}))
      builder.onLoad({filter:/.*/,namespace:"fixture"},()=>({
        contents:"export const app={getPath:()=>"+JSON.stringify(profile)+"},dialog={}"
      }))
    }}]
  })
  const {registerProjectTasks}=await import("data:text/javascript;base64,"+Buffer.from(outputFiles[0].contents).toString("base64"))
  const db=new DatabaseSync(join(profile,"project-tasks","extension-directory.sqlite3"),{readOnly:true})
  try{
    const links=id=>db.prepare("SELECT library, layout FROM board_links WHERE board=?").get(id)
    const {library,layout}=links(board2.id)
    assert(JSON.parse(layout).cards.length)
    const events=[]
    const tasks=async req=>{
      events.push(req.op)
      if(req.op==="profile.prepare")return {ready:true}
      if(req.op==="task_space_v1")return {capability:req.op,capabilities:["extension_directory_v1","extension_distribution_v1","directory_legacy_v1"]}
      assert.equal(req.op,"directory.board")
      assert.equal(req.space,one)
      return {library,revision:board2.revision}
    }
    const studio=async req=>{
      events.push(req.op)
      if(req.op==="state")return {boards:[{...board2,space:one}]}
      assert.equal(req.op,"delete_board")
      assert.equal(req.board,board2.id)
    }
    const win={webContents:{on(){}},once(){},isDestroyed:()=>false,contentView:{children:[]}}
    const bridge=registerProjectTasks(win,()=>{},tasks,studio)
    await bridge.deleteBoard(board2.id,board2.revision)
    assert.deepEqual(events,["profile.prepare","task_space_v1","state","directory.board","delete_board"])
    assert.equal(links(board2.id),undefined)
    assert(links(board1.id))
  }finally{db.close()}
}
async function session(run){
  const packed=isolated?undefined:process.argv[2]
  const app=await _electron.launch({executablePath:packed?resolve(packed):createRequire(import.meta.url)("electron"),
    args:[...(packed?[]:[appDir]),"--user-data-dir="+profile,"--disable-gpu"],timeout:30000})
  try{
    const p=await app.firstWindow()
    const errors=[]
    p.setDefaultTimeout(12000)
    p.on("pageerror",e=>errors.push(e.message))
    p.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push(r.url())})
    await app.evaluate(({app,dialog},home)=>{
      app.setPath("home",home)
      app.prompts=[]
      dialog.showOpenDialog=async()=>({canceled:!app.pick,filePaths:app.pick?[app.pick]:[]})
      dialog.showMessageBox=async(_,options)=>{
        if(options.defaultId!==0||options.cancelId!==0||options.buttons[0]!=="取消")throw Error("unsafe confirmation")
        app.prompts.push(options)
        const response=Number(app.allow===options.buttons[1])
        app.allow=null
        if(app.waiting){
          app.waiting=false
          await new Promise(resolve=>{app.resume=()=>{app.resume=null;resolve()}})
        }
        return {response}
      }
    },home)
    await p.locator(".ct-composer textarea:enabled").waitFor()
    const allow=(action,pick,delay=false)=>app.evaluate(({app},args)=>{[app.allow,app.pick,app.waiting]=args},[action,pick,delay])
    const prompts=()=>app.evaluate(({app})=>app.prompts)
    const answer=async change=>{
      for(let i=0;i<150&&!await app.evaluate(({app})=>!!app.resume);i++)await p.waitForTimeout(30)
      try{await change()}finally{await app.evaluate(({app})=>app.resume())}
    }
    const api=(input={},space=one)=>p.evaluate(input=>window.harness.projects.directory(input),{space,op:"list",...input})
    const list=async(space=one)=>(await api({},space)).page
    const transfer=request=>api({op:"transfer",request})
    const save=(draft,to="custom",format="standard",root="",pluginVersion="")=>transfer({action:"save",draft,to,format,root,pluginVersion})
    const cmd=input=>p.evaluate(input=>window.harness.command(input),input)
    const canvas=async (board,change={action:"list"},space=one)=>
      (await api({op:"canvas",board:board.id,revision:board.revision,change},space)).page
    const grant=async(slug,space=one)=>{
      const item=(await list(space)).items.find(r=>r.slug===slug)
      assert(item)
      await allow("确认授权")
      return (await api({op:"enable",ref:item.ref,access:"read"},space)).page
    }
    const click=(name,context=p)=>context.getByRole("button",{name,exact:true}).click()
    await run({p,api,list,transfer,save,allow,prompts,answer,cmd,canvas,grant,click})
    assert.deepEqual(errors,[])
  }finally{await app.close()}
}
try{
  appDir=await isolatedDesktop(root,profile)
  for(const path of [first,second,home,out])await mkdir(path)
  await put(join(plugin,"plugin.json"),original)
  await put(join(toolPath,"tool.json"),task)
  await put(join(skill,"SKILL.md"),"---\nname: method\nversion: 1\n---\n[说明](references/check.md)\n依赖：Python 3\nscripts/count.py")
  await put(join(skill,"references","check.md"),"仅核对公开样例。")
  await put(join(skill,"scripts","count.py"),'raise Exception("MUST_NOT_EXECUTE")')
  await session(async({p,list,api,transfer,save,allow,prompts,answer,cmd,canvas,grant})=>{
    ;[one,two]=await p.evaluate(async()=>{
      const data=await window.harness.projects.create("项目乙")
      return [data.home,data.spaces.find(s=>s.id!==data.home).id]
    })
    let a=await list()
    assert(a.distribution)
    assert.equal(a.roots.length,0)
    await assert.rejects(save(draft,"project","standard","0".repeat(32)))
    await list()
    await assert.rejects(transfer({action:"retain",draft:{...draft,path:root}}))
    await list()
    await transfer({action:"retain",draft})
    assert.equal((await list(two)).drafts.length,0)
    assert.deepEqual(await readdir(home),[])
    a=await list()
    assert.equal(a.drafts.length,1)
    for(const path of [first,second]){
      await allow("授权发现",path)
      a=(await api({op:"bind"})).page
    }
    const project=page=>page.roots.find(r=>r.label.startsWith("repo ")).ref
    await allow(null)
    await save(draft,"project","standard",project(a))
    assert.deepEqual(await readdir(first),[])
    const path=join(first,".agents","skills","review","SKILL.md")
    const prompt=(await prompts()).at(-1).detail
    assert(prompt.includes(dirname(path))&&prompt.includes("+ SKILL.md")&&prompt.includes("Git"))
    await allow("确认写入")
    a=(await save(draft,"project","standard",project(await list()))).page
    const body=await read(path)
    assert(body.includes(draft.body))
    assert(!body.includes(one)&&!body.includes(first))
    assert(!a.items.find(i=>i.slug==="review").access)
    assert.deepEqual(await readdir(second),[])
    assert.deepEqual(await readdir(home),[])
    assert(!(await list(two)).items.some(i=>i.slug==="review"))
    await allow("确认写入")
    const conflict=await save({...draft,body:"不覆盖"},"project","standard",project(await list()))
    assert.match(conflict.message,/已存在/)
    assert.equal(await read(path),body)
    const active=await grant("review")
    const copied=await transfer({action:"copy",ref:active.items.find(i=>i.slug==="review").ref})
    assert(!copied.editor)
    assert.match(copied.message,/取消/)
    await allow("读取静态包")
    const copy=await transfer({action:"copy",ref:(await list()).items.find(i=>i.slug==="review").ref})
    assert(copy.editor.draft.body.includes(draft.body))
    await allow("确认写入")
    await save({...copy.editor.draft,slug:"global-review"},"user","standalone")
    assert((await read(join(home,".centaurus","skills","global-review","SKILL.md"))).includes(draft.body))
    assert(!(await list(two)).items.find(i=>i.slug==="global-review").access)
    await list()
    await allow("确认写入",dirname(dirname(path)))
    await assert.rejects(save(draft),/发现目录/)
    const redirect=join(root,"redirect")
    await symlink(out,redirect,"junction")
    await list()
    await allow("确认写入",redirect)
    await assert.rejects(save(draft))
    assert.deepEqual(await readdir(out),[])
    await chmod(join(plugin,"plugin.json"),0o444)
    try{
      await list()
      await allow("确认写入",plugin)
      await assert.rejects(save(draft,"plugin","standard","","2"),/可编辑/)
      assert(!(await readdir(root)).includes("review-kit-2"))
    }finally{await chmod(join(plugin,"plugin.json"),0o600)}
    await list()
    await allow("确认写入",plugin,true)
    const broken=save(draft,"plugin","standard","","2").then(()=>false,()=>true)
    await answer(()=>put(join(plugin,"plugin.json"),{...original,version:"3"}))
    assert(await broken)
    assert(!(await readdir(root)).includes("review-kit-2"))
    await put(join(plugin,"plugin.json"),original)
    await list()
    await allow("确认写入",plugin)
    await save(draft,"plugin","standard","","2")
    const manifest=JSON.parse(await read(join(root,"review-kit-2","plugin.json")))
    assert.equal(manifest.version,"2")
    assert.deepEqual(manifest.skills,["skills/review"])
    assert.deepEqual(JSON.parse(await read(join(plugin,"plugin.json"))),original)
    assert.equal(await read(join(root,"review-kit-2","skills","review","SKILL.md")),body)
    assert((await prompts()).at(-1).detail.includes("版本 1 → 2"))
    await allow("确认写入",undefined)
    await save(draft)
    assert.deepEqual(await readdir(out),[])
    for(const text of ["C:\\work\\x","/Users/local/document","/tmp/input","输入/输出：/srv/data/report.csv",
      "资料 (/opt/team/notes)","保存到/tmp/output","路径=/opt/","<a href=\"/etc/passwd\">文件</a>","路径：/工作区/原稿.md","来源：%2Ftmp%2Ftest",
      "token=example","凭据：example","密钥=example","project_grant: true","项目许可：read","审批记录：123",
      "private_input: value","私有输入：原始内容","本机路径：示例","仅供当前项目在本机参考。","仅限本机",
      "来源验收与策略摘要 "+"0".repeat(64),"const pattern = /token=example/g;"]){
      await list()
      await allow("确认写入",out)
      await assert.rejects(save({...draft,body:text}),/文件含路径、凭据或私有信息/)
      assert.deepEqual(await readdir(out),[])
    }
    await list()
    await allow("确认写入",out)
    await assert.rejects(save({...draft,body:"[broken](references/missing.md)"}),/缺少引用文件/)
    assert.deepEqual(await readdir(out),[])
    const examples=[
      "输入/输出、检查/核对、是/否，参考 https://example.org/guide 。",
      "<section><strong>完成</strong><br/></section>",
      "const pattern = /foo\\d+\\/bar/gi; const valid = /pass/i.test(value);",
      "return /word/.test(input) && words.match(/check/g);","正则示例 \x60/word/gi\x60。",
      "不要泄露凭据或密钥。导出时排除项目授权、项目许可、项目绑定、私有输入、本机路径和审批记录。"
    ].join("\n")
    await list()
    await allow("确认写入",out)
    await save({...draft,slug:"syntax",body:examples})
    assert((await read(join(out,"syntax","SKILL.md"))).includes(examples))
    await allow(null,join(out,"syntax"))
    assert((await transfer({action:"import",kind:"skills"})).editor.draft.body.includes(examples))
    await list()
    await allow("确认写入",out,true)
    const race=save(draft).then(()=>false,()=>true)
    await answer(()=>put(join(out,"review","keep.txt"),"original"))
    assert(await race)
    assert.deepEqual(await readdir(join(out,"review")),["keep.txt"])
    await list()
    await allow(null,skill)
    const imported=(await transfer({action:"import",kind:"skills"})).editor
    assert.equal(imported.files.length,2)
    await allow("确认写入",out)
    await assert.rejects(save(imported.draft,"custom","standalone"))
    await list()
    await allow("确认写入",out)
    await save(imported.draft)
    for(const rel of ["scripts/count.py","references/check.md"])assert.equal(await read(join(out,"method",rel)),await read(join(skill,rel)))
    assert.deepEqual((await readdir(join(out,"method"))).sort(),["SKILL.md","references","scripts"])
    await allow("确认写入",out)
    const enhanced=join(out,"enhanced")
    await save({...imported.draft,slug:"enhanced"},"custom","enhanced")
    const standalone=await read(join(enhanced,"skill","SKILL.md"))
    assert(standalone.includes("Python 3")&&!standalone.includes("centaurus"))
    await allow(null,enhanced)
    assert.match((await transfer({action:"import",kind:"skills"})).editor.report,/重新匹配/)
    await put(join(enhanced,"skill","references","check.md"),"mutated")
    await assert.rejects(transfer({action:"import",kind:"skills"}))
    await list()
    await allow(null,toolPath)
    const tool=(await transfer({action:"import",kind:"tools"})).editor.draft
    await allow("确认写入")
    a=(await save(tool,"user")).page
    assert(!a.items.find(i=>i.slug==="count").access)
    await grant("count")
    assert.match((await save(tool,"user")).message,/相同内容/)
    assert.match((await save({...tool,body:JSON.stringify({...task,name:"篡改"})},"user")).message,/未覆盖/)
    assert.equal(JSON.parse(await read(join(home,".centaurus","tools","count","tool.json"))).name,task.name)
    await allow("确认写入")
    const another={...task,id:"sum",name:"求和"}
    await save({...tool,slug:"sum",body:JSON.stringify(another)},"user")
    await grant("sum")
    board1=(await cmd({op:"state"})).boards[0]
    await cmd({op:"board",name:"另一张"})
    board2=(await cmd({op:"state"})).boards.find(b=>b.name==="另一张")
    await assert.rejects(canvas(board1,{action:"list"},two))
    let view=await canvas(board1)
    assert.equal(view.canvas.cards.length,0)
    const entry=slug=>view.items.find(i=>i.slug===slug).ref
    for(const slug of ["count","sum","review"])view=await canvas(board1,{action:"add",ref:entry(slug)})
    assert.equal(view.canvas.cards.length,3)
    view=await canvas(board1,{action:"move",ref:entry("sum"),before:entry("count")})
    assert.equal(view.canvas.cards[0],entry("sum"))
    view=await canvas(board1,{action:"fold",kind:"tools"})
    assert.deepEqual(view.canvas.folded,["tools"])
    const foreign=entry("sum")
    view=await canvas(board2)
    assert.equal(view.canvas.cards.length,0)
    await assert.rejects(canvas(board2,{action:"add",ref:foreign}))
    view=await canvas(board2)
    view=await canvas(board2,{action:"add",ref:entry("count")})
    assert.equal(view.canvas.cards.length,1)
    view=await canvas(board2,{action:"remove",ref:entry("count")})
    await canvas(board2,{action:"add",ref:entry("sum")})
    assert.equal((await canvas(board1)).canvas.cards.length,3)
    assert.equal((await list()).items.filter(r=>r.access).length,3)
    assert.equal((await cmd({op:"state"})).jobs.length,0)
    const db=new DatabaseSync(join(profile,"project-tasks","extension-directory.sqlite3"),{readOnly:true})
    try{
      for(const row of db.prepare("SELECT layout FROM board_links").all()){
        assert.doesNotMatch(row.layout,/清点|求和|核对|body|requirements|permissions|read|access/)
      }
    }finally{db.close()}
  })
  await coldDelete()
  await session(async({p,list,transfer,api,allow,canvas,cmd,click})=>{
    const a=await list()
    const saved=await transfer({action:"resume",id:a.drafts[0].id})
    assert.equal(saved.editor.draft.body,draft.body)
    const view=await canvas(board1)
    assert.deepEqual(view.canvas.folded,["tools"])
    assert.deepEqual(view.canvas.cards.map(ref=>view.items.find(r=>r.ref===ref).slug),["sum","count","review"])
    await allow("确认停用")
    await api({op:"disable",ref:(await list()).items.find(i=>i.slug==="count").ref})
    const updated=await canvas(board1)
    assert.equal(updated.canvas.cards.length,2)
    assert(!JSON.stringify(updated).includes("清点"))
    const b=await canvas(board2)
    await canvas(board2,{action:"add",ref:b.items.find(r=>r.slug==="sum").ref})
    await cmd({op:"delete_board",board:board2.id,revision:board2.revision})
    await cmd({op:"board",name:"新画布"})
    const fresh=(await cmd({op:"state"})).boards.find(b=>b.name==="新画布")
    assert.equal((await canvas(fresh)).canvas.cards.length,0)
    await openCurrentBoard(p)
    await p.locator(".canvas-catalog").waitFor()
    if(await p.getByRole("region",{name:"画布小工具"}).count()===0){
      await click("添加扩展")
      await click("添加小工具")
      await p.locator(".cl-option").filter({hasText:"求和"}).click()
    }
    const tools=p.getByRole("region",{name:"画布小工具"})
    const header=tools.locator(".cl-header")
    if(await header.getAttribute("aria-expanded")==="false")await header.click()
    await click("求和",tools)
    await tools.getByText(/未读取资料/).waitFor()
    await click("移除 求和",tools)
    await tools.waitFor({state:"detached"})
    await p.clock.install()
    await click("扩展中心")
    await p.getByRole("tab",{name:"技能",exact:true}).click()
    const pane=p.locator(".project-directory")
    await click("新建技能",pane)
    await pane.getByLabel("包标识").fill("example")
    await pane.getByLabel(/技能正文 ·/).fill("复核说明")
    assert.equal(await pane.getByLabel("保存位置").inputValue(),"project")
    assert.equal(await pane.getByRole("button",{name:"预览并确认"}).isDisabled(),true)
    await pane.getByLabel("保存位置").selectOption("custom")
    // A focused editor renews the directory without replacing the textarea
    // or resetting the selection, unsaved text or destination.
    const editor=await pane.getByLabel(/技能正文 ·/).elementHandle()
    await editor.focus()
    await editor.evaluate(el=>el.setSelectionRange(1,3))
    assert(await editor.evaluate(el=>document.hasFocus()&&document.activeElement===el))
    await put(join(home,".centaurus","skills","renewed","SKILL.md"),"刷新后可见")
    await p.clock.fastForward(120001)
    await pane.getByText("renewed",{exact:true}).waitFor()
    assert.deepEqual(await editor.evaluate(el=>[el.isConnected,document.activeElement===el,el.value,el.selectionStart,el.selectionEnd]),
      [true,true,"复核说明",1,3])
    await editor.dispose()
    assert.equal(await pane.getByLabel("保存位置").inputValue(),"custom")
    await allow(null,out)
    await click("预览并确认",pane)
    await pane.getByText(/已取消。草稿/).waitFor()
    assert.equal(await pane.getByLabel(/技能正文 ·/).inputValue(),"复核说明")
    assert(!(await readdir(out)).includes("example"))
    assert(!await pane.evaluate(el=>el.scrollWidth>el.clientWidth+1))
  })
  console.log("Distribution passed: verified drafts, four targets, three formats, denial, atomic save, independent tools, scoped and revocable canvas references")
}finally{
  if(dirname(root)===resolve(tmpdir())&&basename(root).startsWith("centaurus-share-"))
    await rm(root,{recursive:true,force:true,maxRetries:6,retryDelay:200})
}
