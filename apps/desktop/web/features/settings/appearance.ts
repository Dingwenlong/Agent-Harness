export const modes = { system:"跟随系统", light:"浅色", dark:"深色" }
export const sizes = {
  compact: ["紧凑",14,13,12], standard: ["标准",16,14,13], large: ["大号",18,16,15],
} as const
export const fonts = {
  system: ["系统默认", '"Segoe UI Variable Text","Segoe UI","Microsoft YaHei UI",system-ui,sans-serif'],
  yahei: ["微软雅黑", '"Microsoft YaHei","Microsoft YaHei UI",sans-serif'],
  deng: ["等线", '"DengXian","Microsoft YaHei",sans-serif'],
  song: ["宋体", '"SimSun","Songti SC",serif'],
  kai: ["楷体", '"KaiTi","Kaiti SC",serif'],
} as const
export const codeFonts = {
  consolas: ["Consolas", 'Consolas,"Microsoft YaHei UI",monospace'],
  cascadia: ["Cascadia Mono", '"Cascadia Mono",Consolas,monospace'],
  courier: ["Courier New", '"Courier New",monospace'],
} as const

export const colors = {accent:"强调色", paper:"背景", ink:"前景"}
export const palettes = {
  centaurus: { name:"Centaurus",
    light:{accent:"#245AD4",paper:"#FFFFFF",ink:"#191D27"},
    dark:{accent:"#8EB4FF",paper:"#16181D",ink:"#F2F4F9"} },
  xcode: { name:"Xcode",
    light:{accent:"#0E0EFF",paper:"#FFFFFF",ink:"#000000"},
    dark:{accent:"#8FAAFF",paper:"#1D1D20",ink:"#F5F5F7"} },
  pine: { name:"松林",
    light:{accent:"#00765B",paper:"#F6FAF7",ink:"#16332C"},
    dark:{accent:"#64D6AE",paper:"#10241F",ink:"#E1F4EA"} },
  amber: { name:"暖砂",
    light:{accent:"#A4461D",paper:"#FFFAF0",ink:"#382618"},
    dark:{accent:"#FFAF7B",paper:"#281F1C",ink:"#F5E6D6"} },
}
export const accentPresets = {"#2563EB":"蓝色","#8651CB":"紫色","#008761":"绿色","#CF601B":"橙色"}
export function accentChoice(current:string,base:string) {
  return current===base ? "default" : Object.hasOwn(accentPresets,current) ? current : "custom"
}
export type ColorKey = keyof typeof colors
export type Palette = Record<ColorKey,string>
type Settings = {
  mode:keyof typeof modes
  theme:keyof typeof palettes
  font:keyof typeof fonts
  codeFont:keyof typeof codeFonts
  size:keyof typeof sizes
}
export type Appearance = Settings & { overrides: Record<string,Partial<Palette>> }
export const defaults: Appearance = {
  mode:"system", theme:"centaurus", font:"system", codeFont:"consolas", size:"standard", overrides:{}
}
export const choices = {mode:modes,theme:palettes,font:fonts,codeFont:codeFonts,size:sizes}
export const keys = <T extends object>(obj:T) => Object.keys(obj) as (keyof T)[]
export function select(p:Appearance, key:keyof Settings, value:string):Appearance {
  return Object.hasOwn(choices[key],value) ? {...p,[key]:value} : p
}
export function resolve(p:Appearance, dark:boolean) {
  const mode = p.mode==="system" ? dark?"dark":"light" : p.mode
  const key = p.theme+"."+mode
  const base = palettes[p.theme][mode]
  return { mode, key, base, palette: {...base,...p.overrides[key]} }
}
function rgb(hex:string) {
  return [1,3,5].map(i=>parseInt(hex.slice(i,i+2),16))
}
function mix(from:string,to:string,weight:number) {
  const other = rgb(to)
  return "#"+rgb(from).map((v,i)=>Math.round(v+(other[i]-v)*weight).toString(16).padStart(2,"0")).join("")
}
function luminance(color:string) {
  const [r,g,b] = rgb(color).map(c=>c/255)
    .map(c=>c<=0.04045 ? c/12.92 : ((c+0.055)/1.055)**2.4)
  return 0.2126*r+0.7152*g+0.0722*b
}
function contrast(a:string,b:string) {
  const x=luminance(a),y=luminance(b)
  return (Math.max(x,y)+0.05)/(Math.min(x,y)+0.05)
}
function readable(color:string,background:string,toward:string) {
  for(let i=0;i<=20;i++){
    const result=mix(color,toward,i/20)
    if(contrast(result,background)>=4.5)return result
  }
  return toward
}
export function validHex(value:unknown):value is string {
  return typeof value==="string" && /^#[0-9a-f]{6}$/i.test(value)
}
export function changeColor(p:Appearance,dark:boolean,name:ColorKey,value:string) {
  if(!validHex(value))return
  const {key,base,palette}=resolve(p,dark)
  const next={...palette,[name]:value.toUpperCase()}
  if(contrast(next.ink,next.paper)<4.5)return
  const custom={...p.overrides[key],[name]:next[name]}
  if(next[name]===base[name])delete custom[name]
  return {...p,overrides:{...p.overrides,[key]:custom}}
}

// Only accept known presets, font identifiers and six-digit RGB values from disk.
export function parseAppearance(raw:unknown):Appearance {
  if(!raw || typeof raw!=="object")return defaults
  const obj=raw as Record<string,unknown>
  let p=defaults
  for(const k of keys(choices))if(typeof obj[k]==="string")p=select(p,k,obj[k])
  const overrides:Appearance["overrides"]={}
  if(obj.overrides && typeof obj.overrides==="object"){
    for(const theme of keys(palettes))for(const mode of ["light","dark"] as const){
      const key=theme+"."+mode
      const source=(obj.overrides as Record<string,unknown>)[key]
      if(!source || typeof source!=="object")continue
      const clean:Partial<Palette>={}
      for(const c of keys(colors)){
        const value=(source as Record<string,unknown>)[c]
        if(validHex(value))clean[c]=value.toUpperCase()
      }
      const {paper,ink}={...palettes[theme][mode],...clean}
      if(contrast(paper,ink)>=4.5)overrides[key]=clean
    }
  }
  return {...p,overrides}
}

export function resolvedSurfaceColors(p:Appearance,systemDark:boolean) {
  const {mode,palette}=resolve(p,systemDark)
  const {paper,ink,accent}=palette
  const dark=mode==="dark"
  const tint=mix(paper,accent,dark ? .16 : .09)
  return {
    accent:readable(accent,tint,ink).toUpperCase(),
    fill:readable(accent,"#ffffff","#000000").toUpperCase(),
    paper:paper.toUpperCase(),
    ink:ink.toUpperCase(),
  }
}

export function applyAppearance(p:Appearance,systemDark:boolean) {
  const el=document.documentElement
  const {mode,palette}=resolve(p,systemDark)
  const {paper,ink,accent}=palette
  const dark=mode==="dark"
  el.dataset.theme=mode
  el.dataset.palette=p.theme
  el.dataset.reading=p.size
  el.style.colorScheme=mode
  const normal=p.theme==="centaurus" && !p.overrides["centaurus."+mode]?.paper && !p.overrides["centaurus."+mode]?.ink
  const sheet=normal ? (dark?"#101216":"#F7F8FA") : mix(paper,dark?"#000000":ink,dark ? .18 : .035)
  const tint=mix(paper,accent,dark ? .16 : .09)
  const primary=readable(accent,tint,ink)
  const fill=readable(accent,"#ffffff","#000000")
  const vars:Record<string,string>={
    paper,ink,sheet,tint,primary,accent:fill,
    "highlight":accent,
    "preview-light":resolve({...p,mode:"light"},false).palette.accent,
    "preview-dark":resolve({...p,mode:"dark"},true).palette.accent,
    "ui-font":fonts[p.font][1],"code-font":codeFonts[p.codeFont][1],
    secondary:readable(mix(paper,ink,.79),sheet,ink),
    muted:readable(mix(paper,ink,.65),sheet,ink),
    stroke:mix(paper,ink,dark ? .16 : .10), edge:mix(paper,ink,.17),
    hover:mix(sheet,ink,.055),
  }
  for(const [key,value] of Object.entries(vars))el.style.setProperty("--"+key,value)
}
