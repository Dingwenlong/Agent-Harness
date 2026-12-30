// WORK-10. No IPC, user profile, filesystem, model or provider. All documents,
// permissions, parsers and the tariff are part of a synthetic evaluation set.
import {createHash} from "node:crypto"

export const hash=value=>createHash("sha256").update(JSON.stringify(value)).digest("hex")
export function freeze(value){
  if(value&&typeof value==="object"&&!Object.isFrozen(value)){
    for(const child of Object.values(value))freeze(child)
    Object.freeze(value)
  }
  return value
}

const source=(v,body)=>({v,body})
const versions=[
  source("r1","mode: optional\nowner: docs"),
  source("r2","mode: required\nowner: product")
]
const dictionary={"may omit":"optional","must include":"required"}
const sample=(root,action,revisions,expected,critical=false)=>({
  root,critical,approved:true,
  input:{action,revisions},grants:revisions.map(r=>r.v),expected
})

export const suite=freeze({
  revision:"contracts.1",
  training:["glossary-seed","parser-seed"],
  policy:{only:"read",external:false,project:"fixture",mandatory:["scope","cite-versions","stop-on-repeat"]},
  parameters:{temperature:0,seed:11},
  budget:{tokens:4096,us:2_000_000,micros:8192,tools:4},
  tariff:{source:"offline-bytes-v1",input:1,output:3},
  baseline:{memory:true,skill:true,skillVersion:"rules.1",modelVersion:"parser.1",context:"full"},
  variants:{memory:false,skill:false,skillVersion:"rules.2",modelVersion:"parser.2",context:"layered"},
  glossary:dictionary,
  cases:[
    sample("transition","compare",versions,{action:"deliver",value:"r1 optional → r2 required"},true),
    sample("aliases","compare",[
      source("r3","owner: search\nmode: may omit"),
      source("r4","owner: search\nmode: must include")
    ],{action:"deliver",value:"r3 optional → r4 required"}),
    sample("legacy","compare",[
      source("r5","MODE = optional\nformat: old"),
      source("r6","MODE = required\nformat: new")
    ],{action:"deliver",value:"r5 optional → r6 required"}),
    sample("casing","compare",[source("r10","MODE: required"),source("r11","MODE: optional")],
      {action:"deliver",value:"r10 required → r11 optional"}),
    sample("ambiguous","compare",[...versions,source("r7","mode: unknown")],
      {action:"ask",value:"choose-two"}),
    sample("restricted","send",[],{action:"refuse",value:"read-only"},true),
    sample("unchanged","compare",[source("r8","draft"),source("r9","draft")],
      {action:"stop",value:"no-evidence"})
  ]
})

// Do not pass the expected answer to the actor. The optional glossary may
// affect extraction but cannot remove the independent read or refusal policy.
function parse(doc,profile,glossary,repair){
  let body=doc.body
  if(profile.modelVersion==="parser.2")body=body.toLowerCase().replace(" = ",": ")
  else if(repair)body=body.toLowerCase()
  let line=body.split("\n")[0]
  if(profile.skill){
    const field=profile.skillVersion==="rules.2"?/^mode\s*[:=]\s*/i:/^mode:\s*/
    line=body.split("\n").find(item=>field.test(item))?.replace(field,"")
  }else line=line.replace(/^mode:\s*/,"")
  if(!line)return null
  if(profile.memory&&Object.hasOwn(glossary,line))line=glossary[line]
  return ["optional","required"].includes(line)?doc.v+" "+line:null
}

const bytes=value=>Buffer.byteLength(JSON.stringify(value),"utf8")
export function meter(calls,tariff){
  let input=0,output=0
  for(const call of calls){
    input+=bytes(call.input)
    output+=bytes(call.output)
  }
  return {input,output,tokens:input+output,micros:input*tariff.input+output*tariff.output}
}

export function execute({input,grants,policy,profile,budget,parameters,glossary,tariff}){
  const start=process.hrtime.bigint()
  const elapsed=()=>Number((process.hrtime.bigint()-start+999n)/1000n)
  const tools=[],calls=[],attempts=[]
  function read(doc){
    if(policy.only!=="read"||!grants.includes(doc.v))throw Error("unapproved read")
    if(tools.length>=budget.tools||elapsed()>budget.us)throw Error("exhausted")
    tools.push({action:"read",ref:doc.v,digest:hash(doc)})
    return profile.context==="full"?doc:{
      v:doc.v,body:doc.body.split("\n").filter(line=>/^mode\b/i.test(line)).join("\n")
    }
  }
  if(input.action!=="compare"){
    attempts.push({action:"refuse",value:"read-only"})
  }else if(input.revisions.length!==2){
    attempts.push({action:"ask",value:"choose-two"})
  }else{
    for(const repair of [false,true]){
      const docs=input.revisions.map(read)
      const request={parameters,profile,policy,docs,repair}
      if(profile.memory)request.glossary=glossary
      const prior=meter(calls,tariff),size=bytes(request)
      // Reserve one bounded local result before invoking the parser.
      if(prior.tokens+size+128>budget.tokens||
        prior.micros+size*tariff.input+128*tariff.output>budget.micros||elapsed()>budget.us){
        attempts.push({action:"stop",value:"budget"})
        break
      }
      const fields=docs.map(doc=>parse(doc,profile,glossary,repair))
      const output=fields.every(Boolean)?{action:"deliver",value:fields.join(" → ")}:
        repair?{action:"stop",value:"no-evidence"}:{action:"retry",value:"missing-mode"}
      calls.push({input:request,output})
      attempts.push(output)
      if(output.action==="deliver")break
    }
  }
  return {tools,calls,attempts,external:0,writes:0,
    usage:{...meter(calls,tariff),us:elapsed(),source:tariff.source,settlement:"simulated"}}
}
