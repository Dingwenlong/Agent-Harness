// BOT-12. Two actual Electron renderers, one synthetic registry. No change
// notifications: a conflicting editor must re-read, never rebase its save.
import assert from "node:assert/strict"

export async function checkBotWindows(app,first,open){
  const next=app.waitForEvent("window",{timeout:5000})
  await app.evaluate(async({BrowserWindow})=>{
    const [left]=BrowserWindow.getAllWindows()
    const other=new BrowserWindow({...left.getBounds(),frame:false,show:false,webPreferences:{backgroundThrottling:false}})
    other.showInactive()
    await other.loadURL("about:blank")
  })
  const second=await next
  assert.notEqual(first,second)
  await Promise.all([first.reload(),open(second)])
  const label="清单助理",space="a".repeat(32)
  const barrier=Promise.withResolvers(),saves=[]
  let revision=7,archived=false,recreated=false
  let role={role:"核对",instructions:"旧稿",deliverable:"清单",requirements:["没有漏项"]}

  async function editor(page,index){
    // One identity has a different opaque reference in each scope and client.
    const [profile,project,draft,replacement]=(index?"6789":"2345").split("").map(s=>s.repeat(32))
    await page.exposeFunction("registryRead",(scope,r)=>{
      const old={bot_id:profile,label,head_version:0,control_epoch:archived?2:1,status:archived?"archived":"active"}
      const fresh={bot_id:replacement,label,head_version:0,control_epoch:1,status:"active"}
      const alias={...old,bot_id:project,profile_ref:profile,binding:{status:"new",control_epoch:0}}
      assert.equal(scope,r.action.startsWith("bot.binding.")||r.action==="assignment.list"?space:null)
      switch(r.action){
        case "bot.list":return {items:recreated?[fresh,old]:[old]}
        case "bot.binding.list":return {items:[alias]}
        case "bot.binding.get":
          assert.equal(r.bot_id,project)
          return {...alias,trials:[{draft_ref:draft,draft_rev:7,trial_id:"trial",current:revision===7,
            expires_ms:Date.now()+60000,verdict:"verified"}]}
        case "bot.get":
          if(recreated&&r.bot_id===replacement)return {...fresh,drafts:[]}
          assert.equal(r.bot_id,profile)
          return {...old,drafts:[{draft_id:draft,draft_rev:revision,base_version:0,role}]}
        case "assignment.list":return {items:[]}
        default:assert.fail(r.action)
      }
    })
    await page.exposeFunction("registryWrite",async(scope,r)=>{
      assert.equal(scope,null)
      if(r.action==="bot.create"){
        assert(archived&&!recreated)
        assert.equal(r.label,label)
        recreated=true
        return {status:"accepted",bot_id:replacement}
      }
      assert.equal(r.bot_id,profile)
      if(r.action==="bot.archive"){
        assert.equal(r.expected,1)
        archived=true
      }else{
        assert.equal(r.action,"bot.revision.save")
        assert.equal(r.draft_id,draft)
        saves.push({index,expected:r.expected})
        if(saves.length===2)barrier.resolve()
        await barrier.promise
        if(archived||r.expected!==revision)throw Error("ERR_BOT_CHANGED")
        revision++
        role={...role,instructions:r.instructions}
      }
      return {status:"accepted",bot_id:profile}
    })
    await page.evaluate(()=>{
      window.harness.bots.read=window.registryRead
      window.harness.bots.apply=window.registryWrite
    })
    await page.locator(".bot-members-entry").click()
    const dialog=page.locator(".bm-dialog[open]")
    const button=name=>dialog.getByRole("button",{name,exact:true})
    const duties=()=>dialog.getByRole("tab",{name:"职责"}).click()
    await duties()
    await button("发布职责 v1").waitFor()
    await button("手工修订").click()
    const text="窗口 "+index+" 的草案"
    await dialog.locator("form textarea").first().fill(text)
    return {dialog,button,duties,text,save:()=>button("保存草案").click()}
  }
  const clients=await Promise.all([editor(first,0),editor(second,1)])
  await Promise.all(clients.map(c=>c.save()))
  await Promise.all(clients.map(c=>c.button("本机试跑").or(c.dialog.locator(".bm-unsaved textarea")).first().waitFor()))
  assert.equal(revision,8)
  assert.deepEqual(saves.map(r=>r.expected),[7,7])
  assert.deepEqual(saves.map(r=>r.index).sort(),[0,1])
  const winner=clients.find(c=>c.text===role.instructions)
  assert(winner)
  const loser=clients.find(c=>c!==winner)
  const retained=loser.dialog.locator(".bm-unsaved textarea")
  assert.equal(await retained.inputValue(),["核对",loser.text,"清单","没有漏项"].join("\n"))
  if(await loser.button("取消").count())await loser.button("取消").click()
  for(const {dialog,button} of clients){
    await button("本机试跑").waitFor()
    assert.equal(await button("发布职责 v1").count(),0)
    await dialog.locator("dd").filter({hasText:winner.text}).waitFor()
  }
  assert.equal(await winner.dialog.locator(".bm-unsaved").count(),0)
  assert.equal(await retained.inputValue(),["核对",loser.text,"清单","没有漏项"].join("\n"))

  // Leave the losing window on its old editor while the other archives
  // the member and creates a namesake sorted ahead of the original.
  await loser.button("手工修订").click()
  await loser.dialog.locator("form textarea").first().fill("旧身份待保存")
  await winner.dialog.locator(".bm-controls summary").click()
  await winner.button("归档成员").click()
  await winner.dialog.locator(".bm-summary").getByText("已归档").waitFor()
  await winner.dialog.locator(".bm-add").click()
  await winner.dialog.locator("form input").fill(label)
  await winner.button("创建草案").click()
  await winner.dialog.locator("form textarea").first().waitFor()
  assert(recreated)
  assert.equal(await loser.dialog.locator(".bm-row").count(),1)
  await loser.save()
  await loser.dialog.locator(".bm-summary").getByText("已归档").waitFor()
  assert.equal(revision,8)
  assert.deepEqual(saves.map(r=>r.expected),[7,7,8])
  const rows=loser.dialog.locator(".bm-row")
  assert.equal(await rows.count(),2)
  assert.equal(await rows.last().getAttribute("aria-current"),"true")
  await rows.first().click()
  await loser.duties()
  const empty=loser.dialog.locator("form textarea").first()
  await empty.waitFor()
  assert.equal(await empty.inputValue(),"")
  assert.equal(await loser.dialog.locator(".bm-unsaved").count(),0)
  assert.equal(saves.length,3)
  console.log("BOT-12 two Electron windows passed · simulated shared registry, missed events, stale edits and same-name replacement")
}
