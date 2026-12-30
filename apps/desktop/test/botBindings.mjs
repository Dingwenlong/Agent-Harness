// BOT-06 isolated renderer. Never connects to a real profile, signer or model.
import assert from "node:assert/strict"
import {copyFile,mkdtemp,rm,writeFile} from "node:fs/promises"
import {createRequire} from "node:module"
import {tmpdir} from "node:os"
import {dirname,join,resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {build} from "esbuild"
import {_electron} from "playwright-core"
import {checkBotRoutes,routeFixture} from "./botRoutes.mjs"
import {checkBotWindows} from "./botWindows.mjs"

const root=await mkdtemp(join(tmpdir(),"centaurus-members-"))
const profile=join(root,"profile")

async function fixture(){
  await copyFile("web/index.html",join(root,"index.html"))
  await build({stdin:{loader:"tsx",resolveDir:process.cwd(),contents:`
    import React from "react"
    import {createRoot} from "react-dom/client"
    import {flushSync} from "react-dom"
    import "./web/styles/style.css"
    import "./web/shell/centaurus.css"
    import "./web/shell/shell.css"
    import {applyLocale} from "./shared/uiLocale"
    import {BotMembers} from "./web/features/bots/botMembers"
    import {ProjectBots} from "./web/features/bots/projectBots"
    import {useBotActivity} from "./web/features/bots/botRail"
    import {memberWork} from "./web/features/bots/botStatus"
    const app=createRoot(document.querySelector("#root"))
    const id="b".repeat(32),projectId="c".repeat(32),space="a".repeat(32)
    const skills=["order","coverage"].map((check,i)=>({slug:String(i).repeat(32),version:1,
      name:"Checklist "+i,digest:String(i).repeat(64),checks:[check]}))
    const guide={slug:"ref",name:"Guide",version:"1.0.0",digest:"9".repeat(64),checks:[],body:"Review scope"}
    window.enableMethods=()=>{
      window.decisions=[]
      window.harness.learning={
        available:async()=>({enabled:true,maintenance:true,bots:true,handoff:true}),
        clear:async()=>{},
        read:async(owner,q)=>{
          if(owner!==space)throw Error("scope")
          if(q.action==="learning.list"&&q.recipient===projectId&&q.page===64)
            return {methods:[{...skills[0],token:"archived",scope:"shared",granted:true,disabled:false,retired:true},
              {...skills[1],token:"unproven",scope:"shared",granted:true,disabled:false,retired:true,gate:"eligible"},
              {...skills[1],name:"Withdrawn",version:2,token:"withdrawn",scope:"shared",granted:true,disabled:false,retired:true,gate:"examples"}],
              history:[{name:"Older",version:1,group:1,ordinal:1,action:"check",use:"retired",retired:true},
                {name:"Legacy",version:1,group:2,ordinal:1,action:"check",use:"unproven",retired:true}]}
          if(q.action==="learning.list"&&q.recipient===projectId&&window.expired)
            return {next:64,methods:[{...skills[0],token:"expired",scope:"shared",granted:true,disabled:false,retired:true,gate:"blocked"}],
              history:[{name:"Expired",version:1,group:1,ordinal:1,action:"adopt",use:"expired",retired:true}]}
          if(q.action==="learning.list"&&q.recipient===projectId)
            return {next:64,methods:[{...guide,token:"method",scope:"shared",granted:true,disabled:false}],
              history:[{name:"Guide",version:"1.0.0",group:1,ordinal:2,action:"adopt",use:"trace"},
                {name:"Check",version:2,group:1,ordinal:1,action:"view",use:"one"},
                {name:"Guide",version:"1.0.0",group:2,ordinal:1,action:"view",use:"two"}]}
          if(q.action==="learning.preview"&&q.domain==="bot"&&q.bot_id===projectId&&q.use==="trace")
            return {title:"Approved",count:1,kind:"method",expected:0,preview:"proof"}
          throw Error("unexpected")
        },
        apply:async(owner,r)=>{window.decisions.push({owner,...r});return {status:"accepted",revision:1}}
      }
    }
    let member,draft,trial,binding,opened=false
    window.writes=[]
    window.reads=[]
    window.enabled=true
    window.resetModel=()=>{
      member=draft=trial=binding=window.picked=undefined
      window.enabled=window.online=true
      window.modelMember=false
      window.writes=[]
      window.launches=[]
      opened=false
      render()
    }
    window.harness={projects:{console:{onDisconnect(fn){window.disconnect=fn;return ()=>{}}}},
      configuredModels:async()=>({plan:{selected:{slug:"example-plan"}},custom:[{id:"Gemini",model:"example-api"}]}),bots:{
      available:async()=>window.readOnly?{enabled:false,maintenance:false,readOnly:true}:{enabled:window.enabled,maintenance:true,model:!!window.online},
      recover:async project=>project===space?"cleared":"pending",
      read:async(scope,r)=>{
        window.reads.push(r.action)
        if(scope!==((r.action.startsWith("bot.binding.")||r.action==="assignment.list")?space:null))throw Error("scope")
        if(r.bot_id&&r.bot_id!==(scope?projectId:id))throw Error("wrong reference")
        const project={...member,bot_id:projectId,profile_ref:id,binding,
          model_member:!!window.modelMember,available:!window.modelMember&&binding?.status==="verified"&&member?.status==="active",trials:trial?[trial]:[]}
        switch(r.action){
          case "bot.list":return {items:member?[member]:[]}
          case "bot.binding.list":return {items:binding?[project]:[],skills}
          case "bot.get":return {...member,drafts:draft&&!member.head_version?[draft]:[]}
          case "bot.binding.get":return {...project,...window.harness.learning&&{skills:[guide]}}
          case "bot.revision.get":return {...draft,version:r.version}
          case "assignment.list":return {items:binding?.version?[{task_id:"root-task",version:1,state:"completed",outcome:"accepted",
            ...(window.modelMember&&{kind:"bot_model"})}]:[]}
          default:throw Error("unexpected read")
        }
      },
      apply:async(scope,r,launch)=>{
        if(launch)window.launches.push(launch)
        if(window.cancelNext){window.cancelNext=false;throw Error("ERR_BOT_CANCELLED")}
        if(window.staleNext){window.staleNext=false;throw Error("ERR_BOT_CHANGED")}
        if(window.unknown){window.unknown=false;throw Error("ERR_BOT_UNKNOWN")}
        window.writes.push([scope,r])
        switch(r.action){
          case "bot.create":member={bot_id:id,label:r.label,head_version:0,status:"active",control_epoch:1};break
          case "bot.revision.save":draft={draft_id:"draft",draft_rev:1,base_version:0,
            role:{...r,...r.model&&{boundary:{location:"model",tools:r.tools}}}};break
          case "bot.trial":
            binding={status:"new",control_epoch:0,change_rev:0}
            trial={trial_id:"trial",draft_id:"project-draft",draft_ref:"draft",draft_rev:1,expires_ms:Date.now()+60000,verdict:"verified",current:true}
            break
          case "bot.revision.publish":member={...member,head_version:1};break
          case "bot.binding.enable":
            if(draft.role.model)window.modelMember=true
            trial.current=false
            binding={status:"verified",phase:"verified",control_epoch:1,version:1,binding_rev:1,change_rev:1,checked_ms:Date.now(),stage:2}
            break
          case "bot.binding.pause":binding={...binding,status:"paused",control_epoch:2};break
          default:throw Error("unexpected write")
        }
        return {status:"accepted",bot_id:scope?projectId:id}
      }
    }}
    function render(locale="zh-CN"){
      applyLocale(locale)
      const close=()=>{opened=false;render(locale)}
      flushSync(()=>app.render(<div className="desktop" style={{"--bar-height":"40px"}}>
        <div className="shell-bar"><div className="shell-tools"/></div>
        <div className="shell">
          <ProjectBots space={space} blocked={opened} data={{spaces:[{id:space,name:"Alpha"}],tasks:[],plans:[]}}
             onMembers={()=>{opened=true;render(locale)}}>
            <main/>
          </ProjectBots>
        </div>
        {opened&&<BotMembers space={space} name="Alpha" session={window.online?"7".repeat(32):undefined}
          onPick={v=>{window.picked=v;close()}}
          onOpen={key=>{window.record=key;close()}} onClose={close}/>}
      </div>))
    }
    window.render=render
    ${routeFixture}
    window.startRail=()=>{
      window.enabled=true
      window.pages=[]
      window.closes=[]
      const first=space,second="e".repeat(32)
      const demo=(ref,name,group)=>({kind:"task",ref,botRef:ref+"-member",botLabel:name,title:name+"工作",
        group,stage:group==="active"?"running":group==="ended"?"ended":"acceptance",mode:"work"})
      const pageRows=[demo("1","资料员","active"),demo("2","当班助手","ended"),demo("3","当班助手","acceptance")]
      const groups=[["1"],["2","3"]]
      function Cockpit(){
        const live=React.useMemo(()=>({center:true,space:first,scope:"当前页",rows:[],
          members:memberWork({coverage:"full",rows:pageRows,memberGroups:groups},r=>r.stage,
            r=>{window.located=r.ref})}),[])
        useBotActivity(live)
        return null
      }
      window.harness.projects.console.onUpdate=fn=>{window.change=fn;return ()=>{window.change=undefined}}
      window.harness.projects.center={
        watch:async()=>true,close:async key=>{window.closes.push(key)},
        page:async input=>{
          window.pages.push(input)
          const key="frame-"+window.pages.length
          const has=input.scope==="first"&&!window.revoke
          const page={ok:{snapshot:key,coverage:"full",live:true,
            rows:has?[demo("4","项目助理","active")]:[],memberGroups:has?[["4"]]:[]}}
          if(window.pause)return new Promise(resolve=>{window.finish=()=>resolve(page)})
          return page
        },
      }
      window.rail=(center,other=false)=>{
        const selected=other?second:first
        flushSync(()=>app.render(<div className="desktop"><div className="shell">
          <ProjectBots key="members" space={selected} blocked={false} center={center}
            data={{spaces:[{id:selected,centerRef:other?"second":"first",name:"Project"}],tasks:[],plans:[]}}>
            {center?<Cockpit/>:<main/>}
          </ProjectBots>
        </div></div>))
      }
      window.rail(false)
    }
    window.modelCenter=async()=>{
      applyLocale("zh-CN")
      let held=false,seq=0
      window.controls=[]
      window.harness.projects.dispatch=async token=>{
        window.controls.push(token)
        held=!held
      }
      window.harness.projects.center={
        close:async()=>{},release:async()=>{},
        page:async()=>{
          const ref="model-"+(++seq)
          return {ok:{snapshot:"s"+seq,at:Date.now(),coverage:"full",current:null,focus:seq>1?ref:null,
            scopes:[],live:false,counts:{all:1,attention:0,active:1,ended:0,acceptance:0},
            rows:[{ref,kind:"bot_model",mode:"work",group:"active",stage:held?"paused":"running",
              title:"Member assignment",projectLabel:"Alpha",created:null}]}}
        },
        resolve:async(snapshot,ref)=>{
          if(window.modelDenied||snapshot!=="s"+seq||ref!=="model-"+seq)return {error:"denied"}
          return {ok:{kind:"bot_model",dispatch:{action:held?"release":"hold",token:ref},
            receipt:{provider:"openai",model:"example-mini",billing:"api_project",version:1,attempts:2}}}
        }
      }
      const {TaskCenter}=await import("./web/features/tasks/taskCenter")
      flushSync(()=>app.render(<TaskCenter project={{id:space,name:"Alpha"}} restore={{current:undefined}}
        open={async()=>{window.openedLocal=true}}/>))
    }
    render()
  `},loader:{".svg":"dataurl"},define:{"process.env.NODE_ENV":'"production"'},
    bundle:true,outfile:join(root,"app.js")})
  const main=join(root,"main.cjs")
  await writeFile(main,`
    const {app,BrowserWindow,screen}=require("electron")
    let win
    app.whenReady().then(()=>{
      const x=Math.min(...screen.getAllDisplays().map(d=>d.bounds.x))-2300
      win=new BrowserWindow({x,y:0,width:1200,height:780,frame:false,show:false,
        webPreferences:{backgroundThrottling:false}})
      win.showInactive()
      win.loadURL("about:blank")
    })
  `)
  return _electron.launch({executablePath:createRequire(import.meta.url)("electron"),
    args:[main,"--user-data-dir="+profile,"--disable-gpu","--disable-renderer-backgrounding",
      "--disable-backgrounding-occluded-windows","--disable-background-networking","--host-resolver-rules=MAP * ~NOTFOUND"]})
}

async function check(page){
  const entry=page.locator(".bot-members-entry")
  const dialog=page.locator(".bm-dialog[open]")
  const primary=dialog.locator(".bm-primary")
  const tab=n=>dialog.locator('[role="tab"]').nth(n)
  for(const width of [1101,1100,721,720,721]){
    await page.setViewportSize({width,height:690})
    await page.locator((width<=720?".shell-tools":".bot-rail")+" .bot-members-entry").waitFor()
    assert.equal(await entry.count(),1)
    if(width>720)assert.equal((await page.locator(".bot-rail").boundingBox()).width,width>1100?44:36)
  }
  await entry.focus()
  await page.keyboard.press("Enter")
  await dialog.locator(".bm-add").click()
  await dialog.locator("form input").fill("清单助理")
  await primary.click()
  const fields=dialog.locator("form :is(input,textarea)")
  for(const [index,value] of ["核对","按明细","清单","没有漏项"].entries())await fields.nth(index).fill(value)
  await page.evaluate(()=>{window.staleNext=true})
  await primary.click()
  const retained=dialog.locator(".bm-unsaved textarea")
  await retained.waitFor()
  assert.equal(await retained.inputValue(),"核对\n按明细\n清单\n没有漏项")
  assert.equal(await page.evaluate(()=>window.writes.length),1)
  await primary.click()
  await retained.waitFor({state:"detached"})
  await dialog.getByRole("checkbox").nth(1).check()
  await dialog.getByRole("checkbox").first().check()
  for(const label of ["本机试跑","发布职责 v1","在此项目启用 v1"]){
    const button=dialog.getByRole("button",{name:label,exact:true})
    await button.waitFor()
    const count=await page.evaluate(()=>window.writes.length)
    await page.evaluate(()=>{window.cancelNext=true})
    await button.click()
    assert.equal(await page.evaluate(()=>window.writes.length),count)
    await button.click()
  }
  await dialog.locator(".bm-version").filter({hasText:"两次回读通过"}).waitFor()
  const writes=await page.evaluate(()=>window.writes)
  assert.deepEqual(writes.map(([scope,r])=>[scope,r.action]),[
    [null,"bot.create"],[null,"bot.revision.save"],["a".repeat(32),"bot.trial"],
    [null,"bot.revision.publish"],["a".repeat(32),"bot.binding.enable"]])
  assert.equal(writes[4][1].expected,0)
  assert.equal(writes[4][1].trial_id,"trial")
  assert.equal(writes[3][1].bot_id,"b".repeat(32))
  assert.equal(writes[3][1].space,"a".repeat(32))
  assert.equal(writes[4][1].bot_id,"c".repeat(32))
  assert.deepEqual(writes[2][1].skills,["1","0"].map(n=>({slug:n.repeat(32),digest:n.repeat(64),version:1})))
  assert.equal(await dialog.getByRole("tab").count(),6)
  await tab(1).focus()
  for(let i=2;i<6;i++){
    await page.keyboard.press("ArrowRight")
    assert.equal(await tab(i).getAttribute("aria-selected"),"true")
  }
  await dialog.locator(".bm-record").filter({hasText:"已完成"}).click()
  assert.equal(await page.evaluate(()=>window.record),"root-task")
  for(const [locale,title,role] of [["en","My bots","Role"],["zh-TW","我的 Bot","職責"],["zh-CN","我的 Bot","职责"]]){
    await page.evaluate(locale=>window.render(locale),locale)
    assert.equal(await entry.getAttribute("aria-label"),title)
    await entry.click()
    assert.equal(await tab(1).textContent(),role)
    await page.keyboard.press("Escape")
    await dialog.waitFor({state:"detached"})
  }
  await entry.click()
  await dialog.locator(".bm-row").focus()
  await page.keyboard.press("Enter")
  await primary.click()
  assert.deepEqual(await page.evaluate(()=>window.picked),{bot_id:"c".repeat(32),label:"清单助理",version:1,expected:1})
  await page.evaluate(()=>window.enableMethods())
  await entry.click()
  await dialog.locator(".bm-compare summary").click()
  await dialog.getByText("Review scope").waitFor()
  await dialog.getByRole("checkbox").check()
  await primary.click()
  assert.deepEqual(await page.evaluate(()=>window.picked.adopt),["ref"])
  await entry.click()
  await tab(3).click()
  const methods=dialog.locator(".bm-methods")
  await methods.locator("summary").first().click()
  await methods.getByText("移除此成员的授权").click()
  await methods.getByText("操作已核实。").waitFor()
  assert.deepEqual(await page.evaluate(()=>window.decisions[0]),{
    owner:"a".repeat(32),action:"learning.propose",domain:"project",expected:0,
    kind:"method",method:"method",usage:"remove",recipient:"c".repeat(32)})
  await methods.getByText("方法履历").click()
  const groups=methods.locator(".bm-method-group")
  assert.equal(await groups.count(),2)
  assert.match(await groups.first().innerText(),/任务 2/)
  assert.match(await groups.last().innerText(),/1\. Check[\s\S]*2\. Guide/)
  await methods.getByText("核对整组依据").click()
  await methods.getByText("记录为学习依据").click()
  await page.waitForFunction(()=>window.decisions.length===2)
  assert.equal(await page.evaluate(()=>window.decisions[1].preview),"proof")
  await methods.getByText("核对整组依据").click()
  await methods.getByText("记录为学习依据").waitFor()
  await page.evaluate(()=>{window.expired=true})
  await dialog.locator('button[aria-label="刷新"]').click()
  await methods.getByText(/1\. Expired/).waitFor()
  assert.equal(await methods.getByText("记录为学习依据").count(),0)
  assert.equal(await methods.getByText("核对整组依据").count(),0)
  await page.evaluate(()=>{delete window.expired})
  await methods.getByText("下一页方法").click()
  const lost=methods.locator("details").filter({hasText:"原共享依据无效"})
  await lost.first().locator("summary").click()
  assert.equal(await lost.count(),2)
  assert.equal(await lost.getByText("共享给此成员").count(),0)
  assert.equal(await lost.getByText(/符合共享条件/).count(),0)
  assert.equal(await lost.first().getByText("撤回共享版本").isVisible(),true)
  assert.equal(await lost.first().getByText("移除此成员的授权").isVisible(),true)
  await lost.last().locator("summary").click()
  await lost.last().getByText(/两个不同场景/).waitFor()
  await methods.getByText("方法履历").click()
  await methods.getByText(/1\. Legacy/).waitFor()
  assert.equal(await methods.getByText("核对整组依据").count(),0)
  const archived=methods.locator("details").filter({hasText:"已归档"})
  await archived.locator("summary").click()
  await archived.getByText("移除此成员的授权").click()
  await page.waitForFunction(()=>window.decisions.length===3)
  assert.equal(await page.evaluate(()=>window.decisions[2].method),"archived")
  await methods.locator(".bm-primary").click()
  await dialog.getByText("更改本项目技能").click()
  await dialog.getByRole("checkbox").check()
  await dialog.locator(".bm-compare dd").last().filter({hasText:"Guide"}).waitFor()
  await page.keyboard.press("Escape")
  await dialog.waitFor({state:"detached"})
  await page.evaluate(()=>{delete window.harness.learning})
  // A verified model member may keep its receipts, but must never take the
  // local send path or try to open an unrelated ordinary task.
  await page.evaluate(()=>{window.modelMember=true;window.record=null;window.picked=null})
  await entry.click()
  await dialog.getByText(/模型渠道尚未核验/).waitFor()
  assert.equal(await dialog.locator('[role=tabpanel] .bm-primary').count(),0)
  await tab(5).click()
  await dialog.locator(".bm-record").filter({hasText:"模型委托"}).waitFor()
  assert.equal(await dialog.locator("button.bm-record").count(),0)
  await page.keyboard.press("Escape")
  await dialog.waitFor({state:"detached"})
  assert.deepEqual(await page.evaluate(()=>[window.picked,window.record]),[null,null])
  await page.evaluate(()=>{window.modelMember=false;window.enabled=false;window.readOnly=true})
  await entry.click()
  await tab(1).click()
  await dialog.locator(".bm-version").waitFor()
  await dialog.getByText("当前仅可查看成员和核对原单。").waitFor()
  assert.equal(await dialog.locator(".bm-add,.bm-primary,.bm-controls").count(),0)
  await dialog.locator(".bm-recover").click()
  await dialog.locator(".bm-receipt").waitFor()
  await page.keyboard.press("Escape")
  await dialog.waitFor({state:"detached"})
  await page.evaluate(()=>{window.readOnly=false})
  await entry.click()
  await tab(1).click()
  assert.equal(await dialog.locator(".bm-add,.bm-primary").count(),0)
  await dialog.locator("summary").click()
  await page.evaluate(()=>{window.unknown=true})
  await dialog.getByRole("button",{name:"仅暂停本项目"}).click()
  await dialog.getByRole("alert").waitFor()
  await dialog.locator(".bm-recover").click()
  await dialog.locator(".bm-receipt").filter({hasText:"没有重新提交"}).waitFor()
  assert.equal(await page.evaluate(()=>window.writes.length),5)
  await tab(1).click()
  await dialog.locator("summary").click()
  await dialog.getByRole("button",{name:"仅暂停本项目"}).click()
  await dialog.locator(".bm-row").filter({hasText:"已暂停"}).waitFor()
  await page.evaluate(()=>window.disconnect())
  await dialog.getByRole("alert").waitFor()
  assert.equal(await dialog.locator(".bm-row").count(),0)
  assert.equal(await page.evaluate(()=>window.writes.length),6)
}

async function modelCheck(page){
  await page.evaluate(()=>window.resetModel())
  const dialog=page.locator(".bm-dialog[open]")
  await page.locator(".bot-members-entry").click()
  await dialog.locator(".bm-add").click()
  await dialog.locator("form input").fill("模型助理")
  await dialog.locator(".bm-primary").click()
  assert.equal(await dialog.locator("form select").inputValue(),"local")
  await dialog.locator("form select").selectOption("model")
  assert.equal(await dialog.getByRole("checkbox").count(),4)
  assert.equal(await dialog.getByRole("checkbox",{checked:true}).count(),0)
  await dialog.getByRole("checkbox",{name:"数值计算"}).check()
  const fields=dialog.locator("form :is(input:not([type=checkbox]),textarea)")
  for(const [index,value] of ["检查","计算","结果","正确"].entries())await fields.nth(index).fill(value)
  await page.evaluate(()=>{
    const models=window.harness.configuredModels
    window.modelReads=0
    window.harness.configuredModels=async()=>++window.modelReads===1?{busy:true,custom:[]}:models()
  })
  await dialog.locator(".bm-primary").click()
  await dialog.locator("form").waitFor({state:"detached"})
  const route=dialog.locator("select")
  for(const [locale,hint,retry] of [["en","The model connection is busy.","Retry"],
    ["zh-TW","模型管道忙碌中","重試"],["zh-CN","模型通道正忙","重试"]]){
    await page.evaluate(lang=>window.render(lang),locale)
    await dialog.getByRole("status").filter({hasText:hint}).waitFor()
    assert.equal(await dialog.getByRole("button",{name:retry,exact:true}).count(),1)
    assert.equal(await dialog.locator(".bm-warn,select").count(),0)
  }
  const reads=await page.evaluate(()=>window.reads.length)
  await dialog.getByRole("button",{name:"重试",exact:true}).click()
  assert.equal(await route.inputValue(),"")
  assert.deepEqual(await page.evaluate(()=>[window.modelReads,window.reads.length,window.launches.length]),[2,reads,0])
  assert.equal(await route.locator("option").count(),2,"A tool-enabled role cannot select a subscription")
  const trial=dialog.getByRole("button",{name:"核对联网试跑"})
  assert(await trial.isDisabled())
  await route.selectOption("Gemini/example-api")
  await trial.click()
  await dialog.getByRole("button",{name:"发布职责 v1"}).click()
  await dialog.getByRole("button",{name:"在此项目启用 v1"}).click()
  await dialog.locator(".bm-version").waitFor()
  const [writes,launches]=await page.evaluate(()=>[window.writes,window.launches])
  assert.deepEqual(writes[1][1].tools,["calculate"])
  assert.equal(writes[1][1].model,true)
  assert.deepEqual(Object.keys(writes[2][1]).sort(),["action","bot_id","draft_id","draft_rev","expected"])
  assert.deepEqual(launches,[{session:"7".repeat(32),route:{provider:"Gemini",model:"example-api"}}])
  await dialog.locator('[role="tab"]').first().click()
  await dialog.locator(".bm-primary").click()
  assert.equal(await page.evaluate(()=>window.picked.model),true)
}

async function railCheck(page){
  const faces=page.locator(".bot-face")
  await page.evaluate(()=>window.startRail())
  await page.locator('.bot-face[data-state="running"][aria-label*="项目助理"]').waitFor()
  assert.equal(await page.evaluate(()=>window.pages[0].members),true)
  assert.equal(await page.evaluate(()=>window.pages[0].scope),"first")
  await faces.first().click()
  assert.equal(await page.locator(".bot-rail .bot-view").count(),0)
  await page.evaluate(()=>{window.revoke=true;window.change("frame-1",true)})
  await page.locator('.bot-face[aria-label*="未提供"]').waitFor()
  assert.doesNotMatch(await page.locator(".bot-rail").innerText(),/项目助理/)
  await page.evaluate(()=>{window.revoke=false;window.pause=true;window.change("frame-2",false)})
  await page.waitForFunction(()=>!!window.finish)
  await page.evaluate(()=>window.rail(true))
  await page.locator('.bot-face[data-state="review"][aria-label*="当班助手"]').waitFor()
  await page.evaluate(()=>window.finish())
  assert.equal(await faces.count(),2)
  assert.equal(await page.evaluate(()=>window.pages.length),3,"cockpit may only use its visible page")
  assert.match(await faces.first().getAttribute("aria-label"),/当班助手/)
  await faces.first().click()
  await page.locator(".bot-rail .bot-view").first().click()
  assert.equal(await page.evaluate(()=>window.located),"3")
  await page.evaluate(()=>{window.pause=false;window.rail(false,true)})
  await page.locator('.bot-face[aria-label*="未提供"]').waitFor()
  assert.equal(await page.evaluate(()=>window.pages.at(-1).scope),"second")
  await page.evaluate(()=>window.disconnect())
  await page.locator('.bot-face[aria-label*="待核对"]').waitFor()
  assert.equal(await page.evaluate(()=>window.writes.length),6)
}

let app
try{
  app=await fixture()
  assert.equal(await app.evaluate(({app})=>app.getPath("userData")),profile)
  const page=await app.firstWindow()
  const errors=[]
  async function open(window){
    window.on("pageerror",err=>errors.push(err.message))
    window.on("request",req=>{if(/^(https?|wss?):/.test(req.url()))errors.push(req.url())})
    window.setDefaultTimeout(5000)
    await window.goto(pathToFileURL(join(root,"index.html")).href)
  }
  await open(page)
  await check(page)
  await railCheck(page)
  await modelCheck(page)
  await checkBotRoutes(page)
  await page.evaluate(()=>window.modelCenter())
  await page.locator('.tc-line[data-kind="bot_model"]').click()
  const detail=page.locator(".tc-model")
  await detail.getByText("example-mini").waitFor()
  const control=detail.locator(".dispatch-action")
  await control.click()
  await page.locator('.tc-line[data-stage="paused"]').waitFor()
  await control.click()
  await page.locator('.tc-line[data-stage="running"]').waitFor()
  await control.waitFor()
  assert.deepEqual(await page.evaluate(()=>window.controls),["model-1","model-2"])
  assert.equal(await page.evaluate(()=>!!window.openedLocal),false)
  await page.evaluate(()=>{window.modelDenied=true})
  await page.locator(".tc-refresh").click()
  await page.locator('.tc-empty[role="alert"]').waitFor()
  assert.equal(await detail.count(),0)
  await checkBotWindows(app,page,open)
  assert.deepEqual(errors,[])
  console.log("BOT-06 renderer fixture passed · 3 languages, 4 widths, 6 tabs, selection, maintenance, project rail, scoped cockpit, disconnect")
}finally{
  await app?.close()
  assert.equal(dirname(root),resolve(tmpdir()))
  await rm(root,{recursive:true,force:true,maxRetries:5,retryDelay:100})
}
