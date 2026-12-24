import React, { useEffect, useState } from "react"
import { BrainCircuit, Database, Palette } from "lucide-react"
import { PersonalSettings, type OpenTaskView } from "../models/personal"
import { ProviderGlyph } from "../chat/conversation"
import { ProjectTransitionPanel } from "./ProjectTransition"
import type { Project } from "../../../shared/projectTasks"
import type { TransitionAPI } from "../../../shared/transition"
import "./settings.css"
import { AppearancePanel, type useAppearance } from "./appearancePanel"

type Props = {
  appearance: ReturnType<typeof useAppearance>
  back?: () => void
  personal: boolean
  focusModels?: boolean
  openTasks: OpenTaskView
  busy: boolean
  projects?: Project[]
  currentSpace?: string
  transition?: TransitionAPI
}
type SettingsTab = "appearance" | "models" | "data"

declare const __BUILD_LABEL__: string

const apiProviders = [
  { id: "Claude" as const, desc: "通过 Anthropic 官方 API Key 接入，密钥仅加密保存在本机。" },
  { id: "Gemini" as const, desc: "通过 Google 官方 API Key 接入，密钥仅加密保存在本机。" },
  { id: "DeepSeek" as const, desc: "通过 DeepSeek 官方 API Key 接入，密钥仅加密保存在本机。" },
]

export function SettingsPage({appearance, personal, focusModels, openTasks, busy, projects, currentSpace, transition}:Props) {
  const [tab, setTab] = useState<SettingsTab>(() => (focusModels || personal ? "models" : "appearance"))
  const [dataSpace, setDataSpace] = useState<string>(() => currentSpace || projects?.[0]?.id || "")
  useEffect(() => {
    if (focusModels || personal) setTab("models")
  }, [focusModels, personal])
  useEffect(() => {
    if (currentSpace && (!dataSpace || !projects?.some(p => p.id === dataSpace))) setDataSpace(currentSpace)
    else if (!dataSpace && projects?.[0]) setDataSpace(projects[0].id)
  }, [currentSpace, projects, dataSpace])

  const hasDataTab = !!transition && !!projects?.length
  const navItems: { id: SettingsTab; label: string; icon: React.ReactNode }[] = [
    { id: "appearance", label: "外观", icon: <Palette size={16}/> },
    { id: "models", label: "模型与授权", icon: <BrainCircuit size={16}/> },
    ...(hasDataTab ? [{ id: "data" as const, label: "数据与核对", icon: <Database size={16}/> }] : []),
  ]
  const dataProject = projects?.find(p => p.id === dataSpace) ?? projects?.[0]

  return <section className="settings-page" aria-label="设置">
    <div className="settings-shell">
      <aside className="settings-nav" aria-label="设置分类">
        <div className="settings-tabs" role="tablist" aria-orientation="vertical" aria-label="设置子菜单">
          {navItems.map((item, idx) => (
            <button key={item.id} type="button" role="tab" id={"settings-tab-" + item.id}
              aria-selected={tab === item.id} aria-controls={"settings-panel-" + item.id}
              className={tab === item.id ? "active" : ""}
              onClick={() => setTab(item.id)}
              onKeyDown={e => {
                if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                  e.preventDefault()
                  const next = navItems[(idx + (e.key === "ArrowDown" ? 1 : navItems.length - 1)) % navItems.length]
                  setTab(next.id)
                  document.getElementById("settings-tab-" + next.id)?.focus()
                }
              }}>
              {item.icon}<span>{item.label}</span>
            </button>
          ))}
        </div>
        {typeof __BUILD_LABEL__ !== "undefined" && <small className="settings-build">{__BUILD_LABEL__}</small>}
      </aside>
      <div className="settings-main">
        <div className="settings-content" role="tabpanel" id={"settings-panel-" + tab} aria-labelledby={"settings-tab-" + tab}>
          {tab === "appearance" ? (
            <AppearancePanel appearance={appearance}/>
          ) : tab === "models" ? (
            <section className="settings-models" aria-label="模型与授权">
              <h2>模型与授权</h2>
              <p className="settings-lead">OpenAI 同时支持 Token Plan（ChatGPT 套餐）授权与 API Key，其余厂商均通过官方 API Key 接入。</p>
              <div className="settings-row setting-model">
                <span className="settings-provider-icon"><ProviderGlyph provider="OpenAI"/></span>
                <div>
                  <h3>OpenAI <small>Token Plan 授权 / API Key</small></h3>
                  <p>支持通过 ChatGPT 账号的 Token Plan 授权使用，或填写 OpenAI 官方 API Key 按量使用。</p>
                </div>
                <div className="settings-actions">
                  <PersonalSettings initialOpen={personal} disabled={busy} openTasks={openTasks} buttonLabel="Token Plan 授权"/>
                  <button className="outline" disabled={busy} onClick={() => void openTasks("custom")}>配置 API Key</button>
                </div>
              </div>
              {apiProviders.map(p => (
                <div className="settings-row setting-model" key={p.id}>
                  <span className="settings-provider-icon"><ProviderGlyph provider={p.id}/></span>
                  <div>
                    <h3>{p.id} <small>仅 API Key</small></h3>
                    <p>{p.desc}</p>
                  </div>
                  <button className="outline" disabled={busy} onClick={() => void openTasks("custom")}>配置 API Key</button>
                </div>
              ))}
            </section>
          ) : hasDataTab && dataProject ? (
            <section className="settings-data" aria-label="数据与核对">
              <div className="settings-data-head">
                <h2>数据与核对</h2>
                {projects!.length > 1 && (
                  <select aria-label="选择要核对的项目" className="settings-project-select" value={dataProject.id}
                    onChange={e => setDataSpace(e.target.value)}>
                    {projects!.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}
                  </select>
                )}
              </div>
              <p className="settings-lead">查看本机任务账本统计、关联旧画布记录或在必要时暂停项目提交。日常使用无需手动干预。</p>
              <div className="settings-data-card">
                <ProjectTransitionPanel key={dataProject.id} project={dataProject} command={transition!}/>
              </div>
            </section>
          ) : null}
        </div>
      </div>
    </div>
  </section>
}
