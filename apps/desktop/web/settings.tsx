import React, { useState } from "react"
import { ArrowLeft, BrainCircuit, HardDrive } from "lucide-react"
import type { ModelPack, ModelSource } from "../shared"
import { PersonalSettings, type OpenTaskView } from "./personal"
import "./settings.css"
import { AppearancePanel, type useAppearance } from "./appearancePanel"

type Props = {
  appearance: ReturnType<typeof useAppearance>
  back: () => void
  personal: boolean
  openTasks: OpenTaskView
  busy: boolean
} & ({
  openStudio:()=>void
  modelsReady?:never
  models?:never
  modelBusy?:never
  onModel?:never
} | {
  openStudio?:never
  modelsReady: boolean
  models: ModelPack
  modelBusy: boolean
  onModel: (source: ModelSource | "import") => Promise<boolean>
})

declare const __BUILD_LABEL__: string

export function SettingsPage({appearance, back, personal, openTasks, modelsReady, models, busy, modelBusy, onModel, openStudio}:Props) {
  const [action, setAction] = useState<ModelSource | "import">()
  async function choose(source: ModelSource | "import") {
    if (!onModel || action || busy || modelBusy) return
    setAction(source)
    try { await onModel(source) } finally { setAction(undefined) }
  }
  const unavailable = busy || modelBusy || !!action
  const status = !models ? "" : models.blocked ? "校验失败" : modelsReady
    ? models.source === "installed" ? "使用导入包" : "使用随附包"
    : models.source === "off" ? "已停用" : "未安装"
  const detail = !models ? "" : action === "import" ? "正在导入并校验文件…"
    : action ? "正在更新模型配置…"
    : modelBusy ? "任务运行中，结束后可以切换模型包。"
    : models.blocked ? "文件未通过校验，已阻止本机推理。"
    : modelsReady ? "Qwen 2.5 · 1.5B + 0.5B，用于知识提炼、本机写作和编程。停用后保留文件。"
    : models.installed || models.bundled ? "启用 Qwen 2.5 模型包后可在本机写作和编程。"
    : "从完整离线包的 resources/models 导入 Qwen 2.5，需约 1.65 GB 空间。"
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
        <div><h3>ChatGPT</h3><p>在主窗口中使用套餐额度处理文本任务。画布内容和附件留在本机。</p></div>
        <PersonalSettings initialOpen={personal} disabled={busy} openTasks={openTasks}/>
      </div>
      <div className="settings-row setting-model">
        <HardDrive/>
        {openStudio ? <>
          <div><h3>本机模型</h3><p>管理用于知识提炼、本机写作和编程的模型包。</p></div>
          <button className="outline" onClick={openStudio}>管理本机模型</button>
        </> : <>
        <div><h3>本机模型 <small>{status}</small></h3><p role="status">{detail}</p></div>
        <div className="settings-actions">
          {action === "import" ? (
            <button className="outline" onClick={()=>window.harness.cancelModelImport()}>取消导入</button>
          ) : <>
            {modelsReady && <button className="outline" disabled={unavailable} onClick={()=>choose("off")}>停用模型</button>}
            {models.bundled && (!modelsReady || models.source!=="bundled") &&
              <button className="outline" disabled={unavailable} onClick={()=>choose("bundled")}>启用随附包</button>}
            {models.installed && (!modelsReady || models.source!=="installed") &&
              <button className="outline" disabled={unavailable} onClick={()=>choose("installed")}>启用导入包</button>}
            {!models.installed && !models.bundled &&
              <button className="outline" disabled={unavailable} onClick={()=>choose("import")}>导入模型包</button>}
          </>}
        </div></>}
      </div>
      {typeof __BUILD_LABEL__!=="undefined"&&<small className="settings-build">{__BUILD_LABEL__}</small>}
    </div>
  </section>
}
