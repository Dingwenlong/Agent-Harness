import {randomBytes} from "node:crypto"
import type {Access,DirectoryPage,PackageKind} from "../../shared/directory"
import {type Candidate,check,sealed} from "./directoryPackages"
import {type Root,type Grant,type Layout,type Entry,type Registry,projection,transaction} from "./directoryStore"

// The authenticated main process supplies identifiers from discovery and
// native confirmation. None of these intents or paths are renderer IPC.
type Item=Pick<Candidate,"slot"|"key"|"source"|"kind"|"digest"|"slug"|"version">&{parent:string|null}
type State={roots:Root[];discover:boolean;revision:number;pending?:string}
type Inspection={grants:Grant[];conflicts:string[];log:DirectoryPage["log"];drafts:NonNullable<DirectoryPage["drafts"]>;revision:number}
type Read=
  |{action:"state"}
  |{action:"audit";revision:number}
  |{action:"reconcile";operation:string}
  |{action:"snapshot";revision:number;key:string;digest:string}
  |{action:"draft";revision:number;id:string}
  |{action:"layout";revision:number;library:string;board:number}
type Change=
  |({action:"bind"}&Root)
  |{action:"remove";source:string}
  |{action:"switch";on:boolean}
  |{action:"disable";key:string}
  |{action:"enable";item:Item&{body:string};access:Access}
  |{action:"retain";id:string;kind:PackageKind;slug:string;version:string;content:string}
  |{action:"discard";id:string}
  |{action:"saveLayout";library:string;board:number;layout:Layout}
  |{action:"board.begin"|"board.finish";library:string;board:number}
type Intent=Read|(({action:"inspect";items:Item[]}|Change)&{revision:number;operation:string})
type Send=<T>(input:unknown)=>Promise<T>
const operationKey=()=>randomBytes(16).toString("hex")
const stale="ERR_APPROVAL_STALE"
const item=({slot,key,source,kind,digest,slug,version,parent}:Candidate):Item=>
  ({slot,key,source,kind,digest,slug,version,parent:parent??null})

export type DirectoryMode="legacy"|"managed"|"maintenance"|"absent"
export function directoryMode(capabilities?:string[]):DirectoryMode|undefined{
  if(!capabilities?.includes("extension_directory_v1"))return
  const managed=capabilities.includes("directory_gateway_v1")
  const legacy=capabilities.includes("directory_legacy_v1")
  const maintenance=capabilities.includes("directory_maintenance_v1")
  const absent=capabilities.includes("directory_absent_v1")
  if([managed,legacy,maintenance,absent].filter(Boolean).length!==1||legacy&&capabilities.includes("learning_maintenance_v1"))return
  return managed?"managed":maintenance?"maintenance":absent?"absent":"legacy"
}

const revisionOK=(n:number)=>Number.isSafeInteger(n)&&n>=0
const operationOK=(s:string)=>typeof s==="string"&&/^[0-9a-f]{32}$/.test(s)
function validateGrant(g:Grant){
  check(sealed(g.key)&&sealed(g.digest)&&revisionOK(g.revision)&&g.revision>0&&
    ["plugins","tools","skills"].includes(g.kind)&&["index","read"].includes(g.access)&&
    (g.stale===0||g.stale===1),stale)
}

export function directoryGateway(mode:DirectoryMode,send:Send,dir:string,tag:string,space:string,current:()=>boolean){
  const maintenance=mode==="maintenance"
  const managed=mode==="managed"||maintenance
  const request=async<T>(input:Intent)=>{
    check(managed&&current(),stale)
    if(maintenance)check(["state","audit","reconcile","remove","disable","board.begin","board.finish"].includes(input.action)||
      input.action==="switch"&&!input.on,stale)
    const reply=await send<T>({op:"directory.gateway",space,input})
    check(current()&&reply,stale)
    return reply
  }
  const local=<T>(fn:(db:Registry)=>T,revision?:number)=>{
    check(mode==="legacy"&&current(),stale)
    return transaction(dir,tag,space,db=>{
      if(revision!==undefined)check(db.state().revision===revision,stale)
      return fn(db)
    })
  }
  const ack=async(input:Intent)=>check((await request<{ok:true}>(input)).ok===true,stale)
  const submit=(revision:number,change:Change,operation=operationKey())=>ack({...change,revision,operation})
  return {
    async state():Promise<State>{
      if(!managed)return local(db=>db.state())
      const s=await request<State>({action:"state"})
      check(Array.isArray(s.roots)&&s.roots.length<=8&&typeof s.discover==="boolean"&&revisionOK(s.revision)&&
        (s.pending===undefined||operationOK(s.pending)),stale)
      for(const r of s.roots)check((sealed(r.source)||operationOK(r.source))&&sealed(r.identity)&&
        typeof r.path==="string"&&typeof r.label==="string",stale)
      return s
    },
    reconcile:(operation:string)=>ack({action:"reconcile",operation}),
    async inspect(initial:State,items:Candidate[]){
      if(!managed)return local(db=>db.inspect(items),initial.revision)
      const seen=new Map(items.map(row=>[row.key,row]))
      const result=await request<Inspection>(maintenance?{action:"audit",revision:initial.revision}:{action:"inspect",items:items.map(item),
        revision:initial.revision,operation:operationKey()})
      const {grants,conflicts,revision,log,drafts}=result
      check(Array.isArray(grants)&&Array.isArray(conflicts)&&Array.isArray(log)&&Array.isArray(drafts)&&
        revisionOK(revision)&&revision>=initial.revision,stale)
      const invalid=new Set(conflicts)
      for(const g of grants){
        validateGrant(g)
        if(!maintenance&&!g.stale){
          const v=seen.get(g.key)
          check(v&&v.slot===g.slot&&v.kind===g.kind&&v.source===g.source&&(v.parent??null)===g.parent&&
            v.digest===g.digest&&!invalid.has(g.key),stale)
        }
      }
      if(maintenance){
        check(!items.length&&!conflicts.length&&!log.length&&!drafts.length&&revision===initial.revision,stale)
        // No package discovery, content, or activation references in maintenance.
        return {...initial,entries:[],lost:grants,log:[],drafts:[]}
      }
      return {...initial,...projection(seen,grants,invalid,true),revision,
        log:log.map(({at,action,kind,digest,revision})=>({at,action,kind,digest,revision})),
        drafts:drafts.map(({id,kind,slug,version})=>({id,kind,slug,version}))}
    },
    async change(revision:number,input:Extract<Change,{action:"bind"|"remove"|"switch"|"disable"}>){
      if(managed)return submit(revision,input)
      return local(db=>{
        switch(input.action){
          case "bind":return db.bind(input)
          case "remove":return db.remove(input.source)
          case "switch":return db.switch(input.on)
          case "disable":return db.disable(input.key)
        }
      },revision)
    },
    async enable(revision:number,entry:Entry,access:Access){
      if(!managed)return local(db=>db.enable(entry,access),revision)
      await submit(revision,{action:"enable",item:{...item(entry.value),body:entry.value.body},access})
    },
    async snapshot(revision:number,v:Candidate){
      if(!managed)return local(db=>db.snapshot(v),revision)
      const {body}=await request<{body:string}>({action:"snapshot",revision,key:v.key,digest:v.digest})
      check(body===v.body,stale)
      return body
    },
    async draft(revision:number,id:string){
      if(!managed)return local(db=>db.draft(id),revision)
      const {content}=await request<{content:string}>({action:"draft",revision,id})
      check(typeof content==="string",stale)
      return content
    },
    async discard(revision:number,id:string){
      if(!managed)return local(db=>db.discard(id),revision)
      await submit(revision,{action:"discard",id})
    },
    async retain(revision:number,id:string,kind:PackageKind,slug:string,version:string,content:string){
      if(!managed)return local(db=>db.retain(id,kind,slug,version,content),revision)
      await submit(revision,{action:"retain",id,kind,slug,version,content})
    },
    async layout(revision:number,library:string,board:number){
      if(!managed)return local(db=>db.layout(library,board),revision)
      const layout=await request<Layout>({action:"layout",revision,library,board})
      check(revisionOK(layout.revision)&&Array.isArray(layout.cards)&&layout.cards.length<=64&&Array.isArray(layout.folded),stale)
      return layout
    },
    async saveLayout(revision:number,library:string,board:number,layout:Layout){
      if(!managed)return local(db=>db.saveLayout(library,board,layout),revision)
      await submit(revision,{action:"saveLayout",library,board,layout})
    },
    async deleteBoard<T>(library:string,board:number,remove:()=>Promise<T>){
      if(!managed){
        check(mode==="legacy"&&current(),stale)
        const result=await remove()
        local(db=>db.forgetBoard(library,board))
        return result
      }
      const {revision,pending}=await this.state()
      check(!pending,stale)
      // A failed or ambiguous Studio operation leaves the old links quarantined.
      // Never clear on catch, reconnect or a matching numeric board ID.
      const operation=operationKey()
      await submit(revision,{action:"board.begin",library,board},operation)
      const result=await remove()
      await submit(revision,{action:"board.finish",library,board},operation)
      return result
    },
  }
}
export type DirectoryGateway=ReturnType<typeof directoryGateway>
