const inherited={length:"先给结论",format:"清单"}
const present={}
function showDefaults(){
  const values=Object.keys(inherited).filter(k=>!present[k]).map(k=>inherited[k])
  one("#inherited").textContent=values.length?"沿用个人偏好 · "+values.join("、")+"（仅本机）":"两项均已在本会话单独设置"
}
for(const b of all("[data-switch]")){
  b.setAttribute("aria-pressed","false")
  b.onclick=e=>{
    e.stopPropagation()
    const {switch:key,value}=b.dataset
    present[key]=value===present[key]?"":value
    choose(key,present[key])
    showDefaults()
  }
}
const noteInput=one('input[aria-label="本机偏好"]')
const noteSave=one('[data-open="confirm-note"]')
function validate(){
  const value=noteInput.value.trim()
  noteSave.disabled=!value||[...value].length>240||new TextEncoder().encode(value).length>720
}
noteInput.oninput=validate
validate()
one("#accept-note").onclick=()=>{
  one("#custom-note").hidden=false
  one("#custom-note").textContent=noteInput.value.trim()
  one("#confirm-note").close()
  noteInput.value=""
  validate()
}
