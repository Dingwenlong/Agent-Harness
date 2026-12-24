import {DatabaseSync} from "node:sqlite"
import {join} from "node:path"
import {lstatSync} from "node:fs"
import type {Anchor,Excerpt,PrivateMark,SelectionRequest,TextRange} from "../../shared/conversation"
import type {SessionKey,SessionTurn} from "../../shared/projectTasks"

type Send=<T>(cmd:unknown)=>Promise<T>
type Scoped=SessionKey & {tag:string;current:()=>boolean}
type Native={digest:string;text:string;title:string;bound:boolean}
type MarkRow=Anchor & {checked:number;revision:number}
const valid=(s:unknown)=>typeof s==="string"&&/^[0-9a-f]{32}$/.test(s)
const sealed=(s:unknown)=>typeof s==="string"&&/^[0-9a-f]{64}$/.test(s)
const number=(n:number)=>Number.isSafeInteger(n)&&n>0
const exact=(obj:object,fields:string[])=>!!obj&&typeof obj==="object"&&!Array.isArray(obj)&&
  Object.keys(obj).length===fields.length&&fields.every(key=>Object.hasOwn(obj,key))
function check(test:unknown,code="ERR_SCOPE_INVALID"):asserts test{
  if(!test)throw Error(code)
}
function range(input:TextRange|Anchor,requireDigest=false):TextRange|Anchor {
  const fields=["session","position","version","role","start","end"]
  check(input&&typeof input==="object")
  const hasDigest="digest" in input
  check(exact(input,hasDigest?[...fields,"digest"]:fields)&&(!requireDigest||hasDigest))
  const {session,position,version,role,start,end}=input
  check(valid(session)&&number(position)&&number(version)&&(role==="user"||role==="assistant")&&
    number(start+1)&&number(end)&&end>start&&end-start<=4096)
  if(hasDigest)check(sealed(input.digest))
  return {session,position,version,role,start,end,...hasDigest?{digest:input.digest}:{}}
}

// The private index lives alongside the owner-bound store. Never persist
// the resolved text, source labels, model inputs, attachments or decisions.
export function privateMarks(dir:string,send:Send){
  const path=join(dir,"conversation-private.sqlite3")
  function local<T>(fn:(db:DatabaseSync)=>T){
    const parent=lstatSync(dir)
    check(parent.isDirectory()&&!parent.isSymbolicLink())
    for(const suffix of ["","-journal","-wal","-shm"]){
      const info=lstatSync(path+suffix,{throwIfNoEntry:false})
      check(!info||info.isFile()&&!info.isSymbolicLink()&&info.nlink===1)
    }
    const db=new DatabaseSync(path)
    try{
      db.exec(`PRAGMA busy_timeout=2000;
        PRAGMA trusted_schema=OFF;
        CREATE TABLE IF NOT EXISTS marks(
          tag TEXT,space TEXT,session TEXT,position INTEGER,version INTEGER,role TEXT,
          start INTEGER,end INTEGER,digest TEXT,checked INTEGER DEFAULT 0,revision INTEGER DEFAULT 1,
          PRIMARY KEY(tag,space,digest)
        ) STRICT;
        CREATE TABLE IF NOT EXISTS times(
          tag TEXT,space TEXT,session TEXT,position INTEGER,version INTEGER,time INTEGER,
          PRIMARY KEY(tag,space,session,position,version)
        ) STRICT;`)
      return fn(db)
    }finally{db.close()}
  }
  function stamp(tag:string,space:string,id:string,turn:SessionTurn,time:number){
    check(sealed(tag)&&valid(space)&&valid(id)&&number(turn.position)&&number(turn.version))
    local(db=>db.prepare("INSERT OR IGNORE INTO times VALUES(?,?,?,?,?,?)")
      .run(tag,space,id,turn.position,turn.version,time))
  }
  async function resolve(scope:Scoped,refs:(TextRange|Anchor)[]):Promise<(Excerpt|null)[]>{
    const {tag,space,id:session,current}=scope
    check(sealed(tag)&&current()&&valid(space)&&valid(session)&&Array.isArray(refs)&&refs.length<=16)
    const ranges=refs.map(r=>range(r))
    const response=await send<(Native|null)[]>({op:"session.excerpts",space,session,ranges})
    check(current()&&Array.isArray(response)&&response.length===ranges.length)
    if(!response.length)return []
    return local(db=>{
      const at=db.prepare("SELECT time FROM times WHERE tag=? AND space=? AND session=? AND position=? AND version=?")
      return response.map((item,i)=>{
        if(!item)return null
        const {text,digest,title,bound}=item,ref=ranges[i]
        check(sealed(digest)&&(!("digest" in ref)||digest===ref.digest)&&typeof title==="string"&&
          typeof text==="string"&&text.length===ref.end-ref.start&&typeof bound==="boolean")
        const time=at.get(tag,space,ref.session,ref.position,ref.version)?.time
        return {ref:{...ref,digest},text,title,bound,...typeof time==="number"?{time}:{}}
      })
    })
  }
  async function marks(scope:Scoped,input:Exclude<SelectionRequest,{action:"resolve"}>):Promise<PrivateMark[]>{
    const {tag,space,id,current}=scope
    const {action}=input
    const fields=["space","id","action"]
    if(action!=="list"){
      check(["add","check","remove"].includes(action)&&exact(input,[...fields,"ref",
        ...action==="add"?[]:["revision"],...action==="check"?["checked"]:[]]))
      const ref=range(input.ref,true) as Anchor
      // A stale source can still be removed from this owner's private index.
      const [item]=await resolve(scope,action==="remove"?[]:[ref])
      check(current()&&(action==="remove"||item),"ERR_EXCERPT_STALE")
      local(db=>{
        if(action==="add"){
          check(ref.session===id)
          db.prepare("INSERT OR IGNORE INTO marks(tag,space,session,position,version,role,start,end,digest) VALUES(?,?,?,?,?,?,?,?,?)")
            .run(tag,space,id,ref.position,ref.version,ref.role,ref.start,ref.end,ref.digest)
        }else{
          check(number(input.revision)&&(action!=="check"||typeof input.checked==="boolean"))
          const keys=[tag,space,ref.digest,input.revision]
          const result=action==="check"?
            db.prepare("UPDATE marks SET checked=?,revision=revision+1 WHERE tag=? AND space=? AND digest=? AND revision=?")
              .run(Number(input.checked),...keys):
            db.prepare("DELETE FROM marks WHERE tag=? AND space=? AND digest=? AND revision=?").run(...keys)
          check(result.changes===1,"ERR_REVISION_CONFLICT")
        }
      })
      return []
    }
    check(exact(input,[...fields,"project"])&&typeof input.project==="boolean")
    await resolve(scope,[])
    const rows=local(db=>db.prepare(`SELECT session,position,version,role,start,end,digest,checked,revision
      FROM marks WHERE tag=? AND space=? AND (? OR session=?) ORDER BY rowid DESC`)
      .all(tag,space,Number(input.project),id) as unknown as MarkRow[])
    const visible:PrivateMark[]=[]
    for(let start=0;start<rows.length;start+=16){
      const batch=rows.slice(start,start+16)
      const excerpts=await resolve(scope,batch.map(({checked,revision,...ref})=>range(ref,true)))
      excerpts.forEach((item,i)=>{
        if(item)visible.push({...item,checked:batch[i].checked===1,revision:batch[i].revision})
      })
    }
    check(current())
    return visible
  }
  return {resolve,marks,stamp}
}
