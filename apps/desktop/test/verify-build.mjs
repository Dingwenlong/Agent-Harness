import assert from "node:assert/strict"
import {randomUUID} from "node:crypto"
import {createRequire} from "node:module"
import {createBuildInfo,verifyPair} from "../verify-build.mjs"

// Offline fixtures only. Never launch a daemon, a model, or Electron.
const {version} = createRequire(import.meta.url)("../package.json")
const expected = {version,protocol:"task_space_v1",schema:8,supported_schemas:[8,9,10,11]}
const hash = "d".repeat(64)
const current = {...expected,daemonSha256:hash}
const front = await createBuildInfo(new URL("./missing-"+randomUUID(),import.meta.url))
assert.deepEqual(front,{...expected,daemonSha256:null})

function rejected(fn) {
  assert.throws(fn,error => error.message.includes("cargo build --release --locked -p agent-daemon") &&
    error.message.includes("npm --prefix apps/desktop run build"))
}
let probes = 0
const read = () => {probes++;return expected}
for (const bad of [null,{},front,{...current,daemonSha256:"c".repeat(64)},
  {...current,version:"0.0.0"},{...current,schema:7},{...current,schema:"8"},{...current,protocol:"old"}])
  rejected(() => verifyPair(bad,hash,read))
rejected(() => verifyPair(front,null,read))
rejected(() => verifyPair({...current,daemonSha256:"invalid"},"invalid",read))
assert.equal(probes,0,"never run a binary that does not match this desktop")
for (const bad of [null,{}, {...expected,schema:6},{...expected,version:"0.0.0"},{...expected,protocol:"old"}])
  rejected(() => verifyPair(current,hash,()=>bad))
// A self-consistent pair from an old release must fail too.
rejected(() => verifyPair({...current,schema:6},hash,()=>({...expected,schema:6})))
verifyPair(current,hash,read)
assert.equal(probes,1)
const legacy={version,protocol:"task_space_v1",schema:8,daemonSha256:hash}
rejected(()=>verifyPair(legacy,hash,()=>legacy))
for(const supported_schemas of [undefined,[8],[9],[8,9],[8,10],[9,10],[8,9,10],[8,10,11],[8,9,10,11,12],[8,10,9,11],"8,9,10,11",null]) {
  rejected(()=>verifyPair(current,hash,()=>({...expected,supported_schemas})))
  rejected(()=>verifyPair({...current,supported_schemas},hash,read))
  rejected(()=>verifyPair({...current,supported_schemas},hash,()=>({...expected,supported_schemas})))
}
rejected(()=>verifyPair({...current,schema:11},hash,()=>({...expected,schema:11})))
assert.equal(probes,1,"a mismatched renderer must not probe the daemon")
console.log("Desktop build identity, CTSK schema and daemon pairing passed")
