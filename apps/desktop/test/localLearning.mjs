// The actual React panel runs in a sandboxed Electron window. All harness
// data, host replies and decisions are synthetic. No daemon or credentials.
import assert from "node:assert/strict"
import {copyFile,mkdtemp,rm,writeFile} from "node:fs/promises"
import {createRequire} from "node:module"
import {tmpdir} from "node:os"
import {dirname,join,resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {build} from "esbuild"
import {_electron} from "playwright-core"

const root=await mkdtemp(join(tmpdir(),"centaurus-learning-ui-"))
const profile=join(root,"profile")
const space="1".repeat(32),session="2".repeat(32),task="3".repeat(32)
const note="4".repeat(32),source="5".repeat(32),proof="6".repeat(32),member="7".repeat(32)

async function launch(){
  await copyFile("web/index.html",join(root,"index.html"))
  await build({stdin:{resolveDir:process.cwd(),loader:"tsx",contents:`
    import React from "react"
    import {createRoot} from "react-dom/client"
    import {flushSync} from "react-dom"
    import {applyLocale} from "./shared/uiLocale"
    import "./web/styles/style.css"
    import {LocalLearning} from "./web/features/learning/localLearning"
    const app=createRoot(document.querySelector("#root"))
    const space="1".repeat(32),session="2".repeat(32),task="3".repeat(32)
    const subscriptions=new Set()
    window.lost=()=>subscriptions.forEach(fn=>fn())
    window.calls=[]
    window.harness={
      projects:{console:{onDisconnect(fn){subscriptions.add(fn);return ()=>subscriptions.delete(fn)}}},
      bots:{available:async()=>({enabled:true}),read:async()=>({items:[]})},
      learning:{
        available:async()=>window.mode,
        clear:async()=>{window.calls.push({action:"clear"})},
        discardTeaching:async()=>{window.calls.push({action:"discard"})},
        teach:async(owner,task,example)=>{
          window.calls.push({action:"teaching",owner,task,example})
          if(example.verify&&window.delayVerify)await new Promise(resolve=>{window.finishVerify=resolve})
          return example.verify?"test sample":example.steps.map(s=>s.slot).join(" ")
        },
        read:async(owner,q)=>{
          window.calls.push({owner,...q})
          if(window.delay===q.domain){
            window.delay=null
            await new Promise(resolve=>{window.finish=resolve})
          }
          if(q.action==="learning.preview")return {title:"synthetic evidence",count:2,kind:"task",expected:0,preview:"6".repeat(32)}
          if(q.action==="memory.explain"){
            if(window.withdrawn)throw Error("required_context_unavailable")
            return {bytes:345,hint:"L0 hint",shortened:true,...q.level>=1&&{method:"L1 method"},
              ...q.level>=2&&{condition:"local_checklist",except:"withdrawn_source"},
              ...q.level>=3&&{evidence:{goal:"original task",receipt:"L3 receipt",count:2,acceptance:1,evaluation:1}}}
          }
          if(q.action==="history.list"){
            const first={target:"1".repeat(32),identity:"i",text:"old content",role:"goal",version:1,position:1,
              session:"s",audience:"a",revision:0,state:"current",residence:"local",scope:"session",selectable:true}
            if(!window.mode.enabled)return {items:[{...first,state:"replaced",revision:1,replacement:"j",selectable:false}]}
            if(!q.page)return {items:[first,{...first,session:"other",identity:"other",target:"3".repeat(32)}],next:1}
            return {items:[{...first,target:"2".repeat(32),identity:"j",position:2,text:"new content"}]}
          }
          if(q.action==="learning.list"&&q.kind==="workflow"){
            const row={name:"Preview",version:2,state:"downranked",failures:2,scenarios:1,candidate:false,
              changed:false,gate:"examples",checks:["order","duplicates"],revision:0}
            return {items:[{...row,token:"a".repeat(32),title:"Rejected"},
              {...row,token:"b".repeat(32),title:"Stale",changed:true,gate:"blocked"},
              {...row,token:"c".repeat(32),title:"Veto",verdict:"veto",reason:"order",changed:true,revision:3,gate:"regression"}]}
          }
          if(q.action==="learning.authorizations"){
            const method={name:"#123456abcdef",version:"1.0",usage:"shared"}
            return q.page===64?{items:[{...method,token:"8".repeat(32)}]}:
              {items:[{...method,label:"Alex",token:"7".repeat(32)}],next:64}
          }
          if(window.mode.authorizations&&q.action==="memory.list")throw Error("project content unavailable")
          const item=(id,kind,revision)=>({target:id.repeat(32),revision,kind,usage:"note",
            content:window.mode.enabled?q.domain+" "+kind:""})
          return {items:[item("4","memory",2),...(owner?[item("5","attribution",1)]:[])]}
        },
        recover:async owner=>{window.calls.push({action:"recover",owner});return "cleared"},
        apply:async(owner,q)=>{
          window.calls.push({owner,...q})
          if(window.answer==="cancel")throw Error("ERR_LEARNING_CANCELLED")
          if(window.answer==="unknown")throw Error("ERR_LEARNING_UNKNOWN")
          if(window.answer==="delay")await new Promise((resolve,reject)=>{
            window.finishWrite=resolve
            window.rejectWrite=code=>reject(Error(code))
          })
          return {status:"accepted",revision:3}
        },
      }
    }
    let generation=0
    window.mount=(locale="zh-CN",bot,enabled=true,lookupOnly=false,handoff=false,authorizations=false,currentSpace=space)=>{
      applyLocale(locale)
      window.answer=""
      window.mode={enabled,maintenance:!lookupOnly,bots:!authorizations,lookupOnly,handoff,authorizations,layers:enabled}
      flushSync(()=>app.render(<LocalLearning key={++generation} space={currentSpace} project={currentSpace===space?"Alpha":"Beta"} session={session} task={task} bot={bot}/>))
    }
    window.mount()
    window.openHistory=async(language,mode)=>{
      const {HistoryPicker}=await import("./web/features/chat/historyPicker")
      applyLocale(language)
      window.answer=""
      window.mode={enabled:mode==="edit",maintenance:true,corrections:mode}
      flushSync(()=>app.render(<HistoryPicker key={++generation} space={space} session={session}
        read={async()=>({availability:"available",items:[]})} changed={()=>window.calls.push({action:"refresh"})}/>))
    }
    window.openReceipt=async()=>{
      applyLocale("en")
      const state=window.receipt={busy:false,preparing:false,modelReads:0,prepares:0,reads:0}
      window.harness.homeChat=async q=>{
        if(q.action==="prepare"){
          state.prepares++
          if(state.busy)return {error:"ERR_PLAN_BUSY"}
          if(state.hold){
            state.hold=false
            state.preparing=true
            await new Promise(resolve=>{state.finish=resolve})
            state.preparing=false
          }
          return {delivery:{ticket:String(state.prepares),history:{items:[]}}}
        }
        if(q.op!=="sources")throw Error("unexpected context call")
        state.reads++
        if(state.busy||state.preparing)return {error:"ERR_PLAN_BUSY"}
        if(state.denied)return {error:"ERR_SCOPE_INVALID"}
        return {items:[{ref:"one",role:"user",position:1,version:1,session:"local",text:"39 px",selection:"project"}]}
      }
      const {useHomeChat}=await import("./web/features/chat/homeChat")
      const {ContextReceipt}=await import("./web/features/chat/messageContext")
      function Conversation({current}){
        React.useEffect(()=>{
          if(current===session&&++state.modelReads===2)state.busy=true
        },[current])
        const {context,refresh,preparing}=useHomeChat(space,current,{selected:{slug:"fixture"},config_revision:1},current===session,"",1)
        state.refresh=refresh
        return <div id="receipt" aria-busy={preparing}>
          {context.available&&<ContextReceipt space={space} session={current} turn={{position:2,version:1}}/>}
        </div>
      }
      state.mount=home=>flushSync(()=>app.render(<Conversation current={home?session:task}/>))
      state.mount(true)
    }
    window.openDirectory=async locale=>{
      const {Directory}=await import("./web/features/extensions/directory")
      applyLocale(locale)
      const item={ref:"grant",kind:"skills",access:"read",revision:2,digest:"a".repeat(64)}
      const page={maintenance:true,pending:true,enabled:false,discover:true,name:"Alpha",
        roots:[{ref:"source",label:"Original",lost:false}],items:[],lost:[item],issues:[],log:[],learned:[]}
      window.directoryCalls=[]
      window.harness.projects.directory=async request=>{
        window.directoryCalls.push(request)
        switch(request.op){
          case "list":break
          case "reconcile":page.pending=false;break
          case "disable":page.lost=[];break
          case "remove":page.roots=[];break
          case "stop":page.discover=false;break
          default:throw Error("unexpected operation")
        }
        return {page:structuredClone(page)}
      }
      flushSync(()=>app.render(<Directory key={++generation} space={space} kind="skills"/>))
    }
    window.openLearn=async()=>{
      const {LearningPage}=await import("./web/features/learning/projectLearning")
      applyLocale("zh-CN")
      window.mode={enabled:true,maintenance:true,bots:true,handoff:true}
      window.harness.projects.learning=async({kind,input})=>{
        if(kind==="turn")return {memory:{revision:1,items:[],local:[],personal:[],remote:[],prompts:{}},skill:null}
        if(input.op==="search")return {items:[]}
        if(input.op==="draft"){window.calls.push({action:"skill.draft",...input});return {cancelled:true}}
        throw Error("unexpected operation")
      }
      const scope={space,project:"Alpha",session,tab:"learn",task:{id:task,title:"Approved"}}
      flushSync(()=>app.render(<LearningPage scope={scope} onBusy={()=>{}} back={()=>{}}/>))
    }
  `},define:{"process.env.NODE_ENV":'"production"'},loader:{".svg":"dataurl"},bundle:true,outfile:join(root,"app.js")})
  const main=join(root,"main.cjs")
  await writeFile(main,`
    const {app,BrowserWindow,screen}=require("electron")
    let win
    app.whenReady().then(()=>{
      const x=Math.min(...screen.getAllDisplays().map(d=>d.bounds.x))-2300
      win=new BrowserWindow({x,y:0,width:1200,height:830,frame:false,show:false,skipTaskbar:true,
        webPreferences:{backgroundThrottling:false,sandbox:true,contextIsolation:true,nodeIntegration:false}})
      win.showInactive()
      win.loadURL("about:blank")
    })
  `)
  return _electron.launch({executablePath:createRequire(import.meta.url)("electron"),args:[
    main,"--user-data-dir="+profile,"--disable-gpu","--disable-background-networking",
    "--disable-renderer-backgrounding","--disable-backgrounding-occluded-windows","--host-resolver-rules=MAP * ~NOTFOUND"]})
}

async function check(page){
  const head=page.locator(".ll-head")
  const tabs=page.locator(".ll-tabs button")
  const editor=page.locator(".ll-body textarea")
  const ready=()=>page.locator('.ll-body[aria-busy="false"]').waitFor()
  const issue=act=>page.locator('[data-learning-action="'+act+'"]')
  const status=page.locator('.ll-body [role="status"]')
  const calls=action=>page.evaluate(action=>window.calls.filter(c=>c.action===action),action)
  const last=async action=>(await calls(action)).at(-1)
  const answer=choice=>page.evaluate(c=>{window.answer=c},choice)
  assert.equal(await head.getAttribute("aria-expanded"),"false")
  assert.equal(await editor.count(),0)
  await head.focus()
  await page.keyboard.press("Enter")
  await ready()
  assert.equal(await head.getAttribute("aria-expanded"),"true")
  assert.deepEqual(await tabs.allTextContents(),["个人","项目","当前会话"])
  assert.deepEqual(await last("memory.list"),{owner:space,action:"memory.list",domain:"project"})
  await editor.fill("not for personal memory")
  await page.evaluate(()=>{window.delay="personal"})
  await tabs.nth(0).click()
  await page.waitForFunction(()=>!!window.finish)
  assert.equal(await editor.inputValue(),"")
  assert.deepEqual(await last("memory.list"),{owner:null,action:"memory.list",domain:"personal"})
  assert.equal(await page.getByText("核对整组依据").count(),0)
  await tabs.nth(2).click()
  await ready()
  await page.evaluate(()=>window.finish())
  await page.getByText("session memory").waitFor()
  assert.equal(await page.getByText("personal memory").count(),0)
  assert.deepEqual(await last("memory.list"),{owner:space,action:"memory.list",domain:"session",session})
  assert.ok((await calls("clear")).length>=2)

  // Cancel and retry must keep the same draft, selection and revision.
  await page.getByRole("button",{name:"修改"}).click()
  assert.equal(await editor.inputValue(),"session memory")
  const noteLimit="🐱".repeat(512)
  for(const bad of ["a\u202eb","a\u0085b","\ufeff",noteLimit+"x"]){
    await editor.fill(bad)
    assert.equal(await editor.inputValue(),bad)
    assert.equal(await issue("memory.correct").last().isDisabled(),true)
    assert.equal(await editor.getAttribute("aria-invalid"),"true")
    assert.match(await status.textContent(),/512/)
  }
  await editor.fill(noteLimit)
  assert.equal(await editor.inputValue(),noteLimit)
  assert.equal(await issue("memory.correct").last().isEnabled(),true)
  assert.equal((await calls("memory.correct")).length,0)
  await editor.fill(" revised text ")
  await answer("cancel")
  await issue("memory.correct").last().click()
  await ready()
  assert.equal(await editor.inputValue()," revised text ")
  assert.equal(await status.count(),0)
  const edit={owner:space,domain:"session",session,action:"memory.correct",target:note,expected:2,content:"revised text"}
  assert.deepEqual(await calls("memory.correct"),[edit])
  await answer("ok")
  await issue("memory.correct").last().click()
  await ready()
  assert.deepEqual(await calls("memory.correct"),[edit,edit])
  assert.equal(await editor.inputValue(),"")
  assert.equal(await status.textContent(),"操作已核实。")
  await page.getByText("核对整组依据").click()
  await page.getByText("synthetic evidence").waitFor()
  assert.deepEqual(await last("learning.preview"),{owner:space,domain:"session",session,task,action:"learning.preview"})
  assert.equal((await calls("learning.propose")).length,0)
  await issue("learning.propose").click()
  await ready()
  assert.deepEqual(await last("learning.propose"),{owner:space,domain:"session",session,action:"learning.propose",expected:0,preview:proof})
  await issue("memory.correct").first().click()
  await ready()
  const adopted=await last("memory.correct")
  assert.equal(adopted.source,source)
  assert.equal(adopted.source_rev,1)
  assert.equal(adopted.usage,"detail")

  await answer("unknown")
  await issue("memory.revoke").click()
  await ready()
  assert.match(await status.textContent(),/核实/)
  assert.equal((await calls("recover")).length,0)
  await issue("recover").click()
  await ready()
  assert.deepEqual(await last("recover"),{action:"recover",owner:space})
  assert.equal((await calls("memory.revoke")).length,1)
  // Folding and switching domains are both unavailable while a native
  // decision is outstanding. A successful reply re-enables navigation.
  await editor.fill("in flight")
  await answer("delay")
  const prior=(await calls("clear")).length
  await issue("memory.correct").last().click()
  await page.waitForFunction(()=>!!window.finishWrite)
  assert.ok(await head.isDisabled())
  assert.equal(await page.locator(".ll-tabs button:disabled").count(),3)
  await page.evaluate(()=>{document.querySelector(".ll-tabs button").click();document.querySelector(".ll-head").click()})
  assert.equal(await editor.inputValue(),"in flight")
  assert.equal((await calls("clear")).length,prior)
  await page.evaluate(()=>{window.finishWrite();delete window.finishWrite})
  await ready()
  assert.ok(await head.isEnabled())
  assert.equal(await page.locator(".ll-tabs button:disabled").count(),0)
  await head.click()
  assert.equal(await editor.count(),0)
  await page.clock.install()
  for(const [lang,title] of [["en","Local memory"],["zh-TW","本機記憶"],["zh-CN","本机记忆"]]){
    await page.evaluate(lang=>window.mount(lang,undefined,true,false,true),lang)
    await page.getByRole("button",{name:title}).click()
    await ready()
    const review=page.locator(".ll-workflow")
    await review.locator("summary").click()
    await review.getByText("Rejected",{exact:true}).waitFor()
    assert.equal(await review.locator("article").nth(1).locator("button,select").count(),0)
    assert.equal(await review.locator("article").nth(2).locator("button").count(),1)
    assert.equal(await review.locator("button:disabled").count(),2)
    for(const width of [1440,1024,390,320]){
      await page.setViewportSize({width,height:820})
      const overflow=await page.locator(".ll-panel").evaluate(async el=>{
        await new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(done)))
        const edge=el.getBoundingClientRect().right+1
        const clipped=Array.from(el.querySelectorAll("*"))
          .filter(e=>e.getBoundingClientRect().right>edge||e.clientWidth&&e.scrollWidth>e.clientWidth+1)
          .map(e=>[e.className||e.tagName,e.clientWidth,e.scrollWidth])
        if(el.scrollWidth>el.clientWidth+1)clipped.push(["scroll",el.scrollWidth,el.clientWidth])
        return clipped
      })
      assert.deepEqual(overflow,[],lang+" at "+width)
    }
  }

  await page.setViewportSize({width:720,height:820})
  const buttons=name=>page.getByRole("button",{name,exact:true})
  const wf=page.locator(".ll-workflow")
  await wf.getByLabel("选择核对项").selectOption("duplicates")
  assert.equal(await buttons("归因失败").getAttribute("data-learning-action"),"learning.propose")
  assert.equal(await buttons("明确否决").getAttribute("data-learning-action"),"learning.propose")
  await buttons("归因失败").click()
  await ready()
  assert.deepEqual(await last("learning.propose"),{owner:space,action:"learning.propose",domain:"project",kind:"workflow",
    token:"a".repeat(32),expected:0,usage:"failure",content:"duplicates"})
  await wf.locator("summary").click()
  assert.equal(await buttons("撤回此判断").getAttribute("data-learning-action"),"learning.withdraw")
  await buttons("撤回此判断").click()
  await ready()
  assert.deepEqual(await last("learning.withdraw"),{owner:space,action:"learning.withdraw",domain:"project",kind:"workflow",
    token:"c".repeat(32),expected:3})
  await buttons("例行任务草案").click()
  const title=page.getByLabel("例行任务草案")
  await title.fill("按周核对")
  await answer("cancel")
  await buttons("核对并保存草案").click()
  await ready()
  assert.equal(await title.inputValue(),"按周核对")
  await answer("")
  await buttons("核对并保存草案").click()
  await ready()
  assert.deepEqual(await last("learning.propose"),{owner:space,domain:"project",action:"learning.propose",
    kind:"routine",source,source_rev:1,expected:0,content:"按周核对"})
  await buttons("新成员草案").click()
  await page.getByLabel("新成员草案").fill("资料复核")
  await buttons("核对并保存草案").click()
  await ready()
  assert.equal((await last("learning.propose")).kind,"new_member")
  const teach=page.locator(".lh-handoff details").filter({hasText:"我演示一次"})
  await teach.locator("summary").click()
  const beforeDemo=(await calls("learning.preview")).length
  // Begin a minute after the panel opens. Its 119s timeout will fire
  // while verification is pending, within teaching's own 90s validity.
  await page.clock.fastForward(60000)
  await buttons("开始演示").click()
  assert.ok(await head.isDisabled())
  assert.ok(await page.locator(".ll-tools button").first().isDisabled())
  await buttons("核对验收任务").click()
  await buttons("暂停").click()
  assert.equal(await buttons("核对验收任务").count(),0)
  await buttons("删步").click()
  assert.ok(await buttons("停止并整理").isDisabled())
  await buttons("继续演示").click()
  await buttons("核对整组成果数").click()
  await buttons("停止并整理").click()
  await teach.getByRole("checkbox").check()
  await teach.getByPlaceholder("用通用参数描述这一步").fill("核对交付数量")
  for(const key of ["适用前提","成功证据","例外"])await teach.getByLabel(key).fill(key)
  assert.ok(await buttons("验证样例").isDisabled())
  assert.ok(await buttons("填入新草案").isEnabled())
  await teach.getByLabel("失败时如何处理").fill("暂停并报告")
  const discarded=(await calls("discard")).length
  const cleared=(await calls("clear")).length
  await page.evaluate(()=>{window.delayVerify=true})
  await buttons("验证样例").click()
  await page.waitForFunction(()=>!!window.finishVerify)
  await page.clock.fastForward(60000)
  assert.ok(await head.isDisabled())
  assert.ok(await buttons("验证样例").isDisabled())
  assert.equal((await calls("discard")).length,discarded)
  assert.equal((await calls("clear")).length,cleared)
  await page.evaluate(()=>{window.delayVerify=false;window.finishVerify()})
  await teach.getByText(/test sample/).waitFor()
  await teach.getByLabel("失败时如何处理").fill("暂停并报告。")
  assert.equal(await teach.getByText(/test sample/).count(),0)
  await buttons("填入新草案").click()
  assert.equal((await calls("discard")).length,discarded+1)
  assert.ok(await head.isEnabled())
  assert.deepEqual((await last("teaching")).example.steps,[{kind:"count",receipt:proof,slot:"核对交付数量"}])
  await buttons("核对并保存草案").click()
  await ready()
  const teaching=await last("learning.propose")
  assert.equal(teaching.kind,"role")
  assert.match(teaching.content,/核对交付数量/)
  assert.doesNotMatch(teaching.content,/synthetic evidence|核对验收任务|66666666/)
  assert.equal((await calls("learning.preview")).length,beforeDemo+2,"never replay the demonstration")
  await teach.locator("summary").click()
  await buttons("开始演示").click()
  await buttons("核对验收任务").click()
  await buttons("放弃演示").click()
  assert.equal(await buttons("删步").count(),0)
  assert.equal(await teach.getByText("synthetic evidence").count(),0)
  assert.ok(await head.isEnabled())
  await buttons("开始演示").click()
  await buttons("核对验收任务").click()
  await page.clock.fastForward(90001)
  await buttons("开始演示").waitFor()
  assert.ok(await head.isEnabled())
  assert.equal((await calls("discard")).length,discarded+3)
  await page.evaluate(()=>{
    window.harness.learning.template=async()=>({format:"centaurus.role.v1",role:"review",
      inputs:"list",deliverable:"report",limits:"local",methods:[],tools:["gap"]})
  })
  await page.locator(".lh-handoff summary").filter({hasText:"岗位模板"}).click()
  await buttons("导入预览").click()
  await page.getByText("gap · 尚未匹配或授权").waitFor()
  await page.evaluate(()=>{
    window.harness.learning.template=async()=>({format:"centaurus.role.v1",role:"review",
      inputs:"list",deliverable:"report",limits:"local",methods:["Duplicate","Unavailable"],tools:["Visible","Denied"]})
    window.harness.projects.directory=async()=>({page:{enabled:true,discover:true,issues:[],lost:[],learned:[{name:"Duplicate"}],
      items:[{kind:"skills",slug:"duplicate",name:"Duplicate"},{kind:"tools",slug:"visible",name:"Visible",access:"read"},
        {kind:"tools",slug:"denied",name:"Denied",access:"index"}]}})
  })
  await buttons("导入预览").click()
  for(const label of ["Duplicate · 同名冲突，请人工核对版本","Unavailable · 当前可见目录中缺失",
    "Visible · 名称匹配，仍需核对版本并单独授权","Denied · 未授权"])await page.getByText(label).waitFor()
  await buttons("填入新草案").click()
  await buttons("核对并保存草案").click()
  await ready()
  assert.equal(JSON.parse((await last("learning.propose")).content).role,"review")

  // A template is portable text. In another project consult only that
  // project's inventory and create a new role draft with no source authority.
  const destination="9".repeat(32)
  const beforeImport=(await calls("learning.propose")).length
  await page.evaluate(other=>{
    window.mount("zh-CN",undefined,true,false,true,false,other)
    window.targetRequests=[]
    window.harness.projects.directory=async q=>{
      window.targetRequests.push(q)
      return {page:{enabled:true,discover:true,issues:[],lost:[],learned:[],items:[]}}
    }
  },destination)
  await head.click()
  await ready()
  await page.locator(".lh-handoff summary").filter({hasText:"岗位模板"}).click()
  await buttons("导入预览").click()
  await page.getByText("Visible · 当前可见目录中缺失").waitFor()
  await buttons("填入新草案").click()
  assert.equal((await calls("learning.propose")).length,beforeImport)
  await buttons("核对并保存草案").click()
  await ready()
  const imported=await last("learning.propose")
  assert.deepEqual(await page.evaluate(()=>window.targetRequests),[{space:destination,op:"list"}])
  assert.equal((await calls("learning.propose")).length,beforeImport+1)
  assert.deepEqual(imported,{owner:destination,action:"learning.propose",domain:"project",
    kind:"role",expected:0,content:imported.content})
  assert.deepEqual(JSON.parse(imported.content).tools,["Visible","Denied"])

  // Parent expiry removes the expanded evidence without dismissing
  // a nested roster or an outstanding native import.
  await page.evaluate(()=>window.mount("zh-CN",undefined,true,false,true))
  await head.click()
  await ready()
  for(let i=0;i<=3;i++){
    await page.locator('[data-memory-layer="'+i+'"]').first().click()
    await page.locator(".ll-explanation").waitFor()
  }
  assert.match(await page.locator(".ll-explanation").innerText(),/L3 receipt/)
  await buttons("交给已有成员").click()
  const roster=page.locator("dialog.bm-dialog[open]")
  await roster.waitFor()
  await page.clock.fastForward(119001)
  assert.equal(await page.locator(".ll-explanation").count(),0)
  assert.ok(await roster.isVisible())
  assert.ok(await head.isDisabled())
  await roster.locator(".bm-header button").last().click()
  await ready()
  await page.evaluate(()=>{
    window.harness.learning.template=async()=>new Promise(resolve=>{window.finishImport=()=>resolve({
      format:"centaurus.role.v1",role:"still active",inputs:"x",deliverable:"y",limits:"z",methods:[],tools:[]})})
  })
  await page.locator(".lh-handoff summary").filter({hasText:"岗位模板"}).click()
  await buttons("导入预览").click()
  await page.waitForFunction(()=>!!window.finishImport)
  await page.clock.fastForward(119001)
  assert.ok(await head.isDisabled())
  await page.evaluate(()=>window.finishImport())
  await page.waitForFunction(()=>document.querySelector(".lh-handoff input")?.value==="still active")
  assert.ok(await head.isEnabled())
  await page.evaluate(()=>{
    window.harness.learning.template=async()=>{throw Error("template unavailable")}
  })
  await buttons("导入预览").click()
  await page.getByText(/请核对格式和路径/).waitFor()
  assert.ok(await head.isEnabled())
  // A late template reply must release only its own hold on navigation.
  await page.evaluate(()=>{
    delete window.finishImport
    window.harness.learning.template=async()=>new Promise(resolve=>{window.finishImport=()=>resolve(null)})
  })
  await buttons("导入预览").click()
  await page.waitForFunction(()=>!!window.finishImport)
  await buttons("交给已有成员").click()
  await roster.waitFor()
  await page.evaluate(()=>window.finishImport())
  await page.waitForFunction(()=>!document.querySelector(".lh-handoff fieldset").disabled)
  assert.ok(await roster.isVisible())
  assert.ok(await head.isDisabled())
  await roster.locator(".bm-header button").last().click()
  await ready()
  assert.ok(await head.isEnabled())

  // Closing the roster first must not refresh away a still-live teaching receipt.
  const beforeClose=(await calls("discard")).length
  await teach.locator("summary").click()
  await buttons("开始演示").click()
  await buttons("核对验收任务").click()
  await buttons("暂停").click()
  await buttons("交给已有成员").click()
  await roster.locator(".bm-header button").last().click()
  assert.ok(await head.isDisabled())
  assert.ok(await buttons("继续演示").isVisible())
  assert.equal((await calls("discard")).length,beforeClose)
  await page.evaluate(()=>window.lost())
  await page.waitForFunction(()=>!document.querySelector(".lh-handoff"))
  assert.equal((await calls("discard")).length,beforeClose+1)

  // Both product switches off. Project owners can still revoke existing
  // grants without opening the member selector or getting any method text.
  await page.evaluate(()=>window.mount("zh-CN",undefined,false,false,false,true))
  await head.click()
  await ready()
  const access=page.locator("summary").filter({hasText:"本项目方法授权"})
  await access.click()
  await buttons("移除此成员的授权").click()
  await ready()
  const reduced={owner:space,domain:"project",action:"learning.propose",kind:"method",expected:0}
  assert.deepEqual(await last("learning.propose"),{...reduced,authorization:member,usage:"remove"})
  await access.click()
  await buttons("下一页").click()
  await buttons("撤回共享版本").click()
  await ready()
  assert.deepEqual(await last("learning.propose"),{...reduced,authorization:"8".repeat(32),usage:"disable"})
  assert.equal(await buttons("交给已有成员").count(),0)
  assert.equal(await editor.count(),0)

  // With learning disabled, only tracking and revocation are available.
  await page.evaluate(()=>window.mount("en",undefined,false))
  await head.click()
  await ready()
  assert.equal(await editor.count(),0)
  assert.equal(await issue("memory.correct").count(),0)
  assert.equal(await page.locator(".ll-row p").count(),0)
  await issue("learning.withdraw").click()
  await ready()
  assert.deepEqual(await last("learning.withdraw"),{owner:space,domain:"project",action:"learning.withdraw",target:source,expected:1})

  // No native host: receipt lookup must not require a list or a write.
  const reads=(await calls("memory.list")).length
  await page.evaluate(()=>window.mount("en",undefined,false,true))
  await head.click()
  await ready()
  await page.getByText(/Confirmation unavailable/).waitFor()
  await issue("recover").click()
  await page.getByText(/Local tracking cleared/).waitFor()
  assert.equal((await calls("memory.list")).length,reads)
  assert.equal(await editor.count(),0)
  assert.equal(await issue("learning.withdraw").count(),0)

  await page.evaluate(()=>window.mount("en"))
  await head.click()
  await ready()
  await editor.fill("offline draft")
  const priorReads=(await calls("memory.list")).length
  await page.evaluate(()=>window.lost())
  await page.getByText("Disconnected.").waitFor()
  assert.ok(await head.isDisabled())
  assert.equal(await page.locator(".ll-tabs button:disabled").count(),3)
  await page.evaluate(()=>{document.querySelector(".ll-head").click();document.querySelector(".ll-tabs button").click()})
  assert.ok(await editor.isDisabled())
  assert.equal(await editor.inputValue(),"")
  assert.equal((await calls("memory.list")).length,priorReads)
  await page.evaluate(id=>window.mount("en",id),member)
  await ready()
  assert.equal(await tabs.count(),0)
  assert.equal(await issue("memory.correct").count(),1)
  assert.deepEqual(await last("memory.list"),{owner:space,action:"memory.list",domain:"bot",bot_id:member})
  await editor.fill("do not retain after disconnect")
  await answer("delay")
  await issue("memory.correct").click()
  await page.waitForFunction(()=>!!window.finishWrite)
  const before=(await calls("memory.list")).length
  await page.evaluate(()=>{window.lost();window.finishWrite()})
  await page.getByText("Disconnected.").waitFor()
  assert.equal(await editor.inputValue(),"")
  assert.ok(await editor.isDisabled())
  assert.equal(await page.locator(".ll-row p").count(),0)
  assert.equal((await calls("memory.list")).length,before)
  await page.setViewportSize({width:1024,height:760})
  await page.evaluate(()=>window.openLearn())
  const choices=page.locator(".learning-checks input[type=checkbox]")
  await choices.first().waitFor()
  assert.equal(await choices.count(),3)
  assert.equal(await page.locator(".learning-checks input:checked").count(),0)
  await buttons("保存为模板").click()
  assert.ok(!("checks" in await last("skill.draft")))
  await choices.nth(2).check()
  await choices.nth(0).check()
  await buttons("保存为模板").click()
  assert.deepEqual((await last("skill.draft")).checks,["order","duplicates"])

  // The maintenance directory is a real clickable path, with no package
  // search, positive grant, draft, or local-content reading controls.
  for(const [locale,title,revoke,manage,remove,stop] of [
    ["zh-CN","核对原单","撤销许可","管理目录","撤销发现","关闭发现"],
    ["en","Check original receipt","Revoke permission","Manage directories","Remove directory","Turn off discovery"],
    ["zh-TW","核對原單","撤銷授權","管理目錄","撤銷探索","關閉探索"]]){
    await page.evaluate(locale=>window.openDirectory(locale),locale)
    await buttons(title).click()
    const dir=page.locator(".project-directory")
    await dir.getByText(/aaaaaaaaaaaa/).waitFor()
    assert.equal(await dir.locator("input,textarea,select").count(),0)
    assert.equal(await buttons("添加项目目录").count(),0)
    await buttons(revoke).click()
    await buttons(manage).click()
    await dir.getByText("Original").waitFor()
    assert.equal(await buttons("添加项目目录").count(),0)
    await buttons(remove).click()
    await buttons(stop).click()
    await buttons(stop).waitFor({state:"detached"})
    assert.equal(await buttons("恢复发现").count(),0)
    assert.deepEqual(await page.evaluate(()=>window.directoryCalls.filter(c=>c.op!=="list")),[
      {space,op:"reconcile"},{space,op:"disable",ref:"grant"},{space,op:"remove",ref:"source"},{space,op:"stop"}])
  }
}

async function checkCorrections(page){
  const mount=async(lang,mode)=>{
    await page.evaluate(([l,m])=>window.openHistory(l,m),[lang,mode])
    await page.locator(".history-open").click()
    await page.locator(".history-correct").click()
    await page.locator(".history-item button").first().waitFor()
  }
  const button=action=>page.locator('[data-learning-action="'+action+'"]')
  const last=action=>page.evaluate(k=>window.calls.filter(q=>q.action===k).at(-1),action)
  const choose=()=>page.locator(".history-item button").first().click()
  for(const [lang,title] of [["zh-CN","更正历史"],["en","Corrections"],["zh-TW","更正歷史"]]){
    await mount(lang,"edit")
    assert.equal(await page.locator("dialog h2").innerText(),title)
    await choose()
    assert.equal(await page.locator(".history-item").count(),0,"different local sessions cannot be paired")
    await page.locator(".history-corrections>.row:last-child button").click()
    await choose()
    assert.deepEqual(await page.locator(".hc-review p").allTextContents(),["old content","new content"])
    for(const width of [1440,1024,390,320]){
      await page.setViewportSize({width,height:760})
      assert(await page.locator(".history-corrections").evaluate(el=>el.scrollWidth<=el.clientWidth+1))
    }
    await page.evaluate(()=>{window.answer="cancel"})
    const refreshes=()=>page.evaluate(()=>window.calls.filter(c=>c.action==="refresh").length)
    const before=await refreshes()
    await button("history.correct").focus()
    await page.keyboard.press("Enter")
    await page.locator(".history-corrections [role=status]").waitFor()
    assert.equal(await page.locator(".hc-review p").count(),2)
    assert.equal(await refreshes(),before)
    await page.evaluate(()=>{window.answer=""})
    await button("history.correct").click()
    await page.locator(".hc-review").waitFor({state:"detached"})
    assert.equal(await refreshes(),before+1)
    assert.deepEqual(await last("history.correct"),{action:"history.correct",owner:space,domain:"project",
      expected:0,source_rev:0,target:"1".repeat(32),source:"2".repeat(32)})
    await page.keyboard.press("Escape")
    await page.locator(".history-corrections").waitFor({state:"detached"})
  }
  const status=page.locator(".history-corrections [role=status]").first()
  for(const outcome of ["accepted","cancelled","unknown"]){
    await mount("en","edit")
    await choose()
    await page.locator(".history-corrections>.row:last-child button").click()
    await choose()
    await page.clock.fastForward(100_000)
    const before=await page.evaluate(()=>{
      window.answer="delay"
      window.finishWrite=undefined
      return window.calls.filter(q=>q.action==="refresh").length
    })
    await button("history.correct").click()
    await page.waitForFunction(()=>!!window.finishWrite)
    await page.clock.fastForward(15_000)
    assert(await button("history.correct").isDisabled())
    assert(await button("recover").isDisabled())
    assert.equal(await page.locator(".hc-review p").count(),2)
    await page.evaluate(result=>{
      if(result==="accepted")window.finishWrite()
      else window.rejectWrite(result==="cancelled"?"ERR_LEARNING_CANCELLED":"ERR_LEARNING_UNKNOWN")
    },outcome)
    await page.locator(".hc-review").waitFor({state:"detached"})
    assert.equal(await status.innerText(),outcome==="accepted"?"Operation verified.":
      outcome==="cancelled"?"Selection expired. Search again.":"Check the last operation before continuing.")
    assert.equal(await page.evaluate(()=>window.calls.filter(q=>q.action==="refresh").length),
      before+Number(outcome!=="cancelled"))
    await page.keyboard.press("Escape")
    await page.locator(".history-corrections").waitFor({state:"detached"})
  }
  await mount("en","withdraw")
  await choose()
  assert.equal(await button("history.correct").count(),0)
  await button("history.withdraw").click()
  assert.deepEqual(await last("history.withdraw"),{action:"history.withdraw",owner:space,domain:"project",
    expected:1,target:"1".repeat(32)})
  await page.evaluate(()=>window.lost())
  await page.locator(".history-corrections").waitFor({state:"detached"})
}

async function checkReceipts(page){
  await page.evaluate(()=>window.openReceipt())
  const button=page.locator(".ctx-source-link")
  const reader=page.locator(".history-reader")
  const reads=()=>page.evaluate(()=>window.receipt.reads)
  await button.waitFor()
  await page.evaluate(()=>window.receipt.mount(false))
  await button.waitFor({state:"detached"})
  // This session was already eligible. Do not reuse the prior handshake
  // while the fresh prepare is blocked on initial model discovery.
  await page.evaluate(()=>window.receipt.mount(true))
  await page.waitForFunction(()=>window.receipt.busy&&window.receipt.prepares>=2)
  assert.equal(await button.count(),0)
  await page.evaluate(()=>{window.receipt.busy=false})
  await page.clock.fastForward(150)
  await button.waitFor()

  // An ordinary re-prepare can race a click even after successful reopen.
  await page.evaluate(()=>{window.receipt.hold=true;window.receipt.refresh()})
  await page.waitForFunction(()=>window.receipt.preparing)
  await button.click()
  await page.waitForFunction(()=>window.receipt.reads>=1)
  assert.equal(await reader.locator("[role=status]").count(),0)
  await page.evaluate(()=>window.receipt.finish())
  await page.clock.fastForward(2000)
  const original=reader.locator(".history-selection p")
  assert.equal(await original.innerText(),"39 px")
  assert((await reads())>=2)
  await page.locator('#receipt[aria-busy="false"]').waitFor()
  const prepares=await page.evaluate(()=>window.receipt.prepares)
  await page.evaluate(()=>window.dispatchEvent(new Event("focus")))
  await page.clock.fastForward(500)
  assert.equal(await page.evaluate(()=>window.receipt.prepares),prepares)

  // Never retry a lost scope. The polling read must clear the old body.
  const before=await reads()
  await page.evaluate(()=>{window.receipt.denied=true})
  await page.clock.fastForward(5000)
  await reader.locator("[role=alert]").waitFor()
  assert.equal(await original.count(),0)
  await page.clock.fastForward(10_000)
  assert.equal(await reads(),before+1)
  await page.keyboard.press("Escape")
  await reader.waitFor({state:"detached"})

  await page.evaluate(()=>{window.receipt.busy=true})
  await button.click()
  await page.clock.runFor(3500)
  assert.match(await reader.locator("[role=alert]").innerText(),/another request/)
  assert.equal(await reads(),before+7,"bounded busy retries")
  await page.keyboard.press("Escape")
  await button.click()
  await page.evaluate(()=>window.lost())
  await reader.waitFor({state:"detached"})
  const disconnected=await reads()
  await page.clock.fastForward(5000)
  assert.equal(await reads(),disconnected)
}

async function checkLayers(page){
  const next=n=>page.locator('[data-memory-layer="'+n+'"]').first().click()
  const detail=page.locator(".ll-explanation")
  for(const locale of ["zh-CN","en","zh-TW"]){
    await page.evaluate(locale=>window.mount(locale),locale)
    await page.locator(".ll-head").click()
    for(let i=0;i<4;i++){
      await next(i)
      await detail.waitFor()
      const text=await detail.innerText()
      assert.ok(text.includes("L"+i)&&text.includes("345"))
      assert.equal(text.includes("L3 receipt"),i===3)
      assert.equal(text.includes("L1 method"),i>=1)
    }
    await page.locator(".ll-tabs button").first().click()
    await detail.waitFor({state:"detached"})
  }
  await page.evaluate(()=>window.mount("en"))
  await page.locator(".ll-head").click()
  await next(0)
  await detail.waitFor()
  await page.evaluate(()=>{window.finish=null;window.delay="project"})
  await next(1)
  await page.waitForFunction(()=>!!window.finish)
  await page.locator(".ll-tabs button").first().click()
  await page.getByText("personal memory",{exact:true}).waitFor()
  await page.evaluate(()=>window.finish())
  assert.equal(await detail.count(),0)
  await page.evaluate(()=>{window.mount("en");window.withdrawn=true})
  await page.locator(".ll-head").click()
  await next(0)
  await page.getByText(/Required evidence is missing/).waitFor()
  assert.equal(await page.locator("[data-memory-layer],.ll-explanation").count(),0)
  await page.evaluate(()=>{window.withdrawn=false})
}

let app
try{
  app=await launch()
  assert.equal(await app.evaluate(({app})=>app.getPath("userData")),profile)
  const page=await app.firstWindow()
  page.setDefaultTimeout(5000)
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.goto(pathToFileURL(join(root,"index.html")).href,{timeout:30000})
  try{
    await check(page)
    await checkLayers(page)
    await checkCorrections(page)
    await checkReceipts(page)
  }finally{assert.deepEqual(errors,[])}
  console.log("B3 renderer: scopes, cancellation, recovery, overlapping handoffs, teaching expiry, method and directory maintenance, correction expiry, receipt retries, disconnect, 3 locales and 4 widths passed")
}finally{
  await app?.close()
  assert.equal(dirname(root),resolve(tmpdir()))
  await rm(root,{recursive:true,force:true,maxRetries:5,retryDelay:100})
}
