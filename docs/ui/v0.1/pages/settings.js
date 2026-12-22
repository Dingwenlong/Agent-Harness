choose("size","16")
one("#palette").onchange=e=>{
  const value=["#245ad4","#1672ce","#137568","#96552d"][e.target.selectedIndex]
  root.style.setProperty("--primary",value)
  one('[data-color="primary"]').value=value
}
for(const field of all("[data-color]"))field.oninput=()=>root.style.setProperty("--"+field.dataset.color,field.value)
for(const field of all("[data-font]"))field.onchange=()=>{
  const key=field.getAttribute("aria-label")
  const dest=key==="代码字体"?one("code"):root
  dest.style.fontFamily=field.value==="系统默认"?"":field.value
}

const sections=all('[data-switch="settings"]')
if(["#models","#data"].includes(location.hash))choose("settings",location.hash.slice(1))
for(const [i,button] of sections.entries())button.onkeydown=e=>{
  if(!["ArrowUp","ArrowDown"].includes(e.key))return
  e.preventDefault()
  const next=sections[(i+(e.key==="ArrowUp"?-1:1)+sections.length)%sections.length]
  next.click()
  next.focus()
}
