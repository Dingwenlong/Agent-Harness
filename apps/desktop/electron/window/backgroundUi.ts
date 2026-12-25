import {Menu,type Tray,type MessageBoxOptions} from "electron"
import {listenLocale,text} from "../../shared/uiLocale"

// The live tray follows locale changes. Open dialogs keep their initial copy.
export function localizeTray(tray:Tray,restore:()=>void,quit:()=>void){
  const sync=()=>{
    tray.setToolTip(text("tray.title"))
    tray.setContextMenu(Menu.buildFromTemplate([
      {label:text("tray.show"),click:restore},
      {label:text("tray.quit"),click:quit},
    ]))
  }
  sync()
  return listenLocale(sync)
}

export function exitQuestion():MessageBoxOptions{
  return {
    title:text("exit.title"),message:text("exit.question"),detail:text("exit.detail"),
    type:"question",buttons:[text("common.cancel"),text("exit.continue"),text("exit.stop")],
    defaultId:0,cancelId:0,noLink:true,
  }
}
