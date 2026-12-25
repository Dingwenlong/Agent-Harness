// No type in this interface can be used as a quote or send ticket.
export type HistoryQuery=
  | {mode:"search";query:string;cursor?:string}
  | {mode:"search";source_ref:string}
  | {mode:"previous";session:string}
  | {mode:"only_this";source_ref?:string}
export type HistoryItem={
  source_ref:string;position:number;version:number;role:"user"|"assistant"
  range:{start:number;end:number};text:string;local_only:true
  provenance:"verified"|"unverified";availability:"available";reason_code:"ok"|"source_unverified"
}
export type HistoryPage={
  items:HistoryItem[];cursor:string|null;local_only:true
  provenance:HistoryItem["provenance"]|"unknown";availability:"available"|"missing"|"stale"
  reason_code:HistoryItem["reason_code"]|"previous_missing"|"version_changed"
}
export type HistoryRead=(query:HistoryQuery)=>Promise<HistoryPage>

// Apply the same local-only projection on either side of a bridge.
function check(ok:unknown):asserts ok{if(!ok)throw Error("unavailable")}
const integer=(n:unknown)=>Number.isSafeInteger(n)&&Number(n)>0
const hex=(v:unknown,n:number)=>typeof v==="string"&&v.length===n&&/^[0-9a-f]+$/.test(v)
function item(row:any):HistoryItem{
  const {source_ref,position,version,role,range,text,local_only,provenance,availability,reason_code}=row
  check(hex(source_ref,64)&&integer(position)&&integer(version)&&(role==="user"||role==="assistant"))
  const {start,end}=range
  check(Number.isSafeInteger(start)&&start>=0&&integer(end)&&typeof text==="string"&&text.trim()&&
    text.length===end-start&&text.length<=4096&&local_only===true&&availability==="available")
  check(provenance==="verified"&&reason_code==="ok"&&role==="user"||
    provenance==="unverified"&&reason_code==="source_unverified")
  return {source_ref,position,version,role,range:{start,end},text,local_only,provenance,availability,reason_code}
}
export function historyPage(data:any):HistoryPage{
  const {items,cursor,local_only,provenance,availability,reason_code}=data
  check(local_only===true&&Array.isArray(items)&&items.length<=12&&(cursor===null||hex(cursor,64)))
  const rows:HistoryItem[]=items.map(item)
  if(availability==="available"){
    const unverified=rows.some(x=>x.provenance==="unverified")
    check(reason_code===(unverified?"source_unverified":"ok")&&
      provenance===(unverified?"unverified":rows.length?"verified":"unknown"))
  }else check(provenance==="unknown"&&!rows.length&&!cursor&&
    (availability==="missing"&&reason_code==="previous_missing"||availability==="stale"&&reason_code==="version_changed"))
  return {items:rows,cursor,local_only,provenance,availability,reason_code}
}
