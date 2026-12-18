import { contextBridge, ipcRenderer } from "electron"

contextBridge.exposeInMainWorld("personalText",{
  request:(method:string,p:object={})=>ipcRenderer.invoke("personal-text-rpc",method,p)
})
