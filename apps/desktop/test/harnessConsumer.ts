// Standalone TypeScript consumer. No preload global, desktop imports, native
// dependencies or client signing keys. The injected reader has already paired.
import {HarnessClient,HarnessError,type HarnessTransport} from "../shared/sdk"

export async function consume(host:HarnessTransport,onLost:()=>void){
  const client=await HarnessClient.connect(host,onLost)
  try{
    const page=await client.open()
    if(client.can("events.next"))return {client,page:await client.snapshot()}
    return {client,page}
  }catch(e){client.disconnect();throw e}
}

type Frame=
  |{op:"project.open"|"project.snapshot";space:string}
  |{op:"events.next";space:string;cursor:string;wait_ms:number}
  |{op:"events.cancel";space:string;cursor:string}
export interface Observer{
  description:unknown
  request:(frame:Frame)=>Promise<unknown>
  onLost:HarnessTransport["onLost"]
}
function object(v:unknown):v is Record<string,unknown>{
  return !!v&&typeof v==="object"&&!Array.isArray(v)
}
function valid(ok:unknown):asserts ok{if(!ok)throw new HarnessError("invalid_response")}

// This endpoint is restricted to the first eight identities in one project.
// No titles, detail reads, native handoff or checklist submissions.
export function observe(peer:Observer,space:string):HarnessTransport{
  let binding:string|undefined
  function requireScope(project:string){
    if(project!==binding)throw new HarnessError("stale")
  }
  async function send(frame:Frame){
    const result=await peer.request(frame)
    valid(object(result))
    if(result.type==="error")throw {code:result.code}
    return result
  }
  async function page(op:"project.open"|"project.snapshot"){
    const v=await send({op,space})
    valid(v.space===space&&typeof v.scope_id==="string"&&/^[0-9a-f]{64}$/.test(v.scope_id)&&
      (!binding||binding===v.scope_id)&&Array.isArray(v.tasks)&&v.tasks.length<=8)
    binding=v.scope_id
    const rows=v.tasks.map(task=>{
      valid(object(task)&&typeof task.task_ref==="string"&&/^[0-9a-f]{32}$/.test(task.task_ref))
      return {row:task.task_ref,title:"",state:""}
    })
    return {project:binding,projects:[{token:binding,name:"Test project"}],rows,more:false,subscription:v.subscription}
  }
  return {
    onLost:peer.onLost,
    async describe(){
      const d=peer.description
      valid(object(d)&&d.type==="session.describe"&&d.project===space&&/^[0-9a-f]{32}$/.test(space))
      return {protocol:d.protocol,version:d.version,
        valid_until:d.valid_until,capabilities:d.capabilities}
    },
    async open({project,next}){
      if(next)throw new HarnessError("capability_unavailable")
      if(project)requireScope(project)
      return page("project.open")
    },
    events:{
      async snapshot(project){requireScope(project);return page("project.snapshot")},
      async next(project,cursor,wait_ms){requireScope(project);return send({op:"events.next",space,cursor,wait_ms})},
      async cancel(project,cursor){requireScope(project);return send({op:"events.cancel",space,cursor})}
    }
  }
}
