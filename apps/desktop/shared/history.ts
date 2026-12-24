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
