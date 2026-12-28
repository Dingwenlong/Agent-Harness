// BOT-10 uses the same isolated Electron document as botBindings. No
// production token, account, network, database or test-only IPC endpoint.
import assert from "node:assert/strict"

export const routeFixture=`
    import {useBotChoice} from "./web/features/bots/useBotChoice"
    function Route({scope}){
      const m=useBotChoice(scope,true,()=>{window.routeFailed=true})
      const mode=m.changing?"switching":m.dialog?"choosing":m.pick?m.pick.bot_id:m.locked?"blocked":"ordinary"
      return <section id="route" data-mode={mode}>
        <textarea id="sample" defaultValue="@Alex"/>
        <button onClick={m.open}>list</button>
        {m.dialog&&["a","b"].map(bot_id=><button key={bot_id}
          onClick={()=>m.select({label:"Alex",bot_id,version:1,expected:1})}>{bot_id}</button>)}
        <button onClick={m.clear}>clear</button>
      </section>
    }
    window.route=(scope,remount=false)=>{
      if(remount)flushSync(()=>app.render(null))
      flushSync(()=>app.render(<Route scope={scope}/>))
    }
    window.transitions=[]
    window.harness.recipient=async value=>{
      window.transitions.push(value)
      if(window.delaySelection)return new Promise(resolve=>{window.finishSelection=resolve})
      return true
    }
`

export async function checkBotRoutes(page){
  const show=(s,remount=false)=>page.evaluate(([scope,restart])=>window.route(scope,restart),[s,remount])
  const mode=m=>page.locator('#route[data-mode="'+m+'"]').waitFor({state:"attached"})
  const click=label=>page.getByRole("button",{name:label,exact:true}).click()
  const select=async id=>{await click("list");await mode("choosing");await click(id)}
  await show("project:A")
  await page.locator("#sample").fill("@Alex @Alex")
  await mode("ordinary")
  assert.deepEqual(await page.evaluate(()=>window.transitions),[])
  await select("b")
  await mode("b")
  assert.equal(await page.evaluate(()=>localStorage.getItem("centaurus.bot.review.v1:project:A")),"1")
  await show("project:A",true)
  await mode("blocked")
  await show("other:B")
  await mode("ordinary")
  await show("project:A")
  await mode("blocked")
  await click("clear")
  await mode("ordinary")
  // Discard an in-flight receiver acknowledgement after navigation.
  await click("list")
  await mode("choosing")
  await page.evaluate(()=>{window.delaySelection=true})
  await click("a")
  await mode("switching")
  await page.evaluate(()=>{window.delaySelection=false})
  await show("other:B")
  await mode("ordinary")
  await page.evaluate(()=>window.finishSelection(true))
  assert.equal(await page.evaluate(()=>localStorage.getItem("centaurus.bot.review.v1:other:B")),null)
  await select("a")
  await mode("a")
  await page.evaluate(()=>window.disconnect())
  await mode("blocked")
  assert.equal(await page.evaluate(()=>!!window.routeFailed),false)
  console.log("BOT-10 duplicate names, explicit choice, reconnect, stale receiver, project change and disconnect passed")
}
