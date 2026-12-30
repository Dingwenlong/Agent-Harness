export type Category="plugins"|"skills"|"tools"
export type Access="index"|"read"
export const categories={plugins:"插件",skills:"技能",tools:"小工具"}
export const rights={index:"仅登记版本",read:"本机阅读说明"}
export type Source="personal"|"project"|"portable"
export type PackageKind="skills"|"tools"
export type Draft={kind:PackageKind;slug:string;version:string;body:string;handle?:string}
export type Editor={draft:Draft;files:string[];report:string}
export type Destination="user"|"project"|"plugin"|"custom"
export type Format="standard"|"standalone"|"enhanced"
export type Transfer=
  |{action:"import";kind:PackageKind}
  |{action:"copy";ref:string}
  |{action:"resume"|"discard";id:string}
  |{action:"retain";draft:Draft}
  |{action:"save";draft:Draft;to:Destination;format:Format;root:string;pluginVersion:string}
export type CanvasChange=
  |{action:"list"}
  |{action:"add"|"remove";ref:string}
  |{action:"move";ref:string;before:string}
  |{action:"fold";kind:PackageKind}
export type CanvasInput={space:string;op:"canvas";board:number;revision:number;change:CanvasChange}
export type CanvasPage={cards:string[];folded:PackageKind[]}
export type ResourceRow={
  ref:string;kind:Category;slug:string;name:string;origin:Source;label:string
  version:string;digest:string;provider?:string;requirements:string[]
  effects?:string[]
  access?:Access;revision?:number;blocked?:string;replace?:boolean
}
export type DirectoryPage={
  maintenance?:boolean
  pending?:boolean
  distribution?:boolean
  drafts?:{id:string;kind:PackageKind;slug:string;version:string}[]
  canvas?:CanvasPage
  name:string;enabled:boolean;discover:boolean;roots:{ref:string;label:string;lost:boolean}[]
  items:ResourceRow[];issues:string[];lost:{ref:string;kind:Category;digest:string;access?:Access;revision?:number}[]
  learned:{name:string;version:number;digest:string;ref?:string}[]
  log:{at:number;action:string;kind:Category|"root"|"directory";digest:string;revision:number}[]
}
export type DirectoryInput=
  |CanvasInput
  |{space:string;op:"transfer";request:Transfer}
  |{space:string;op:"list"|"bind"|"stop"|"start"|"reconcile"}
  |{space:string;op:"remove"|"disable"|"read";ref:string}
  |{space:string;op:"enable";ref:string;access:Access}
export type DirectoryResult={page:DirectoryPage;message?:string;note?:string;editor?:Editor}
export type DirectoryAPI=(request:DirectoryInput)=>Promise<DirectoryResult|null>
