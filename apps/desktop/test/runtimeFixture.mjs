// Isolated debug daemon built with --features runtime-isolation. The private
// parent of these scratch profiles must already have an owner-only DACL.
import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {createHash} from "node:crypto"
import {createReadStream} from "node:fs"
import {createRequire} from "node:module"
import {copyFile,cp,lstat,mkdir,mkdtemp,readFile,readdir,realpath,writeFile} from "node:fs/promises"
import {tmpdir} from "node:os"
import {basename,dirname,isAbsolute,join,relative,resolve} from "node:path"

const testDaemon=process.env.CENTAURUS_TEST_DAEMON
if(testDaemon)assert(isAbsolute(testDaemon))
export const isolated=process.argv[2]==="--isolated"?resolve(process.argv[3]):
  process.argv.length===2?testDaemon:undefined
export async function fixtureExecutable(base,profile){
  if(!isolated)return process.argv[2]
  const desktop=await pairedDesktop(base,profile)
  await desktop.seal()
  return desktop.exe
}

export async function initializeFixture(base,profile,config=join(base,"application")){
  if(!isolated)return
  await mkdir(config,{recursive:true})
  await mkdir(profile)
  initialize(isolated,profile,config)
}

// Existing Electron suites exercise the original desktop binary. Only seed
// the empty task ledger, once per fresh profile, before any Studio data.
export async function initializeDesktopProfile(base,profile,daemon=testDaemon){
  if(!daemon)return
  assert(isAbsolute(daemon))
  assert.match(basename(base),/^(?:centaurus|harness|agent)-[a-z0-9-]+-[a-zA-Z0-9]{6}$/)
  assert((await lstat(base)).isDirectory())
  assert.equal(relative(await realpath(tmpdir()),dirname(await realpath(base))),"")
  assert.equal(dirname(resolve(profile)),resolve(base))
  assert(!/[\r\n]/.test(profile))
  await mkdir(profile,{recursive:true})
  assert((await lstat(profile)).isDirectory())
  assert.deepEqual(await readdir(profile),[])
  const config=await mkdtemp(join(base,"test-app-"))
  initialize(daemon,profile,config)
  assert((await lstat(join(profile,"project-tasks","tasks.sqlite3"))).isFile())
}

function initialize(daemon,profile,config){
  const result=spawnSync(daemon,["runtime","serve","--init","--profile-stdin","--test-app-root",config],{
    input:profile+"\nshutdown\n",windowsHide:true,shell:false,encoding:"utf8",timeout:30000,
  })
  if(result.error)throw result.error
  assert.equal(result.status,0,result.stdout)
  assert.equal(JSON.parse(result.stdout).type,"ready")
}

export async function isolatedDesktop(base,profile){
  if(!isolated)return "."
  await initializeFixture(base,profile)
  const target=join(base,"target","release")
  await mkdir(target,{recursive:true})
  await copyFile(isolated,join(target,"agent-daemon.exe"))
  const dir=join(base,"apps","desktop")
  await mkdir(dir,{recursive:true})
  await cp("dist",join(dir,"dist"),{recursive:true})
  await copyFile("package.json",join(dir,"package.json"))
  return dir
}

async function sha(path){
  const hash=createHash("sha256")
  for await(const chunk of createReadStream(path))hash.update(chunk)
  return hash.digest("hex")
}

// Prepare the same on-disk pairing inputs as package-win.mjs. The application
// is disposable, the provider channels disabled, and all files stay in one test
// directory. A feature-gated daemon must also accept explicit test isolation.
export async function pairedDesktop(base,profile,fresh=false){
  assert(isolated)
  const runtime=createRequire(import.meta.url)("electron")
  const dest=join(base,"package"),exe=join(dest,"Centaurus.exe")
  const resources=join(dest,"resources"),app=join(resources,"app")
  const config=join(resources,"runtime-test-app-root")
  const binary=join(resources,"agent-daemon.exe")
  await mkdir(dest)
  await cp(dirname(runtime),dest,{recursive:true,
    filter:path=>path!==runtime&&!path.endsWith("default_app.asar")})
  await copyFile(runtime,exe)
  await copyFile(isolated,binary)
  await mkdir(app)
  await cp("dist",join(app,"dist"),{recursive:true})
  const {version}=JSON.parse(await readFile("package.json","utf8"))
  await writeFile(join(app,"package.json"),JSON.stringify({
    name:"agent-harness-desktop",productName:"Centaurus",version,main:"dist/main.cjs"
  }))
  await writeFile(join(resources,"edition.json"),JSON.stringify({edition:"lite",components:[]}))
  for(const name of ["personal-text.disabled","personal-connect.disabled"])await writeFile(join(resources,name),"",{flag:"wx"})
  if(fresh)await mkdir(config)
  else await initializeFixture(base,profile,config)
  const digest=name=>sha(join(app,"dist",name))
  async function seal(){
    const text_files={}
    for(const name of ["textPreload.cjs","reviewPreload.cjs","text.html","text.js","text.css","review.html","review.css"])
      text_files[name]=await digest(name)
    await writeFile(join(resources,"personal-preview.json"),JSON.stringify({
      text_capability:"personal_text_v1",text_files,capability:"plan_connect_v1",channel:"personal-local-preview",
      desktop:await sha(exe),daemon:await sha(binary),main:await digest("main.cjs"),preload:await digest("preload.cjs"),
      web:await digest("app.js"),html:await digest("index.html"),
    },null,2)+"\n",{flag:"wx"})
  }
  return {exe,app,config,seal}
}
