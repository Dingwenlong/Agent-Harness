import {DatabaseSync} from "node:sqlite"
import {join} from "node:path"
import {lstatSync} from "node:fs"
import type {Access,Category,DirectoryPage} from "../../shared/directory"
import {type Candidate,check,hash} from "./directoryPackages"
import type {PackageKind} from "../../shared/directory"
import {text} from "../../shared/uiLocale"

export type Layout={revision:number;cards:{key:string;digest:string;grant:number}[];folded:PackageKind[]}

export type Root={source:string;path:string;identity:string;label:string}
export type Grant={slot:string;key:string;source:string;kind:Category;parent:string|null;digest:string;access:Access;revision:number;stale:number}
export type Entry={value:Candidate;blocked?:string;active?:Grant;replace?:boolean}
const schema=`
  PRAGMA trusted_schema=OFF;
  PRAGMA busy_timeout=2000;
  CREATE TABLE IF NOT EXISTS directory(scope TEXT PRIMARY KEY, discover INTEGER NOT NULL) STRICT;
  CREATE TABLE IF NOT EXISTS package_drafts(scope TEXT,id TEXT,kind TEXT,slug TEXT,version TEXT,content TEXT,
    PRIMARY KEY(scope,id)) STRICT;
  CREATE TABLE IF NOT EXISTS board_links(scope TEXT,library TEXT,board INTEGER,revision INTEGER,layout TEXT,
    PRIMARY KEY(scope,library,board)) STRICT;
  CREATE TABLE IF NOT EXISTS roots(scope TEXT,source TEXT,path TEXT,identity TEXT,label TEXT,
    PRIMARY KEY(scope,source), UNIQUE(scope,identity)) STRICT;
  CREATE TABLE IF NOT EXISTS versions(scope TEXT,key TEXT,digest TEXT,PRIMARY KEY(scope,key)) STRICT;
  CREATE TABLE IF NOT EXISTS snapshots(scope TEXT,key TEXT,body TEXT,seal TEXT,PRIMARY KEY(scope,key)) STRICT;
  CREATE TABLE IF NOT EXISTS grants(scope TEXT,slot TEXT,key TEXT,source TEXT,kind TEXT,parent TEXT,
    digest TEXT,access TEXT,revision INTEGER,stale INTEGER,PRIMARY KEY(scope,slot)) STRICT;
  CREATE TABLE IF NOT EXISTS decisions(scope TEXT,revision INTEGER,at INTEGER,action TEXT,kind TEXT,
    key TEXT,digest TEXT,PRIMARY KEY(scope,revision)) STRICT;
  CREATE TRIGGER IF NOT EXISTS decisions_keep BEFORE DELETE ON decisions
    BEGIN SELECT RAISE(ABORT,'audit'); END;
  CREATE TRIGGER IF NOT EXISTS decisions_fixed BEFORE UPDATE ON decisions
    BEGIN SELECT RAISE(ABORT,'audit'); END;
  CREATE TRIGGER IF NOT EXISTS versions_fixed BEFORE UPDATE ON versions
    BEGIN SELECT RAISE(ABORT,'version'); END;
  CREATE TRIGGER IF NOT EXISTS snapshots_fixed BEFORE UPDATE ON snapshots
    BEGIN SELECT RAISE(ABORT,'snapshot'); END;
`

// All calls are synchronous and local. Never hold the SQLite write lock
// across discovery, a native dialog, IPC or a task profile operation.
export function transaction<T>(dir:string,tag:string,space:string,fn:(db:Registry)=>T){
  const path=join(dir,"extension-directory.sqlite3")
  const parent=lstatSync(dir)
  check(parent.isDirectory()&&!parent.isSymbolicLink())
  for(const suffix of ["","-journal","-wal","-shm"]){
    const info=lstatSync(path+suffix,{throwIfNoEntry:false})
    check(!info||info.isFile()&&!info.isSymbolicLink()&&info.nlink===1)
  }
  const db=new DatabaseSync(path)
  try{
    db.exec("PRAGMA trusted_schema=OFF; PRAGMA busy_timeout=2000; BEGIN IMMEDIATE")
    // Only negotiated legacy stores can create a directory. Refuse a
    // replaced or migrated file before even attempting legacy DDL.
    check(db.prepare("PRAGMA application_id").get()?.application_id===0&&
      db.prepare("PRAGMA user_version").get()?.user_version===0,"ERR_SCOPE_INVALID")
    db.exec(schema)
    const result=fn(new Registry(db,hash([tag,space])))
    db.exec("COMMIT")
    return result
  }catch(error){
    if(db.isTransaction)db.exec("ROLLBACK")
    throw error
  }finally{db.close()}
}

export class Registry {
  constructor(private db:DatabaseSync,private scope:string){}
  drafts(){
    return this.db.prepare("SELECT id,kind,slug,version FROM package_drafts WHERE scope=? ORDER BY rowid DESC")
      .all(this.scope) as NonNullable<DirectoryPage["drafts"]>
  }
  draft(id:string){
    const data=this.db.prepare("SELECT content FROM package_drafts WHERE scope=? AND id=?").get(this.scope,id)
    check(typeof data?.content==="string","ERR_APPROVAL_STALE")
    return data.content
  }
  retain(id:string,kind:PackageKind,slug:string,version:string,content:string){
    check(this.drafts().length<32,"ERR_PACKAGE_LIMIT")
    this.db.prepare("INSERT INTO package_drafts VALUES(?,?,?,?,?,?)").run(this.scope,id,kind,slug,version,content)
  }
  discard(id:string){
    check(this.db.prepare("DELETE FROM package_drafts WHERE scope=? AND id=?").run(this.scope,id).changes===1,"ERR_APPROVAL_STALE")
  }
  layout(library:string,board:number):Layout{
    const row=this.db.prepare("SELECT revision,layout FROM board_links WHERE scope=? AND library=? AND board=?")
      .get(this.scope,library,board)
    if(!row)return {revision:0,cards:[],folded:[]}
    const {cards,folded}=JSON.parse(String(row.layout))
    check(Array.isArray(cards)&&cards.length<=64&&Array.isArray(folded))
    return {revision:Number(row.revision),cards,folded}
  }
  saveLayout(library:string,board:number,{cards,folded,revision}:Layout){
    check(cards.length<=64&&revision===this.layout(library,board).revision,"ERR_REVISION_CONFLICT")
    this.db.prepare("INSERT OR REPLACE INTO board_links VALUES(?,?,?,?,?)")
      .run(this.scope,library,board,revision+1,JSON.stringify({cards,folded}))
  }
  forgetBoard(library:string,board:number){
    this.db.prepare("DELETE FROM board_links WHERE scope=? AND library=? AND board=?").run(this.scope,library,board)
  }
  state(){
    const s=this.scope
    const roots=this.db.prepare("SELECT source,path,identity,label FROM roots WHERE scope=? ORDER BY source").all(s) as Root[]
    const revision=Number(this.db.prepare("SELECT max(revision) AS n FROM decisions WHERE scope=?").get(s)?.n??0)
    const discover=this.db.prepare("SELECT discover FROM directory WHERE scope=?").get(s)?.discover!==0
    return {roots,discover,revision}
  }
  history(){
    return this.db.prepare("SELECT revision,at,action,kind,digest FROM decisions WHERE scope=? ORDER BY revision DESC LIMIT 30")
      .all(this.scope) as DirectoryPage["log"]
  }
  private record(action:string,kind:Category|"directory"|"root",key:string,digest:string){
    const revision=Number(this.db.prepare("SELECT coalesce(max(revision),0)+1 AS n FROM decisions WHERE scope=?").get(this.scope)?.n)
    this.db.prepare("INSERT INTO decisions VALUES(?,?,?,?,?,?,?)").run(this.scope,revision,Date.now(),action,kind,key,digest)
    return revision
  }
  private grants(){
    return this.db.prepare("SELECT * FROM grants WHERE scope=?").all(this.scope) as Grant[]
  }
  private drop(g:Grant,reason:string){
    this.db.prepare("DELETE FROM grants WHERE scope=? AND slot=?").run(this.scope,g.slot)
    this.record(reason,g.kind,g.key,g.digest)
  }
  bind(root:Root){
    const {roots,discover}=this.state()
    check(discover&&roots.length<8&&!roots.some(r=>r.identity===root.identity),"ERR_DIRECTORY_ROOT")
    this.db.prepare("INSERT INTO roots VALUES(?,?,?,?,?)").run(this.scope,root.source,root.path,root.identity,root.label)
    this.record("授权发现","root",root.source,hash(root.identity))
  }
  remove(source:string){
    const root=this.state().roots.find(r=>r.source===source)
    check(root,"ERR_APPROVAL_STALE")
    for(const g of this.grants())if(g.source===source)this.drop(g,"随来源撤销")
    this.db.prepare("DELETE FROM roots WHERE scope=? AND source=?").run(this.scope,source)
    this.record("撤销发现","root",source,hash(root.identity))
  }
  switch(on:boolean){
    check(this.state().discover!==on,"ERR_APPROVAL_STALE")
    this.db.prepare("INSERT OR REPLACE INTO directory VALUES(?,?)").run(this.scope,Number(on))
    this.record(on?"恢复发现":"关闭发现","directory","","")
    if(!on)for(const g of this.grants())this.suspend(g)
  }
  private suspend(g:Grant){
    if(g.stale)return
    this.db.prepare("UPDATE grants SET stale=1 WHERE scope=? AND slot=?").run(this.scope,g.slot)
    this.record("来源待复核",g.kind,g.key,g.digest)
    g.stale=1
  }
  disable(key:string){
    const grants=this.grants()
    const bound=grants.find(g=>g.key===key)
    check(bound,"ERR_APPROVAL_STALE")
    for(const g of grants)if(g.parent===key)this.drop(g,"随插件停用")
    this.drop(bound,"项目停用")
  }
  inspect(items:Candidate[]){
    const grants=this.grants(),seen=new Map<string,Candidate>(),conflicts=new Set<string>()
    for(const value of items){
      const prev=seen.get(value.key)
      if(prev&&prev.digest!==value.digest)conflicts.add(value.key)
      else seen.set(value.key,value)
    }
    const lookup=this.db.prepare("SELECT digest FROM versions WHERE scope=? AND key=?")
    const add=this.db.prepare("INSERT INTO versions VALUES(?,?,?)")
    // A rebuilt index can restore candidates, never an effective grant.
    for(const g of grants)if(lookup.get(this.scope,g.key)?.digest!==g.digest)this.suspend(g)
    for(const [key,value] of seen){
      if(conflicts.has(key))continue
      const old=lookup.get(this.scope,key)
      if(!old)add.run(this.scope,key,value.digest)
      else if(old.digest!==value.digest)conflicts.add(key)
    }
    const usable=(g:Grant)=>!conflicts.has(g.key)&&seen.get(g.key)?.digest===g.digest
    const provider=(key:string)=>grants.some(g=>g.key===key&&!g.stale&&usable(g)&&g.kind==="plugins")
    for(const g of grants)if(!usable(g)||g.parent&&!provider(g.parent))this.suspend(g)
    return {...projection(seen,grants,conflicts),...this.state(),log:this.history(),drafts:this.drafts()}
  }
  enable(entry:Entry,access:Access){
    check(!entry.blocked&&this.state().discover,"ERR_APPROVAL_STALE")
    const v=entry.value,s=this.scope
    const prior=this.grants().find(g=>g.slot===v.slot)
    if(prior?.key===v.key&&!prior.stale&&prior.access===access)return
    if(prior&&prior.key!==v.key)this.disable(prior.key)
    if(access==="read"){
      const seal=hash([v.digest,v.body])
      this.db.prepare("INSERT OR IGNORE INTO snapshots VALUES(?,?,?,?)").run(s,v.key,v.body,seal)
      this.snapshot(v)
    }
    const revision=this.record(access==="read"?"允许本机阅读":"仅登记版本",v.kind,v.key,v.digest)
    this.db.prepare("INSERT OR REPLACE INTO grants VALUES(?,?,?,?,?,?,?,?,?,0)")
      .run(s,v.slot,v.key,v.source,v.kind,v.parent??null,v.digest,access,revision)
  }
  snapshot(v:Candidate){
    const snap=this.db.prepare("SELECT body,seal FROM snapshots WHERE scope=? AND key=?").get(this.scope,v.key)
    check(snap&&typeof snap.body==="string"&&snap.seal===hash([v.digest,snap.body])&&snap.body===v.body,"ERR_APPROVAL_STALE")
    return snap.body
  }
}

export function projection(seen:Map<string,Candidate>,grants:Grant[],conflicts:Set<string>,requireParentRead=false){
  const active=new Map(grants.filter(g=>!g.stale).map(g=>[g.key,g]))
  const occupied=new Set(grants.map(g=>g.slot))
  const entries:Entry[]=[]
  for(const value of seen.values()){
    const provider=value.parent&&active.get(value.parent)
    const grant=active.get(value.key)
    const blocked=conflicts.has(value.key)?"同一版本内容冲突，请发布新版本":
      value.parent&&(!provider||provider.kind!=="plugins"||provider.source!==value.source)?"请先启用提供此项的插件":
      requireParentRead&&provider&&provider.access!=="read"?text("dir.parentRead"):undefined
    entries.push({value,blocked,active:grant,replace:occupied.has(value.slot)&&!grant})
  }
  return {entries,lost:grants.filter(g=>g.stale)}
}
