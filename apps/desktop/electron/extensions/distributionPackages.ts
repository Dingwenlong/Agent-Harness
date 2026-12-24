import {createHash} from "node:crypto"
import {posix} from "node:path"
import type {Draft,Format,PackageKind} from "../../shared/directory"
import {check,decode} from "./directoryPackages"
import {manifest,secret} from "./portableScan"
import {safeName} from "../security/staticFiles"

export type Files=Record<string,string>
export type PackageData={files:Files;hash:string;identity:string;readonly:boolean}
const restricted="ERR_PACKAGE_PRIVATE",invalid="ERR_PACKAGE_FORMAT",missing="ERR_PACKAGE_MISSING"
export const validName=(s:unknown):s is string=>typeof s==="string"&&/^[a-z0-9][a-z0-9_.+-]{0,63}$/i.test(s)&&!s.includes("..")&&safeName(s)&&!secret.test(s)
const sha=(value:string)=>createHash("sha256").update(value).digest("hex")
const namespace={source:"local",label:"本机",origin:"personal" as const}
const script=(name:string)=>name.split("/").includes("scripts")
// Slash-separated words are common in Chinese. Ignore closing tags and
// delimited JS patterns only for path detection, never for credential checks.
const closingTag=/<\/[a-z][\w.:-]*\s*>/gi
const jsPattern=/\/(?![/*\s])(?:\\[^\r\n]|[^/\\\r\n])+\/[dgimsuvy]*(?=[ \t]*(?:[;,)\]}\x60]|$|\.(?:test|exec)\s*\())/gm
function maskPattern(literal:string,index:number,text:string){
  const before=text.slice(Math.max(0,index-64),index)
  const after=index+literal.length
  const inline=before.endsWith("\x60")&&text[after]==="\x60"&&/\/[dgimsuvy]+$/.test(literal)
  return inline||/(?:[=(,!\[]|=>|\breturn\b)[ \t]*$/.test(before)||/^\.(?:test|exec)\s*\(/.test(text.slice(after,after+32))?" ":literal
}
// Check known roots even next to Chinese prose or in ambiguous tokens like "=/tmp/".
const unixRoot=/(?<![a-z0-9_./-])\/(?:bin|dev|etc|home|media|mnt|opt|private|root|srv|tmp|users|usr|var|volumes)\//i
const unixPath=/(?:^|[^\p{L}\p{M}\p{N}_./-])\/(?=[\p{L}\p{N}_.~-])/mu
const privateField=/(?:项目(?:授权|许可|绑定)|私有输入|本机路径|审批记录|密钥|凭据)["']?\s*[:=]/
const watermark=/来源验收与策略摘要|仅供当前项目|仅限本机/
export function safeText(text:string){
  check(typeof text==="string"&&Buffer.byteLength(text)<=65536&&!!text.trim(),invalid)
  const normalized=text.normalize("NFKC")
  for(const value of [normalized,normalized.replace(/\\u([a-f\d]{4})|\\x([a-f\d]{2})/gi,(_,a,b)=>String.fromCharCode(parseInt(a||b,16)))
    .replace(/%([a-f\d]{2})/gi,(_,v)=>String.fromCharCode(parseInt(v,16)))]) {
    check(!secret.test(value)&&!/[^\S\r\n\t ]|[\p{Cf}\p{Cs}\x00-\x08\x0b\x0c\x0e-\x1f\x7f]/u.test(value),restricted)
    check(!unixRoot.test(value)&&!/(?<![a-z0-9_+-])[a-z]:[\\/]|\\\\|(?<!:)\/\/[\w.-]+\/|file:|(?:^|[\s("'=])(?:~|\.\.)[\\/]|%[a-z_]+%[\\/]|https?:\/\/[^/\s]*@/imu.test(value),restricted)
    check(!unixPath.test(value.replace(closingTag," ").replace(jsPattern,maskPattern)),restricted)
    check(!privateField.test(value)&&!watermark.test(value),restricted)
    check(!/(?:project[_ -]?(?:id|grant|permission|scope)|space[_ -]?id|private[_ -]?(?:input|key)|access[_ -]?token|client[_ -]?secret|api[_ -]?key|user[_ -]?data|approvals?|receipts?|session[_ -]?id|grants?|password|cookie|credentials?|authorization|bearer|token|secret|policy|binding)s?["']?\s*[:=]|(?:^|[?&])(?:key|sig|auth|token)=|(?:^|\W)AKIA[A-Z0-9]{16}\b/imu.test(value),restricted)
  }
}
function checkValues(value:unknown){
  if(typeof value==="string")safeText(value)
  if(value&&typeof value==="object")for(const [key,item] of Object.entries(value)){
    safeText(key+"=");checkValues(item)
  }
}
export function checkFiles(files:Files){
  const names=new Set<string>()
  let bytes=0
  for(const [path,body] of Object.entries(files)){
    const key=path.normalize("NFC").toLowerCase()
    check(path.length<=260&&path.split("/").every(s=>safeName(s)&&!s.startsWith("."))&&!names.has(key),invalid)
    names.add(key);bytes+=Buffer.byteLength(body)
    safeText(path);safeText(body)
    if(path.endsWith(".json"))checkValues(JSON.parse(body))
  }
  check(names.size&&names.size<=32&&bytes<=768*1024,"ERR_PACKAGE_LIMIT")
}
function fields(value:Record<string,unknown>,keys:string[]){
  check(Object.keys(value).every(k=>keys.includes(k)),invalid)
}
function parseSkill(raw:string,fallback:string){
  const text=raw.trim().replace(/\r\n/g,"\n")
  const front=/^---\n([\s\S]*?)\n---(?:\n|$)/.exec(text)
  check(!text.startsWith("---\n")||front,invalid)
  const meta=new Map<string,string>()
  if(front)for(const line of front[1].split("\n")){
    const m=/^(name|description|version):\s*(.+?)\s*$/.exec(line)
    check(m&&!meta.has(m[1]),invalid)
    let value=m[2].replace(/^'(.*)'$/,"$1")
    if(value.startsWith('"')){
      try{value=JSON.parse(value)}catch{throw Error(invalid)}
    }
    check(typeof value==="string"&&!/[\r\n]/.test(value),invalid)
    meta.set(m[1],value)
  }
  const name=meta.get("name")
  const slug=validName(name)?name.toLowerCase():fallback.toLowerCase()
  const body=text.slice(front?.[0].length??0).trim()
  check(!!body,invalid)
  return {slug,version:meta.get("version")??"1.0.0",body,description:meta.get("description")??name??slug}
}
function tool(raw:string){
  const data=manifest(Buffer.from(raw))
  fields(data,["name","description","id","version","permissions","dependencies","effects","implementation",
    "inputs","outputs","license","operation","interface","examples","requirements"])
  check(validName(data.id)&&validName(data.version),invalid)
  return data
}
export function unpack(files:Files,kind:PackageKind,folder:string,release?:string){
  checkFiles(files)
  let report="已核对静态内容。未安装、启用或运行。"
  if(kind==="skills"&&Object.hasOwn(files,"centaurus.json")){
    const extra=manifest(Buffer.from(files["centaurus.json"]))
    fields(extra,["format","digest","requirements"])
    check(extra.format==="centaurus.skill.v1"&&Object.keys(files).every(k=>k==="centaurus.json"||k.startsWith("skill/")),invalid)
    files=Object.fromEntries(Object.entries(files).filter(([p])=>p!=="centaurus.json").map(([p,b])=>[p.slice(6),b]))
    check(extra.digest===fingerprint(files)&&JSON.stringify(extra.requirements)===JSON.stringify(needs(files["SKILL.md"])),invalid)
    report="增强包摘要已核对。依赖需在接收项目重新匹配，未继承许可。"
  }
  const main=kind==="tools"?"tool.json":"SKILL.md"
  let raw=files[main]
  check(!!raw,invalid)
  if(kind==="tools"){
    const data=manifest(Buffer.from(raw))
    if(data.id===undefined||data.version===undefined&&release!==undefined){
      data.id??=folder
      data.version??=release
      raw=JSON.stringify(data,null,2)+"\n"
    }
  }
  const info=kind==="tools"?tool(raw):parseSkill(raw,folder)
  const slug="id" in info?info.id.toLowerCase():info.slug
  check(validName(slug)&&validName(info.version),invalid)
  const extra=Object.fromEntries(Object.entries(files).filter(([name])=>name!==main))
  check(Object.keys(extra).every(k=>/^(?:(?:references|assets|docs|examples|scripts|schemas)\/|LICENSE$|README\.md$|DEPENDENCIES\.md$)/.test(k)),invalid)
  const draft:Draft={kind,slug,version:info.version,body:raw}
  const standard=assemble(draft,extra,"standard")
  return {draft,extra,report:report+" "+standard.report}
}
function needs(body:string){
  return body.split(/\r?\n/).filter(line=>/^(?:必需|可选|依赖|运行环境|requires|dependencies)\s*[:：]/i.test(line)).map(x=>x.trim())
}
export function fingerprint(files:Files){
  return sha(JSON.stringify(Object.entries(files).sort(([a],[b])=>a<b?-1:a>b?1:0)))
}
export function assemble(draft:Draft,extra:Files,format:Format){
  const {kind,slug,version,body}=draft
  check(validName(slug)&&slug===slug.toLowerCase()&&validName(version),invalid)
  safeText(body)
  const files:Files={...extra}
  if(kind==="skills"){
    const info=parseSkill(body,slug)
    const description=info.description===info.slug?slug:info.description
    check(description.length<=240&&!/[\r\n]/.test(description),invalid)
    files["SKILL.md"]="---\nname: "+slug+"\ndescription: "+JSON.stringify(description)+"\nversion: "+version+"\n---\n"+info.body+"\n"
    for(const match of info.body.matchAll(/\]\(([^)\s]+)(?:\s+[^)]*)?\)|\b((?:references|scripts|assets|examples|docs)\/[\w.+/-]+)/g)){
      const link=match[1]??match[2]
      if(/^(?:https?:\/\/|#)/i.test(link))continue
      const path=link.split("#")[0]
      check(!path.includes("\\")&&!path.split("/").includes("..")&&Object.hasOwn(files,posix.normalize(path)),missing)
    }
  }else{
    check(format==="standard",invalid)
    const data=tool(body)
    check(data.id.toLowerCase()===slug&&data.version===version,invalid)
    if(data.implementation)check(Object.hasOwn(files,data.implementation),missing)
    files["tool.json"]=body
  }
  checkFiles(files)
  const item=decode({folder:slug,kind,entries:files,hash:fingerprint(files)},namespace)[0]
  const requirements=kind==="skills"?needs(files["SKILL.md"]):item.requirements
  const scripts=Object.keys(files).filter(script)
  const pure=kind==="skills"&&requirements.length===1&&/^(?:依赖|dependencies)\s*[:：]\s*(?:无|none)$/i.test(requirements[0])&&!scripts.length
  if(format==="standalone")check(pure&&!Object.keys(extra).some(p=>/DEPENDENCIES\.md$/i.test(p)),missing)
  const report=["静态说明可读，未验证执行环境。",requirements.length?"依赖与声明 · "+requirements.join("、"):"依赖未声明，需另行核对。",
    scripts.length?"含 "+scripts.length+" 个私有脚本，仅按文本保存，须确认可再分发。":""].filter(Boolean).join(" ")
  if(format==="enhanced"){
    const result:Files={"centaurus.json":JSON.stringify({format:"centaurus.skill.v1",digest:fingerprint(files),requirements},null,2)+"\n"}
    for(const [k,v] of Object.entries(files))result["skill/"+k]=v
    checkFiles(result)
    return {files:result,report}
  }
  return {files,report}
}

export function pluginDraft(source:Files,draft:Draft,skill:Files,version:string){
  checkFiles(source)
  check(draft.kind==="skills"&&validName(version)&&source["plugin.json"],invalid)
  const data=manifest(Buffer.from(source["plugin.json"]))
  fields(data,["id","version","name","description","skills","tools","contributes","dependencies","permissions","license"])
  const slug=String(data.id??data.name).toLowerCase()
  check(validName(slug)&&data.version!==version,invalid)
  const decodePlugin=(entries:Files)=>decode({folder:slug,kind:"plugins",entries,hash:fingerprint(entries)},namespace)
  decodePlugin(source)
  const path="skills/"+draft.slug
  check(!Object.keys(source).some(p=>p.toLowerCase().startsWith(path+"/")),"ERR_PACKAGE_EXISTS")
  const contributes=data.skills!==undefined?data:(data.contributes??={})
  if(data.contributes)fields(data.contributes,["skills","tools"])
  const previous=data.version
  data.version=version
  ;(contributes.skills??=[]).push(path)
  const files:Files={...source,"plugin.json":JSON.stringify(data,null,2)+"\n"}
  for(const [k,v] of Object.entries(skill)){
    const name=k==="centaurus.json"?"docs/"+draft.slug+"/centaurus.json":path+"/"+k.replace(/^skill\//,"")
    check(!Object.hasOwn(files,name),"ERR_PACKAGE_EXISTS")
    files[name]=v
  }
  checkFiles(files)
  decodePlugin(files)
  return {files,name:slug+"-"+version,change:"plugin.json · 版本 "+previous+" → "+version+"，新增贡献 "+path}
}
