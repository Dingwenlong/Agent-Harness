// Run only on the two isolated Rust-created candidate tasks, in the new
// desktop package. The calling harness owns the process and all disk checks.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"

const expected="# 待办清单\n\n- [ ] 检查安装包\n- [ ] 核对版本\n- [ ] 准备发布清单\n"
const sha=value=>createHash("sha256").update(value).digest("hex")
const idPattern=/^[0-9a-f]{32}$/
const digestPattern=/^[0-9a-f]{64}$/

export async function decide(app,page,targets){
  assert.deepEqual(targets.map(t=>t.decision).sort(),["accept","reject"])
  assert.equal(new Set(targets.map(t=>t.id)).size,2)
  assert.equal(new Set(targets.map(t=>t.session)).size,2)
  const click=(name,container=page)=>container.getByRole("button",{name,exact:true}).click()
  const detail=({space,id})=>page.evaluate(ref=>window.harness.projects.detail(ref),{space,id})
  const forged=input=>page.evaluate(x=>window.harness.projects.review(x),input)
  const dialogs=()=>app.evaluate(({app})=>app.testReview.calls)
  const grant=target=>app.evaluate(({app},target)=>{app.testReview.allow=target},target)
  await app.evaluate(({app,dialog,BrowserWindow})=>{
    const win=BrowserWindow.getAllWindows()[0]
    app.testReview={calls:[],original:dialog.showMessageBox,allow:null}
    dialog.showMessageBox=async(owner,options)=>{
      const {title,buttons,defaultId,cancelId,detail}=options
      const state=app.testReview,allow=state.allow
      state.allow=null
      if(owner!==win||title!=="任务验收"||defaultId!==0||cancelId!==0||buttons[0]!=="取消")
        throw Error("Unexpected desktop confirmation")
      const response=allow&&allow.action===buttons[1]&&
        [allow.run,allow.hash,allow.proof,allow.evidence,allow.session].every(s=>detail.includes(s))?1:0
      state.calls.push({response,action:buttons[1]})
      return {response}
    }
  })
  try{
    const before=await Promise.all(targets.map(detail))
    const count=()=>page.evaluate(async()=>(await window.harness.projects.list()).tasks.length)
    const roots=await count()
    await click("任务记录")
    for(const [i,t] of targets.entries()){
      const original=before[i],accept=t.decision==="accept"
      for(const value of [t.space,t.id,t.session])assert.match(value,idPattern)
      assert.equal(original.session,t.session)
      assert.equal(original.hash,t.hash)
      assert.equal(t.hash,sha(expected))
      assert.equal(original.output,expected)
      assert.equal(original.outcome,"pending")
      assert.equal(original.attempt,1)
      assert.equal(original.artifacts.length,1)
      assert.equal(original.artifacts[0].version,1)
      assert.equal(original.artifacts[0].usable,false)
      assert.match(original.runtimeRun,digestPattern)
      assert.match(original.reviewSeal,digestPattern)
      assert.notEqual(original.reviewSeal,before[1-i].reviewSeal)
      const {space,id,session,hash,decision}=t
      const ref={space,id,revision:original.revision,hash,decision}
      const prompts=(await dialogs()).length
      // Same body, different task/session. A stale selection or omitted seal
      // must not even reach a native dialog.
      await assert.rejects(forged({...ref,reviewSeal:before[1-i].reviewSeal}))
      await assert.rejects(forged(ref))
      assert.equal((await dialogs()).length,prompts)
      await page.locator('.project-row[data-space="'+space+'"][data-task="'+id+'"]').click()
      const view=page.locator(".project-detail")
      await view.locator(".project-outcome.pending").waitFor()
      assert.equal(await view.locator(".ct-result-body pre").textContent(),expected)
      const button=accept?"满意，收下结果":"不满意"
      const action=accept?"验收通过":"不采用"
      await grant({action,run:original.runtimeRun,hash,proof:original.artifacts[0].proof,
        evidence:original.evidence,session:session.slice(0,8)})
      await click(button,view)
      const status=accept?"accepted":"rejected"
      await view.locator(".project-outcome."+status).waitFor()
      const after=await detail(t)
      assert.equal(after.outcome,status)
      assert.equal(after.revision,original.revision+1)
      assert.equal(after.runtimeRun,original.runtimeRun)
      assert.deepEqual(after.runs,original.runs)
      assert.deepEqual(after.units,original.units)
      assert.equal(after.modelSpent,original.modelSpent)
      assert.equal(after.spent,original.spent)
      assert.equal(after.artifacts[0].proof,original.artifacts[0].proof)
      assert.equal(after.artifacts[0].usable,accept)
      assert.equal(after.artifacts[0].status,status)
      assert.equal(after.reviewSeal,undefined)
      const late={...ref,reviewSeal:original.reviewSeal}
      await assert.rejects(forged(late))
      await assert.rejects(forged({...late,decision:accept?"reject":"accept"}))
      if(!accept){
        const {artifact,version,decision:receipt}=after.artifacts[0]
        const key={space,artifact,version,hash,decision:receipt}
        const outcome=await page.evaluate(key=>window.harness.projects.outcome({...key,action:"read"}),key)
        assert.equal(outcome.usable,false)
        assert.equal(outcome.learningEligible,false)
        assert.equal(await view.locator(".project-learn-bar").count(),0)
        const thread=await page.evaluate(ref=>window.harness.projects.openSession(ref),{space,id:session})
        assert.equal(thread.turns.length,1)
        assert.equal(thread.turns[0].task,id)
        await assert.rejects(page.evaluate(x=>window.harness.projects.reuse(x),{...key,
          session,action:"report",purpose:"input"}))
      }
      assert.equal((await dialogs()).length,prompts+1)
      assert.deepEqual((await dialogs()).at(-1),{response:1,action})
      assert.equal(await count(),roots)
      await click("返回任务记录",view)
    }
  }finally{
    await app.evaluate(({app,dialog})=>{
      dialog.showMessageBox=app.testReview.original
      delete app.testReview
    })
  }
}
