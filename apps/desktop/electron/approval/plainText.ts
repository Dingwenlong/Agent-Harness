import {randomUUID} from "node:crypto"
import {isDeepStrictEqual} from "node:util"

type Disclosure={
  name:string; session:string; granted:boolean; permit:string; binding:string
  account:string; model:string; config:number; instructions:string; seconds:number; maxBytes:number
}

// Keep the permission and projection fingerprints in main. The embedded
// composer can reference one disclosure, never approve a different challenge.
export function offerPlain(d:Disclosure,state:{account:string;model:string;config:number}){
  const hash=(v:string)=>typeof v==="string"&&/^[a-f0-9]{64}$/.test(v)
  if(!d||!hash(d.permit)||typeof d.granted!=="boolean"||!(d.granted?hash(d.binding):d.binding==="")||
     typeof d.name!=="string"||!d.name||typeof d.session!=="string"||!/^[a-f0-9]{8}$/.test(d.session)||
     !d.account||!d.model||d.account!==state.account||d.model!==state.model||d.config!==state.config||
     typeof d.instructions!=="string"||!d.instructions||d.seconds!==120||d.maxBytes!==65536)
    throw "ERR_POLICY_CHANGED"
  const {name,session,granted,instructions,config,account,model,seconds,maxBytes}=d
  const ticket=randomUUID().replaceAll("-","")
  return {
    preview:{ticket,name,session,granted,instructions},
    permit:d.permit,
    match:(fresh:unknown)=>isDeepStrictEqual(d,fresh),
    begin(input:{ticket:string;expected_config_revision:number;text:string},expectedInstructions=instructions){
      if(input.ticket!==ticket||input.expected_config_revision!==config)throw "ERR_POLICY_CHANGED"
      const until=performance.now()+15_000
      let stage:"send"|"project_access"|undefined=granted?"send":"project_access"
      const expected={account,model,seconds,maxBytes,instructions:expectedInstructions,text:input.text}
      return (kind:string,details:unknown)=>{
        const valid=kind===stage&&performance.now()<until&&
          isDeepStrictEqual(details,kind==="project_access"?{name,session}:expected)
        stage=valid&&kind==="project_access"?"send":undefined
        return valid
      }
    }
  }
}
