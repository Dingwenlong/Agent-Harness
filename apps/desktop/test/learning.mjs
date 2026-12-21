// Real isolated profile, preload, main-process authorization and daemon. Only
// native confirmation clicks are simulated. No model or Studio is needed.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {mkdtemp,readFile,readdir,rm} from "node:fs/promises"
import {createRequire} from "node:module"
import {tmpdir} from "node:os"
import {basename,dirname,join,resolve} from "node:path"
import {_electron} from "playwright-core"

const root=resolve(tmpdir())
const temp=await mkdtemp(join(root,"centaurus-learning-"))
const profile=join(temp,"profile")
const packed=process.argv[2]
let app
try{
  app=await _electron.launch({
    executablePath:packed?resolve(packed):createRequire(import.meta.url)("electron"),
    args:[...(packed?[]:["."]),"--user-data-dir="+profile,"--disable-gpu"],timeout:30000,
  })
  const page=await app.firstWindow()
  page.setDefaultTimeout(12000)
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("external request")})
  const actual=await app.evaluate(({app,dialog,BrowserWindow})=>{
    const win=BrowserWindow.getAllWindows()[0]
    win.focus()
    app.prompts=[]
    dialog.showMessageBox=async(owner,options)=>{
      if(owner!==win||options.defaultId!==0||options.cancelId!==0||options.buttons[0]!=="取消")
        throw Error("Invalid confirmation")
      const response=app.allow===options.buttons[1]?1:0
      app.allow=null
      app.prompts.push({action:options.buttons[1],detail:options.detail,response})
      return {response}
    }
    return app.getPath("userData")
  })
  assert.equal(resolve(actual),profile)
  const allow=action=>app.evaluate(({app},action)=>{app.allow=action},action)
  const prompts=()=>app.evaluate(({app})=>app.prompts)
  const click=name=>page.getByRole("button",{name,exact:true}).click()
  const task=()=>page.evaluate(async()=>{
    const api=window.harness.projects
    const [row]=(await api.list()).tasks
    return api.detail({space:row.space,id:row.id})
  })
  await page.getByLabel("任务目标",{exact:true}).fill("核对私有材料；发送邀请；核对私有材料")
  await allow("确认执行")
  await click("发送")
  await page.locator(".project-detail .project-outcome.pending").waitFor()
  const {space,session,id}=await task()
  const invoke=value=>page.evaluate(value=>window.harness.projects.learning(value),value)
  const learn=input=>invoke({space,session,kind:"learn",input})
  const memory=input=>invoke({space,session,kind:"memory",input})
  const turn=(input={})=>invoke({space,session,kind:"turn",input})
  const draft={op:"draft",task:id,name:"活动清单"}
  await assert.rejects(learn(draft))
  await allow("验收通过")
  await click("验收通过")
  await page.locator(".project-detail .project-outcome.accepted").waitFor()
  assert.equal((await task()).outcome,"accepted")
  await click("提炼技能")
  const sheet=page.getByRole("dialog",{name:"记忆与技能"})
  await sheet.getByLabel("技能名称").waitFor()
  assert.equal(await sheet.getByLabel("已验收的任务").inputValue(),id)
  await sheet.getByRole("button",{name:"会话记忆"}).click()
  await sheet.getByLabel("本机偏好",{exact:true}).fill("请先核实负责人，再列出里程碑")
  await allow("确认")
  await sheet.getByRole("button",{name:"保存本机偏好"}).click()
  const editor=sheet.getByLabel("脱敏后的偏好提示")
  await editor.waitFor()
  assert.equal(await editor.inputValue(),"")
  await editor.fill("优先按阶段排序并列出风险")
  await sheet.getByRole("button",{name:"本机技能"}).click()
  await sheet.getByRole("button",{name:"会话记忆"}).click()
  assert.equal(await editor.inputValue(),"优先按阶段排序并列出风险")
  await sheet.getByRole("button",{name:"保存提示草稿"}).click()
  const reviewPrompt=sheet.getByRole("button",{name:"核对并授权"})
  await reviewPrompt.waitFor()
  assert(await reviewPrompt.isDisabled())
  await sheet.getByLabel("下次应该怎么做？").fill("先确认日期，再安排发布")
  await allow("确认")
  await sheet.getByRole("button",{name:"记录纠正"}).click()
  await sheet.getByText(/已记录纠正/).waitFor()
  await sheet.getByRole("button",{name:"关闭"}).click()
  await sheet.waitFor({state:"detached"})
  // Pin the same session explicitly. IPC cannot substitute another project or session.
  await page.evaluate(ref=>window.harness.projects.openSession(ref),{space,id:session})
  const other="0".repeat(32)
  await assert.rejects(invoke({space,session:other,kind:"turn",input:{}}))
  await assert.rejects(invoke({space:other,session,kind:"memory",input:{action:"context"}}))
  assert.equal((await learn({op:"sources"})).items[0].id,id)
  const note=await memory({action:"context"})
  assert.deepEqual(note.local,["请先核实负责人，再列出里程碑"])
  assert.deepEqual(note.remote,[])
  assert.equal(note.prompts.preference.state,"draft")
  assert.equal(note.prompts.preference.text,"优先按阶段排序并列出风险")
  const grant={target:"preference",draft:note.prompts.preference.id,revision:note.revision}
  await assert.rejects(memory({...grant,action:"approve_prompt"}))
  await assert.rejects(memory({...grant,action:"review_prompt",text:"不允许替换原提示"}))
  await assert.rejects(memory({...grant,action:"review_prompt"}))
  const initial=await memory({action:"undo",id:note.items.find(x=>x.value==="instruction").id,revision:note.revision})
  assert.equal(initial.prompts.preference,undefined)
  assert.equal(initial.mode,"hybrid")
  assert.match(initial.summary,/通过 1 项/)
  assert(!initial.summary.includes("私有材料"))
  assert.deepEqual(initial.remote,[])
  assert.equal((await turn({cache:initial.cache})).memory.delta,null)
  const mode={action:"mode",mode:"deep_dialectic",revision:initial.revision}
  assert.deepEqual(await memory(mode),{cancelled:true})
  await allow("确认")
  const deep=await memory(mode)
  assert.equal(deep.mode,mode.mode)
  await allow("确认")
  const explicit=await memory({action:"set",revision:deep.revision,value:"concise",remote:false})
  const preference=explicit.items.find(item=>item.value==="concise")
  assert.equal(preference.origin,"explicit_default")
  const current=await turn({cache:initial.cache})
  assert.equal(current.memory.changed,true)
  assert.deepEqual(current.memory.delta.replace,[preference.label])
  assert.deepEqual(current.memory.remote,[])
  const undo={action:"undo",revision:explicit.revision,id:preference.id}
  const count=(await prompts()).length
  assert.deepEqual((await memory(undo)).local,[])
  await assert.rejects(memory(undo))
  assert.equal((await prompts()).length,count)

  const search=()=>learn({op:"search",query:"活动"})
  assert.deepEqual(await learn(draft),{cancelled:true})
  assert.deepEqual((await search()).items,[])
  const cancelled=(await prompts()).at(-1)
  assert.equal(cancelled.action,"确认发布")
  assert.equal(cancelled.response,0)
  await allow("确认发布")
  const skill=await learn(draft)
  assert.equal(skill.scripts,false)
  assert.equal(skill.name,draft.name)
  assert.match(skill.slug,/^[0-9a-f]{32}$/)
  assert(Number.isSafeInteger(skill.version)&&skill.version>0)
  assert.equal(skill.digest,createHash("sha256").update(skill.body).digest("hex"))
  assert(!skill.body.includes("私有材料"))
  const approved=(await prompts()).at(-1)
  assert(approved.detail.includes(skill.digest)&&approved.detail.includes(skill.body))
  assert(!cancelled.detail.includes(skill.digest))
  const {slug,version,digest}=skill
  const archive=join(profile,"skills",slug,"archive","v"+version,"SKILL.md")
  assert.equal(await readFile(archive,"utf8"),skill.body)
  assert.deepEqual(await readdir(dirname(archive)),["SKILL.md"])
  const [published]=(await search()).items
  assert.equal(published.digest,digest)
  assert(!Object.hasOwn(published,"body"))
  assert.equal((await turn()).skill,null)
  const load={op:"load",slug,version,digest}
  assert.deepEqual(await learn(load),{cancelled:true})
  await allow("加载")
  assert.deepEqual(await learn(load),skill)
  assert.deepEqual((await turn()).skill,skill)
  const currentSkill=(await turn()).memory
  assert.equal(currentSkill.prompts.skill.version,version)
  assert.equal(currentSkill.prompts.skill.text,undefined)
  const writeSkill={action:"draft_prompt",target:"skill",source:currentSkill.prompts.skill.source,revision:currentSkill.revision}
  await assert.rejects(memory({...writeSkill,text:"活动清单"}))
  const saved=await memory({...writeSkill,text:"相同事项合并后按优先级列出"})
  assert.equal(saved.prompts.skill.state,"draft")
  assert.deepEqual(saved.remote,[])
  await learn({op:"unload"})
  assert.equal((await turn()).skill,null)
  assert.equal((await turn()).memory.prompts.skill,undefined)
  const before=(await prompts()).length
  for(const op of ["approve","cancel","execute"])await assert.rejects(learn({...load,op}))
  await assert.rejects(learn({...draft,scripts:true}))
  assert.equal((await prompts()).length,before)
  assert.equal((await search()).items.length,1)
  await page.evaluate(()=>window.harness.projects.releaseSession())
  await assert.rejects(turn())
  assert.deepEqual(errors,[])
  assert(!(await readdir(profile)).some(name=>name==="content"||name.startsWith("studio.sqlite3")))
  console.log("Session memory, local review, frozen /learn, versioned loading and IPC isolation passed")
}finally{
  await app?.close()
  if(dirname(temp)===root&&basename(temp).startsWith("centaurus-learning-"))
    await rm(temp,{recursive:true,force:true,maxRetries:5,retryDelay:250})
}
