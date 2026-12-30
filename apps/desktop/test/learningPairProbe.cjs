// Prepended only to a disposable copy of the product main. Count IPC types,
// never record arguments. No method or gate is exposed to the renderer.
;(()=>{
  const {app,ipcMain}=require("electron")
  const assert=require("node:assert/strict")
  const {realpathSync}=require("node:fs")
  const {tmpdir}=require("node:os")
  const {basename,dirname,join}=require("node:path")
  const root=realpathSync(process.env.CENTAURUS_PAIR_ROOT)
  assert.match(basename(root),/^centaurus-b3-pair-[a-zA-Z0-9]{6}$/)
  assert.equal(dirname(root),realpathSync(tmpdir()))
  assert(app.isPackaged&&app.commandLine.hasSwitch("user-data-dir"))
  assert.equal(realpathSync(app.getPath("userData")),join(root,"profile"))
  // Start with an empty browser navigation store, then retain the real
  // selection across a cold restart. The profile and both databases stay put.
  const browser=join(root,"session-probe")
  assert.equal(realpathSync(browser),browser)
  app.setPath("sessionData",browser)
  let release
  const gate=new Promise(resolve=>{release=resolve})
  const trace=app.pairTrace={opens:0,finished:0,releases:0,lists:0}
  app.resumePairSession=release
  const original=ipcMain.handle.bind(ipcMain)
  ipcMain.handle=(name,handler)=>{
    if(!["project-open-session","project-release-session","project-sessions"].includes(name))return original(name,handler)
    return original(name,async(...args)=>{
      if(name==="project-open-session"){
        trace.opens++
        let timer
        try{
          await Promise.race([gate,new Promise((_,reject)=>{
            timer=setTimeout(()=>reject(Error("session probe timeout")),30000)
          })])
        }finally{clearTimeout(timer)}
        const result=await handler(...args)
        trace.finished++
        return result
      }
      if(name==="project-release-session")trace.releases++
      else trace.lists++
      return handler(...args)
    })
  }
})();
