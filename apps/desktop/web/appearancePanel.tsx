import React, { useEffect, useLayoutEffect, useState } from "react"
import {
  accentChoice, accentPresets, applyAppearance, changeColor, codeFonts, colors, defaults, fonts, keys, modes,
  palettes, parseAppearance, resolve, resolvedSurfaceColors, select, sizes, validHex, type Appearance, type ColorKey,
} from "./appearance"
import "./appearance.css"

const storageKey="centaurus.appearance.v1"
function loadPreferences():Appearance {
  try {
    const saved=localStorage.getItem(storageKey)
    if(saved)return parseAppearance(JSON.parse(saved))
    return parseAppearance({mode:localStorage.getItem("centaurus.theme"),size:localStorage.getItem("centaurus.readingSize")})
  } catch { return defaults }
}

export function useAppearance() {
  const [prefs, setPrefs]=useState(loadPreferences)
  const [systemDark, setDark]=useState(()=>matchMedia("(prefers-color-scheme: dark)").matches)
  const [saved, setSaved]=useState(true)
  const {mode}=resolve(prefs,systemDark)
  const surface=resolvedSurfaceColors(prefs,systemDark)
  useEffect(()=>{
    const media=matchMedia("(prefers-color-scheme: dark)")
    const sync=()=>setDark(media.matches)
    media.addEventListener("change",sync)
    sync()
    return ()=>media.removeEventListener("change",sync)
  },[])
  useLayoutEffect(()=>applyAppearance(prefs,systemDark),[prefs,systemDark])
  useLayoutEffect(()=>{
    void window.harness.setCaptionTheme(mode,prefs.size,surface,prefs.mode==="system").catch(()=>{})
  },[mode,prefs.mode,prefs.size,surface.accent,surface.fill,surface.paper,surface.ink])

  function update(value:Appearance){
    setPrefs(value)
    try {
      localStorage.setItem(storageKey,JSON.stringify(value))
      setSaved(true)
    } catch { setSaved(false) }
  }
  return {prefs,systemDark,saved,update}
}

function ColorField({name, value, commit}:{name:ColorKey;value:string;commit:(value:string)=>boolean}) {
  const [draft, edit]=useState(value)
  const [error, warn]=useState("")
  const label=colors[name]
  useEffect(()=>{edit(value);warn("")},[value])
  function save(input:string){
    const hex=input.trim().toUpperCase().replace(/^#?/,"#")
    if(hex===value){edit(value);warn("");return}
    if(!validHex(hex))warn("请输入 6 位十六进制颜色")
    else if(!commit(hex))warn("前景和背景太接近，请换一个颜色")
    else {edit(hex);warn("");return}
    edit(value)
  }
  return <div className="color-field" data-field={name}>
    <div className="color-pill">
      <input type="color" aria-label={"选择"+label} value={value} onChange={e=>save(e.target.value)}/>
      <input type="text" aria-label={label+" HEX"} spellCheck={false} maxLength={7}
        value={draft} onChange={e=>edit(e.target.value)} onBlur={e=>save(e.target.value)}
        onKeyDown={e=>{
          if(e.nativeEvent.isComposing)return
          if(e.key==="Enter"){e.preventDefault();e.currentTarget.blur()}
          if(e.key==="Escape"){e.stopPropagation();edit(value);warn("")}
        }}/>
    </div>
    <small role="status" hidden={!error}>{error}</small>
  </div>
}

const hints={accent:"用于高亮和选中的控件",paper:"工作区的主背景色",ink:"主要文字的颜色"}
export function AppearancePanel({appearance}:{appearance:ReturnType<typeof useAppearance>}) {
  const {prefs,systemDark,saved,update}=appearance
  const {key,mode,palette,base}=resolve(prefs,systemDark)
  const size=sizes[prefs.size]
  const choose=(name:Parameters<typeof select>[1],value:string)=>update(select(prefs,name,value))
  const color=(name:ColorKey,value:string)=>{
    const next=changeColor(prefs,systemDark,name,value)
    if(next)update(next)
    return !!next
  }
  return <section className="appearance" aria-label="外观">
    <h2>外观</h2>
    <div className="pref-row mode-row">
      <div><h3>颜色模式</h3><p>选择浅色、深色或跟随系统</p></div>
      <div className="mode-cards" role="group" aria-label="颜色模式">
        {keys(modes).map(k=><button type="button" key={k} title={modes[k]} aria-label={modes[k]}
          data-mode={k} aria-pressed={prefs.mode===k} onClick={()=>choose("mode",k)}>
          <span className="mode-screen" aria-hidden="true"><i/><i/></span>
        </button>)}
      </div>
    </div>
    <div className="pref-row">
      <div><h3>主题</h3><p>每个主题分别保存浅色和深色配色</p></div>
      <div className="theme-picker"><span aria-hidden="true">Aa</span>
        <select aria-label="主题" value={prefs.theme} onChange={e=>choose("theme",e.target.value)}>
          {keys(palettes).map(k=><option key={k} value={k}>{palettes[k].name}</option>)}
        </select>
      </div>
    </div>
    {keys(colors).map(name=><div className="pref-row" key={key+name}>
      <div><h3>{colors[name]}</h3><p>{hints[name]}</p></div>
      <div className="color-tools">
        {name==="accent" && <select aria-label="强调色预设" value={accentChoice(palette.accent,base.accent)}
          onChange={e=>{
            if(e.target.value==="custom") document.querySelector<HTMLInputElement>('[data-field="accent"] input[type=color]')?.click()
            else color("accent",e.target.value==="default"?base.accent:e.target.value)
          }}>
          <option value="default">主题色</option>
          {keys(accentPresets).map(hex=><option value={hex} key={hex}>{accentPresets[hex]}</option>)}
          <option value="custom">自定义</option>
        </select>}
        <ColorField name={name} value={palette[name]} commit={hex=>color(name,hex)}/>
      </div>
    </div>)}
    <div className="pref-row">
      <div><h3>字体</h3><p>用于菜单、控件和正文</p></div>
      <select aria-label="界面字体" value={prefs.font} onChange={e=>choose("font",e.target.value)}>
        {keys(fonts).map(k=><option key={k} value={k}>{fonts[k][0]}</option>)}
      </select>
    </div>
    <div className="pref-row">
      <div><h3>阅读字号</h3><p>正文 {size[1]} px · 辅助文字 {size[3]} px</p></div>
      <div className="pref-choice" role="radiogroup" aria-label="阅读字号">
        {keys(sizes).map(id=><label key={id}>
          <input type="radio" name="reading" value={id} checked={prefs.size===id} onChange={()=>choose("size",id)}/>
          {sizes[id][0]}
        </label>)}
      </div>
    </div>
    <div className="type-preview" aria-live="polite">
      两件商品的总价为 6 元。<code>return price * count</code>
      <small>{palettes[prefs.theme].name} · {modes[mode]} · {fonts[prefs.font][0]} · {size[1]} px</small>
    </div>
    <div className="appearance-footer">
      <details><summary>高级</summary>
        <label>代码字体
          <select aria-label="代码字体" value={prefs.codeFont} onChange={e=>choose("codeFont",e.target.value)}>
            {keys(codeFonts).map(k=><option key={k} value={k}>{codeFonts[k][0]}</option>)}
          </select>
        </label>
      </details>
      <button type="button" className="pref-reset" onClick={()=>update(defaults)}>重置外观</button>
    </div>
    {!saved&&<p role="alert">外观设置未能保存，仅在当前窗口生效。</p>}
  </section>
}
