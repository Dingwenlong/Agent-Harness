// Real desktop, project daemon and isolated SQLite. Only the two native dialogs
// are simulated. This suite must work without a Studio database or model account.
import {fixtureExecutable} from "./runtimeFixture.mjs"
import assert from "node:assert/strict"
import { DatabaseSync } from "node:sqlite"
import { _electron } from "playwright-core"
import { mkdtemp, readdir, rm, writeFile } from "node:fs/promises"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { basename, dirname, join, resolve } from "node:path"

const root=resolve(tmpdir())
const temp=await mkdtemp(join(root,"centaurus-outcomes-"))
const profile=join(temp,"profile")
const executable=await fixtureExecutable(temp,profile)
const packaged=executable&&resolve(executable)
const executablePath=packaged||createRequire(import.meta.url)("electron")
const paths=["price.ts","candidate.ts"].map(name=>join(temp,name))

async function session(run){
  const app=await _electron.launch({executablePath,args:[...(packaged?[]:["."]),"--user-data-dir="+profile,"--disable-gpu"],timeout:30000})
  try{
    const page=await app.firstWindow()
    const errors=[]
    page.on("pageerror",e=>errors.push(e.message))
    page.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("external request")})
    page.setDefaultTimeout(12000)
    const data=await app.evaluate(({app,dialog,BrowserWindow},files)=>{
      const window=BrowserWindow.getAllWindows()[0]
      window.focus()
      app.history=[]
      dialog.showOpenDialog=async owner=>{
        if(owner!==window)throw Error("Unexpected picker owner")
        return {canceled:false,filePaths:files}
      }
      dialog.showMessageBox=async(owner,options)=>{
        if(owner!==window||options.defaultId!==0||options.cancelId!==0||options.buttons[0]!=="取消")
          throw Error("Invalid confirmation")
        app.history.push({action:options.buttons[1],detail:options.detail})
        const response=app.allow===options.buttons[1]?1:0
        app.allow=null
        return {response}
      }
      return app.getPath("userData")
    },paths)
    assert.equal(resolve(data),profile)
    const click=name=>page.getByRole("button",{name,exact:true}).click()
    const allow=action=>app.evaluate(({app},value)=>{app.allow=value},action)
    const history=()=>app.evaluate(({app})=>app.history)
    const input=page.getByLabel("任务目标",{exact:true})
    const current=page.locator(".ao-current")
    const list=()=>page.evaluate(()=>window.harness.projects.list())
    const library=async(draft)=>{
      if(draft){
        // Hold a writer in the isolated profile across the click. The outcome
        // read must not race the exclusive draft save or report lost access.
        const db=new DatabaseSync(join(profile,"project-tasks","tasks.sqlite3"))
        try{
          db.exec("PRAGMA busy_timeout=2000; BEGIN IMMEDIATE")
          await input.fill(draft)
          await click("资料库")
          await page.evaluate(()=>new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done()))))
        }finally{db.close()}
      }else await click("资料库")
      await page.getByRole("heading",{name:"资料库",exact:true}).waitFor()
      await current.getByLabel("成果正文").waitFor()
    }
    const send=async()=>{
      await allow("确认执行")
      await click("发送")
      await page.locator(".project-detail .project-outcome.pending").waitFor()
    }
    const accept=async()=>{
      await allow("验收通过")
      await click("满意，收下结果")
      await page.locator(".project-detail .project-outcome.accepted").waitFor()
    }
    await input.waitFor()
    await run({page,input,click,allow,history,current,library,list,send,accept})
    assert.deepEqual(errors,[])
  }finally{await app.close()}
  assert.deepEqual((await readdir(profile)).filter(n=>n==="content"||n.startsWith("studio.sqlite3")),[])
}

try{
  await writeFile(paths[0],"export const price = 1\n")
  await writeFile(paths[1],"export const price = 2\n")
  let first
  await session(async({page,input,click,allow,history,current,library,list,send,accept})=>{
    await input.fill("对比两份价格快照")
    await click("添加资料")
    await page.getByText("候选版 · candidate.ts",{exact:true}).waitFor()
    await send()
    const group=page.getByRole("group",{name:"本次交付"})
    assert.equal(await group.locator(".ao-delivery").count(),2)
    await group.getByRole("button",{name:/changes-report\.md/}).click()
    await group.getByText(/补丁 SHA-256/).waitFor()
    first=await group.getByLabel("成果正文").innerText()
    await accept()
    const prompt=(await history()).at(-1)
    assert.match(prompt.detail,/全部成果将一并通过验收。共 2 项/)
    assert.match(prompt.detail,/changes\.patch/)
    assert.match(prompt.detail,/changes-report\.md/)
    await library()
    await page.locator(".ao-catalog").getByRole("button",{name:/changes-report\.md/}).click()
    await current.getByRole("button",{name:"修订报告"}).waitFor()
    assert.equal(await current.getByLabel("成果正文").innerText(),first)
    await current.getByText("来源与验收依据").click()
    await current.getByText(/已登记为本机候选证据/).waitFor()
    await allow("确认引用")
    await click("用于新对话")
    await page.locator(".ct-attachments").getByText("changes-report.md",{exact:true}).waitFor()
    assert.equal(await input.inputValue(),"")
    await library("核对资料并生成覆盖报告草稿")
    await page.locator(".ao-catalog").getByRole("button",{name:/changes-report\.md/}).click()
    await allow("确认引用")
    await click("修订报告")
    await page.waitForFunction(()=>document.querySelector('[aria-label="任务目标"]')?.value==="生成新版资料覆盖报告")
    await send()
    await click("历史版本")
    await group.getByRole("button",{name:/changes-report\.md/}).click()
    assert.equal(await group.getByLabel("成果正文").innerText(),first)
    await accept()
    assert.equal((await list()).tasks.length,2)
  })
  await session(async({page,input,click,allow,history,current,library,list,send,accept})=>{
    await library()
    await page.locator(".ao-catalog").getByRole("button",{name:/report\.md/}).click()
    const selector=current.getByLabel("成果版本")
    assert.equal(await selector.locator("option").count(),2)
    await selector.selectOption({label:"v1 · 已完成"})
    await current.getByText(/补丁 SHA-256/).waitFor()
    assert.equal(await current.getByLabel("成果正文").innerText(),first)
    await click("撤回验收")
    // A visible reuse button can still be disabled while the native prompt
    // is pending. Do not grant the next prompt until cancellation has settled.
    await current.locator('.ao-preview[aria-busy="false"]').waitFor()
    assert.equal((await history()).filter(call=>call.action==="撤回验收").length,1)
    await current.getByRole("button",{name:"用于新对话"}).waitFor()
    assert.equal((await list()).tasks.filter(t=>t.outcome==="accepted").length,2)
    await allow("撤回验收")
    await click("撤回验收")
    await current.getByText(/此次验收已撤回/).waitFor()
    assert.equal(await current.getByLabel("成果正文").innerText(),first)
    await selector.selectOption({label:"v2 · 引用失效（原已完成）"})
    await current.getByText(/上游成果已失效/).waitFor()
    await current.getByText("来源与验收依据").click()
    await current.getByText(/该版本当前不参与学习/).waitFor()
    assert.equal(await current.getByRole("button",{name:"用于新对话"}).count(),0)
    assert.equal((await list()).tasks.filter(t=>t.outcome==="inconclusive").length,1)
    await click("任务记录")
    await page.locator(".project-row .ct-status").filter({hasText:"已撤回"}).waitFor()
    await page.locator(".project-row .ct-status").filter({hasText:"引用失效"}).waitFor()
    await click("打开会话 · 核对资料并生成覆盖报告草稿")
    await page.getByText("草稿中的成果引用已失效").waitFor()
    assert.equal(await page.getByRole("button",{name:"发送",exact:true}).count(),0)
    await click("确认移除失效引用")
    await input.waitFor()
    assert.equal(await input.inputValue(),"核对资料并生成覆盖报告草稿")
    assert.equal(await page.locator(".ct-attachments button").count(),0)
    await click("新对话")
    // The new composer no longer exposes the legacy message-only switch.
    // Create that delivery through the project API, then review it in the UI.
    await input.waitFor()
    await allow("确认执行")
    await page.evaluate(async()=>{
      const api=window.harness.projects
      const {home:space}=await api.list()
      const session=crypto.randomUUID().replaceAll("-","")
      const goal="核对库存；发送邀请"
      const generation=await api.saveSession({space,id:session,generation:0,model:"auto",goal:"",kind:"",
        sources:[],message:{goal,response:"整理清单",edit:false}})
      await api.run(await api.draft(),{space,session,generation,goal,sources:[],action:"checklist",delivery:"message"})
    })
    await click("任务记录")
    await page.locator(".project-row").filter({hasText:"核对库存"}).click()
    await page.locator(".project-detail .project-outcome.pending").waitFor()
    assert.equal(await page.getByRole("button",{name:"导出副本"}).count(),0)
    await accept()
    await library()
    await current.getByRole("heading",{name:"文字成果"}).waitFor()
    assert.match(await current.getByLabel("成果正文").innerText(),/核对库存/)
    assert.deepEqual((await history()).map(p=>p.action),["撤回验收","撤回验收","确认执行","验收通过"])
    assert.equal((await list()).tasks.length,3)
  })
  console.log("Project outcomes passed: bundle review, revision, restore, withdrawal and message-only delivery")
}finally{
  if(dirname(temp)===root&&basename(temp).startsWith("centaurus-outcomes-"))
    await rm(temp,{recursive:true,maxRetries:5,retryDelay:250})
}
