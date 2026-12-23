# Centaurus 桌面界面设计

[产品能力继承与回归矩阵](../regression/README.md) · [页面与跨页交互](../regression/interactions.md) · [版本演进规范](../regression/evolution.md)

**[V0.1 Beta 分页设计](v0.1/README.md)** · [离线交互目录](v0.1/index.html) · [个人空间](v0.1/pages/personal-space.md) · [工作区界面规格](v0.1/workspace-spec.md) · [应用图标](#centaurus-应用图标)

[V0.2 设计与离线原型](../v0.2/README.md)单独维护。各批次桌面实现与演示范围见[V0.2 逐项回归](../regression/v0.2.md)。

[V0.2.1 独立 Runtime、内部 SDK 与三语基线](v0.2.1/README.md)覆盖 R1、R2。在[语言原型](v0.2.1/index.html)切换简体中文、English 和繁體中文（台灣），默认简体中文。另可在共享原型核对[后台资格](v0.2.3/index.html#background)和[请求恢复](v0.2.3/index.html#recovery)。

[V0.2.2 驾驶舱、启航与我的 Bot](v0.2.2/README.md)覆盖 B1–B6。打开[离线交互稿](v0.2.2/index.html)，从[驾驶舱](v0.2.2/pages/tasks.md)筛选任务、查看进度、核对交付，再试用长期委托和例行任务。刷新后恢复样例。

[B5 会话内交互预览](v0.2.2/index.html#chat/design)在回复中切换场景、调整参数并对比原稿。也可从[项目对话](v0.2.2/index.html#mention/design)试排报告，选择要带入草稿的修改意见。

[V0.2.3 多端接入与联合验收](v0.2.3/README.md)覆盖 R3–R5 的 Web、VS Code、MCP 与外部 SDK 设计。用[多端原型](v0.2.3/index.html)核对 Web 查单与[外部委派](v0.2.3/index.html#delegation)，或打开[会话内交互预览](v0.2.3/index.html#preview)对照各端的调参、只读和交付范围。各版自有页面沿用三语基线。原型只模拟部分路径，实际交付范围以对应版本验收为准。

## 桌面主窗口与 V0.1 Beta 离线稿

本机打开 `v0.1/index.html`，从「个人空间」开始，按页面名称搜索或沿界面跳转。每页有独立的 Markdown 说明与同名 HTML 交互稿。页面只操作虚构样例，刷新即复原。GitHub 上可直接阅读设计说明，预览交互时请保留目录结构。

| 从哪里开始 | 设计说明 |
|---|---|
| 左下角管理本人数据 | [个人空间](v0.1/pages/personal-space.md)管理跨项目默认值和个人记忆。[会话记忆](v0.1/pages/session-memory.md)和[常用模板](v0.1/pages/skills.md)在会话内管理。[设置](v0.1/pages/settings.md)单独管理外观、账号与模型 |
| 提交目标到收下结果 | [新对话](v0.1/pages/home.md) → [任务对话](v0.1/pages/conversation.md) → [任务详情](v0.1/pages/task-detail.md)，也可从[任务记录](v0.1/pages/tasks.md)重新打开 |
| 整理和使用资料 | [资料库](v0.1/resource-library.md) · [文件与成果](v0.1/pages/library.md) · [知识笔记](v0.1/pages/knowledge.md) · [项目画布](v0.1/pages/canvas.md) · [本地资料收件箱](v0.1/pages/inbox.md) · [扩展中心](v0.1/pages/plugins.md) |
| 在项目间切换 | [项目与对话](v0.1/pages/projects.md) · [工作区搜索](v0.1/pages/search.md) · [收件提醒](v0.1/pages/notifications.md) |

共用布局、快捷键和焦点行为见[主窗口与导航](v0.1/workspace-spec.md#33-桌面主窗口与导航)。[多标签工作面板](v0.1/workspace-panel.html)单独演示候选右栏，实际开放范围见[实施与验收矩阵](../v0.1/implementation-matrix.md)。

## 阅读字号

在桌面或[设置交互稿](v0.1/pages/settings.html)的「设置 → 外观」中，切换「紧凑」「标准」「大号」可即时预览。默认选择「标准」，重新选中即可恢复推荐值。三档正文分别为 14、16、18 px，输入框最小 16 px。字号变化不缩放画布坐标。桌面应用沿用已有的本机偏好，V0.1 Beta 离线稿的更改只在本页生效。已归档的初稿截图保留当时的样式。

## 初稿与历史预览

以下为早期 Work / Coding 原型，保留当时的导航、示例与截图。当前页面请使用上方 V0.1 Beta 目录。

[打开独立交互稿](centaurus.html) · [桌面首页](screens/home.png) · [Work](screens/work.png) · [Coding](screens/coding.png) · [窄屏首页](screens/mobile.png) · [菜单](screens/menu.png) · [单次授权](screens/approval.png)

[查看已接入的桌面预览和验证记录](../archive/v2/phase-2/g0-preview.md) · [真实桌面首页](runtime/home.png)

**原型评审范围**　个人桌面工作空间。目标是让使用者进入时能交代一项工作，回来时能看清还有什么需要自己决定。独立 HTML 只演示界面。打开原型时，产品运行时、已安装应用、签名、数据和 [v2.8 封存基线](../v2/phase-2/BASELINE.md)均保持原状。

![Centaurus 首页](screens/home.png)

## 体验路径

双击本地 `centaurus.html` 即可预览。页面自包含，无需登录、项目文件、服务器或联网。内置任务可演练决定，自定义内容只生成内存草稿。刷新页面会恢复样例。网页上的确认只更新预览状态，不能用于真实授权。

| 入口 | 试用动作 | 应能判断的事实 |
|---|---|---|
| 新建任务 | 在 Work 输入目标，切换到 Coding，再切回来。用加号选择资料，按 Enter 预览 | 两种模式分别保留草稿。预览展示项目、版本、权限和模型。普通内容可存为草稿 |
| 待你处理 · 撰写新品发布邀请函 | 核对简报、品牌语气、字数和关键词，验收后到资料库打开成果。再撤回验收或提出修改 | 检查通过后仍需人决定。撤回保留原成果和来源，待处理数量随状态变化 |
| 待你处理 · 调整商品单价与结算逻辑 | 先看差异与引用范围，拒绝授权，再主动查看范围并允许本次验证 | 拒绝后保留补丁。演示用例通过后仍明确显示工程未运行、未写回。接受补丁不批准文件操作 |
| 任务中心 | 查看全部、待处理、Work、Coding、草稿。用 Ctrl K 搜索，按 Enter 进入首个匹配项 | 同一任务在同一列表中只有一行。最近列表和检查记录共用同一份状态 |
| 窄屏 | 切换深色，打开菜单，再查看任务详情或授权范围 | 任务内容单列。详情临时展开，授权从底部弹出，关闭后保留阅读位置 |

## 初稿界面规则

- **初稿菜单。** `centaurus.html` 和本页归档截图保留最初的纯文字布局。当前桌面和 V0.1 Beta 离线稿采用上方的图文导航。
- **一个输入区。** Work 用资料与交付要求，Coding 用源码与验证目标。输入斜线可选择技能。模型、权限和项目随任务展示。用户更换项目时先确认是否移除旧来源。Alt N 返回输入，Shift Enter 换行。
- **一个任务页。** 最上方保留原目标，中段给出进度与产物，决定紧邻对应版本。可由步骤进入来源、差异或用例。画布、知识维护和模型安装留作独立后续设计，不占新建任务首屏。
- **区分完成与许可。** 分别呈现执行事实、验收依据、用户决定及是否写回。正式产品需由可信窗口重新取得冻结详情。界面不自行签发授权或产生测试证明。
- **布局。** 常规侧栏 244 px，输入区最大宽度 740 px。宽度达到 1180 px 时任务详情默认并排。1060 px 及以下按需打开侧面抽屉，880 px 及以下导航收起，630 px 及以下采用单列和底部弹层。窄屏为同一套界面的布局验证，尚未提供跨端连接。
- **视觉。** 亮色正文 `#191D27`、侧栏 `#F7F8FA`、操作蓝 `#3066EB`、深色画面 `#16181D`。标准档正文和输入 16 px，侧栏任务、步骤与代码 14 px，辅助文字 13 px，桌面首页标题 30 px。采用 Segoe UI、微软雅黑与 PingFang SC，代码使用等宽字体。状态的名称与颜色同时出现。

布局参考了 MiniMax Code 的桌面输入区和 [Agents Anywhere 的窄屏会话与确认方式](https://github.com/anywhere-labs/Agents-Anywhere/blob/main/docs/images/readme-mobile.webp)。本稿采用独立绘制的标识、控件及示例任务。

## Centaurus 应用图标

<img src="centaurus.svg" width="100" alt="蓝色 C 环抱四角星">

蓝色弧带形成首字母 C，开口处留出一枚四角星。小尺寸保留弧带和星点之间的透空区域，亮色和深色使用同一图形。

| 文件 | 用途 |
|---|---|
| [centaurus.svg](centaurus.svg) | 可缩放的矢量母版。早期单文件交互稿内置相同路径，V0.1 Beta 分页稿引用此文件 |
| [centaurus.png](centaurus.png) | 矢量母版导出的 512 × 512 透明图 |
| [centaurus.ico](centaurus.ico) | Windows 图标，内含 16、20、24、32、40、48、64、96、128、256 px |
| [界面尺寸预览](screens/icon-sizes.png) | 同一枚图标在亮色与深色底上的小尺寸检查 |
| [原始概念图](centaurus-concept.png) | 内置图像生成工具输出的透明概念图。正式预览图形以重绘的 SVG 为准 |

<details>
<summary>概念图生成提示词</summary>

```text
Use case: logo-brand
Asset type: a single finished square transparent application icon for Centaurus, a desktop agent workspace.
Design a distinctive, compact blue letter C curling around a single precise four-point navigation star in the open counter on the right. The C is sculpted from a single broad, folded orbital ribbon, nearly circular with an unmistakable opening pointing right. The flat upturned lower swoosh crosses the front of the satin upper arc at the lower left and lifts smoothly to a tapered end on the right. Upper arc fades from sky blue into rich ultramarine, lower sweep from indigo at the fold through royal blue to luminous arctic blue at the right tip. Small deep blue to bright cyan star, about 35% of the mark height, sits slightly right of centre in the negative space, crisply detached with generous clear separation all around. Smooth controlled gradients, bold silhouette, exact curves, polished restrained depth. Extremely clear at 24px on white or dark surfaces. Front-facing, optically centered, fills 88% of the square. Transparent canvas and transparent inner cutouts. No tile or backdrop, no outer shadow, no outline, no text or other lettering, no extra stars, no texture, no additional elements, no mockup.
```

</details>

## 本轮检查

Chrome 中检查了 320、375、390、768、1024、1280、1440 px 七种宽度下的首页、Coding 模板、任务页面、任务中心和技能页，核对主要容器没有横向溢出，侧栏及顶栏没有图像。另验证 Work 验收与撤回、修改要求、Coding 拒绝与再授权、草稿隔离及搜索。未发生外部请求或页面脚本错误。这些结果只覆盖界面样例，不能代替引擎、持久化或安全验收。
