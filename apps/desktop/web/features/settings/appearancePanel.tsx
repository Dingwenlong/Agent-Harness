import {text as tr} from "../../../shared/uiLocale"
import {LanguagePicker} from "./locale"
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
  const [error, warn]=useState<""|"settings.invalidHex"|"settings.lowContrast">("")
  const label=tr("settings."+name)
  useEffect(()=>{edit(value);warn("")},[value])
  function save(input:string){
    const hex=input.trim().toUpperCase().replace(/^#?/,"#")
    if(hex===value){edit(value);warn("");return}
    if(!validHex(hex))warn("settings.invalidHex")
    else if(!commit(hex))warn("settings.lowContrast")
    else {edit(hex);warn("");return}
    edit(value)
  }
  return <div className="color-field" data-field={name}>
    <div className="color-pill">
      <input type="color" aria-label={tr("settings.pick",{color:label})} value={value} onChange={e=>save(e.target.value)}/>
      <input type="text" aria-label={label+" HEX"} spellCheck={false} maxLength={7}
        value={draft} onChange={e=>edit(e.target.value)} onBlur={e=>save(e.target.value)}
        onKeyDown={e=>{
          if(e.nativeEvent.isComposing)return
          if(e.key==="Enter"){e.preventDefault();e.currentTarget.blur()}
          if(e.key==="Escape"){e.stopPropagation();edit(value);warn("")}
        }}/>
    </div>
    <small role="status" hidden={!error}>{error&&tr(error)}</small>
  </div>
}

const themeLabel=(id:keyof typeof palettes)=>id==="pine"||id==="amber"?tr("settings."+id):palettes[id].name
const fontLabel=(id:keyof typeof fonts)=>id==="system"?tr("settings.fontSystem"):fonts[id][0]
const accentKey={"#2563EB":"blue","#8651CB":"purple","#008761":"green","#CF601B":"orange"}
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
  return <section className="appearance" aria-label={tr("settings.appearance")}>
    <h2>{tr("settings.appearance")}</h2>
    <LanguagePicker/>
    <div className="pref-row mode-row">
      <div><h3>{tr("settings.colorMode")}</h3><p>{tr("settings.colorHint")}</p></div>
      <div className="mode-cards" role="group" aria-label={tr("settings.colorMode")}>
        {keys(modes).map(k=><button type="button" key={k} title={tr("settings."+k)} aria-label={tr("settings."+k)}
          data-mode={k} aria-pressed={prefs.mode===k} onClick={()=>choose("mode",k)}>
          <span className="mode-screen" aria-hidden="true"><i/><i/></span>
        </button>)}
      </div>
    </div>
    <div className="pref-row">
      <div><h3>{tr("settings.theme")}</h3><p>{tr("settings.themeHint")}</p></div>
      <div className="theme-picker"><span aria-hidden="true">Aa</span>
        <select aria-label={tr("settings.theme")} value={prefs.theme} onChange={e=>choose("theme",e.target.value)}>
          {keys(palettes).map(k=><option key={k} value={k}>{themeLabel(k)}</option>)}
        </select>
      </div>
    </div>
    {keys(colors).map(name=><div className="pref-row" key={key+name}>
      <div><h3>{tr("settings."+name)}</h3><p>{tr("settings."+name+"Hint")}</p></div>
      <div className="color-tools">
        {name==="accent" && <select aria-label={tr("settings.accentPreset")} value={accentChoice(palette.accent,base.accent)}
          onChange={e=>{
            if(e.target.value==="custom") document.querySelector<HTMLInputElement>('[data-field="accent"] input[type=color]')?.click()
            else color("accent",e.target.value==="default"?base.accent:e.target.value)
          }}>
          <option value="default">{tr("settings.default")}</option>
          {keys(accentPresets).map(hex=><option value={hex} key={hex}>{tr("settings."+accentKey[hex])}</option>)}
          <option value="custom">{tr("settings.custom")}</option>
        </select>}
        <ColorField name={name} value={palette[name]} commit={hex=>color(name,hex)}/>
      </div>
    </div>)}
    <div className="pref-row">
      <div><h3>{tr("settings.font")}</h3><p>{tr("settings.fontHint")}</p></div>
      <select aria-label={tr("settings.fontField")} value={prefs.font} onChange={e=>choose("font",e.target.value)}>
        {keys(fonts).map(k=><option key={k} value={k}>{fontLabel(k)}</option>)}
      </select>
    </div>
    <div className="pref-row">
      <div><h3>{tr("settings.size")}</h3><p>{tr("settings.sizeHint",{body:size[1],extra:size[3]})}</p></div>
      <div className="pref-choice" role="radiogroup" aria-label={tr("settings.size")}>
        {keys(sizes).map(id=><label key={id}>
          <input type="radio" name="reading" value={id} checked={prefs.size===id} onChange={()=>choose("size",id)}/>
          {tr("settings."+id)}
        </label>)}
      </div>
    </div>
    <div className="type-preview" aria-live="polite">
      {tr("settings.example")}<code>return price * count</code>
      <small>{themeLabel(prefs.theme)} · {tr("settings."+mode)} · {fontLabel(prefs.font)} · {size[1]} px</small>
    </div>
    <div className="appearance-footer">
      <details><summary>{tr("settings.advanced")}</summary>
        <label>{tr("settings.code")}
          <select aria-label={tr("settings.code")} value={prefs.codeFont} onChange={e=>choose("codeFont",e.target.value)}>
            {keys(codeFonts).map(k=><option key={k} value={k}>{codeFonts[k][0]}</option>)}
          </select>
        </label>
      </details>
      <button type="button" className="pref-reset" onClick={()=>update(defaults)}>{tr("settings.reset")}</button>
    </div>
    {!saved&&<p role="alert">{tr("settings.unsaved")}</p>}
  </section>
}
