import {createConnection} from "node:net"
import {readFrames} from "./daemonFrames"

export const exact=(v:any,keys:string[])=>!!v&&typeof v==="object"&&!Array.isArray(v)&&
  Object.keys(v).length===keys.length&&keys.every(key=>Object.hasOwn(v,key))
export const hex=(value:unknown,length=32):value is string=>typeof value==="string"&&value.length===length&&/^[a-f0-9]+$/.test(value)
const unavailable=()=>Error("runtime_unavailable")

// Only a trusted desktop-resident helper may introduce this one-shot channel.
// Its proof never travels back over the socket. The peer must give the proof
// and the exact process identity and epoch checked by the helper first.
export function desktopChannel(offer:any,connected:()=>void,closed:()=>void){
  if(!exact(offer,["runtime_attached","connect","proof","instance_epoch","pid","created"])||
    offer.runtime_attached!==true||!hex(offer.connect,64)||!hex(offer.proof,64)||!hex(offer.instance_epoch)||
    !Number.isSafeInteger(offer.pid)||offer.pid<=0||offer.pid>0xffffffff||
    typeof offer.created!=="string"||!/^[1-9]\d{0,19}$/.test(offer.created)||BigInt(offer.created)>0xffffffffffffffffn)throw unavailable()
  const pipe=createConnection("\\\\.\\pipe\\centaurus-runtime-desktop-"+offer.connect)
  let stage:"proof"|"pairing"|"active"|"closed"="proof"
  let history=false,validUntil=0
  let awaiting:{op:string;resolve:(result:any)=>void;reject:(error:Error)=>void}|undefined
  let deadline=setTimeout(close,10_000)
  let expiry:ReturnType<typeof setTimeout>|undefined
  function close(){
    if(stage==="closed")return
    stage="closed"
    clearTimeout(deadline)
    clearTimeout(expiry)
    const lost=awaiting
    awaiting=undefined
    pipe.destroy()
    lost?.reject(unavailable())
    closed()
  }
  pipe.on("error",close)
  pipe.on("end",close)
  pipe.on("close",close)
  readFrames(pipe,line=>{
    const message=JSON.parse(line)
    if(stage==="proof"){
      if(!exact(message,["type","proof","instance_epoch","pid","created"])||message.type!=="desktop.verified"||
        ["proof","instance_epoch","pid","created"].some(k=>message[k]!==offer[k]))return close()
      stage="pairing"
      clearTimeout(deadline)
      deadline=setTimeout(close,125_000)
      pipe.write(JSON.stringify({op:"desktop.pair",instance_epoch:offer.instance_epoch})+"\n")
      return
    }
    if(stage==="pairing"){
      const features=message?.capabilities
      const ttl=message?.valid_until-Date.now()
      if(!exact(message,["type","host_mode","instance_epoch","registration_id","valid_until","capabilities"])||
        message.type!=="session.describe"||message.host_mode!=="standalone"||message.instance_epoch!==offer.instance_epoch||
        !hex(message.registration_id)||!Number.isSafeInteger(message.valid_until)||ttl<=0||ttl>1_800_000||
        !Array.isArray(features)||!["project.open","task.get","artifact.get","desktop.handoff"].every(op=>features.includes(op)))return close()
      history=features.includes("conversation.find")
      validUntil=message.valid_until
      stage="active"
      clearTimeout(deadline)
      expiry=setTimeout(close,ttl)
      connected()
      return
    }
    if(stage!=="active"||!awaiting||!message||typeof message!=="object"||Array.isArray(message))return close()
    const call=awaiting
    if(call.op==="desktop.handoff"){
      if(!((exact(message,["type"])&&message.type==="handoff.ready")||
        (exact(message,["type","code"])&&message.type==="error"&&message.code==="instance_busy")))return close()
    }else if(call.op==="conversation.find"&&message.type==="error"&&message.code==="unavailable"&&exact(message,["type","code"])){
      clearTimeout(deadline)
      awaiting=undefined
      call.reject(unavailable())
      return
    }else if(message.type)return close()
    clearTimeout(deadline)
    awaiting=undefined
    call.resolve(message)
    if(message.type==="handoff.ready")close()
  },close,()=>stage==="active"?65535:4095)
  function request(op:"project.open"|"task.get"|"artifact.get"|"conversation.find"|"desktop.handoff",fields:Record<string,unknown>={}):Promise<any>{
    if(op==="conversation.find"&&!history)return Promise.reject(unavailable())
    if(awaiting||stage!=="active"||!pipe.writable||Object.hasOwn(fields,"op"))return Promise.reject(unavailable())
    const frame=JSON.stringify({op,...fields})+"\n"
    if(Buffer.byteLength(frame)>4096)return Promise.reject(unavailable())
    return new Promise((resolve,reject)=>{
      awaiting={op,resolve,reject}
      deadline=setTimeout(close,op==="desktop.handoff"?15_000:8_000)
      try{pipe.write(frame)}catch{close()}
    })
  }
  return {request,close,get history(){return history},get validUntil(){return validUntil}}
}
export type RuntimeChannel=ReturnType<typeof desktopChannel>
