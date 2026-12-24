// A window-local projection of visible metadata. Callers keep the original
// reference for navigation. No body, absolute filesystem path or IPC query.
export const categories={
  task:"任务",plan:"计划",space:"项目",source:"输入文件",output:"成果",
  board:"画布",asset:"资料",atom:"知识",code:"源码",inbox:"收件箱",
} as const
export type Category=keyof typeof categories
export type Entry<T>={
  key:string; kind:Category; name:string; location:string; info?:string; target:T
}
const files=new Set<Category>(["source","output","asset","code","inbox"])
const normalize=(text:string)=>text.normalize("NFKC").replaceAll("\\","/").toLowerCase()
const leaf=(name:string)=>name.slice(name.lastIndexOf("/")+1)

export function buildIndex<T>(entries:Entry<T>[]){
  return entries.map(entry=>{
    const title=normalize(entry.name)
    const file=files.has(entry.kind)
    const name=file?leaf(title):title
    const dot=name.lastIndexOf(".")
    const ext=file&&dot>0?name.slice(dot+1):""
    const path=normalize(entry.location)+(entry.location?"/":"")+title
    const kind=entry.kind
    const types=[kind,categories[kind],...(file?["file","文件"]:[])]
    const tags=normalize(entry.info??"")
    return {entry,name,path,types,tags,file,ext}
  })
}

type Item<T>=ReturnType<typeof buildIndex<T>>[number]

// Match a complete name or relative path. The last star is the only saved
// backtracking point, so even adversarial user text is never a RegExp.
function wildcard(mask:string){
  const pattern=Array.from(mask)
  return (text:string)=>{
    const chars=Array.from(text)
    let i=0,j=0,star=-1,retry=0
    while(i<chars.length){
      if(pattern[j]==="*"){star=j++;retry=i}
      else if(pattern[j]==="?"||pattern[j]===chars[i]){j++;i++}
      else if(star!==-1){j=star+1;i=++retry}
      else return false
    }
    while(pattern[j]==="*")j++
    return j===pattern.length
  }
}

function terms(input:string){
  const tokens=normalize(input).match(/(?:[^\s"]+|"[^"]*"?)+/gu)??[]
  return tokens.flatMap(raw=>{
    const exclude=raw.length>1&&(raw[0]==="!"||raw[0]==="-")
    const token=exclude?raw.slice(1):raw
    const prefix=/^(ext|path|type|name):/.exec(token)?.[0]??""
    const text=token.slice(prefix.length).replaceAll('"',"")
    if(!text)return []
    const choices=text.split(/[;,|]/u).map(s=>s.replace(/^\*?\./,"")).filter(Boolean)
    const match=/[*?]/.test(text)?wildcard(text):undefined
    function score(item:Item<unknown>){
      if(prefix==="ext:")return item.file&&choices.includes(item.ext)?0:-1
      if(prefix==="type:")return choices.some(c=>item.types.includes(c))?0:-1
      const path=prefix==="path:"||text.includes("/")
      if(match)return match(path?item.path:item.name)?1:-1
      if(prefix!=="path:"){
        if(item.name===text)return 0
        if(item.name.startsWith(text))return 1
        if(item.name.includes(text))return 2
        if(prefix==="name:")return -1
      }
      if(item.path.includes(text))return 3
      return !path&&item.tags.includes(text)?4:-1
    }
    return [{exclude,score}]
  })
}

export function searchIndex<T>(index:Item<T>[],input:string){
  const query=terms(input)
  const ranks=new Map<number,Entry<T>[]>()
  const totals=new Map<Category,number>()
  outer:for(const item of index){
    let rank=0
    for(const term of query){
      const score=term.score(item)
      if(term.exclude?score>=0:score<0)continue outer
      if(!term.exclude)rank+=score
    }
    const bucket=ranks.get(rank)
    if(bucket)bucket.push(item.entry)
    else ranks.set(rank,[item.entry])
    totals.set(item.entry.kind,(totals.get(item.entry.kind)??0)+1)
  }
  const rows=[...ranks.keys()].sort((a,b)=>a-b).flatMap(k=>ranks.get(k)!)
  return {rows,totals}
}
