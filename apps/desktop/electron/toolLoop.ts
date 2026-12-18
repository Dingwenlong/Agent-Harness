import { randomBytes } from "node:crypto"
import { setTimeout as delay } from "node:timers/promises"
import type { Asset, ModeDraft, Snapshot } from "../shared"
import type { LoopAction, LoopRef, LoopRequest, LoopView } from "../toolLoop"
import { roundSource, uniqueFiles, type RoundSource } from "../rounds"
import { sourceEvidence } from "./roundGate"
import type { WorkspaceSend } from "./workCopy"

type Choice = {goal:string; allowed:LoopAction[]; facts:string[]}
type Choose = (choice:Choice, signal:AbortSignal)=>Promise<LoopAction>
type Confirm = (message:string, detail:string)=>Promise<boolean>
type Session = {controller:AbortController; ref:string; view:LoopView; issued:boolean}
const positive=(v:number)=>Number.isSafeInteger(v)&&v>0
const clean=(s:string)=>s.replace(/[\p{Cc}\p{Cf}\p{Cs}\p{Zl}\p{Zp}]/gu," ")
const same=(a:unknown,b:unknown)=>JSON.stringify(a)===JSON.stringify(b)
const view=(status:LoopView["status"]):LoopView=>({status,calls:0,steps:[]})
const refKey=(v:LoopRef)=>v.kind+"-"+v.board+"-"+v.id
const key=(src:RoundSource)=>"wp3-"+refKey(src)+"-"+src.output
const validRef=(p:LoopRef)=>p&&(p.kind==="inspect"||p.kind==="report")&&positive(p.board)&&positive(p.id)
function valid(v:unknown):v is LoopRequest{
  if(!v||typeof v!=="object"||Array.isArray(v))return false
  const p=v as LoopRequest
  return Object.keys(p).sort().join(",")==="allowPreview,allowSave,allowText,board,goal,id,kind,revision"&&
    validRef(p)&&positive(p.revision)&&typeof p.allowText==="boolean"&&typeof p.allowSave==="boolean"&&
    typeof p.allowPreview==="boolean"&&(!p.allowPreview||p.allowText)&&(!p.allowSave||p.allowPreview)&&typeof p.goal==="string"&&p.goal.length<=400&&!!p.goal.trim()&&
    Array.from(p.goal).length<=200&&clean(p.goal)===p.goal
}
function check(ok:unknown,why:LoopView["status"]="changed"):asserts ok{
  if(!ok)throw why
}

// The workspace renderer cannot send these two daemon operations. A separate
// request key prevents a late answer or cancel from changing the next choice.
export function localChooser(studio:WorkspaceSend):Choose{
  return async(input,signal)=>{
    const key=randomBytes(16).toString("hex")
    // Cancellation is complete only once the old worker has relinquished
    // the model. Never dispatch a tool from a late response.
    async function stop(){
      for(let i=0;i<100;i++){
        const reply=await studio<{pending?:boolean}>({op:"work_step_poll",key,cancel:true})
        if(!reply.pending)return
        await delay(50)
      }
    }
    let done=false
    try{
      signal.throwIfAborted()
      const started=await studio<{pending:boolean}>({op:"work_step_start",key,...input})
      check(started.pending===true,"failed")
      for(let tick=0;tick<850;tick++){
        await delay(200,undefined,{signal})
        const reply=await studio<{pending?:boolean;action?:LoopAction}>({op:"work_step_poll",key,cancel:false})
        if(reply.pending===true)continue
        done=true
        check(reply.action&&input.allowed.includes(reply.action),"failed")
        return reply.action
      }
      throw "limit"
    }finally{if(!done)await stop().catch(()=>{})}
  }
}

export function createToolLoop(studio:WorkspaceSend,confirm:Confirm,focused:()=>boolean,choose:Choose=localChooser(studio)){
  const state=()=>studio<Snapshot>({op:"state"})
  const {read,evidence}=sourceEvidence(studio)
  const recent=new Map<string,LoopView>()
  let current:Session|undefined
  function resolve(s:Snapshot,p:LoopRef){
    const src=roundSource(s,p.kind,p.id)
    check(src?.accepted&&src.board===p.board)
    // Do not fan out a new loop from a result of this loop.
    check(p.kind!=="report"||!s.mode_tasks.find(t=>t.id===p.id)?.key.startsWith("wp3-"))
    return src
  }
  async function prior(s:Snapshot,src:RoundSource){
    const child=s.mode_tasks.find(t=>t.key===key(src))
    if(!child)return
    const output=s.assets.find(f=>f.id===child.output)
    check(child.board===src.board&&child.task_mode==="work"&&child.action==="report"&&
      child.after===(src.kind==="report"?src.id:null)&&output?.origin==="output"&&child.hash===output.hash)
    await read(output)
    return "mode:"+child.id
  }

  async function drive(p:LoopRequest,session:Session){
    const {controller,view:v}=session
    const signal=controller.signal
    const deadline=Date.now()+600000
    const active=()=>{
      check(Date.now()<deadline,"limit")
      check(current===session&&!signal.aborted&&focused(),"interrupted")
    }
    const authorize=async(message:string,detail:string)=>{
      active()
      check(detail.length<=1500,"limit")
      v.status="confirming"
      const until=Date.now()+120000
      const approved=await new Promise<boolean>((resolve,reject)=>{
        const interrupt=()=>{cleanup();reject("interrupted")}
        const timer=setTimeout(interrupt,120000)
        function cleanup(){
          clearTimeout(timer)
          signal.removeEventListener("abort",interrupt)
        }
        signal.addEventListener("abort",interrupt,{once:true})
        confirm(message,detail).then(resolve,reject).finally(cleanup)
      })
      active()
      check(Date.now()<until,"interrupted")
      check(approved,"cancelled")
    }
    active()
    const initial=await state()
    const src=resolve(initial,p)
    const existing=await prior(initial,src)
    if(existing){v.row=existing;v.status="saved";return}
    const model=initial.modelPack?.source
    function ready(s:Snapshot){
      check(s.modelsReady&&!s.modelPack?.blocked&&s.modelPack?.source===model&&
        (model==="bundled"||model==="installed"),"unavailable")
      check(!s.runs.some(r=>r.state==="running"||r.state==="stopping"),"busy")
    }
    ready(initial)
    const start=await evidence(initial,src)
    check(start.board.revision===p.revision)
    const title="资料核对报告 "+(src.kind==="inspect"?"检查":"报告")+" "+src.id
    const after=src.kind==="report"?src.id:null
    const label=(a:Asset)=>"#"+a.id+" "+clean(a.name)+" v"+a.version+" · "+a.hash.slice(0,12)
    const scope="画布「"+clean(start.board.name)+"」 v"+p.revision+" · 来源 #"+src.id+" "+clean(src.title)
    const preface=after?"预览将附上前置报告的前 320 字（可能包含已引用的知识）。":""
    await authorize("允许本机模型规划并调用所选工具？",[
      scope,"目标  "+p.goal,...start.files.map(label),
      "按摘要去重。"+(p.allowText?"允许读取所列原文，统计字数。"+(p.allowPreview?"允许预览报告。"+preface:"禁止预览。"):"禁止读取原件正文。"),
      p.allowSave?"允许申请保存一份报告，写入前会再次确认。":"仅核对，不保存报告。",
      "本机 Qwen2.5 只接收目标和统计，不接收文件名或资料正文。不联网。最多 4 次工具调用、5 次决策，限时 10 分钟。"
    ].join("\n"))

    async function verify(){
      active()
      const s=await state()
      ready(s)
      const next=resolve(s,p)
      check(same(src,next)&&!s.mode_tasks.some(t=>t.key===key(src)))
      check((await evidence(s,next)).proof===start.proof)
      active()
    }
    let files=start.files
    const counts=new Map<number,number>()
    const countText=()=>files.reduce((n,f)=>n+(counts.get(f.id)??0),0)
    const facts=[(src.kind==="inspect"?"来源检查":"来源报告")+"已验收，共"+src.total+
      "份原件，其中重复"+(src.total-src.unique)+"份，共"+files.reduce((n,f)=>n+f.size,0)+"字节。"]
    const has=(a:LoopAction)=>v.steps.some(t=>t.action===a)
    let preview:Awaited<ReturnType<typeof previewReport>>|undefined
    async function previewReport(){
      const draft:ModeDraft={key:key(src),board:p.board,revision:p.revision,task_mode:"work",action:"report",
        title,inputs:files.map(f=>f.id),atoms:[],after}
      const result=(await studio<Snapshot>({op:"mode_preview",draft})).mode_preview
      const expected=after?[...draft.inputs,src.output]:draft.inputs
      check(result&&same(result.inputs,expected)&&result.total===expected.length&&
        Number.isSafeInteger(result.covered)&&result.covered>=0&&result.covered<=result.total&&
        /^[a-f0-9]{64}$/.test(result.hash)&&/^[a-f0-9]{64}$/.test(result.digest))
      return {draft,result}
    }
    while(v.calls<5){
      await verify()
      const allowed:LoopAction[]=[]
      if(preview){
        if(p.allowSave&&preview.result.outcome==="pending"&&preview.result.covered===preview.result.total)
          allowed.push("save")
      }else{
        if(!has("dedupe")&&(!has("measure")||src.unique<src.total))allowed.push("dedupe")
        if(p.allowText){
          if(!has("measure"))allowed.push("measure")
          if(p.allowPreview&&has("measure")&&files.every(f=>f.size<=1048576))allowed.push("preview")
        }
      }
      allowed.push("stop")
      if(allowed.length===1){
        v.steps.push({action:"stop",summary:"已无可用的后续工具，本次规划结束。"})
        v.status="stopped"
        return
      }
      v.status="planning"
      v.calls++
      const action=await choose({goal:p.goal,allowed:[...allowed],facts:[...facts]},signal)
      check(allowed.includes(action),"failed")
      await verify()
      v.status="executing"
      if(action==="stop"){
        v.steps.push({action,summary:"模型选择结束，不再调用工具。"})
        v.status="stopped"
        return
      }
      check(v.steps.length<4,"limit")
      let summary:string
      if(action==="dedupe"){
        files=uniqueFiles(files)
        summary="已去重，保留 "+files.length+" 份原件，跳过 "+(src.total-files.length)+" 份重复副本。"
        if(has("measure"))summary+="保留的可读正文共 "+countText()+" 字符。"
      }else if(action==="measure"){
        let usable=0,skipped=0
        for(const file of files){
          await verify()
          if(!file.mime.startsWith("text/")&&file.mime!=="application/json"||file.size>1048576){skipped++;continue}
          const text=await read(file)
          if(text.trim())usable++
          counts.set(file.id,Array.from(text).length)
        }
        summary="已统计 "+files.length+" 份，其中 "+usable+" 份有正文，共 "+countText()+" 字符，跳过 "+skipped+" 份非文本或超限资料。"
      }else if(action==="preview"){
        preview=await previewReport()
        const {covered,total}=preview.result
        summary="报告已预览，正文覆盖 "+covered+"/"+total+" 份"+(after?"（含前置报告）":"")+
          (covered===total?"，覆盖完整。":"，覆盖不全，不可保存。")
      }else{
        check(action==="save"&&preview&&p.allowText&&p.allowSave)
        const {draft,result}=preview
        await authorize("将这份报告保存为待验收任务？",[
          scope,title,...files.map(label),preface,
          "正文覆盖 "+result.covered+"/"+result.total+"，每份只摘录前 320 个字符。",
          "写入资料空间，不会替你验收或改动原件。","SHA-256  "+result.hash,
        ].filter(Boolean).join("\n"))
        await verify()
        check(same(preview,await previewReport()))
        active()
        session.issued=true
        const saved=await studio<Snapshot>({op:"mode_submit",draft,digest:result.digest})
        const row=await prior(saved,src)
        const child=saved.mode_tasks.find(t=>t.id===saved.result)
        check(child?.key===draft.key&&child.outcome==="pending"&&child.hash===result.hash&&
          same(child.inputs,result.inputs)&&child.board_revision===p.revision&&row==="mode:"+child.id)
        v.row=row
        v.steps.push({action,summary:"已保存，等待你验收。"})
        v.status="saved"
        return
      }
      await verify()
      v.steps.push({action,summary})
      facts.push(summary)
    }
    v.status="limit"
  }

  function cancel(s:Session,status:"cancelled"|"interrupted"|"limit"){
    s.controller.abort()
    s.view.status=s.issued?"unknown":status
  }
  async function start(value:unknown):Promise<LoopView>{
    if(!valid(value))return view("invalid")
    if(current)return view("busy")
    const p=structuredClone(value)
    const s:Session={ref:refKey(p),controller:new AbortController(),view:view("planning"),issued:false}
    current=s
    recent.delete(s.ref)
    const timeout=setTimeout(()=>cancel(s,"limit"),600000)
    void drive(p,s).catch(error=>{
      if(s.controller.signal.aborted)return
      s.view.status=s.issued?"unknown":["changed","unavailable","busy","cancelled","limit","interrupted"].includes(error)?error:"failed"
    }).finally(()=>{
      clearTimeout(timeout)
      if(current===s)current=undefined
      recent.set(s.ref,s.view)
      if(recent.size>64)recent.delete(recent.keys().next().value!)
    })
    return structuredClone(s.view)
  }
  async function status(p:LoopRef):Promise<LoopView>{
    if(!validRef(p))return view("invalid")
    const ref=refKey(p)
    if(current?.ref===ref)return structuredClone(current.view)
    const last=recent.get(ref)
    try{
      const s=await state()
      const src=resolve(s,p)
      if(last&&last.status!=="unknown"&&last.status!=="saved")return structuredClone(last)
      const found=await prior(s,src)
      if(found)return {...structuredClone(last??view("saved")),status:"saved",row:found}
      return last?view("unknown"):view("idle")
    }catch{return view("changed")}
  }
  async function stop(p:LoopRef){
    if(current&&validRef(p)&&current.ref===refKey(p))cancel(current,"cancelled")
    return status(p)
  }
  return {start,status,stop,reset:()=>{if(current)cancel(current,"interrupted")}}
}
