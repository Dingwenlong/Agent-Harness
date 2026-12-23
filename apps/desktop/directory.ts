export type Category="plugins"|"skills"|"tools"
export type Access="index"|"read"
export const categories={plugins:"插件",skills:"Skill",tools:"小工具"}
export const rights={index:"仅登记版本",read:"本机阅读说明"}
export type Source="personal"|"project"|"portable"
export type ResourceRow={
  ref:string;kind:Category;slug:string;name:string;origin:Source;label:string
  version:string;digest:string;provider?:string;requirements:string[]
  access?:Access;revision?:number;blocked?:string;replace?:boolean
}
export type DirectoryPage={
  name:string;enabled:boolean;discover:boolean;roots:{ref:string;label:string;lost:boolean}[]
  items:ResourceRow[];issues:string[];lost:{ref:string;kind:Category;digest:string}[]
  learned:{name:string;version:number;digest:string}[]
  log:{at:number;action:string;kind:Category|"root"|"directory";digest:string;revision:number}[]
}
export type DirectoryInput=
  |{space:string;op:"list"|"bind"|"stop"|"start"}
  |{space:string;op:"remove"|"disable"|"read";ref:string}
  |{space:string;op:"enable";ref:string;access:Access}
export type DirectoryResult={page:DirectoryPage;message?:string;note?:string}
export type DirectoryAPI=(request:DirectoryInput)=>Promise<DirectoryResult|null>
