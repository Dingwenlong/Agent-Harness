import {build} from "esbuild"

const fixture=String.raw`
import {EventEmitter} from "node:events"
import {Duplex,PassThrough} from "node:stream"
export const app=globalThis.transportTest.app??Object.assign(new EventEmitter(),{
  getPath:()=>"isolated-profile",getAppPath:()=>"app",isPackaged:!!globalThis.transportTest.packaged,
})
globalThis.transportTest.app=app
export function createConnection(path){
  const state=globalThis.transportTest
  state.pipe=Object.assign(new Duplex({read(){},write(data,encoding,callback){
    state.frames.push(JSON.parse(data.toString()));callback()
  }}),{path,unref(){}})
  return state.pipe
}
export function spawn(...args){
  const {calls,frames}=globalThis.transportTest
  calls.push(args)
  const child=Object.assign(new EventEmitter(),{stdin:new PassThrough(),stdout:new PassThrough(),unref(){}})
  child.stdin.on("data",data=>{
    if (/^[0-9]+-[0-9]+\n$/.test(data.toString())) globalThis.transportTest.proof=data.toString()
    else frames.push(JSON.parse(data.toString()))
  })
  globalThis.transportTest.child=child
  return child
}
`
export async function bundle(packaged){
const {outputFiles}=await build({
  stdin:{contents:'export * from "./electron/runtime/daemon";export * from "./electron/runtime/desktopWindow"',resolveDir:process.cwd(),loader:"ts"},platform:"node",bundle:true,format:"esm",write:false,
  define:packaged?{"process.platform":'"win32"',"process.resourcesPath":'"resources"'}:{},
  plugins:[{name:"memory-pipes",setup(builder){
    builder.onResolve({filter:/^(electron|node:child_process|node:net)$/},args=>({path:args.path,namespace:"fixture"}))
    builder.onLoad({filter:/.*/,namespace:"fixture"},()=>({contents:fixture,loader:"js",resolveDir:process.cwd()}))
  }}],
})

return import("data:text/javascript;base64,"+Buffer.from(outputFiles[0].contents).toString("base64"))
}
