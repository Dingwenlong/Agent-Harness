// B2 model recipient in the actual desktop composer and isolated preload.
// Only the roster, model operation and its receipt are simulated. The paired
// fixture disables providers, writes real local drafts and checks the ledger.
import assert from "node:assert/strict"
import {writeFile} from "node:fs/promises"
import {join} from "node:path"
import {DatabaseSync} from "node:sqlite"
import {fixture} from "./taskCenterFixture.mjs"

await fixture({size:1,bots:true},async session=>{
  await session(true,async({app,page,profile,calls,ready})=>{
    const space=ready[0].space
    const goal="为读书会整理一份三项准备清单。"
    const member="b".repeat(32)
    // These temporary handlers exist only in this disposable Electron process.
    await app.evaluate(({app,ipcMain},{space,member})=>{
      const profile={bot_id:"a".repeat(32),label:"清单助理",head_version:2,control_epoch:1,status:"active"}
      const local={...profile,profile_ref:profile.bot_id,bot_id:member,model_member:true,
        binding:{binding_rev:3,version:2,control_epoch:1,change_rev:3,status:"verified"}}
      const trace=app.composerTrace={orders:[],stops:[],ordinary:[]}
      const mock=(name,fn)=>{
        ipcMain.removeHandler(name)
        ipcMain.handle(name,(_event,input)=>fn(input))
      }
      mock("personal-chat",input=>{
        trace.ordinary.push(input.action)
        return {error:"ERR_POLICY_CHANGED"}
      })
      mock("project-bot-available",()=>({enabled:true,maintenance:true,model:true}))
      mock("project-bot-read",({space:scope,request:r})=>{
        const project=r.action.startsWith("bot.binding.")||r.action==="assignment.list"
        if(scope!==(project?space:null)||r.bot_id&&r.bot_id!==(project?member:profile.bot_id))throw Error("scope")
        switch(r.action){
          case "bot.list":return {items:[profile]}
          case "bot.binding.list":return {items:[local]}
          case "bot.get":return {...profile,drafts:[]}
          case "bot.binding.get":return {...local,trials:[]}
          case "bot.revision.get":return {role:{role:"整理清单",boundary:{location:"model"}}}
          case "assignment.list":return {items:[]}
          default:throw Error("unexpected member request")
        }
      })
      let pending
      mock("project-bot-apply",input=>{
        trace.orders.push(input)
        if(trace.orders.length===1)return new Promise((_resolve,reject)=>{pending={token:input.stop,reject}})
        return {status:"accepted",bot_id:member}
      })
      mock("project-bot-stop",token=>{
        trace.stops.push(token)
        if(pending?.token!==token)return false
        pending.reject(Error("ERR_BOT_CANCELLED"))
        pending=undefined
        return true
      })
    },{space,member})
    const trace=()=>app.evaluate(({app})=>app.composerTrace)
    const input=page.getByLabel("任务目标",{exact:true})
    const send=page.locator(".ct-composer .ct-send")
    const choice=page.locator(".ct-bot-choice")
    const stop=page.locator("button[data-member-stop]")
    await input.fill(goal)
    await page.locator(".bot-members-entry").click()
    await page.getByRole("button",{name:"在会话中 @ 此成员"}).click()
    await choice.getByText("@清单助理 · v2",{exact:true}).waitFor()
    await choice.getByText("联网模型 · 需确认",{exact:true}).waitFor()
    assert.equal(await send.getAttribute("data-chat-ticket"),null)
    assert.equal(await page.locator(".ct-composer .model-trigger").count(),0)
    async function capture(name){
      const output=process.env.CENTAURUS_B2_DESKTOP_CAPTURE
      if(!output)return
      await page.mouse.move(0,0)
      await writeFile(join(output,name+".png"),await page.screenshot({animations:"disabled"}),{flag:"wx"})
    }
    await capture("composer")

    const db=new DatabaseSync(join(profile,"project-tasks","tasks.sqlite3"),{readOnly:true})
    try{
      const saved=(text=goal)=>db.prepare("SELECT session_id,generation FROM session_heads WHERE space_id=? AND json_extract(draft,'$.goal')=?").all(space,text)
      const drafts=saved()
      assert.equal(drafts.length,1)
      const [{session_id:id,generation}]=drafts
      const turns=()=>db.prepare("SELECT count(*) n FROM session_turns WHERE space_id=? AND session_id=?").get(space,id).n
      assert.equal(turns(),0)
      await send.click()
      await stop.waitFor()
      assert.equal(await input.isDisabled(),true)
      await capture("sending")
      // A scripted click must not exercise the preload's trusted stop path.
      await stop.evaluate(button=>button.click())
      assert.deepEqual((await trace()).stops,[])
      await page.bringToFront()
      await stop.click()
      await stop.waitFor({state:"detached"})
      assert.equal(await input.inputValue(),goal)
      assert.equal(await page.locator(".bm-result").count(),0)
      assert.deepEqual(saved(),drafts)
      assert.equal(turns(),0)

      // A fresh user gesture after cancellation receives the model receipt.
      await input.press("Enter")
      await page.locator(".bm-result [role=status]").filter({hasText:/委托已受理/}).waitFor()
      await choice.getByText("重新选择成员",{exact:true}).waitFor()
      assert.equal(await send.isDisabled(),true)
      assert.equal(await input.inputValue(),goal)
      await capture("receipt")
      await input.press("Enter")
      const {orders,stops,ordinary}=await trace()
      assert.equal(orders.length,2)
      for(const {stop:token,...order} of orders){
        assert.match(token,/^[0-9a-f]{32}$/)
        assert.deepEqual(order,{space,launch:{session:id},request:{action:"assignment.request",
          bot_id:member,version:2,expected:3,session:id,generation,goal}})
      }
      assert.notEqual(orders[0].stop,orders[1].stop)
      assert.deepEqual(stops,[orders[0].stop])
      assert.deepEqual(ordinary,[])
      assert.deepEqual(await calls(),[])
      assert.deepEqual(saved(),drafts)
      assert.equal(turns(),0)

      // Repeat from the bottom composer of an existing task conversation.
      // The recipient and the request must not cross the session boundary.
      const history=()=>db.prepare("SELECT * FROM session_turns WHERE space_id=?").all(space)
      const previous=history()
      assert.equal(previous.length,1)
      await page.locator("nav .session-list button").filter({hasText:"库存 000"}).first().click()
      await page.locator(".chat-current-turn").filter({hasText:"库存 000"}).waitFor()
      await choice.waitFor({state:"detached"})
      const followup="补充送货前的两项核对步骤。"
      const reply=page.locator(".turn-dock").getByLabel("继续对话",{exact:true})
      await reply.fill(followup)
      await page.locator(".bot-members-entry").click()
      await page.getByRole("button",{name:"在会话中 @ 此成员"}).click()
      await choice.getByText("@清单助理 · v2",{exact:true}).waitFor()
      const [current]=saved(followup)
      assert.equal(current.session_id,previous[0].session_id)
      assert.notEqual(current.session_id,id)
      await capture("conversation")
      await send.click()
      await page.locator(".bm-result [role=status]").filter({hasText:/委托已受理/}).waitFor()
      const next=await trace()
      assert.equal(next.orders.length,3)
      assert.deepEqual(next.orders[2].request,{...orders[1].request,goal:followup,session:current.session_id,
        generation:current.generation})
      assert.deepEqual(next.orders[2].launch,{session:current.session_id})
      assert.equal(await reply.inputValue(),followup)
      assert.deepEqual(next.ordinary,[])
      assert.deepEqual(saved(),drafts)
      assert.deepEqual(history(),previous)
      await capture("conversation-receipt")

      // BOT-21: the reserved command cannot reach an already selected
      // model member, the ordinary composer, or a new local task.
      // The previous receipt invalidated its recipient. Select it again
      // so we exercise the command guard with a live member selection.
      await choice.getByRole("button",{name:"重新选择成员",exact:true}).click()
      await page.getByRole("button",{name:"在会话中 @ 此成员"}).click()
      const command="/learn 核对输入顺序"
      await reply.fill(command)
      await choice.getByText("@清单助理 · v2",{exact:true}).waitFor()
      await send.click()
      await page.getByText(/请先取消成员选择，再在原会话使用/).first().waitFor()
      assert.equal(await reply.inputValue(),command)
      assert.deepEqual(await trace(),next)
      assert.deepEqual(history(),previous)
      assert.deepEqual(await calls(),[])
    }finally{db.close()}
  },true)
})
console.log("B2 new and existing chats: model choice, trusted stop, retry, receipts, scoped drafts and no ordinary sends passed (simulated member IPC)")
