// 编辑只作用于这个页面实例。带入操作不会将输入写进 URL 或其他文档。
const hasSession=location.hash!=="#empty"
if(!hasSession)one('main a[href="session-memory.html"]').closest("section").hidden=true
const notes=hasSession?["我的读者是产品经理，技术术语请附上解释。"]:[]
const editor=one("#edit"), field=one("#edit textarea"), save=one("#save")
let index, action
const cleanNote=()=>field.value.trim()
function check(){
  const n=[...cleanNote()].length
  save.disabled=action!=="remove"&&(!n||n>240||/[\p{Cc}\p{Cs}\p{Cf}\p{Zl}\p{Zp}]/u.test(cleanNote()))
  one("#editor-tip").textContent=action==="remove"?"移除后，已带入的会话和本机历史版本会保留。":
    (action==="apply"?"仅预填本机偏好。桌面端另需保存确认。":"只保存在本页，刷新后还原。")+"　"+n+" / 240"
}
function showEditor(next, i){
  action=next
  index=i
  field.value=notes[i]??""
  field.readOnly=next==="remove"
  const [title,button]={add:["添加记忆","保存记忆"],edit:["编辑记忆","保存记忆"],
    remove:["移除记忆","确认移除"],apply:["个人项目 · 当前会话的本机偏好","预览带入"]}[next]
  one("#editor-title").textContent=title
  save.textContent=button
  check()
  editor.showModal()
  if(!field.readOnly)field.focus()
}
function renderNotes(){
  const list=one("#notes"), filter=one("#note-filter")
  list.replaceChildren()
  one("#count").textContent=notes.length||""
  one("#scope").hidden=!notes.length
  one("#scope").textContent=(hasSession?"选一条带入「个人项目」当前会话，确认后才生效。":"打开一个会话后，可以从这里挑选记忆带入。")+(notes.length===32?" 已达 32 条上限。":"")
  one("#memory-empty").hidden=!!notes.length
  one("#add").disabled=notes.length>=32
  filter.hidden=notes.length<=5
  notes.forEach((value,i)=>{
    if(!filter.hidden&&!value.toLowerCase().includes(filter.value.trim().toLowerCase()))return
    const row=document.createElement("div")
    row.innerHTML=svg("bookmark")+'<span class="grow"></span><div class="row"></div>'
    row.querySelector("span").textContent=value
    for(const [key,title,icon] of [["apply","带入会话"],["edit","编辑记忆","home"],["remove","移除记忆","trash"]]){
      if(key==="apply"&&!hasSession)continue
      const button=document.createElement("button")
      button.title=title
      button.setAttribute("aria-label",title)
      if(icon)button.innerHTML=svg(icon)
      else {button.className="text";button.textContent=title+" ↗"}
      button.onclick=()=>showEditor(key,i)
      row.lastChild.append(button)
    }
    list.append(row)
  })
  if(notes.length&&!list.childElementCount)list.textContent="没有找到相关记忆。"
}
one("#add").onclick=()=>showEditor("add",-1)
field.oninput=check
one("#note-filter").oninput=renderNotes
save.onclick=()=>{
  if(action==="apply")toast("已预览带入，未改动会话或个人记忆。")
  else{
    if(action==="add")notes.unshift(cleanNote())
    if(action==="edit")notes[index]=cleanNote()
    if(action==="remove")notes.splice(index,1)
    one("#note-filter").value=""
    renderNotes()
  }
  editor.close()
}
choose("length",hasSession?"concise":"auto")
choose("format",hasSession?"list":"auto")
renderNotes()
