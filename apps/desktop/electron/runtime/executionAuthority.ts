// Execution proofs are owned by a single main-process connection. They never
// become task fields in the renderer, navigation state or a persisted receipt.
type Send=(command:object)=>Promise<unknown>
type Foreground={run_ref:string; control_epoch:number; renewal_proof:string}
type Entry={run:Foreground; owner:string; timer?:ReturnType<typeof setInterval>; renewing:boolean}
const valid=(value:unknown):value is string=>typeof value==="string"&&/^[a-f0-9]{64}$/.test(value)
const failed=()=>Error("ERR_SCOPE_INVALID")

export function executionAuthority(send:Send,close:()=>void){
  const runs=new Map<string,Entry>()
  let generation=0,enabled=false,dead=false
  let draining:Promise<void>|undefined
  function forget(entry:Entry){
    clearInterval(entry.timer)
    if(runs.get(entry.run.run_ref)===entry)runs.delete(entry.run.run_ref)
  }
  function disconnect(){
    if(dead)return
    dead=true
    generation++
    for(const entry of runs.values())forget(entry)
  }
  function fail(){disconnect();close();throw failed()}
  async function control(command:object){
    let timer:ReturnType<typeof setTimeout>|undefined
    try{
      return await Promise.race([send(command),new Promise<never>((_,reject)=>{
        timer=setTimeout(()=>reject(failed()),8000)
      })])
    }finally{clearTimeout(timer)}
  }
  function schedule(entry:Entry){
    const {run_ref,control_epoch,renewal_proof:proof}=entry.run
    entry.timer=setInterval(async()=>{
      if(dead||runs.get(run_ref)!==entry||entry.renewing)return
      entry.renewing=true
      try{
        // A completed, superseded or expired execution stops here. No acquire
        // is inferred from a renewal failure or from an observation.
        if(await control({op:"run.renew",run_ref,control_epoch,proof})!==true)forget(entry)
      }catch{forget(entry)}finally{entry.renewing=false}
    },10_000)
    entry.timer.unref()
  }
  function install(run:Foreground,version:number,owner:string){
    if(dead||!enabled||!run||Object.keys(run).length!==3||!valid(run.run_ref)||
      !valid(run.renewal_proof)||!Number.isSafeInteger(run.control_epoch)||run.control_epoch<1)fail()
    if(version!==generation||draining)return
    const old=runs.get(run.run_ref)
    if(old){
      if(old.run.control_epoch>=run.control_epoch)return
      forget(old)
    }
    const entry={run,owner,renewing:false}
    runs.set(run.run_ref,entry)
    schedule(entry)
  }
  function revoke(owner?:string){
    const released:Promise<unknown>[]=[]
    for(const entry of runs.values()){
      if(owner!==undefined&&owner!==entry.owner)continue
      forget(entry)
      const {run_ref,control_epoch}=entry.run
      released.push(control({op:"run.release",run_ref,control_epoch}))
    }
    // Invalidate queued work too, including a grant whose success frame has
    // not reached this host. Releasing a private model lease is narrower.
    if(owner===undefined)released.push(control({op:"run.release_all"}))
    return Promise.all(released).then(results=>{
      if(!results.every(v=>v===true))fail()
    },fail)
  }
  function releaseAll():Promise<void>{
    if(dead)return Promise.reject(failed())
    if(!enabled)return Promise.resolve()
    if(draining)return draining
    generation++
    draining=revoke().finally(()=>{draining=undefined})
    return draining
  }
  return {
    negotiate:(capabilities?:string[])=>{enabled=capabilities?.includes("execution_authority_v1")===true},
    generation:()=>generation,
    wait:()=>draining,
    install,disconnect,releaseAll,
    releasePersonal:(id:string)=>{if(!dead&&enabled)void revoke(id).catch(()=>{})},
  }
}
