import {writeFile} from "node:fs/promises"
import {basename,dirname} from "node:path"
import {identity,bounded,safeName} from "../security/staticFiles"
import {manifest} from "../extensions/portableScan"
import {safeText} from "../extensions/distributionPackages"
import {teachingChecks,type Teaching,type Template} from "../../shared/learning"
import {text as tr} from "../../shared/uiLocale"

// Templates are authored as generic fields. No serializer for Bot, memory,
// decision, receipt or directory rows is reachable from this path.
function check(ok:unknown):asserts ok{if(!ok)throw Error("ERR_LEARNING_CHANGED")}
export function validateDraft(value:string){
  safeText(value)
  const s=value.normalize("NFKC")
  check(!/[\\@<>]|[a-z0-9]{32}|[a-z0-9_-]{40,}|(?:^|[^a-z0-9])(?:sk[-_]|gh[pousr]_|github_pat_|xox[baprs]-|aiza)|eyJ[\w-]+\.[\w-]+\.[\w-]+/iu.test(s))
  const folded=s.replace(/[\s"'_-]/g,"")
  check(!/(?:密[码碼鑰钥]|[凭憑][据據證]|令牌|權杖|口令|私[钥鑰]|金鑰|账号|帳號|项目名称|專案名稱|审批记录|私人标记|私人標記|私有记忆|私人記憶|原始输入|原始輸入|apikey|projectname|privatekey|secret|token|password|authorization|credential|receipt|grant)[:=]|%[a-f\d]{2}/iu.test(folded))
}
function line(value:unknown,max:number){
  check(typeof value==="string"&&value.trim()===value&&value.length<=max)
  validateDraft(value)
  const s=value.normalize("NFKC")
  check(!/["|&;]|\b(?:node|python|bash|cmd|rm|sh|pwsh)\s+|[\w.][\w.]*\(|\.(?:exe|bat|cmd|sh|ps1|js|py)\b/iu.test(s))
  check(!/[<>{}\x00-\x1f\\/@\x60%=$]|\.{2}|[a-f0-9]{32}|\b(?:javascript|powershell|cmd\.exe|curl|wget|eval|function|file:|data:|ssh|https?)\b|(?:^|\s)(?:[a-z]:|~)/iu.test(s))
  return value
}
function names(value:unknown){
  check(Array.isArray(value)&&value.length<=8&&new Set(value).size===value.length)
  return value.map(name=>line(name,48))
}
export function prepareExample(value:unknown){
  check(value&&typeof value==="object"&&Object.keys(value).sort().join(",")==="checks,steps,verify")
  const {steps,checks,verify}=value as Teaching
  check(Array.isArray(steps)&&steps.length>0&&steps.length<=8&&typeof verify==="boolean"&&
    Array.isArray(checks)&&checks.length===teachingChecks.length)
  const content=[...steps.map(step=>{
    check(step&&Object.keys(step).sort().join(",")==="kind,receipt,slot"&&
      (step.kind==="inspect"||step.kind==="count"))
    return tr("lh."+step.kind)+" · "+line(step.slot,40)
  }),...teachingChecks.map((key,i)=>tr("lh."+key)+" · "+(!verify&&checks[i]===""?"—":line(checks[i],64)))].join("\n")
  check(content.length<=512)
  validateDraft(content)
  return {steps,content,verify}
}
// No task APIs: the only sample input is a synthetic two-deliverable checklist.
export function runExample(steps:Teaching["steps"]){
  const sample={title:"Example",deliverables:["a","b"]}
  return steps.map(s=>s.slot+" · "+(s.kind==="inspect"?sample.title:sample.deliverables.length)).join("\n")
}
export function validateTemplate(value:unknown):Template{
  check(value&&typeof value==="object"&&!Array.isArray(value)&&
    Object.keys(value).sort().join(",")==="deliverable,format,inputs,limits,methods,role,tools")
  const {format,role,deliverable,limits,inputs,methods,tools}=value as Template
  check(format==="centaurus.role.v1")
  const data={format,role:line(role,96),deliverable:line(deliverable,96),limits:line(limits,96),
    inputs:line(inputs,96),methods:names(methods),tools:names(tools)} as const
  check(JSON.stringify(data).length<=512)
  return data
}
type Prompt=(path:string,body:string)=>Promise<boolean>
export async function exchangeTemplate(path:string,exporting:boolean,value:unknown,prompt:Prompt,current:()=>boolean){
  check(current()&&safeName(basename(path))&&path.toLowerCase().endsWith(".json"))
  const parent=await identity(dirname(path),true)
  const raw=exporting?undefined:await bounded(path,8192)
  const template=validateTemplate(raw?manifest(raw):value)
  const content=JSON.stringify(template,null,2)+"\n"
  check(current())
  if(!await prompt(path,content))return
  check((await identity(dirname(path),true)).key===parent.key&&current())
  if(raw){
    check((await bounded(path,8192)).equals(raw)&&current())
  }else{
    // The save picker cannot authorize overwriting the original or another
    // file occupying the destination between the preview and the commit.
    await writeFile(path,content,{mode:0o600,flag:"wx",flush:true})
    check((await bounded(path,8192)).equals(Buffer.from(content))&&current())
  }
  return template
}
