# Centaurus V0.2.2 · 驾驶舱与我的 Bot

[打开离线设计稿](index.html) · [启航动画预览](launch.webp) · [启航与品牌表达](launch.md) · [版本方案](../../v0.2.2/README.md) · [界面设计总览](../README.md)

[对话中的历史来源](pages/chat.md#历史参考与交接)沿用[新对话走查](../v0.2.1/index.html#chat/history)。长会话检索、纠错和成员交接见 [CTX-07–08](../../v0.2.2/acceptance.md#会话历史)，实际权限变化待运行验收。

**[AD37 单入口设计](../../v0.2.2/task-center-contract.md)**　启航后进入「驾驶舱」。按任务状态找工作，点击一行进入原任务或计划。原任务记录和控制台不再并列。[查看主界面截图](task-center.png) · [专项验收](../../v0.2.2/acceptance.md#驾驶舱专项验收)

**版本与样例。** V0.2.2 的 B1 交付驾驶舱与启航，B2–B6 逐批扩展 Bot，全部沿用 [V0.2.1 语言契约](../../v0.2.1/language-contract.md)。这里用简体中文合成样例演示工作流程，语言切换与缺译回退可在[三语原型](../v0.2.1/index.html)走查。截图与动效文件保留为历史快照，图中旧版本标识不代表当前归属。页面版本与交互以[可点击原型](index.html)为准。

打开 [index.html](index.html) 体验 3 秒启航动画，按 Esc 或点「跳过」可立即进入。[直接进驾驶舱](task-center.html)和下面的页面链接都跳过动画。标题栏可切换明暗、重播启航或打开当前页说明。左栏可换同事，点组名查看名单，点加号请 Bot Designer 起草职责。

悬停右侧头像查看工作进度，点击展开该成员的任务。技术架构师的样例同时有待授权和执行中的任务，可验证[角标优先顺序与项目隔离](pages/bots.md#走查)。

**B5 · [会话内交互预览](pages/chat.md#会话内交互预览)**　打开[右侧 Bot 状态](index.html#chat/design)试调右栏宽度和角标大小，或打开[架构报告布局](index.html#mention/design)调整条目间距和标题字号。点对比图标看原稿，点上箭头把修改意见追加到对话草稿。所有样例都留在当前页面内存。

[V0.2.3 多端对照](../v0.2.3/index.html#preview)沿用架构报告示例，分别展示 Web 预览、VS Code 证据和外部委派的限定交付。

| 设计说明 | 离线交互 | 核对重点 |
| --- | --- | --- |
| [驾驶舱](pages/tasks.md) | [打开](index.html#tasks) | 组合筛选、查看进度和成果、核对两项交付、模拟验收，返回后保留原位置与条件。 |
| [我的 Bot](pages/bots.md) | [打开](index.html#bots) | 从左栏组名打开名单，点「＋」进入 Bot Designer。点 AI Chief、Bot Designer、技术架构师或知识管理员进入各自的六页签。 |
| [对话](pages/chat.md) | [打开](index.html#chat) | 点左栏 Bot 名称。默认展示技术架构师的只读报告，点「查看证据」核对原任务与输入版本。 |
| [职责](pages/role.md) | [打开](index.html#role) | 从 Bot 名称进入「职责」，核对目标、项目、可用材料、交付、禁止事项和生效版本。 |
| [记忆](pages/memory.md) | [打开](index.html#memory) | 从工作记录提交复盘建议，回到「记忆」核对来源、作用项目和内容。 |
| [技能与工具](pages/tools.md) | [打开](index.html#tools) | 核对岗位绑定的工作方法、版本和本机只读工具。文件写入、Git 和外发单独标明禁止。 |
| [例行任务](pages/routines.md) | [打开](index.html#routines) | 从对话侧栏或已验收交付打开。检查负责人版本、触发条件、时区、执行方式及范围。 |
| [工作记录](pages/history.md) | [打开](index.html#history) | 查看技术架构师的历史报告、版本、验收结论与本页操作。点「追溯」核对证据，再决定是否复盘。 |
| [Bot Designer](pages/designer.md) | [打开](index.html#designer) | 从「我的 Bot」右侧加号、Designer 对话、职责修订或已验收的报告进入。样例遇到同名技术架构师，建议修订 v1。 |
| [项目对话 · @Bot](pages/mention.md) | [打开](index.html#mention) | 从新对话或 Bot 详情进入。用 @Bot 选择接收方，核对当前项目，填写补充目标。 |
| [验收后复用](pages/handoff.md) | [打开](index.html#handoff) | 从驾驶舱或成员工作记录打开 A-17。先追溯证据，再从三个独立入口选择。 |

## 建议走查顺序

1. 在[驾驶舱](index.html#tasks)找「待验收」的反馈摘要，模拟收下整组成果并返回。然后从[项目对话](index.html#mention)选择同事，切到未授权的个人项目，再切回 Centaurus。
2. 打开[职责](index.html#role)，分别暂停项目绑定和成员。只恢复一项，对话仍不能交办。恢复两项后从[验收后的报告](index.html#handoff)分别试用保存技能、新成员委托草案和例行草案。确认没有自动创建或启用任务。
3. [手工修订](index.html#designer/manual)试跑、发布后模拟回读不符。再从 A-17 接续新成员草案，Designer 演示同名岗位修订。重新核对、试跑、发布、启用并回读。
4. 进入[例行任务](index.html#routines)单独开启触发，暂停，再恢复。模拟版本变化，先跳过一次，再核对下一次。只有确认本次执行才向驾驶舱添加一条待验收任务。
5. 从[工作记录](index.html#history)追溯 A-17，将复盘建议交给用户确认，再试用撤回。

## 演示边界

保留目录结构即可离线打开。两个入口共用 bots.js、task-center.js、launch.js 和对应样式，沿用上级目录的品牌图与 V0.1 桌面样式。「最近对话」回到当前项目样例。资料库、扩展中心、个人空间、设置和搜索链接到既有 V0.1 静态稿。其他同事可用 `#chat/chief`、`#chat/design`、`#chat/curator` 直接定位。

所有材料和结果均为合成样例。操作只影响当前页面，刷新重置。没有账号、网络、模型、文件访问或真实调度。回读、回退和权限拦截只演示界面状态，实际功能须独立验收。
