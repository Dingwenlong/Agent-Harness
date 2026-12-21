import React from "react"
import { ArrowLeft, BrainCircuit, SlidersHorizontal } from "lucide-react"
import { PersonalSettings, type OpenTaskView } from "./personal"
import "./settings.css"
import { AppearancePanel, type useAppearance } from "./appearancePanel"

type Props = {
  appearance: ReturnType<typeof useAppearance>
  back: () => void
  personal: boolean
  openTasks: OpenTaskView
  busy: boolean
}

declare const __BUILD_LABEL__: string

export function SettingsPage({appearance, back, personal, openTasks, busy}:Props) {
  return <section className="settings-page" aria-label="设置">
    <div className="settings-content">
      <div className="settings-title">
        <h1>设置</h1>
        <button className="settings-back" onClick={back} disabled={busy} title="返回上一页 (Esc)"><ArrowLeft/>返回</button>
      </div>
      <AppearancePanel appearance={appearance}/>
      <h2>模型选择</h2>
      <div className="settings-row setting-model">
        <BrainCircuit/>
        <div><h3>ChatGPT</h3><p>连接你的 ChatGPT 账号，帮你写文案、拆解复杂任务并自动检查质量。</p></div>
        <PersonalSettings initialOpen={personal} disabled={busy} openTasks={openTasks}/>
      </div>
      <div className="settings-row setting-model">
        <SlidersHorizontal/>
        <div><h3>自定义模型</h3><p>接入 Claude、Gemini、DeepSeek，使用你自己的账号密钥，按厂商用量计费。</p></div>
        <button className="outline" disabled={busy} onClick={()=>void openTasks("custom")}>管理自定义模型</button>
      </div>
      {typeof __BUILD_LABEL__!=="undefined"&&<small className="settings-build">{__BUILD_LABEL__}</small>}
    </div>
  </section>
}
