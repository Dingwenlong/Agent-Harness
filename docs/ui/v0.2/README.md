# Centaurus V0.2.0 桌面页面设计

本目录对应 **V0.2.0 Alpha**（`0.2.0-alpha.6`）。标题栏渠道与版本共用一个 1 px 描边的 `Alpha v0.2.0` 标签。保留的 33 组早期页面样例用于[继承回归](../../regression/interactions.md)。本版交互以[桌面主窗口与项目会话](desktop-shell.md)及下列专项设计为准，实际验收见[收口记录](../../v0.2/beta.md)。

**[打开交互目录](index.html)** · [个人空间](pages/personal-space.md) · [公共交互规格](workspace-spec.md) · [现行架构](../../v0.2/architecture-v0.2.md) · [返回界面设计](../README.md)

每个页面、可单独核对的标签和关键确认界面都有一份设计说明和一份同名 HTML。说明标出实际入口、范围、具体状态、桌面实现和相关测试。小菜单、空态和普通编辑弹层随所属页面维护。索引中的独立文件不代表应用新增窗口。

- **直接试用**　保留目录结构，本机打开 `index.html`，可按现名或旧名搜索，选择宽屏或窄屏。点「独立打开」查看原尺寸。也可直接打开 `pages/` 下任一 HTML。GitHub 文件页展示静态源码。
- **主窗口与对话**　[新对话](pages/home.html)和[任务对话](pages/conversation.html)沿用桌面版的紧凑标题栏、可调侧栏和右侧 Bot 栏。标题栏「…」内可切换明暗、查看目录和页面说明。对照 [V0.2.2 多角色对话](../v0.2.2/index.html#mention)可查看同一 Bot 接受工作与提出需求时的位置变化。
- **验证重点**　先看个人空间的[首次打开](pages/personal-space.html#empty)与[已有会话](pages/personal-space.html)两种状态，对照[会话记忆](pages/session-memory.html)，再走[新对话](pages/home.html) → [任务对话](pages/conversation.html) → [结果核对](pages/task-detail.html) → [常用模板](pages/skills.html)。从[项目画布](pages/canvas.html)可进入文件夹与源码目录样例。
- **演示范围**　只用虚构材料。输入、筛选与决定仅在当前页有效，刷新即重置，跨页使用固定样例。不会连接模型、读取账号、访问用户文件或产生真实授权。采纳、记账、跨页恢复及系统权限须在桌面端另外验证。
- **名称对照**　新建任务 → 新对话，任务中心 → 任务记录，「我的文件」与「知识笔记」合入[资料库](resource-library.md)，插件 → 扩展中心，本机技能 → 常用模板。「个人空间」维护本人数据，「个人项目」是一个工作项目。

## 本版专项设计

- [Agent 控制台](agent-console.html)展示项目内的任务进度、阻塞和证据。
- [会话选区](conversation-selection.html)演示选段操作和跨页定位。
- [任务详情](task-detail.md)说明交付版本、证据、验收和反馈。

## 新建与交付

| 设计说明 | 离线稿 | 核对重点 |
|---|---|---|
| [新对话](pages/home.md) | [打开](pages/home.html) | 从一句目标开始，允许不选画布、不登录模型账号就准备本机任务。 |
| [任务对话](pages/conversation.md) | [打开](pages/conversation.html) | 读已提交的目标和本轮结果，在同一对话继续补充或打开关联任务。 |
| [任务记录](pages/tasks.md) | [打开](pages/tasks.html) | 在一处找到待决定的结果、已完成的交付、未执行计划和旧记录。 |
| [任务详情](pages/task-detail.md) | [打开](pages/task-detail.html) | 先读交付结果，再按需检查证据，明确表达是否收下这一版。 |
| [已保存的计划](pages/plan.md) | [打开](pages/plan.html) | 在采纳规划之后单独选择资料、执行方式和本次授权范围。 |
| [旧任务详情](pages/legacy-task.md) | [打开](pages/legacy-task.html) | 找回旧画布下的执行证据和未决结果，保留其原始处理范围。 |

## 资料与画布

| 设计说明 | 离线稿 | 核对重点 |
|---|---|---|
| [文件与成果](pages/library.md) | [打开](pages/library.html) | 按当前项目一起浏览交付成果和导入的资料，核对具体版本后再决定用途。 |
| [知识笔记](pages/knowledge.md) | [打开](pages/knowledge.html) | 从文件中挑出可核对的知识，用户确认后才可在选定范围内引用。 |
| [项目画布](pages/canvas.md) | [打开](pages/canvas.html) | 在项目内整理资料卡，明确选中要用的版本，再把它们交给同一套任务流程。 |
| [本地资料收件箱](pages/inbox.md) | [打开](pages/inbox.html) | 在画布上管理临时文件夹连接，按需选取文档并确认导入。 |
| [项目工作区](pages/project-index.md) | [打开](pages/project-index.html) | 从画布临时查看授权目录内的源码，在带入完整快照前检查命中范围。 |
| [旧画布知识](pages/legacy-knowledge.md) | [打开](pages/legacy-knowledge.html) | 核对早期保存在单张画布中的规则与出处，避免误认为项目通用知识。 |

## 插件与个人设置

| 设计说明 | 离线稿 | 核对重点 |
|---|---|---|
| [个人空间](pages/personal-space.md) | [打开](pages/personal-space.html) | 管理本人在这台电脑上的记忆和回答偏好。进入页面不会创建对话。 |
| [会话记忆](pages/session-memory.md) | [打开](pages/session-memory.html) | 查看当前对话采用的个人默认值、自己指定的要求和从交付中学到的建议。 |
| [常用模板](pages/skills.md) | [打开](pages/skills.html) | 把已验收的工作步骤存成本机技能，在指定会话中主动加载。 |
| [扩展中心 · 迷你应用](pages/plugins.md) | [打开](pages/plugins.html) | 查看内置工具能处理的资料、开关状态和可用能力。 |
| [扩展中心 · 插件与 Skill](pages/extensions.md) | [打开](pages/extensions.html) | 分别管理外部插件和 Skill，先检查来源和版本。 |
| [设置](pages/settings.md) | [打开](pages/settings.html) | 按分类调整外观、管理模型与授权、核对项目数据，返回时延续原来的工作。 |

## 导航与项目

| 设计说明 | 离线稿 | 核对重点 |
|---|---|---|
| [项目与对话导航](pages/projects.md) | [打开](pages/projects.html) | 从项目树找到原对话、画布或存档，从编辑区切换项目。 |
| [工作区搜索](pages/search.md) | [打开](pages/search.html) | 从标题栏或 Ctrl + K 查找当前工作区内有权限看到的对象。 |
| [收件提醒](pages/notifications.md) | [打开](pages/notifications.html) | 快速知道已连接文件夹是否有变化，避免默认启动同步。 |
| [项目规则](pages/project-rules.md) | [打开](pages/project-rules.html) | 查看当前项目的交付限制、可用本机工具和模型联网开关。 |
| [项目核对](pages/reconcile.md) | [打开](pages/reconcile.html) | 核对本机任务与旧版记录的来源和版本，找回需要处理的历史事项。 |

## 模型与确认

| 设计说明 | 离线稿 | 核对重点 |
|---|---|---|
| [ChatGPT 账号与模型](pages/chatgpt-account.md) | [打开](pages/chatgpt-account.html) | 区分账号登录、套餐使用许可、模型选择和一次任务发送。 |
| [ChatGPT 文本任务](pages/chatgpt-text.md) | [打开](pages/chatgpt-text.html) | 在主窗口内的隔离视图提交一次文本请求，单独核对结果。 |
| [ChatGPT 规划任务](pages/chatgpt-plan.md) | [打开](pages/chatgpt-plan.html) | 从目标生成候选计划，先审阅建议，再决定是否采纳。 |
| [当前项目 · ChatGPT 规划](pages/project-planning.md) | [打开](pages/project-planning.html) | 为已绑定的项目和对话选择一种本机工具，并在采纳后保存项目计划。 |
| [双模型协作](pages/chatgpt-team.md) | [打开](pages/chatgpt-team.html) | 查看规划、执行、复核和返工各自的提交范围。 |
| [ChatGPT 复盘](pages/reflection.md) | [打开](pages/reflection.html) | 用户另写脱敏案例，核对后带回建议，保留是否采用的决定。 |
| [ChatGPT 任务记录](pages/chatgpt-history.md) | [打开](pages/chatgpt-history.html) | 回看本机账户下的回答、验收和用量状态。 |
| [自定义模型](pages/custom-models.md) | [打开](pages/custom-models.html) | 分别配置 OpenAI、Claude、Gemini、DeepSeek 的 API Key 与关联模型，选择本次工具权限。 |
| [自定义 API 模型记录](pages/api-history.md) | [打开](pages/api-history.html) | 查看当前会话内厂商请求的输入、回答、用量和采纳决定。 |
| [发送前核对](pages/review.md) | [打开](pages/review.html) | 规划等请求须先核对接收方、计费来源、正文和授权范围。普通文本在输入页确认。 |

## 范围与维护

- **现行入口**　通用标题栏和项目树由 [preview.js](preview.js) 提供，布局与明暗共用 [desktop.css](desktop.css)。原生窗口控制由系统负责。为便于走查，稿件顶栏提供目录、说明和明暗切换。
- **页面更新**　保持 `pages/<名称>.md` 与 `pages/<名称>.html` 同名。新增或拆分独立页面时，在本页和 [index.html](index.html) 登记，并更新相关入口。页面改名优先保留文件名，旧称加入搜索词。不要把真实用户信息放进样例。
- **检查文件**　在仓库根目录运行 `node docs/ui/v0.2/check-pages.mjs`，检查同名文件、标题、两个目录、本地链接、Alpha 标签描边、标题栏版本号、资料库视图、扩展分类与模型入口。脚本只读，无需安装依赖。布局、交互与真实业务需分别验证。
- **验证范围**　[本版实施记录](../../v0.2/README.md)与[逐项矩阵](../../regression/v0.2.md)分别列出已交付和待验证行为。网页样例不能替代主窗口测试。
