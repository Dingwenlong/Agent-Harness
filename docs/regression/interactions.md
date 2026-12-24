# V0.1 页面与跨页交互回归

[总矩阵](README.md) · [33 份页面设计](../ui/v0.2/README.md) · [公共交互](../ui/v0.2/workspace-spec.md) · [旧版测试边界](../v0.2/contracts/legacy-tests.md)

从用户操作反查设计、实现和相关测试。链接的测试是最近的核查入口，未覆盖的细节按末列手工复验。每次改版同时检查入口、焦点、取消、失败、切项目、重启与失权。后续命名或行为以[演进规范](evolution.md)的替代记录为准。

[V0.2.0 桌面主窗口与项目会话](../ui/v0.2/desktop-shell.md)沿用以下 49 个编号。标明 V0.2.0 的检查补充当前桌面行为，原页面链接保留 V0.1 设计。

## 窗口、导航与个人工作区

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| UI-01 | 新对话可以只写目标，默认不关联画布，无模板占位 | 桌面 | [新对话](../ui/v0.2/pages/home.md) · [实现](../../apps/desktop/web/shell/projectDesk.tsx) · [相关测试](../../apps/desktop/test/centaurus.mjs) | 用 Alt+N 新建，空白不能发送。Shift+Enter 换行，Enter 提交。无模型也可走授权的本机任务。 |
| UI-02 | 项目、画布、加号选材分别控制 | 桌面 | [新对话](../ui/v0.2/pages/home.md) · [实现](../../apps/desktop/web/shell/projectDesk.tsx) · [相关测试](../../apps/desktop/test/projectRouting.mjs) | 画布只列当前项目。首条发送后隐藏关联选择，切云模型不得透传附件。 |
| UI-03 | 首条消息界定项目内对话 | 桌面 | [项目与对话导航](../ui/v0.2/pages/projects.md) · [多项目](../ui/v0.2/desktop-shell.md#项目与最近对话) · [实现](../../apps/desktop/web/features/projects/projectSessions.tsx) · [草稿](../../apps/desktop/test/planCatalog.mjs) · [项目树](../../apps/desktop/test/projectTasks.mjs) | 空白及未发送草稿不占项目列表或分页。有文字或附件的草稿可从最近对话找回，首发后只出现一次。V0.2.0 同时展开甲乙项目，分别翻页、重试。甲保存草稿不重置乙的分页。 |
| UI-04 | 归档收进右键菜单，保留键盘路径 | 桌面 | [项目与对话导航](../ui/v0.2/pages/projects.md) · [实现](../../apps/desktop/web/features/projects/projectSessions.tsx) · [菜单](../../apps/desktop/test/planCatalog.mjs) · [分项目归档](../../apps/desktop/test/projectTasks.mjs) | 行内无归档按钮。右键或 Shift+F10 不切换对话，从最近对话的「…」查看归档并恢复。任务继续保留。V0.2.0 退出归档保留展开的项目，点击「最近对话」收起全部项目。 |
| UI-05 | 项目树中的画布组按需展开 | 桌面 | [项目与对话导航](../ui/v0.2/pages/projects.md) · [实现](../../apps/desktop/web/features/projects/projectSessions.tsx) · [相关测试](../../apps/desktop/test/boardNavigation.mjs) · [centaurus.mjs](../../apps/desktop/test/centaurus.mjs) · [画布归属](../../apps/desktop/test/projections.mjs) | 展开项目才出现画布组、数量与新增入口，默认收起。一级导航不再出现「无限画布」。V0.2.0 进入画布展开所属项目，手动收起不关闭画布或折叠其他项目。 |
| UI-06 | 原项目内续聊，切项目保留各自草稿 | 桌面 | [任务对话](../ui/v0.2/pages/conversation.md) · [实现](../../apps/desktop/web/features/chat/conversation.tsx) · [相关测试](../../apps/desktop/test/conversation.mjs) | 切回核对内容、附件和归属。修改已派发请求不能重复执行，历史失权不回显材料。 |
| UI-07 | 标题栏或 Ctrl+K 搜索当前工作区 | 桌面 | [工作区搜索](../ui/v0.2/pages/search.md) · [标题栏](../ui/v0.2/desktop-shell.md#标题栏与搜索) · [实现](../../apps/desktop/web/features/search/workspaceSearch.tsx) · [索引](../../apps/desktop/test/searchIndex.mjs) · [入口](../../apps/desktop/test/centaurus.mjs) | 组合短语、排除、通配和类型。方向键切换、Enter 打开、Esc 退出。精确匹配优先，同任务去重。V0.2.0 收起侧栏后分别用放大镜和 Ctrl+K 打开，退出仍收起。 |
| UI-08 | 仅查获准的工作区元数据 | 桌面 | [工作区搜索](../ui/v0.2/pages/search.md) · [实现](../../apps/desktop/web/features/search/workspaceSearch.tsx) · [相关测试](../../apps/desktop/test/centaurus.mjs) | 撤销目录授权后重开结果，路径不可用。不得遍历磁盘、拉正文、续权、自动选材或联网。 |
| UI-09 | Ctrl+, 进设置，模型菜单可直达授权页 | 桌面 | [设置](../ui/v0.2/pages/settings.md) · [实现](../../apps/desktop/web/features/settings/settings.tsx) · [相关测试](../../apps/desktop/test/centaurus.mjs) | Esc 返回正确视图并复核权限，草稿保留。原生输入、可信确认期间不能借热键离开。 |
| UI-10 | 系统、浅色、深色与独立配色 | 桌面 | [设置](../ui/v0.2/pages/settings.md) · [实现](../../apps/desktop/web/features/settings/settings.tsx) · [相关测试](../../apps/desktop/test/personalSurface.mjs) · [centaurus.mjs](../../apps/desktop/test/centaurus.mjs) | 修改字号、强调色后重启。重置外观不得重置账号、语言、项目权限及任务，写失败如实提示。 |
| UI-11 | 左下角个人空间管理本机记忆及默认偏好 | 桌面 | [个人空间](../ui/v0.2/pages/personal-space.md) · [实现](../../apps/desktop/web/features/personal/personalSpace.tsx) · [相关测试](../../apps/desktop/test/personalSpace.mjs) | 无「返回新建任务」。会话设置优先，个人记忆须显式选择，跨会话不自动共享正文，冲突时重读。 |
| UI-12 | 会话偏好快捷入口与完整管理分开 | 桌面 | [会话记忆](../ui/v0.2/pages/session-memory.md) · [实现](../../apps/desktop/web/features/learning/projectLearning.tsx) · [相关测试](../../apps/desktop/test/learning.mjs) | 详略与形式各选一项，切会话不串写。自定义、纠正、撤回后核对下一轮，云端提示单独审阅。 |
| UI-13 | 已验收轨迹提炼、审核后启用模板 | 桌面 | [常用模板](../ui/v0.2/pages/skills.md) · [实现](../../apps/desktop/web/features/learning/projectLearning.tsx) · [相关测试](../../apps/desktop/test/learning.mjs) | 无合格来源时不可发布。核对版本、停用和复用。脚本不开放，不继承旧审批，模板正文不自动上云。 |
| UI-14 | 仅手写脱敏样例发给 ChatGPT 复盘 | 桌面 | [ChatGPT 复盘](../ui/v0.2/pages/reflection.md) · [实现](../../apps/desktop/web/views/text/text.tsx) · [相关测试](../../apps/desktop/test/learning.mjs) · [projectPlanFlow.mjs](../../apps/desktop/test/projectPlanFlow.mjs) | 无自动填充。建议仅供选填，切会话不回填，无自动发布或成功证据。 |

## 任务、模型与可信确认

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| UI-15 | 跨项目任务记录与旧画布待办合并展示 | 桌面 | [任务记录](../ui/v0.2/pages/tasks.md) · [实现](../../apps/desktop/web/shell/projectDesk.tsx) · [相关测试](../../apps/desktop/test/centaurus.mjs) | 按完整身份去重，筛选后保留待处理项。普通聊天不计任务数。V0.2.2 去向见 TC 系列。 |
| UI-16 | 验收依据绑定具体成果版本 | 桌面 | [任务详情](../ui/v0.2/pages/task-detail.md) · [实现](../../apps/desktop/web/shell/projectDesk.tsx) · [相关测试](../../apps/desktop/test/projectTasks.mjs) | 执行结束仍需人工验收。过期、暂停、上游撤回时限制操作，返工保留旧证据。 |
| UI-17 | 原文与排版只影响阅读 | 桌面 | [任务详情](../ui/v0.2/pages/task-detail.md) · [实现](../../apps/desktop/web/shell/projectDesk.tsx) · [相关测试](../../apps/desktop/test/markdown.mjs) · [markdown.tsx](../../apps/desktop/web/components/markdown.tsx) | 切换前后比对原串、复制与验收依据。HTML 作文本，恶意长串不冻结页面。 |
| UI-18 | 项目规则只收紧现有授权 | 桌面 | [项目规则](../ui/v0.2/pages/project-rules.md) · [页内保存](../ui/v0.2/desktop-shell.md#项目规则) · [实现](../../apps/desktop/web/features/projects/projectRules.tsx) · [保存回归](../../apps/desktop/test/projectRouting.mjs) · [规划限制](../../apps/desktop/test/projectPlanFlow.mjs) | V0.2.0 页底核对变更，点一次「保存规则」，无二次弹窗。还原原值禁用保存，取消、模拟点击或旧修订不写入。规则变化使旧预览失效。禁止模型后不能经别的会话或厂商绕开。 |
| UI-19 | 设置内核对旧画布与项目归属 | 桌面 | [项目核对](../ui/v0.2/pages/reconcile.md) · [实现](../../apps/desktop/web/features/settings/ProjectTransition.tsx) · [相关测试](../../apps/desktop/test/projectTransition.mjs) | 错库、同名、回执未知时先刷新。取消不写入，不迁移凭据或旧审批。 |
| UI-20 | 旧任务原库查阅与未决结算 | 桌面 | [旧任务详情](../ui/v0.2/pages/legacy-task.md) · [实现](../../apps/desktop/web/shell/centaurus.tsx) · [相关测试](../../apps/desktop/test/legacySuite.mjs) | 读旧记录，完成原待办，再试旧决策和新派发应拒绝。旧版对照单独运行。 |
| UI-21 | 账号授权、套餐目录和默认模型 | 桌面 | [ChatGPT 账号与模型](../ui/v0.2/pages/chatgpt-account.md) · [实现](../../apps/desktop/web/features/models/personal.tsx) · [相关测试](../../apps/desktop/test/planCatalog.mjs) | 仅显示当前账号关联模型及真实 ID，重启保留选择，换账号隔离缓存，开发目录不读个人凭据。 |
| UI-22 | 从已关联目录直接选模 | 桌面 | [新对话](../ui/v0.2/pages/home.md) · [实现](../../apps/desktop/web/shell/projectDesk.tsx) · [相关测试](../../apps/desktop/test/planCatalog.mjs) | 不弹二次确认或成功框，保留草稿，不发请求。区分 Token Plan 和 API Key，思考档位的本机偏好不冒充请求参数。 |
| UI-23 | 新对话自动判断文本、规划和协作 | 桌面 | [V0.1 入口](../ui/v0.2/pages/chatgpt-text.md) · [会话内套餐](../ui/v0.2/desktop-shell.md#新对话中的-chatgpt-套餐) · [输入框](../../apps/desktop/web/features/chat/homeChat.tsx) · [本机判断](../../apps/desktop/shared/homeChat.ts) · [直发模拟](../../apps/desktop/test/planCatalog.mjs) · [历史入口](../../apps/desktop/test/personalSurface.mjs) | 选择套餐后直接点发送或按 Enter，留在当前会话。首次发送授权当前项目与会话。历史、引用、文件和本机验收条件不自动发送。上次额度受限不锁死下次手动发送。 |
| UI-24 | 发送前在会话内核对外发范围 | 桌面 | [会话内套餐](../ui/v0.2/desktop-shell.md#新对话中的-chatgpt-套餐) · [前台手势](../../apps/desktop/electron/preload.ts) · [授权核对](../../apps/desktop/electron/models/homeChat.ts) · [直发模拟](../../apps/desktop/test/planCatalog.mjs) · [隔离核对](../../apps/desktop/test/text.mjs) | 核对项目、会话、模型和指令。模拟点击、正文替换、隐藏的协作附加项不得发送。一项协作只能接续当前目标的角色和步骤。复盘与自定义 API 保留单独核对。 |
| UI-25 | 按原账号和原计费范围回看记录 | 桌面 | [ChatGPT 任务记录](../ui/v0.2/pages/chatgpt-history.md) · [实现](../../apps/desktop/web/views/text/text.tsx) · [相关测试](../../apps/desktop/test/text.mjs) | 不完整时标出结果或用量未知，不能填零或自动重发。网络详情默认收起。 |
| UI-26 | 规划文字与可执行计划分开 | 桌面 | [V0.1 入口](../ui/v0.2/pages/chatgpt-plan.md) · [会话内套餐](../ui/v0.2/desktop-shell.md#新对话中的-chatgpt-套餐) · [解析](../../apps/desktop/shared/projectPlan.ts) · [计划回归](../../apps/desktop/test/projectPlanFlow.mjs) · [无效计划](../../apps/desktop/test/planCatalog.mjs) | 解析失败提示未生成计划，原回答保留在本机记录。保存不启动工具，资料和知识不会随规划外发。 |
| UI-27 | 项目和当前会话独立授权后规划 | 桌面 | [V0.1 入口](../ui/v0.2/pages/project-planning.md) · [会话内套餐](../ui/v0.2/desktop-shell.md#新对话中的-chatgpt-套餐) · [实现](../../apps/desktop/electron/ipc/personal.ts) · [相关测试](../../apps/desktop/test/projectPlanFlow.mjs) | 仅本机、撤权、会话变化阻止发送。保存回执不明先查任务，避免重计费。 |
| UI-28 | 从已保存计划另行授权执行 | 桌面 | [已保存的计划](../ui/v0.2/pages/plan.md) · [实现](../../apps/desktop/web/features/tasks/projectPlanView.tsx) · [相关测试](../../apps/desktop/test/projectPlanFlow.mjs) | 取消审批后核对待办，已消费、已停止、来源无效的计划不可重放。 |
| UI-29 | 分角色选模与限次返工 | 桌面 | [V0.1 入口](../ui/v0.2/pages/chatgpt-team.md) · [会话内套餐](../ui/v0.2/desktop-shell.md#新对话中的-chatgpt-套餐) · [实现](../../apps/desktop/electron/models/homeChat.ts) · [角色回归](../../apps/desktop/test/planCatalog.mjs) · [历史兼容](../../apps/desktop/test/workSurface.mjs) | 缺必要模型明确停止。示例纳入发送核对，核验仅针对示例，不写原文件，不声称工程测试通过。 |
| UI-30 | OpenAI、Claude、Gemini、DeepSeek 分开配置 | 桌面 | [自定义模型](../ui/v0.2/pages/custom-models.md) · [实现](../../apps/desktop/web/features/models/customModels.tsx) · [相关测试](../../apps/desktop/test/providers.mjs) | 原生录 Key，删除或换 Key 后旧授权失效。检查各渠道记录和费用来源，禁自动切换。 |
| UI-31 | 本次工具选择和受控多步调用 | 桌面 | [自定义模型](../ui/v0.2/pages/custom-models.md) · [实现](../../apps/desktop/web/features/models/customModels.tsx) · [相关测试](../../apps/desktop/test/providers.mjs) | 检查轮次上限，目录名或文件片段回传单独确认，知识匹配正文留本机。离线协议不证明真实收费请求。 |
| UI-32 | API 记录保留请求时模型与计费身份 | 桌面 | [自定义 API 模型记录](../ui/v0.2/pages/api-history.md) · [实现](../../apps/desktop/web/features/models/customModels.tsx) · [相关测试](../../apps/desktop/test/providers.mjs) | 换配置后复查旧记录。中断、未完成或未知结果禁完成态动作，不自动重试。 |

## 资料、画布和扩展

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| UI-33 | 资料库统一「文件与成果」「知识笔记」 | 桌面 | [文件与成果](../ui/v0.2/pages/library.md) · [实现](../../apps/desktop/web/features/library/ProjectOutcomes.tsx) · [相关测试](../../apps/desktop/test/resourceLibrary.mjs) | 默认文件页。按项目、类型、收藏、全部版本及正文搜索，切项目或无结果清空旧预览，浏览空项目不建库。 |
| UI-34 | 按版收藏、导出、加入画布与知识互跳 | 桌面 | [文件与成果](../ui/v0.2/pages/library.md) · [实现](../../apps/desktop/web/features/library/ProjectOutcomes.tsx) · [相关测试](../../apps/desktop/test/outcomes.mjs) | 导入新版后旧版引用不漂移。查看相关知识再回原文，应落到同一版本。导出不静默覆盖。 |
| UI-35 | TXT、Markdown、Word、Excel、CSV、文字 PDF 的本机提炼 | 桌面 | [知识笔记](../ui/v0.2/pages/knowledge.md) · [实现](../../apps/desktop/web/shell/projectDesk.tsx) · [相关测试](../../apps/desktop/test/documents.mjs) · [knowledgeHub.tsx](../../apps/desktop/web/features/knowledge/knowledgeHub.tsx) | 复用已导入来源，最多选 16 份有效文本。检查原文定位、手动添加、候选保存与中断，未确认不得引用。 |
| UI-36 | 项目知识与个人通用显式区分 | 桌面 | [知识笔记](../ui/v0.2/pages/knowledge.md) · [实现](../../apps/desktop/web/shell/projectDesk.tsx) · [相关测试](../../apps/desktop/test/projectKnowledge.mjs) · [knowledgeHub.tsx](../../apps/desktop/web/features/knowledge/knowledgeHub.tsx) | 仅操作可见候选，单批至多 256，确认默认取消。来源变化须复核，新版重提不自动通过。 |
| UI-37 | 旧画布知识按原范围查阅 | 桌面 | [旧画布知识](../ui/v0.2/pages/legacy-knowledge.md) · [实现](../../apps/desktop/web/features/knowledge/knowledge.tsx) · [相关测试](../../apps/desktop/test/knowledge.mjs) | 来源改变不再直接复用，不默认提升为个人通用，撤权后不能沿旧入口读原文。 |
| UI-38 | 只选版本参与任务，结果卡回填 | 桌面 | [项目画布](../ui/v0.2/pages/canvas.md) · [实现](../../apps/desktop/web/app.tsx) · [相关测试](../../apps/desktop/test/projections.mjs) | 缩放、移动、框选、交换对比顺序。移除卡不删源，删除或移动后不重复回填。弹窗和设置不响应画布快捷键。 |
| UI-39 | 更多菜单与空画布移除 | 桌面 | [项目画布](../ui/v0.2/pages/canvas.md) · [实现](../../apps/desktop/web/app.tsx) · [相关测试](../../apps/desktop/test/boardNavigation.mjs) · [projectSessions.tsx](../../apps/desktop/web/features/projects/projectSessions.tsx) | 菜单含改名、文件夹和源码。空态、更多、左栏悬停仅对可删空画布生效，无额外弹窗。最后一张或有关联时禁止删除。 |
| UI-40 | 画布文件夹卡与收件箱使用同一临时连接 | 桌面 | [本地资料收件箱](../ui/v0.2/pages/inbox.md) · [实现](../../apps/desktop/web/features/canvas/folders.tsx) · [相关测试](../../apps/desktop/test/folders.mjs) | 仅授权首层，刷新与监听独立，最多八项逐份确认，取消保留已导入部分，切换或退出释放连接。 |
| UI-41 | 铃铛查看收件提醒 | 桌面 | [收件提醒](../ui/v0.2/pages/notifications.md) · [实现](../../apps/desktop/web/shell/shell.tsx) · [相关测试](../../apps/desktop/test/folders.mjs) | 无连接不自动监听，查看不导入、不提炼、不发起任务。断开失败允许重试。 |
| UI-42 | 授权源码只读索引、符号定位和快照 | 桌面 | [项目工作区](../ui/v0.2/pages/project-index.md) · [实现](../../apps/desktop/web/features/coding/projectIndex.tsx) · [相关测试](../../apps/desktop/test/indexIdle.mjs) | 最多 600 份、8 MiB，核对后至多选四份。超限、无权跳过，切走或空闲释放句柄，不执行源码。 |
| UI-43 | 扩展中心承接插件、Skill 和静态包 | 桌面 | [扩展中心 · 插件与 Skill](../ui/v0.2/pages/extensions.md) · [实现](../../apps/desktop/web/features/extensions/portable.tsx) · [相关测试](../../apps/desktop/test/portable.mjs) | 新版本按授权范围管理。重复导入保留画布设置，脚本及执行权限不随包传递。V0.2 分发另验。 |
| UI-44 | 迷你应用与工具发现 | 桌面 | [扩展中心 · 迷你应用](../ui/v0.2/pages/plugins.md) · [实现](../../apps/desktop/web/features/extensions/plugins.tsx) · [相关测试](../../apps/desktop/test/plugins.mjs) | 资料检查、排版海报按启用状态和 Work/Coding 发现。停用保留旧成果，开启不跳过项目规则或审批。 |

## 横向细节

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| UI-45 | 左上蓝色 C 和一个 1px 描边的渠道版本标签 | 桌面 | [新对话](../ui/v0.2/pages/home.md) · [标题栏](../ui/v0.2/desktop-shell.md#标题栏与搜索) · [实现](../../apps/desktop/web/shell/shell.tsx) · [相关测试](../../apps/desktop/test/centaurus.mjs) · [shell.css](../../apps/desktop/web/shell/shell.css) | V0.1 为 Beta v0.1.0。V0.2.0 从左到右为蓝色 C、侧栏开关、全局搜索和单个渠道版本标签。版本由构建注入，收放侧栏时两个按钮等大且位置固定。 |
| UI-46 | 亮暗主题与宽窄窗口背景一致 | 桌面 | [任务对话](../ui/v0.2/pages/conversation.md) · [实现](../../apps/desktop/web/features/extensions/plugins.tsx) · [相关测试](../../apps/desktop/test/centaurus.mjs) | 分别打开项目对话和迷你应用，比较内容区、两侧和底部背景，卡片宽度保留。 |
| UI-47 | 离开知识笔记后立即新对话 | 桌面 | [知识笔记](../ui/v0.2/pages/knowledge.md) · [实现](../../apps/desktop/web/shell/projectDesk.tsx) · [相关测试](../../apps/desktop/test/resourceLibrary.mjs) | 重复切换、返回并快速按快捷键。无残留忙碌提示、空白页或旧请求覆盖，草稿完整。 |
| UI-48 | 常驻壳层和 Studio 共享导航 | 桌面 | [项目与对话导航](../ui/v0.2/pages/projects.md) · [实现](../../apps/desktop/web/app.tsx) · [相关测试](../../apps/desktop/test/folders.mjs) · [projectDesk.tsx](../../apps/desktop/web/shell/projectDesk.tsx) · [侧栏](../../apps/desktop/web/shell/railLayout.ts) · [主窗口](../../apps/desktop/test/centaurus.mjs) | 快速切换搜索、设置、画布与项目。焦点只归一处，旧桥接回调不得覆盖新视图，退出释放目录资源。V0.2.0 拖宽后收起，左缘浮出不挤正文，按空格展开恢复原宽，重启后复核。 |
| UI-49 | 主题同步与嵌入页隔离 | 桌面 | [发送前核对](../ui/v0.2/pages/review.md) · [实现](../../apps/desktop/electron/main.ts) · [相关测试](../../apps/desktop/test/personalSurface.mjs) · [reviewPreload.ts](../../apps/desktop/electron/window/reviewPreload.ts) | 明暗切换后核对标题栏、文本页和审批。拒绝非法色值或非授权发送者，审批保持可信滚动门禁。 |
