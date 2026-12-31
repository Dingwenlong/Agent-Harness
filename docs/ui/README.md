# Centaurus 桌面界面设计

[产品能力继承与回归矩阵](../regression/README.md) · [页面与跨页交互](../regression/interactions.md) · [版本演进规范](../regression/evolution.md)

**[V0.2.0 分页设计](v0.2/README.md)** · [离线交互目录](v0.2/index.html) · [个人空间](v0.2/pages/personal-space.md) · [工作区界面规格](v0.2/workspace-spec.md) · [应用图标](#centaurus-应用图标)

[V0.2.0 实施顺序](../v0.2/README.md) · [主窗口与项目会话](v0.2/desktop-shell.md) · [控制台](v0.2/agent-console.html) · [会话执行过程](v0.2/conversation-selection.html#run)。各批次桌面实现与演示范围见[V0.2 逐项回归](../regression/v0.2.md)。

[V0.2.1 独立 Runtime、内部 SDK 与三语基线](v0.2.1/README.md)覆盖 R1、R2。在[语言原型](v0.2.1/index.html)切换简体中文、English 和繁體中文（台灣），默认简体中文。另可在共享原型核对[后台资格](v0.2.3/index.html#background)和[请求恢复](v0.2.3/index.html#recovery)。

[V0.2.2 驾驶舱、启航与我的 Bot](v0.2.2/README.md)覆盖 B1–B6。打开[离线交互稿](v0.2.2/index.html)，从[驾驶舱](v0.2.2/pages/tasks.md)筛选任务、查看进度、核对交付，再试用长期委托和例行任务。刷新后恢复样例。

[B5 会话内交互预览](v0.2.2/index.html#chat/design)在回复中切换场景、调整参数并对比原稿。也可从[项目对话](v0.2.2/index.html#mention/design)试排报告，选择要带入草稿的修改意见。

[V0.2.3 多端接入与联合验收](v0.2.3/README.md)按原验收分组展示 [CLI](v0.2.3/index.html#cli)、[手机遥控](v0.2.3/index.html#mobile)、[自托管](v0.2.3/index.html#host)、[云任务](v0.2.3/index.html#cloud)、[云端 Bot](v0.2.3/index.html#cloud-bot)与[例行任务](v0.2.3/index.html#cloud-routine)。第六组覆盖 Web、VS Code、MCP 与外部 SDK。按[当前实施顺序](../v0.2.3/README.md#实施顺序)优先接入本机工具。用[多端原型](v0.2.3/index.html)核对 Web 查单与[外部委派](v0.2.3/index.html#delegation)，或打开[会话内交互预览](v0.2.3/index.html#preview)对照各端的调参、只读和交付范围。各版自有页面沿用三语基线。原型只模拟部分路径，实际交付范围以对应版本验收为准。

[本机工作表现](v0.2.2/index.html#performance/architect)可对照[页面说明](v0.2.2/pages/performance.md)核对统计范围，回到原任务并试做复盘。[云端工作表现](v0.2.3/index.html#quality)可按[跨端说明](v0.2.3/pages/quality.md)试走暂停、交接与换版重验。两处均为独立合成样例。

## 桌面主窗口与分页原型

本机打开 `v0.2/index.html`，从「个人空间」开始，按页面名称搜索或沿界面跳转。每页有独立的 Markdown 说明与同名 HTML 交互稿。页面只操作虚构样例，刷新即复原。GitHub 上可直接阅读设计说明，预览交互时请保留目录结构。

| 从哪里开始 | 设计说明 |
|---|---|
| 左下角管理本人数据 | [个人空间](v0.2/pages/personal-space.md)管理跨项目默认值和个人记忆。[会话记忆](v0.2/pages/session-memory.md)和[常用模板](v0.2/pages/skills.md)在会话内管理。[设置](v0.2/pages/settings.md)单独管理外观、账号与模型 |
| 提交目标到收下结果 | [新对话](v0.2/pages/home.md) → [任务对话](v0.2/pages/conversation.md) → [任务详情](v0.2/pages/task-detail.md)，也可从[任务记录](v0.2/pages/tasks.md)重新打开 |
| 整理和使用资料 | [资料库](v0.2/resource-library.md) · [文件与成果](v0.2/pages/library.md) · [知识笔记](v0.2/pages/knowledge.md) · [项目画布](v0.2/pages/canvas.md) · [本地资料收件箱](v0.2/pages/inbox.md) · [扩展中心](v0.2/pages/plugins.md) |
| 在项目间切换 | [项目与对话](v0.2/pages/projects.md) · [工作区搜索](v0.2/pages/search.md) · [收件提醒](v0.2/pages/notifications.md) |
| 使用模型 | [账号与模型](v0.2/pages/chatgpt-account.md) · [普通文本](v0.2/pages/chatgpt-text.md) · [任务规划](v0.2/pages/chatgpt-plan.md) · [协作](v0.2/pages/chatgpt-team.md) · [API Key](v0.2/pages/custom-models.md) |

运行 `node docs/ui/v0.2/check-pages.mjs` 检查 33 组页面与引用。三版待实现原型均引用[公共样式](v0.2/desktop.css)。在仓库根目录运行 `node docs/regression/check-prototypes.mjs` 复核交互，依赖桌面端已安装的测试库和浏览器。

## 阅读字号

在桌面或[设置交互稿](v0.2/pages/settings.html)的「设置 → 外观」中，切换「紧凑」「标准」「大号」可即时预览。默认选择「标准」，重新选中即可恢复推荐值。三档正文分别为 14、16、18 px，输入框最小 16 px。字号变化不缩放画布坐标。桌面应用沿用已有的本机偏好，离线稿的更改只在当前页面生效。

## Centaurus 应用图标

[SVG 母版](centaurus.svg) · [透明 PNG](centaurus.png) · [Windows 图标](../../apps/desktop/web/assets/centaurus.ico) · [图标尺寸对照](screens/icon-sizes.png)
