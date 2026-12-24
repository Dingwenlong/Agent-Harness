import assert from "node:assert/strict"
import {build} from "esbuild"

const {outputFiles}=await build({
  entryPoints:["web/features/search/searchIndex.ts"],bundle:true,format:"esm",platform:"node",write:false
})
const {buildIndex,searchIndex}=await import("data:text/javascript;base64,"+Buffer.from(outputFiles[0].contents).toString("base64"))
const input=[
  ["code","Totals.test.ts","src/reports"],
  ["asset","周报 预算.pdf","项目 A"],
  ["code","totals.ts","src/reports"],
  ["code","totals.tsx","src/ui"],
  ["task","核对预算","资料准备","待验收"],
  ["source","预算.txt","项目 A"],
  ["output","💡.md","项目 B"],
  ["inbox","v1(2)[3].md","收件"],
  ["board","预算","示例"],
]
const index=buildIndex(input.map(([kind,name,location,info],i)=>({key:String(i),kind,name,location,info,target:i})))
const check=(term,ids)=>assert.deepEqual(searchIndex(index,term).rows.map(r=>r.target),ids,term)
check("预算",[8,5,1,4])
check("预算 周报",[1])
check('path:"项目 A" type:文件',[1,5])
check('name:"周报 预算"',[1])
check("*.ts !test",[2])
check("src\\reports\\*.ts",[0,2])
check("path:src ext:TS;tsx -test",[2,3])
check("type:源码 name:totals.ts",[2,3])
check("ｔｏｔａｌｓ．ｔｓ",[2,3])
check("type:输入文件 ext:.txt",[5])
check("type:成果 ?.md",[6])
check("type:收件箱 (2)[3]",[7])
check("待验收",[4])
check("ext:md;pdf !type:资料",[6,7])
check('path:"src/ui" !ext:tsx',[])
check("**?*?*z*",[])
check("x.*(foo|bar)",[])
check("name:项目",[])
check("   ",input.map((_,i)=>i))
assert.equal(searchIndex(index,"type:文件").totals.get("code"),3)
const many=buildIndex(Array.from({length:1203},(_,i)=>({
  key:String(i),kind:"code",name:"file-"+i+".rs",location:"src",target:i
})))
assert.equal(searchIndex(many,"src/*.rs").rows.length,1203)
assert.equal(searchIndex(many,"file-1202").rows[0].target,1202)
console.log("Workspace search: matching, order, categories, exclusions and large result sets passed")
