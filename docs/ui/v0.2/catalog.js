const links=[...document.querySelectorAll("nav a[data-id]")]
const frame=document.querySelector("iframe")
const stage=document.querySelector("#stage")
const size=document.querySelector("select")
const find=document.querySelector("input")
const get=id=>document.getElementById(id)
const decode=name=>links.find(link=>link.dataset.id===name)
let current
function show(link,navigate=true){
  if(!link||link===current)return
  current=link
  for(const a of links)a.removeAttribute("aria-current")
  link.setAttribute("aria-current","page")
  get("name").textContent=link.textContent
  get("description").textContent=link.dataset.summary
  get("spec").href="pages/"+link.dataset.id+".md"
  get("open").href=link.href
  if(navigate)frame.src=link.href
}
for(const a of links)a.onclick=e=>{
  if(e.ctrlKey||e.metaKey||e.shiftKey)return
  e.preventDefault()
  location.hash=a.dataset.id
  show(a)
}
function pick(){
  const link=decode(location.hash.slice(1))||decode("personal-space")
  show(link)
  if(!link.hidden)link.scrollIntoView({block:"nearest"})
}
window.addEventListener("hashchange",pick)
window.addEventListener("message",e=>{
  if(e.source!==frame.contentWindow)return
  const link=decode(e.data?.screen)
  if(link&&link!==current){
    show(link,false)
    location.replace("#"+link.dataset.id)
  }
})
find.oninput=()=>{
  const query=find.value.trim().toLowerCase()
  for(const a of links)a.hidden=!(a.textContent+" "+a.dataset.terms+" "+a.dataset.id).toLowerCase().includes(query)
  for(const group of document.querySelectorAll("nav section"))group.hidden=!group.querySelector("a:not([hidden])")
  const count=links.filter(a=>!a.hidden).length
  get("count").textContent=count
  get("miss").hidden=count>0
}
find.onkeydown=e=>{
  if(e.key==="Enter")links.find(a=>!a.hidden)?.click()
  if(e.key==="Escape"){find.value="";find.oninput()}
}
function layout(){
  const width=Number(size.value)||stage.clientWidth
  const scale=stage.clientWidth/width
  if(!scale)return
  frame.style.width=width+"px"
  frame.style.height=Math.ceil(stage.clientHeight/scale)+"px"
  frame.style.transform="scale("+scale+")"
}
size.onchange=layout
if(innerWidth<800)size.value="0"
new ResizeObserver(layout).observe(stage)
pick()
