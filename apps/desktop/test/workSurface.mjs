// Exercise the real Centaurus main window and its isolated task view offline.
import assert from "node:assert/strict"
import {mkdtemp,rm} from "node:fs/promises"
import {tmpdir} from "node:os"
import {join} from "node:path"
import {setTimeout as delay} from "node:timers/promises"
import {launchMain,sendPlain} from "./embeddedMain.mjs"

const scratch=await mkdtemp(join(tmpdir(),"centaurus-surface-"))
const goal="离线摘要 <b>ok</b>"
const answer="<em>验收样例</em>🌱"
const planGoal="请把我选的资料整理成会议简报，引用已确认的会议规则，再根据简报起草一段发言稿。"
const planAnswer='[["materials","*"],["knowledge","会议"],["report","会议简报"],["draft","根据会议简报起草一段发言稿"]]'
function backend(app,parent,textHost,confirmText,planningInput,{goal,answer,planGoal,planAnswer},applyLocale){
  const planned=planningInput(planGoal)
  const state={config:7,account:"ChatGPT 0001",model:"example",auth:"authorized",quota:"unknown",run:null,
    delivery:{name:"测试项目",session:"12345678",ticket:"a".repeat(32),granted:true,instructions:"只输出文本"}}
  const trace={attempts:[],sent:[],reviews:[],saves:[],closed:[],unexpected:[]}
  const items=[]
  const record=(id,text,answer,created_at_ms)=>({id,text,answer,created_at_ms,
    model:state.model,account:state.account,status:"completed",outcome:"pending",input:3,output:5,total:8})
  const host=textHost(async(owner,method,p)=>{
    if(owner!==parent) throw Error("The embedded task lost its window owner")
    if(method==="status")return state
    if(method==="history")return {items}
    if(method==="team_start"){
      trace.team=[p.goal]
      items.unshift({...record(p.id,p.goal.text,null,5000),status:"interrupted",
        team:{steps:[{step:1,model:"gpt-6.3-astra"}],criteria:["核对兼容"],limit:3+2*p.goal.max_repairs}})
      state.next={id:p.id,step:2}
      return {...state,next:null,run:{id:p.id,partial:"",stopping:false}}
    }
    if(method==="send"||method==="send_plain"){
      const direct=method==="send_plain"
      if(direct){
        if(p.ticket!==state.delivery.ticket)throw Error("wrong disclosure")
        const {ticket,...request}=p
        p=request
      }
      trace.attempts.push(p)
      if(p.text!==goal&&p.text!==planned)return {error:"ERR_INVALID_REQUEST"}
      if(direct!==(p.text===goal))throw Error("wrong send route")
      const confirmed=direct||await confirmText(owner,{account:state.account,model:state.model,
        text:p.text,instructions:"只输出文本",seconds:120,maxBytes:65536},()=>host.owner()===parent)
      if(!confirmed)return {error:"ERR_PLAN_CANCELLED"}
      trace.sent.push(p)
      const reply=p.text===planned?planAnswer:answer
      items.unshift(record(p.id,p.text,reply,1000))
      return {...state,run:{id:p.id,partial:"",stopping:false}}
    }
    if(method==="review"){
      trace.reviews.push(p)
      items.find(i=>i.id===p.id).outcome=p.accept?"accepted":"rejected"
      return state
    }
    if(method==="save"){
      trace.saves.push(p)
      if(!items.some(i=>i.id===p.id&&i.outcome==="accepted"))return {error:"ERR_SCOPE_INVALID"}
      return {saved:true}
    }
    trace.unexpected.push(method)
    return {error:"ERR_INVALID_REQUEST"}
  })
  app.fixture={
    parent,host,trace,planned,applyLocale,
    // Step advancement originates outside the renderer. Status is read-only.
    advanceTeam(){
      const {id,step}=state.next
      const item=items[0]
      if(id!==item.id||step!==item.team.steps.length+1||step>3)throw Error("unexpected turn")
      trace.team.push({id,step})
      item.team.steps.push({step,model:step%2?"gpt-6.3-astra":"gpt-6.2-sol"})
      if(step===3)Object.assign(item,{status:"completed",answer:"已核对兼容"})
      state.next=step===3?null:{id,step:step+1}
    },
    historyCases(){
      items.unshift(record("1".repeat(32),planningInput("旧版摘要",1),'[["materials","*"],["report","历史摘要"]]',3100))
      items.unshift(record("2".repeat(32),planningInput("旧版越界",1),'[["materials","*"],["report","旧报告"],["draft","写发言稿"]]',3200))
      items.unshift(record("3".repeat(32),planningInput("检查版本并写核查说明"),'[["materials","*"],["inspect","版本检查"],["draft","根据资料检查统计写一份核查说明"]]',3300))
      items.unshift(record("d".repeat(32),planningInput("不支持的操作"),'[["materials","*"],["shell","launch"]]',4000))
    },
    open(surface){
      parent.focus()
      host.open(parent,surface,{theme:"dark",size:"large"}).then(ok=>trace.closed.push(ok))
    },
    pending(){
      items.unshift(record("b".repeat(32),"另一个待验任务","待验的合成回答",2000))
      items.unshift({...record("c".repeat(32),"最新失败任务",null,3000),status:"failed",error:"ERR_STREAM_EOF"})
      items[1].status="running"
      state.run={id:items[1].id,partial:"原始串流片段",stopping:false}
    },
    finish(){
      items[1].status="completed"
      state.run=null
    }
  }
}
let app
try{
  app=await launchMain(scratch,backend,{goal,answer,planGoal,planAnswer},true)
  const parent=await app.firstWindow()
  parent.setDefaultTimeout(8000)
  const draft=parent.getByLabel("任务目标",{exact:true})
  await draft.fill("local-only-draft")
  assert.equal(await parent.evaluate(()=>typeof window.personalText),"undefined")

  async function until(test,description){
    const end=Date.now()+10000
    do {
      if(await test())return
      await delay(40)
    } while(Date.now()<end)
    assert.fail("Timed out waiting for "+description)
  }
  // A WebContentsView is not a BrowserWindow. Inspect its own document, never
  // the parent DOM, using only test-authored functions and literal arguments.
  const view=(fn,...args)=>app.evaluate(({app},js)=>
    app.fixture.parent.contentView.children[0].webContents.executeJavaScript(js),
    "("+fn.toString()+")(..."+JSON.stringify(args)+")")
  const trace=()=>app.evaluate(({app})=>app.fixture.trace)
  // The host's regular listener forwards the locale to the isolated view.
  async function language(locale,back){
    await app.evaluate(({app},value)=>app.fixture.applyLocale(value),locale)
    await until(()=>view((value,label)=>document.documentElement.lang===value&&
      document.querySelector("nav .back")?.textContent===label,locale,back),"text view language "+locale)
  }
  const focus=async()=>{
    await app.evaluate(({app})=>{
      const {parent}=app.fixture
      parent.focus()
      parent.contentView.children[0].webContents.focus()
    })
    await until(()=>app.evaluate(({app})=>{
      const {parent}=app.fixture
      return parent.isFocused()&&parent.contentView.children[0].webContents.isFocused()
    }),"native focus in the embedded view")
  }
  const open=async surface=>{
    await app.evaluate(({app},mode)=>app.fixture.open(mode),surface)
    await until(()=>app.evaluate(({app})=>{
      const {parent,host}=app.fixture
      const [child]=parent.contentView.children
      return host.owner()===parent&&!!child&&child.webContents.getURL().endsWith("/text.html")
        &&!child.webContents.isLoadingMainFrame()
    }),"isolated task document")
    await focus()
    await until(()=>view(()=>document.body.innerText.includes("example")),"initial status")
    assert.equal(await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows().length),1)
    assert.equal(await view(()=>window.personalText.surface),surface)
    assert.deepEqual(await view(()=>[document.documentElement.dataset.theme,document.documentElement.dataset.reading]),["dark","large"])
    assert.deepEqual(await view(()=>[typeof window.harness,typeof window.require,typeof window.process]),
      ["undefined","undefined","undefined"])
    assert(!await view(()=>document.body.innerText.includes("local-only-draft")))
    return app.evaluate(({app})=>{
      const {parent}=app.fixture
      const child=parent.contentView.children[0]
      return child.webContents.id
    })
  }
  const closed=async(count,id)=>{
    await until(()=>app.evaluate(({app,webContents},[n,previous])=>{
      const {parent,host,trace}=app.fixture
      return trace.closed.length===n&&!host.owner()&&!parent.contentView.children.length&&!webContents.fromId(previous)
    },[count,id]),"view teardown")
    assert.equal(await draft.inputValue(),"local-only-draft")
    assert(!await parent.evaluate(()=>document.body.innerText.includes("验收样例")))
  }
  const click=async name=>{
    await focus()
    await until(()=>view(label=>{
      const button=[...document.querySelectorAll("button")].find(b=>b.textContent.trim()===label||b.getAttribute("aria-label")===label)
      if(!button||button.disabled)return false
      // Back destroys this very renderer. Return from the probe first and
      // wait for the native teardown, rather than racing a disposed frame.
      if(label==="返回工作台")requestAnimationFrame(()=>button.click())
      else button.click()
      return true
    },name),name)
  }
  const fill=async(name,value)=>assert(await view((label,text)=>{
    const field=[...document.querySelectorAll("textarea,input")].find(e=>e.getAttribute("aria-label")===label||
      [...e.labels].some(l=>l.textContent.trim()===label))
    if(!field||field.disabled)return false
    field.focus()
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field),"value").set.call(field,text)
    field.dispatchEvent(new Event("input",{bubbles:true}))
    return field.value===text
  },name,value),name)
  for(const invalid of [undefined,"window","bad"]){
    assert.equal(await app.evaluate(({app},mode)=>{
      const {parent,host}=app.fixture
      return host.open(parent,mode)
    },invalid),false)
  }
  const first=await open("work")
  assert.equal(await view(()=>getComputedStyle(document.querySelector(".text-surface>main")).borderRadius),"8px")
  assert(await view(()=>document.querySelector(".text-surface>main").getBoundingClientRect().bottom===innerHeight))
  assert.equal(await view(()=>document.querySelector("textarea").value),"")
  assert.equal(await app.evaluate(({app})=>{
    const {parent,host}=app.fixture
    return host.open(parent,"history")
  }),false)
  assert(await app.evaluate(({app})=>{
    const {parent}=app.fixture
    const child=parent.contentView.children[0]
    const [width,height]=parent.getContentSize()
    const box=child.getBounds()
    return parent.contentView.children.length===1&&child.webContents.session!==parent.webContents.session&&
      !child.webContents.session.isPersistent()&&box.y===40&&box.x===0&&box.width===width&&box.y+box.height===height
  }))
  await app.evaluate(({app})=>{app.fixture.parent.setContentSize(960,720)})
  await until(()=>app.evaluate(({app})=>{
    const {parent}=app.fixture
    const [width,height]=parent.getContentSize()
    const box=parent.contentView.children[0].getBounds()
    return width===960&&height===720&&box.y===40&&box.width===width&&box.y+box.height===height
  }),"work surface resize")
  const fake={id:"a".repeat(32),text:"unauthorized",expected_config_revision:7}
  for(const [method,p] of [["send",fake],["history",{}],["review",{id:fake.id,accept:true}],["save",{id:fake.id}],["back",{}]]){
    const reply=await parent.evaluate(([op,args])=>window.wrongSenderProbe(op,args),[method,p])
    assert.equal(reply.error,"ERR_INVALID_REQUEST")
  }
  for(const extra of [{approved:true},{board:1},{tools:[]},{history:[]},{url:"x"},{criteria:"local"}]){
    const reply=await view(p=>window.personalText.request("send",p),{...fake,...extra})
    assert.equal(reply.error,"ERR_INVALID_REQUEST")
  }
  assert.equal((await view(id=>window.personalText.request("save",{id,answer:"replaced"}),fake.id)).error,"ERR_INVALID_REQUEST")
  assert.deepEqual(await trace(),{attempts:[],sent:[],reviews:[],saves:[],closed:[],unexpected:[]})

  await fill("本次输入",goal)
  await language("en","Back to workspace")
  assert(await view(text=>document.querySelector("textarea[data-plain-input]").value===text&&
    document.querySelector(".delivery").textContent.includes("测试项目 · Conversation 12345678 · Authorized")&&
    document.querySelector(".delivery details div").textContent==="只输出文本"&&
    document.querySelector("[data-plain-ticket]").textContent==="Send",goal))
  await language("zh-CN","返回工作台")
  await view(()=>[...document.querySelectorAll("summary")].find(e=>e.textContent.includes("本机验收条件")).click())
  await fill("必含文字","验收样例")
  await fill("指定结尾","🌱")
  await fill("最多字数","0")
  await until(()=>view(()=>document.querySelector(".box button").disabled),"invalid local limit")
  await fill("最多字数","14")
  const preview=async expected=>{
    const next=app.waitForEvent("window",{timeout:10000})
    await click("核对并发送")
    const review=await next
    review.setDefaultTimeout(8000)
    await review.waitForFunction(()=>document.getElementById("text")?.textContent)
    assert.equal(await review.locator("#text").textContent(),expected)
    assert.equal(await review.locator("#text b").count(),0)
    assert.equal(await review.evaluate(()=>typeof window.personalText),"undefined")
    assert(!/验收样例|local-only-draft|🌱|本机专用标记/.test(await review.locator("body").innerText()))
    await app.evaluate(({BrowserWindow})=>{BrowserWindow.getAllWindows().find(w=>w.isModal()).focus()})
    return review
  }
  const extraWindows=[]
  const unexpected=w=>extraWindows.push(w)
  app.on("window",unexpected)
  await focus()
  await sendPlain(app)
  await until(()=>view(()=>document.body.innerText.includes("采纳回答")),"completed candidate")
  assert.equal(await view(()=>document.querySelector(".bot-slot:last-child .bot-face").getAttribute("aria-label")),"文本助手 · 等你确认")
  await view(()=>document.querySelector(".bot-slot:last-child .bot-face").click())
  await until(()=>view(()=>document.querySelector(".bot-pop")?.textContent.includes("待确认")),"receipt summary")
  const summary=await view(()=>document.querySelector(".bot-pop").textContent)
  assert(!summary.includes(goal)&&!summary.includes(answer))
  await view(()=>document.querySelector(".bot-close").click())
  assert(await view(text=>document.body.innerText.includes(text)&&!document.querySelector(".result pre em"),answer))
  assert.deepEqual(await view(()=>[...document.querySelectorAll('[aria-label="本机验收结果"] li strong')].map(el=>el.textContent)),
    ["通过","通过","通过"])
  assert(!await view(()=>[...document.querySelectorAll("button")].some(b=>b.textContent.includes("保存到资料库")&&!b.disabled)))
  const before=await trace()
  app.off("window",unexpected)
  assert.equal(extraWindows.length,0)
  assert.equal(before.attempts.length,1)
  assert.equal(before.sent.length,1)
  const [{id}]=before.sent
  assert.match(id,/^[a-f0-9]{32}$/)
  assert.deepEqual(before.sent,[{id,text:goal,expected_config_revision:7}])
  assert.deepEqual(before.reviews,[])
  assert.deepEqual(before.saves,[])
  await click("采纳回答")
  await until(()=>view(()=>document.querySelector(".bot-slot:last-child .bot-face").dataset.state==="done"),"reviewed text task")
  await click("保存到资料库")
  await until(()=>view(()=>[...document.querySelectorAll("button")].some(b=>b.textContent.includes("已保存到资料库")&&b.disabled)),"saved receipt")
  assert.deepEqual((await trace()).reviews,[{id,accept:true}])
  assert.deepEqual((await trace()).saves,[{id}])
  await click("返回工作台")
  await closed(1,first)
  assert.deepEqual((await trace()).closed,[true])

  await app.evaluate(({app})=>app.fixture.pending())
  const history=await open("history")
  assert.notEqual(history,first)
  await language("en","Back to workspace")
  assert(await view(()=>document.querySelector('.result [role="status"]')?.textContent==="Generating an unverified response"&&
    document.querySelector(".result pre:last-child")?.textContent==="原始串流片段"&&
    document.querySelector(".bot-slot:last-child .bot-face")?.getAttribute("aria-label")==="Text assistant · Running"))
  await language("zh-TW","返回工作區")
  assert(await view(()=>document.querySelector("main>footer button")?.textContent==="停止產生"&&
    document.querySelector("nav [aria-current=true] small")?.textContent==="產生中 · "+new Date(2000).toLocaleDateString("zh-TW")))
  await app.evaluate(({app})=>app.fixture.finish())
  await until(()=>view(()=>document.body.innerText.includes("待验的合成回答")),"first pending history entry")
  assert(await view(()=>document.querySelector("main>footer .primary")?.textContent==="採用回覆"))
  await view(()=>document.querySelector("nav section button").click())
  await until(()=>view(()=>document.body.innerText.includes("連線已結束，但未收到完成事件。")),"localized stream error")
  await language("en","Back to workspace")
  assert(await view(()=>document.body.innerText.includes("The connection closed without a completion event.")&&
    document.body.innerText.includes("ERR_STREAM_EOF")&&document.querySelector(".question")?.textContent==="最新失败任务"))
  await language("zh-CN","返回工作台")
  assert(!await view(()=>document.querySelector('[aria-label="本机验收结果"]')))
  await app.evaluate(({app})=>app.fixture.host.close())
  await closed(2,history)
  const fresh=await open("work")
  assert.equal(await view(()=>document.querySelector("textarea").value),"")
  assert(!await view(()=>document.body.innerText.includes("待验的合成回答")))
  // The same draft can be sent literally, or with the disclosed planning
  // instructions. The byte budget must include the entire planning template.
  await click("规划任务")
  await fill("本次输入","x".repeat(16384))
  await until(()=>view(()=>document.querySelector(".box button").disabled),"template counts towards input limit")
  await click("文本任务")
  await until(()=>view(()=>!document.querySelector(".box button").disabled),"literal text fits the limit")
  await click("规划任务")
  await fill("本次输入",planGoal)
  await view(()=>document.querySelector(".criteria summary").click())
  await fill("必含文字","本机专用标记")
  const planned=await app.evaluate(({app})=>app.fixture.planned)
  assert(planned.startsWith("Centaurus Work Plan v2\n")&&planned.endsWith(planGoal))
  assert(!/local-only-draft|本机专用标记|离线摘要/.test(planned))
  await view(()=>document.querySelector(".compose .plan-raw summary").click())
  assert.equal(await view(()=>document.querySelector(".compose .plan-raw pre").textContent),planned)
  await language("en","Back to workspace")
  assert(await view(raw=>document.querySelector(".compose .plan-raw[open] summary")?.textContent==="Review planning instructions and goal"&&
    document.querySelector(".compose .plan-raw pre").textContent===raw&&
    document.querySelector(".criteria[open] summary")?.textContent==="Local checks"&&
    document.querySelector(".criteria[open] input")?.value==="本机专用标记",planned))
  await language("zh-CN","返回工作台")
  const cancel=await preview(planned)
  await cancel.getByRole("button",{name:"取消",exact:true}).click()
  await until(()=>view(()=>document.body.innerText.includes("已取消，未发送")),"cancelled plan")
  assert.equal(await view(()=>document.querySelector("textarea").value),planGoal)
  assert.equal((await trace()).sent.length,1)
  const disclosure=await preview(planned)
  await disclosure.locator("#disclosure").evaluate(el=>{el.scrollTop=el.scrollHeight})
  await disclosure.getByRole("button",{name:"确认发送一次",exact:true}).click()
  await until(()=>view(()=>document.querySelectorAll(".plan-preview li").length===4),"validated planning response")
  assert.deepEqual(await view(()=>[...document.querySelectorAll(".plan-preview li")].map(e=>e.textContent)),
    ["手动选择本机资料","查找已确认的知识「会议」","生成资料报告","建议在本机写稿根据会议简报起草一段发言稿"])
  const consent=await view(()=>document.querySelector(".draft-consent").textContent)
  assert.match(consent,/另行确认.*最多返工 2 次.*不会发回 ChatGPT/)
  assert.equal(await view(()=>document.querySelector(".plan-preview h3").textContent),"会议简报")
  assert.equal(await view(()=>document.querySelector(".result .question").textContent),planGoal)
  await view(()=>document.querySelector(".plan-preview summary").click())
  assert.equal(await view(()=>document.querySelector(".plan-preview pre").textContent),planAnswer)
  assert.equal(await view(()=>document.querySelector(".checks .warn").textContent),"未通过")
  const planningTrace=await trace()
  assert.deepEqual(planningTrace.saves,[{id}])
  const planId=planningTrace.sent[1].id
  assert.notEqual(id,planId)
  assert.deepEqual(planningTrace.sent[1],{id:planId,text:planned,expected_config_revision:7})
  await click("采纳回答")
  await click("保存到资料库")
  await until(()=>view(()=>document.body.innerText.includes("已保存到资料库")),"saved plan receipt")
  await click("返回工作台")
  await closed(3,fresh)

  await app.evaluate(({app})=>app.fixture.historyCases())
  const reopened=await open("history")
  await until(()=>view(()=>document.body.innerText.includes("只能作为普通文本")),"unsupported tool restricted to text")
  assert(!await view(()=>document.querySelector(".plan-preview")))
  async function selectHistory(goal){
    await view(target=>[...document.querySelectorAll("nav section button")].find(b=>b.textContent.includes(target)).click(),goal)
    await until(()=>view(target=>document.querySelector(".result .question")?.textContent===target,goal),"history restores original goal")
  }
  await selectHistory("旧版摘要")
  assert.equal(await view(()=>document.querySelector(".plan-preview h3").textContent),"历史摘要")
  assert(!await view(()=>document.querySelector(".draft-goal")))
  await selectHistory("旧版越界")
  assert(!await view(()=>document.querySelector(".plan-preview")))
  assert(await view(()=>document.body.innerText.includes("只能作为普通文本")))
  await selectHistory("检查版本并写核查说明")
  assert.equal(await view(()=>document.querySelector(".draft-goal").textContent),"根据资料检查统计写一份核查说明")
  await selectHistory(planGoal)
  await until(()=>view(()=>document.querySelector(".plan-preview h3")?.textContent==="会议简报"),"history restores plan from the receipt")
  assert.equal(await view(()=>document.querySelector(".draft-goal").textContent),"根据会议简报起草一段发言稿")
  assert(!await view(()=>document.querySelector(".checks")))
  await click("返回工作台")
  await closed(4,reopened)
  const collab=await open("work")
  await click("协作任务")
  assert(await view(()=>document.body.innerText.includes("合计最多 7 次套餐请求")))
  await view(()=>{
    const limit=document.querySelector('[aria-label="协作最多返工"]')
    limit.value="0"
    limit.dispatchEvent(new Event("change",{bubbles:true}))
  })
  assert(await view(()=>document.body.innerText.includes("合计最多 3 次套餐请求")))
  for(const extra of [{max_repairs:3},{max_repairs:0,role:"reviewer"}]){
    const denied=await view(x=>window.personalText.request("team_start",{id:"a".repeat(32),expected_config_revision:1,
      goal:{text:"核对接口兼容",required:"",source:"",cases:[],...x}}),extra)
    assert.equal(denied.error,"ERR_INVALID_REQUEST")
  }
  await fill("本次输入","核对接口兼容")
  await language("zh-TW","返回工作區")
  assert(await view(()=>document.querySelector('select[aria-label="協作最多修改次數"]')?.value==="0"&&
    document.querySelector(".team-limit small").textContent.includes("最多 3 次方案請求")&&
    document.querySelector(".criteria summary").textContent.includes("TypeScript 測試案例")&&
    document.querySelector(".box textarea").value==="核对接口兼容"))
  await language("zh-CN","返回工作台")
  await click("核对并开始")
  for(const step of [2,3]){
    await until(()=>view(n=>document.body.innerText.includes("等待确认第 "+n+" 次请求"),step),"team prompt "+step)
    assert.equal(await view(()=>document.querySelector(".bot-face").getAttribute("aria-label")),"协作助手 · 等你确认")
    assert.equal((await view(n=>window.personalText.request("team_next",{id:"a".repeat(32),step:n}),step)).error,"ERR_INVALID_REQUEST")
    await app.evaluate(({app})=>app.fixture.advanceTeam())
  }
  await until(()=>view(()=>document.body.innerText.includes("已核对兼容")),"team result")
  assert.equal(await view(()=>document.querySelectorAll('[aria-label="协作记录"] details').length),3)
  assert(await view(()=>document.body.innerText.includes("协作记录 · 3 / 3 次")&&document.body.innerText.includes("独立复核")))
  await click("返回工作台")
  await closed(5,collab)
  const reflection=await open("reflect")
  const example="請核對原始用語 · sample 🌱"
  await fill("本次输入",example)
  await until(()=>view(text=>document.querySelector(".plan-raw pre").textContent.endsWith(text),example),"reflection draft")
  const original=await view(()=>document.querySelector(".plan-raw pre").textContent)
  await language("en","Back to workspace")
  assert(await view((draft,request)=>document.querySelector('textarea[aria-label="Your input"]')?.value===draft&&
    document.querySelector(".plan-raw pre").textContent===request&&
    document.querySelector(".box footer small").textContent===new TextEncoder().encode(request).length.toLocaleString("en")+" / 16,384 bytes",example,original))
  await language("zh-TW","返回工作區")
  assert(await view((draft,request)=>document.querySelector('textarea[aria-label="本次輸入"]')?.value===draft&&
    document.querySelector(".plan-raw pre").textContent===request&&document.querySelector(".box footer small").textContent.endsWith("位元組"),example,original))
  await language("zh-CN","返回工作台")
  await click("返回工作台")
  await closed(6,reflection)
  const project=await open("project")
  await language("en","Back to workspace")
  await click("Check code")
  const literal="检查我选的源码，找出未解决的 TODO 和合并冲突。"
  await until(()=>view(text=>document.querySelector(".box textarea").value===text,literal),"literal project example")
  const request=await view(()=>document.querySelector(".plan-raw pre").textContent)
  await language("zh-TW","返回工作區")
  assert(await view((draft,raw)=>document.querySelector('.project-examples[aria-label="試用範例"]')?.textContent.includes("檢查原始碼")&&
    document.querySelector(".box textarea").value===draft&&document.querySelector(".plan-raw pre").textContent===raw,literal,request))
  await language("zh-CN","返回工作台")
  await click("返回工作台")
  await closed(7,project)
  const final=await trace()
  assert.deepEqual(final.team[0],{text:"核对接口兼容",required:"",source:"",cases:[],max_repairs:0})
  assert.equal(final.team.length,3)
  assert.deepEqual(final.team[2],{id:final.team[1].id,step:3})
  assert.equal(final.team[1].step,2)
  assert.equal(final.sent.length,2)
  assert.equal(final.attempts.length,3)
  assert.deepEqual(final.reviews,[{id,accept:true},{id:planId,accept:true}])
  assert.deepEqual(final.saves,[{id},{id:planId}])
  assert.deepEqual(final.unexpected,[])
  console.log("Main window: embedded Work isolation, text and plan disclosure, team steps, local checks, review, save and history passed")
} finally {
  if(app){
    for(const win of app.windows().reverse())if(!win.isClosed())await win.close().catch(()=>{})
    await app.close()
  }
  await rm(scratch,{recursive:true,maxRetries:5})
}
