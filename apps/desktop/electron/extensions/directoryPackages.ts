import {createHash} from "node:crypto"
import type {Resource,BundleRow} from "../../shared/desktop"
import type {Category,ResourceRow,Source} from "../../shared/directory"
import {manifest,secret} from "./portableScan"

export const hash=(value:unknown)=>createHash("sha256").update(JSON.stringify(value)).digest("hex")
export const sealed=(s:unknown)=>typeof s==="string"&&/^[a-f0-9]{64}$/.test(s)
export function check(value:unknown,code="ERR_INVALID_REQUEST"):asserts value {
  if(!value)throw Error(code)
}
type Location={source:string;label:string;origin:Source}
export type Candidate=Omit<ResourceRow,"ref"|"access"|"blocked"|"replace"|"revision"> & {
  slot:string;key:string;source:string;parent?:string;body:string
}
type Package={folder:string;kind:Category;hash:string;entries:Record<string,string>}
export type Scan={identity:string;packages:Package[];issues:string[]}

function slug(value:unknown){
  check(typeof value==="string"&&/^[a-z0-9][a-z0-9._+-]{0,79}$/i.test(value)&&!value.includes("..")&&!secret.test(value))
  return value.toLowerCase()
}
function label(value:unknown){
  check(typeof value==="string"&&value.length>0&&value.length<=96&&value.trim()===value&&
    !/[\p{Cc}\p{Cf}<>/\\:]/u.test(value)&&!secret.test(value))
  return value
}
function version(value:unknown){
  check(typeof value==="string"&&/^[a-z0-9][a-z0-9._+-]{0,63}$/i.test(value)&&!secret.test(value))
  return value
}
function text(value:string){
  check(typeof value==="string"&&!!value.trim()&&Buffer.byteLength(value)<=65536&&!secret.test(value)&&
    !/[\0\u202a-\u202e\u2066-\u2069]|(?<![a-z0-9_+-])[a-z]:[\\/]|\\\\[^\\]+\\|\/(?:home|Users|etc|root|private|var)\//i.test(value))
  return value.trim()
}
function requirements(value:unknown):string[]{
  if(value===undefined)return []
  check(Array.isArray(value)&&value.length<=12)
  return value.map(slug)
}
function resource(location:Location,kind:Category,id:string,name:string,release:string,digest:string,
  body:string,needs:string[],parent?:Candidate):Candidate {
  // Selection is by explicit identity and provider, never translated display
  // name, folder order, or the first match from another project.
  const slot=hash([kind,parent?.slot,id])
  const key=hash([location.source,slot,parent?.key,release])
  return {...location,kind,slot,key,slug:id,name,version:release,digest,body,requirements:needs,
    ...parent?{parent:parent.key,provider:parent.name+" · "+parent.version}:{}}
}
function method(raw:string,folder:string){
  const body=text(raw).replace(/\r\n/g,"\n")
  const data=new Map<string,string>()
  if(body.startsWith("---\n")){
    const end=body.indexOf("\n---",4)
    check(end>0&&end<=8192&&body.slice(end+4).trim())
    for(const line of body.slice(4,end).split("\n")){
      const match=/^(name|version|description):\s*(.*)$/.exec(line)
      if(!match)continue
      check(!data.has(match[1]))
      data.set(match[1],match[2].replace(/^(['"])(.*)\1$/,"$2"))
    }
  }
  return {body,name:label(data.get("name")||folder),release:data.get("version")}
}

export function decode(pack:Package,location:Location):Candidate[]{
  const {kind,entries,hash:digest}=pack
  check(sealed(digest))
  const folder=slug(pack.folder)
  const file=(path:string)=>{
    check(Object.hasOwn(entries,path))
    return text(entries[path])
  }
  const skill=(path:string,id:string,parent?:Candidate)=>{
    const value=method(file(path),id)
    return resource(location,"skills",id,value.name,value.release!==undefined?version(value.release):
      parent?.version??digest.slice(0,12),digest,value.body,[],parent)
  }
  const tool=(path:string,id:string,parent?:Candidate)=>{
    const data=manifest(Buffer.from(file(path)))
    const key=slug(data.id??id)
    check(!parent||key===id)
    const needs=[...requirements(data.permissions),...requirements(data.dependencies)]
    const effects=requirements(data.effects)
    needs.push(...effects)
    if(data.implementation!==undefined){
      check(typeof data.implementation==="string"&&data.implementation.split("/").every((s:string)=>!!slug(s)))
    }
    return {...resource(location,"tools",key,label(data.name??key),version(data.version??parent?.version),
      digest,text(data.description??data.name??key),needs,parent),effects}
  }
  if(kind==="skills")return [skill("SKILL.md",folder)]
  if(kind==="tools")return [tool("tool.json",folder)]
  check(kind==="plugins")
  const data=manifest(Buffer.from(file("plugin.json")))
  const id=slug(data.id??data.name??folder)
  check(!["asset-inspector","poster"].includes(id))
  const parent=resource(location,kind,id,label(data.name??id),version(data.version),digest,
    text(data.description??data.name??id),[...requirements(data.permissions),...requirements(data.dependencies)])
  const result=[parent]
  const nested=data.contributes
  if(nested!==undefined)check(nested&&typeof nested==="object"&&!Array.isArray(nested))
  const seen=new Set<string>()
  for(const category of ["skills","tools"] as const){
    check(!(nested?.[category]!==undefined&&data[category]!==undefined))
    const list=nested?.[category]??data[category]??[]
    check(Array.isArray(list)&&list.length<=24)
    const entry=category==="skills"?"SKILL.md":"tool.json"
    for(const item of list){
      const raw=typeof item==="string"?item:item?.path
      check(typeof raw==="string")
      const parts=raw.split("/")
      check(parts[0]===category&&(parts.length===2||parts.length===3&&parts[2]===entry))
      const key=slug(parts[1]),path=category+"/"+parts[1]+"/"+entry
      check(!seen.has(path.toLowerCase())&&(item.id===undefined||slug(item.id)===key))
      seen.add(path.toLowerCase())
      result.push(category==="skills"?skill(path,key,parent):tool(path,key,parent))
    }
  }
  return result
}

// Portable bundles are immutable personal-library versions. Board-specific
// enabled and revision are never part of the project identity or its rights.
export type Legacy=Pick<BundleRow,"slug"|"version"|"origin"|"digest"|"connections">&{files:Resource[]}
export function portable(row:Legacy,location:Location):Candidate[]{
  const id=slug(row.slug),release=version(row.version)
  check(sealed(row.digest))
  const standalone=row.origin==="skill"
  const files=row.files
  check(files.every(f=>f.kind==="skill")&&(!standalone||files.length===1))
  const parent=resource(location,standalone?"skills":"plugins",id,id,release,row.digest,
    standalone?text(files[0].body):id+" · "+files.length+" 份技能说明",
    row.connections?["连接未授权"]:[])
  if(standalone)return [parent]
  const seen=new Set<string>()
  return [parent,...files.map(f=>{
    const folder=f.path.split("/").at(-2)??id
    const key=slug(folder)
    check(!seen.has(key))
    seen.add(key)
    const body=method(f.body,folder)
    return resource(location,"skills",key,body.name,release,row.digest,body.body,[],parent)
  })]
}
