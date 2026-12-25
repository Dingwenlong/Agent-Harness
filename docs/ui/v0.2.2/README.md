# Centaurus V0.2.2 · 驾驶舱与我的 Bot

[打开离线设计稿](index.html) · [启航动画预览](launch.webp) · [启航与品牌表达](launch.md) · [版本方案](../../v0.2.2/README.md) · [界面设计总览](../README.md)

[对话中的分工](pages/chat.md#消息方向与身份)可在[架构一致性检查](index.html#mention)中查看。左侧是执行工作的 Bot，右侧是提出需求的我或另一位 Bot。点左栏「新对话」进入[空白输入页](index.html#mention/new)。

[对话中的历史来源](pages/chat.md#历史参考与交接)沿用[新对话走查](../v0.2.1/index.html#chat/history)。长会话检索、纠错和成员交接见 [CTX-07–08](../../v0.2.2/acceptance.md#会话历史)，实际权限变化待运行验收。

**[AD37 单入口设计](../../v0.2.2/task-center-contract.md)**　启航后进入「驾驶舱」。按任务状态找工作，点击一行进入原任务或计划。原任务记录和控制台不再并列。[查看主界面截图](task-center.png) · [专项验收](../../v0.2.2/acceptance.md#驾驶舱专项验收)

**版本与样例。** V0.2.2 的 B1 交付驾驶舱与启航，B2–B6 逐批扩展 Bot，全部沿用 [V0.2.1 语言契约](../../v0.2.1/language-contract.md)。这里用简体中文合成样例演示工作流程，语言切换与缺译回退可在[三语原型](../v0.2.1/index.html)走查。驾驶舱、[右侧成员入口](bot-rail.png)、共创和工作页预览截图使用同一主窗口布局。页面版本与交互以[可点击原型](index.html)为准。

打开 [index.html](index.html) 体验 3 秒启航动画，按 Esc 或点「跳过」可立即进入。[直接进驾驶舱](task-center.html)和下面的页面链接都跳过动画。右上角「原型选项」提供当前页说明、重播启航和明暗切换。

**主窗口。** 沿用 [V0.2.0 桌面布局](../v0.2/desktop-shell.md#标题栏与搜索)。40 px 标题栏左侧依次放 C 图标、侧栏开关、全局搜索和设计稿版本。页标题跟随内容区左缘，收件提醒在右上。中间工作区使用 8 px 圆角。左栏保留新对话、驾驶舱、资料库、扩展中心、项目和最近对话，底部为个人空间、设置两个图标。

**[会话状态栏](pages/chat.md#会话状态栏)。** 打开[项目对话](index.html#mention)或[成员对话](index.html#chat)，底板左侧显示项目和会话偏好。悬停或点击右侧两个入口，分别查看累计 Token 和当前上下文用量的占位浮层。离开对话后，画布恢复到底边。

**我的 Bot。** 右栏三个头像可查看工作进度，点击后选「进入对话」。头像下方分隔线后的成员图标打开[完整名单](index.html#bots)，包括 Bot Designer、手工修订和新建入口。窗口宽度不超过 720 px 时，名单入口移至右上角。左栏不再显示成员分组、名单或创建按钮。见[角标优先顺序与项目隔离](pages/bots.md#走查)。

**B5 · [会话内交互预览](pages/chat.md#会话内交互预览)**　打开[右侧 Bot 状态](index.html#chat/design)试调右栏宽度和角标大小，或打开[架构报告布局](index.html#mention/design)调整条目间距和标题字号。点对比图标看原稿，点上箭头把修改意见追加到对话草稿。所有样例都留在当前页面内存。

**[共创与交接](pages/chat.md#共创与交接)**　从 [AI Chief](index.html#chat/chief) 改写愿景，预览后先取消，再选择「中断恢复」并确认。到驾驶舱展开「交接原文」，核对自己的修改和评审重点。对照[专属与共享技能](index.html#tools/chief)，模拟解除一方绑定或撤回版本。换个重点试跑时刷新页面重新开始。

[V0.2.3 多端对照](../v0.2.3/index.html#preview)沿用架构报告示例，分别展示 Web 预览、VS Code 证据和外部委派的限定交付。

| 设计说明 | 离线交互 | 核对重点 |
| --- | --- | --- |
| [驾驶舱](pages/tasks.md) | [打开](index.html#tasks) | 组合筛选、查看进度和成果、核对两项交付、模拟验收，返回后保留原位置与条件。 |
| [我的 Bot](pages/bots.md) | [打开](index.html#bots) | 从右栏或窄屏右上角打开名单，B2 保留六个基础页签，B5 增加第七页「工作表现」。 |
| [对话](pages/chat.md) | [打开](index.html#chat) | 点击右侧头像后选「进入对话」，也可从名单选择成员。技术架构师的只读报告可核对原任务与输入版本。 |
| [职责](pages/role.md) | [打开](index.html#role) | 从 Bot 名称进入「职责」，核对目标、项目、可用材料、交付、禁止事项和生效版本。 |
| [记忆](pages/memory.md) | [打开](index.html#memory) | 从工作记录提交复盘建议，回到「记忆」核对来源、作用项目和内容。 |
| [技能与工具](pages/tools.md) | [打开](index.html#tools) | 核对岗位绑定的工作方法、版本和本机只读工具。文件写入、Git 和外发单独标明禁止。 |
| [例行任务](pages/routines.md) | [打开](index.html#routines) | 从对话侧栏或已验收交付打开。检查负责人版本、触发条件、时区、执行方式及范围。 |
| [工作记录](pages/history.md) | [打开](index.html#history) | 查看技术架构师的历史报告、版本、验收结论与本页操作。点「追溯」核对证据，再决定是否复盘。 |
| [工作表现](pages/performance.md) | [打开](index.html#performance/architect) | 切换 7 / 30 天，核对首次通过、返工与主动停止，查看原任务、记忆对照和换模型后的重验范围。 |
| [Bot Designer](pages/designer.md) | [打开](index.html#designer) | 从名单页的「新建 Bot」、Designer 对话、职责修订或已验收的报告进入。样例遇到同名技术架构师，建议修订 v1。 |
| [项目对话 · @Bot](pages/mention.md) | [打开](index.html#mention) | 查看两轮对话和报告证据。在输入框左下角选接收方，核对补充目标。 |
| [验收后复用](pages/handoff.md) | [打开](index.html#handoff) | 从驾驶舱或成员工作记录打开 A-17。先追溯证据，再从三个独立入口选择。 |

## 建议走查顺序

1. 在[驾驶舱](index.html#tasks)找「待验收」的反馈摘要，模拟收下整组成果并返回。然后从[项目对话](index.html#mention)选择同事，切到未授权的个人项目，再切回 Centaurus。
2. 打开[职责](index.html#role)，分别暂停项目绑定和成员。只恢复一项，对话仍不能交办。恢复两项后从[验收后的报告](index.html#handoff)分别试用保存技能、新成员委托草案和例行草案。确认没有自动创建或启用任务。
3. [手工修订](index.html#designer/manual)试跑、发布后模拟回读不符。再从 A-17 接续新成员草案，Designer 演示同名岗位修订。重新核对、试跑、发布、启用并回读。
4. 进入[例行任务](index.html#routines)单独开启触发，暂停，再恢复。模拟版本变化，先跳过一次，再核对下一次。只有确认本次执行才向驾驶舱添加一条待验收任务。
5. 从[工作记录](index.html#history)追溯 A-17，将复盘建议交给用户确认，再试用撤回。
6. 进入[工作表现](index.html#performance/architect)，展开「恢复流程检查」，切换近 7 天核对样本提示。模拟更换评审模型，展开 A-26 看当时为什么需要本人决定。切到个人项目，核对原报告、数字和建议均被清除。

## 演示边界

保留目录结构即可离线打开。两个入口共用 frame.js、frame.css、bots.js、co-creation.js、task-center.js、work-preview.js、performance.js、launch.js 和对应样式。「最近对话」回到当前项目样例。资料库、扩展中心、个人空间、设置、收件和搜索等既有静态稿在新标签页打开，保留本页草稿。其他同事可用 `#chat/chief`、`#chat/design`、`#chat/curator` 直接定位。

所有材料和结果均为合成样例。操作只影响当前页面，刷新重置。没有账号、网络、模型、文件访问或真实调度。回读、回退和权限拦截只演示界面状态，实际功能须独立验收。
