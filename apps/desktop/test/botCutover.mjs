// Exercise the paired isolated daemon through the production preload on the same
// disposable ledger, with and without --bots. No native prompt is accepted.
import assert from "node:assert/strict"
import {fixture} from "./taskCenterFixture.mjs"

await fixture({size:1,bots:true},async session=>{
  for(const enabled of [true,false]){
    await session(true,async({page,calls,ready})=>{
      const capabilities=await page.evaluate(()=>window.harness.bots.available())
      assert.deepEqual(capabilities,{enabled,maintenance:true})
      const roster=await page.evaluate(()=>window.harness.bots.read(null,{action:"bot.list"}))
      assert.deepEqual(roster.items,[])
      const [{space,id,revision,hash}]=ready
      const original=await page.evaluate(ref=>window.harness.projects.detail(ref),{space,id})
      assert.equal(original.state,"completed")
      assert.equal(original.revision,revision)
      assert.equal(original.hash,hash)
      await page.locator(".bot-members-entry").click()
      const dialog=page.locator(".bm-dialog[open]")
      await dialog.waitFor()
      await dialog.locator(".bm-body > h3").waitFor()
      assert.equal(await dialog.locator(".bm-add").count(),Number(enabled))
      if(!enabled){
        await assert.rejects(page.evaluate(()=>window.harness.bots.apply(null,{action:"bot.create",label:"Sample"})))
      }
      await page.keyboard.press("Escape")
      await dialog.waitFor({state:"detached"})
      assert.deepEqual(await calls(),[])
    },enabled)
  }
})
console.log("BOT-15 CTSK 8 → 9 → 10, B2 cockpit → B1 maintenance, unchanged identity, ordinary work and zero bot effects passed")
