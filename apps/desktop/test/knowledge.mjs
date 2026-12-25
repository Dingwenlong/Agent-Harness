import assert from "node:assert/strict"
import { initializeDesktopProfile } from "./runtimeFixture.mjs"
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises"
import { createRequire } from "node:module"
import { tmpdir } from "node:os"
import { basename, dirname, join, resolve } from "node:path"
import { _electron } from "playwright-core"
import { utils, write } from "@e965/xlsx"
import { openCurrentBoard } from "./boardNavigation.mjs"

// Pass --model to exercise the local extraction pipeline on a linked workbook.
// Native file/confirmation dialogs use synthetic data in a disposable profile.
const packaged = process.argv.slice(2).find(arg => !arg.startsWith("--"))
const inference = process.argv.includes("--model")
const parent = resolve(tmpdir())
const folder = await mkdtemp(join(parent,"centaurus-knowledge-e2e-"))
const profile = join(folder,"profile")
const file = join(folder,"差旅管理.txt")
const rules = ["出差报销必须在返回后七天内提交。","采购金额超过5000元时，须由主管审批。"]
const subject = "差旅报销时限"
const errors = []
const click = (p, name) => p.getByRole("button",{name,exact:true}).click()
async function session(work) {
  const app = await _electron.launch({
    executablePath: packaged ? resolve(packaged) : createRequire(import.meta.url)("electron"),
    args:[...(packaged ? [] : ["."]),"--user-data-dir="+profile,"--disable-gpu"],
  })
  try {
    const p = await app.firstWindow()
    p.setDefaultTimeout(12000)
    p.on("pageerror",e=>errors.push(e.message))
    p.on("request",r=>{if(/^(https?|wss?):/.test(r.url()))errors.push("unexpected network request")})
    const actual = await app.evaluate(({app,dialog},path)=>{
      app.prompts=[]
      dialog.showOpenDialog=async()=>({canceled:false,filePaths:[path]})
      dialog.showMessageBox=async(_,opts)=>{
        app.prompts.push(opts)
        return {response:opts.defaultId===0&&opts.cancelId===0&&app.allow===opts.buttons[1]?1:0}
      }
      return app.getPath("userData")
    },file)
    assert.equal(resolve(actual),profile)
    await p.locator(".ct-composer textarea:enabled").waitFor()
    const {home} = await p.evaluate(()=>window.harness.projects.list())
    const allow = action => app.evaluate(({app},name)=>{app.allow=name},action)
    const list = (scope=home)=>p.evaluate(s=>window.harness.library.list(s),scope)
    await work({p,app,allow,home,list})
    assert.deepEqual(errors,[])
  } finally { await app.close() }
}

try {
  await initializeDesktopProfile(folder, profile)
  await writeFile(file,rules.join("\n"))
  await session(async({p,home,list,allow})=>{
    await click(p,"资料库")
    await p.getByRole("tab",{name:"知识笔记"}).click()
    await click(p,"导入文件")
    await p.getByText("差旅管理.txt · v1",{exact:true}).waitFor()
    assert.equal(await p.getByLabel("知识适用范围").inputValue(),home)
    assert.deepEqual(await list(),[])
    const source=await p.evaluate(async()=>(await window.harness.command({op:"state"})).assets[0].id)
    // The general-purpose command endpoint cannot publish or send data to the worker.
    for(const op of ["library_propose","library_review","knowledge_extract","read_original"])
      await assert.rejects(p.evaluate(op=>window.harness.command({op}),op))
    if(inference) {
      await click(p,"开始提炼")
      await p.locator(".kh-receipt").waitFor({timeout:180000})
      const rows=await list()
      assert.ok(rows.length>=2,await p.locator(".kh-page").innerText())
      assert.ok(rows.every(a=>a.generator==="local"&&a.state==="candidate"&&rules.join("\n").includes(a.quote)))
      const more=await p.evaluate(({home,source})=>window.harness.library.extract(home,[source]),{home,source})
      assert.equal(more.added.length,0)
      assert.ok(more.duplicates.length>=2)
    } else {
      for(let i=0;i<2;i++) {
        await click(p,"手动添加")
        await p.getByLabel("知识名称").fill(i?"采购审批":"差旅要求")
        await p.getByLabel("知识正文").fill(rules[i])
        await click(p,"保存候选")
        await p.getByRole("dialog",{name:"提炼知识"}).waitFor({state:"hidden"})
      }
    }
    const row=(await list()).find(a=>a.body.includes("七天"))
    assert.ok(row)
    await p.locator(".kh-list button").filter({hasText:row.name}).first().click()
    const card=p.locator(".k-card").filter({hasText:"七天"})
    await click(card,"编辑")
    await p.getByLabel("知识名称").fill(subject)
    await p.getByLabel("知识正文").fill(rules[0])
    await click(p,"保存候选")
    await p.locator(".k-card").filter({hasText:subject}).waitFor()
    await p.getByLabel("全选待确认").check()
    const confirm=p.getByRole("button",{name:/确认所选/})
    await confirm.click()
    assert.ok((await list()).every(a=>a.state!=="active"))
    await allow("确认生效")
    await confirm.click()
    await p.locator(".kh-receipt").filter({hasText:"已确认"}).waitFor()
    const rows=await list()
    assert.equal(rows.filter(a=>a.state==="active").length,2)
    assert.equal(rows.filter(a=>a.state==="rejected").length,1)
    assert.deepEqual(await list("personal"),[])
    const item=rows.find(a=>a.name===subject)
    assert.equal(item.source,source)
    assert.ok(item.location.startsWith("第 "))
    await assert.rejects(p.evaluate(scope=>window.harness.library.save(scope,{
      source:1,name:"虚构",kind:"rule",aliases:[],quote:"不存在的原文",body:"错误"
    }),home))
  })
  await session(async({p,allow,app,list})=>{
    await p.keyboard.press("Control+k")
    await p.getByLabel("搜索目标").fill(subject)
    await p.getByRole("option").filter({hasText:subject}).waitFor()
    await p.keyboard.press("Enter")
    await p.locator(".k-card:focus").filter({hasText:subject}).waitFor()
    await click(p,"新对话")
    await allow("确认执行")
    await p.getByLabel("任务目标",{exact:true}).fill("核对"+subject+"；提交材料；保存记录")
    await click(p,"发送")
    const detail=p.locator(".project-detail")
    await detail.getByText("待确认",{exact:true}).first().waitFor()
    assert.ok((await app.evaluate(({app})=>app.prompts)).some(x=>x.detail.includes("引用项目知识 · "+subject)))
    assert.ok((await detail.locator(".ct-result-body").innerText()).includes(rules[0]))
    await allow("验收通过")
    await click(p,"满意，收下结果")
    await detail.getByText("已完成",{exact:true}).first().waitFor()
    await click(p,"资料库")
    await click(p,"成果")
    await p.getByLabel("成果正文").waitFor()
    await p.getByRole("tab",{name:"知识笔记"}).click()
    await p.locator(".kh-list button").filter({hasText:subject}).click()
    await click(p.locator(".k-card").filter({hasText:subject}),"查看来源")
    await writeFile(file,"出差报销必须在返回后三天内提交。")
    await click(p,"导入新版本")
    await p.getByLabel("切换版本").waitFor()
    await p.getByRole("tab",{name:"知识笔记"}).click()
    await p.locator(".k-card").filter({hasText:subject}).getByText("待复核",{exact:true}).waitFor()
    assert.ok((await list()).every(a=>!a.fresh))
    const old=await p.evaluate(async()=>{
      const tasks=window.harness.projects
      const [t]=(await tasks.list()).tasks
      return tasks.detail({space:t.space,id:t.id})
    })
    assert.equal(old.outcome,"accepted")
    assert.ok(old.routing.knowledge.some(k=>k.body===rules[0]&&k.sourceVersion===1))
  })
  if(inference)await session(async({p,app,list,allow})=>{
    const directory=join(folder,"财务资料")
    await mkdir(directory)
    const book=utils.book_new()
    utils.book_append_sheet(book,utils.aoa_to_sheet([["城市","住宿限额"],["北京","500 元"],["上海","600 元"]]),"住宿")
    await writeFile(join(directory,"差旅标准.xlsx"),write(book,{type:"buffer",bookType:"xlsx"}))
    await app.evaluate(({dialog},path)=>{
      dialog.showOpenDialog=async()=>({canceled:false,filePaths:[path]})
    },directory)
    await openCurrentBoard(p)
    await click(p,"更多")
    await click(p,"连接本机文件夹")
    const card=p.getByRole("group",{name:"文件夹 · 财务资料"})
    await card.locator(".folder-title b").dblclick()
    const panel=p.getByRole("dialog",{name:"文件夹资料"})
    await allow("导入此文件")
    await panel.getByLabel("选择 差旅标准.xlsx").check()
    await click(panel,"摘录知识")
    await p.locator(".kh-picked").getByText("差旅标准.xlsx · v1").waitFor()
    await p.getByLabel("知识适用范围").selectOption("personal")
    await click(p,"选择文件提炼")
    await p.getByLabel("差旅标准.xlsx · v1").check()
    await click(p,"开始提炼")
    await p.locator(".kh-receipt").waitFor({timeout:180000})
    const rows=await list("personal")
    assert.equal(rows.length,2,await p.locator(".kh-page").innerText())
    assert.ok(rows.some(a=>a.location.includes("住宿 A2:B2")&&a.body.includes("北京")&&a.body.includes("500")))
    assert.ok(rows.some(a=>a.location.includes("住宿 A3:B3")&&a.body.includes("上海")&&a.body.includes("600")))
    assert.ok(rows.every(a=>a.state==="candidate"&&a.generator==="local"))
    assert.ok((await list()).every(a=>a.filename!=="差旅标准.xlsx"))
  })
  console.log("Scoped knowledge review, recall, acceptance, stale sources and frozen citations passed"+(inference?" with local excerpts and a linked Excel workbook":""))
} finally {
  if(dirname(folder)===parent&&basename(folder).startsWith("centaurus-knowledge-e2e-"))
    await rm(folder,{recursive:true,maxRetries:4,retryDelay:200})
}
