# Centaurus V0.2.1 · 独立 Runtime、内部 SDK 与三语基线

[打开设置](index.html) · [版本设计](../../v0.2.1/README.md) · [架构](../../v0.2.1/architecture-v0.2.1.md) · [Runtime 契约](../../v0.2.1/runtime-contract.md) · [语言契约](../../v0.2.1/language-contract.md) · [验收清单](../../v0.2.1/acceptance.md)

[试用新对话参考历史](index.html#chat/history) · [走查说明](pages/chat.md#参考历史)。切换连续追问、新会话、来源不明和仅本机旧记录样例。三语共用原文，预览只在当前页面内存中运行。

R1 的[逐任务后台资格](../v0.2.3/index.html#background)与 R2 的[请求恢复和重新核权](../v0.2.3/index.html#recovery)复用 V0.2.3 多端原型，便于跨版联验。R1、R2 的实际验收使用本机核心和内部 SDK，不依赖 Web 上线。

本页用 V0.2.2 的驾驶舱与启航样例检查三语呈现。正式入口和业务行为由 [V0.2.2](../v0.2.2/README.md) 交付。以下设置截图及各页截图保留调整版本顺序前的历史标签，当前版本与操作以离线交互稿为准。

首次打开默认简体中文。在「设置 → 外观 → 软件语言」切换，也可以直接使用标题栏的地球图标旁的语言选择器。两个入口使用同一份设置。选项始终显示各自的语言名称，即使误选也能找到熟悉的文字。

| 简体中文（预设） | English | 繁體中文（台灣） |
| --- | --- | --- |
| [![简体中文设置](settings-zh-CN.png)](settings-zh-CN.png) | [![Settings in English](settings-en.png)](settings-en.png) | [![繁體中文設定](settings-zh-TW.png)](settings-zh-TW.png) |
| 设置 → 外观 → 软件语言 | Settings → Appearance → App language | 設定 → 外觀 → 軟體語言 |

## 体验顺序

1. 在[设置](index.html#settings)选 English，点「Replay launch」。确认启航提示和跳过按钮同步切换。看[设置设计](pages/settings.md)和[启航设计](pages/launch.md)。
2. 在[驾驶舱](index.html#cockpit)筛选「Ready for review」，展开一项任务。用标题栏切换为繁體中文（台灣），观察时间和状态，核对标题原文和展开位置。看[驾驶舱设计](pages/cockpit.md)。
3. 在[新对话](index.html#chat)输入一句话，用标题栏切回简体中文。草稿应保持原样。看[新对话设计](pages/chat.md)。
4. 回到设置，展开底部的[离线检查](pages/settings.md#离线检查)。选 English，模拟缺失「新对话」的整条文案。该入口回到简中，其余界面与保存仍可用。再模拟缺失费用译文和过旧审批说明，对比整组回退与禁止确认。

## 离线范围

保留目录结构，在浏览器中打开 `index.html`。原型沿用 [Centaurus 标志](../centaurus.svg)、[桌面样式](../v0.2/desktop.css)和 [V0.2.2 启航动画](../v0.2.2/launch.md)，使用[独立三语词表](messages.js)。动画脚本缺失时保留静态文案和全部语言检查。问号链接指向简体中文设计说明。

同一入口再次打开时，浏览器本地存储可用就会记住语言。刷新会清空示例草稿、筛选、外观及故障预览。原型使用合成任务，无账号、模型请求或桌面偏好读写。预览只展示说明的选择、冻结和阻断。跨实例查账、受信确认和回执核销另按[实施后复验](../../v0.2.1/acceptance.md#桌面版实施后复验)执行。
