// Run via directoryBoards.mjs --isolated <daemon> --knowledge.
// Uses its own freshly migrated database, the stock preload and real rule editor.
import assert from "node:assert/strict"

async function confirmations(app){
  await app.evaluate(({app,dialog,BrowserWindow})=>{
    const win=BrowserWindow.getAllWindows()[0]
    app.next=[]
    app.questions=[]
    dialog.showMessageBox=async(owner,o)=>{
      const expected=app.next.shift()
      const response=o.buttons.indexOf(expected)
      app.questions.push({buttons:o.buttons,detail:o.detail})
      if(owner!==win||response<0||o.defaultId!==0||o.cancelId!==0||o.buttons[0]!=="取消"){
        app.unexpected.push(o.buttons)
        return {response:0}
      }
      return {response}
    }
  })
  const answers=(...next)=>app.evaluate(({app},next)=>{
    if(app.next.length)throw Error("unconsumed confirmation")
    app.next=next;app.questions=[]
  },next)
  const questions=()=>app.evaluate(({app})=>app.questions)
  return {answers,questions}
}

export async function verifyKnowledge(app,page){
  const {answers,questions}=await confirmations(app)
  const project=await page.evaluate(async()=>(await window.harness.projects.list()).home)
  const profile=space=>page.evaluate(space=>window.harness.projects.profile({space,action:"get"}),space)
  const initial=await profile(project)
  assert.deepEqual(initial.knowledgeCapacity,{bytes:8000,revision:1})
  const other=await page.evaluate(async project=>
    (await window.harness.projects.create("隔离测试乙")).spaces.find(s=>s.id!==project).id,project)
  const rule=page.locator(".project-rules")
  const field=rule.locator("input[name=knowledgeCapacity]")
  const submit=rule.locator("[data-save-capacity]")
  async function edit(){
    await page.getByRole("button",{name:"项目设置 · 个人项目",exact:true}).click()
    await field.waitFor()
  }
  const cancel=()=>rule.getByRole("button",{name:"取消",exact:true}).click()
  async function budget(value){
    const rev=Number(await field.getAttribute("data-revision"))
    await field.fill(String(value))
    assert(await rule.locator("[data-save-rules]").isDisabled())
    await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].focus())
    await page.waitForFunction(()=>document.hasFocus())
    await submit.click()
    await rule.getByText("已保存容量",{exact:true}).waitFor()
    assert.equal(await field.getAttribute("data-revision"),String(rev+1))
    const state=await profile(project)
    assert.deepEqual(state.knowledgeCapacity,{bytes:value,revision:rev+1})
    assert.deepEqual(state.settings,initial.settings)
    assert.equal(state.revision,initial.revision)
    return state
  }
  await edit()
  for(const input of ["-1","1.2","1e2"," ","\ufeff","1\u0085","1\u202e","8001","0".repeat(4097)]){
    await field.fill(input)
    assert(await submit.isDisabled())
  }
  for(const action of ["capacity","saveCapacity"])await assert.rejects(page.evaluate(({space,action})=>
    window.harness.projects.profile({space,action,revision:1,...(action==="capacity"?{bytes:0}:{})}),{space:project,action}))
  await field.fill("1")
  await submit.evaluate(el=>el.click())
  await rule.getByRole("alert").waitFor()
  assert.deepEqual(await profile(project),initial)
  // Reading a different project's settings before clicking invalidates this
  // dialog even though both independent revisions are 1.
  assert.deepEqual((await profile(other)).knowledgeCapacity,initial.knowledgeCapacity)
  await submit.click()
  await rule.getByRole("alert").waitFor()
  assert.deepEqual(await profile(project),initial)
  await cancel()
  await edit()
  const required=rule.locator("input[name=required]")
  await required.fill("绝不能一起保存")
  await budget(0)
  assert.equal(await required.inputValue(),"绝不能一起保存")
  assert(await rule.locator("[data-save-rules]").isEnabled())
  await cancel()
  assert.deepEqual((await profile(other)).knowledgeCapacity,initial.knowledgeCapacity)
  console.log("Knowledge: independent capacity CAS, trusted clicks, project isolation and input boundaries")

  const name="联合库存核对",quote="优先核对仓库，再核实数量。"
  const source=await page.evaluate(async({space,text})=>{
    const filename="联合库存准则.md"
    await window.harness.command({op:"note",space,name:filename,text})
    return (await window.harness.command({op:"state"})).assets.find(a=>a.name===filename).id
  },{space:project,text:quote})
  async function publish(body){
    const {added}=await page.evaluate(({space,draft})=>window.harness.library.save(space,draft,undefined,space),
      {space:project,draft:{name,quote,kind:"rule",source,aliases:[],body}})
    assert.equal(added.length,1)
    await answers("确认生效")
    await page.evaluate(({space,ids})=>window.harness.library.review(space,ids,"approve"),{space:project,ids:added})
    return added[0]
  }
  const list=()=>page.evaluate(s=>window.harness.library.list(s),project)
  const first=await publish(quote)
  const run=async(...picks)=>{
    await answers(...picks)
    return page.evaluate(async({space,name})=>{
      const api=window.harness.projects
      await api.releaseSession()
      const session=crypto.randomUUID().replaceAll("-",""),goal=name+"；检查材料；登记进度"
      const generation=await api.saveSession({space,id:session,generation:0,model:"auto",goal:"",kind:"",
        sources:[],message:{goal,response:"整理清单",edit:false}})
      const task=await api.run(await api.draft(),{space,session,generation,goal,sources:[],action:"checklist"})
      if(!task)return task
      for(let attempt=0;attempt<100;attempt++){
        const row=await api.detail({space,id:task.id})
        if(!["queued","running"].includes(row.state))return row
        await new Promise(resolve=>setTimeout(resolve,100))
      }
      throw Error("local task did not settle")
    },{space:project,name})
  }
  assert.equal(await run("取消"),null)
  assert.deepEqual((await questions())[0].buttons,["取消","必需当前版","固定此版","可选当前版"])
  await assert.rejects(run("必需当前版"),/必需知识不可用或容量不足/)
  await assert.rejects(run("固定此版"),/必需知识不可用或容量不足/)
  assert.equal(await page.evaluate(async()=>(await window.harness.projects.list()).tasks.length),0)
  const skipped=await run("可选当前版","确认执行")
  assert.deepEqual(skipped.routing.knowledgePolicy,[{mode:"optional",status:"capacity"}])
  assert.deepEqual(skipped.routing.knowledge,[])
  assert.match((await questions()).at(-1).detail,/容量不足，已跳过可选项/)
  await edit()
  const restored=await budget(8000)
  await cancel()
  for(const [choice,mode] of [["固定此版","fixed"],["必需当前版","current"],["可选当前版","optional"]]){
    const task=await run(choice,"确认执行")
    assert.equal(task.state,"completed")
    assert.deepEqual(task.routing.knowledgePolicy,[{mode,status:"used"}])
    assert.equal(task.routing.knowledge[0].id,first)
    assert.equal(task.routing.knowledge[0].version,1)
    assert((await questions()).at(-1).detail.includes(choice+" · 项目 · "+name+" v1"))
  }
  const second=await publish("补充检查数量与库存记录。")
  assert.equal((await list()).find(row=>row.id===first).state,"superseded")
  const updated=await run("必需当前版","确认执行")
  assert.equal(updated.routing.knowledge[0].id,second)
  assert.equal(updated.routing.knowledge[0].version,2)
  const retire=()=>page.evaluate(({space,id})=>window.harness.library.review(space,[id],"retire"),{space:project,id:first})
  await answers("取消")
  await retire()
  assert.equal((await list()).find(row=>row.id===first).state,"superseded")
  await answers("停用此版本")
  await retire()
  assert.match((await questions())[0].detail,/已固定此版/)
  const rows=await list()
  assert.equal(rows.find(row=>row.id===first).state,"retired")
  assert.equal(rows.find(row=>row.id===second).state,"active")
  await answers()
  console.log("Knowledge: native policy choices, explicit cancellation, required denial, optional omission, actual citations and retirement")
  const pinned=await run("固定此版","确认执行")
  assert.equal(pinned.routing.knowledge[0].id,second)
  const third=await publish("请核对仓库与当日入库记录。")
  await answers()
  return {project,name,second,third,pinned:pinned.id,revision:restored.knowledgeCapacity.revision}
}

export async function verifyKnowledgeMaintenance(app,page,{project,name,second,third,pinned,revision}){
  const {answers,questions}=await confirmations(app)
  const list=()=>page.evaluate(space=>window.harness.library.list(space),project)
  const detail=()=>page.evaluate(ref=>window.harness.projects.detail(ref),{space:project,id:pinned})
  const visible=()=>page.evaluate(async id=>(await window.harness.projects.list()).tasks.some(t=>t.id===id),pinned)
  const version=(await list()).find(row=>row.id===second)
  assert.equal(version.state,"superseded")
  assert(await visible())
  assert.equal((await detail()).routing.knowledge[0].id,second)
  const profile=await page.evaluate(space=>window.harness.projects.profile({action:"get",space}),project)
  assert(!profile.knowledgeCapacity)
  for(const action of ["capacity","saveCapacity"])await assert.rejects(page.evaluate(input=>
    window.harness.projects.profile(input),{space:project,revision,action,...(action==="capacity"?{bytes:0}:{})}))

  // A legacy task may still use the active version, but the page cannot
  // request a pin or gain access to the version picker in maintenance.
  await answers("取消")
  const result=await page.evaluate(async({space,name,seal})=>{
    const api=window.harness.projects
    await api.releaseSession()
    const session=crypto.randomUUID().replaceAll("-",""),goal=name+"；盘点库存"
    const generation=await api.saveSession({space,id:session,generation:0,model:"auto",goal:"",kind:"",
      sources:[],message:{goal,response:"整理清单",edit:false}})
    const request={space,session,generation,goal,sources:[],action:"checklist"}
    const denied=await api.run(await api.draft(),{...request,knowledge:["fixed:"+seal]}).then(()=>false,()=>true)
    if(!denied)throw Error("renderer supplied a knowledge pin")
    return api.run(await api.draft(),request)
  },{space:project,name,seal:version.seal})
  assert.equal(result,null)
  const preview=await questions()
  assert.equal(preview.length,1)
  assert.deepEqual(preview[0].buttons,["取消","确认执行"])
  assert(preview[0].detail.includes(name+" v3"))

  await page.locator(".menu").getByRole("button",{name:"资料库",exact:true}).click()
  await page.getByRole("tab",{name:"知识笔记"}).click()
  const hub=page.locator(".kh-page")
  await hub.getByRole("button",{name:"历史",exact:true}).click()
  const card=hub.locator(".k-card")
  await card.waitFor()
  if(await card.locator(".k-state").textContent()!=="已替换")
    await hub.locator(".kh-item:not(.active) button").click()
  await card.getByText("已替换",{exact:true}).waitFor()
  const retire=card.getByRole("button",{name:"停用此版本"})
  await answers("取消")
  await retire.click()
  await page.waitForFunction(()=>!document.querySelector(".kh-page .k-footer button:disabled"))
  assert.equal((await list()).find(row=>row.id===second).state,"superseded")
  assert.equal((await detail()).routing.knowledge[0].id,second)
  await answers("停用此版本")
  await retire.click()
  await hub.getByText("已停用 1 条知识",{exact:true}).waitFor()
  const prompt=(await questions())[0].detail
  assert(prompt.includes(name+" v2")&&prompt.includes("已固定此版"))
  const rows=await list()
  assert.equal(rows.find(row=>row.id===second).state,"retired")
  assert.equal(rows.find(row=>row.id===third).state,"active")
  assert(!await visible())
  await assert.rejects(detail())
  await assert.rejects(page.evaluate(({space,id})=>window.harness.library.review(space,[id],"retire"),
    {space:project,id:second}))
  await answers()
  console.log("Knowledge maintenance: pinned v2 revoked in the UI, v3 retained, new pins and capacity changes denied")
}
