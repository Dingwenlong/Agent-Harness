# Centaurus 能力与证据

[产品](PRODUCT.md) · [领域模型](DOMAIN.md) · [使用体验](EXPERIENCE.md) · [系统架构](ARCHITECTURE.md) · [能力与证据](CAPABILITY-MATRIX.md)

本页回答“今天能用到哪一步，下一次改动要保住什么”。按用户行为查下表，再到[八张回归明细](regression/README.md)核对稳定编号、证据和预期。**范围、实现和实测分别记录。** 测试文件存在、按钮可点或原型可走查都不能证明真实业务已通过。

## 当前对照

| 对照 | 可以据此判断什么 | 不能向外推断什么 |
|---|---|---|
| [内部 p21](v0.2/beta.md) · 标签 `v0.2.0-internal.p21` 对应 `6363160`，成包源码 `815de6b` | Windows x64、Alpha.6、CTSK 8、`task_space_v1`。收口记录中有 Rust、桌面、旧库和打包专项结果 | 尚未公开发布 Beta。相同版本号的后续源码不自动获得该包实测结论 |
| [p20 实机](v0.2/beta.md#p20-真实渠道复验) · `de92dba` | ChatGPT 套餐 Astra 的直接发送、生成中停止、撤权恢复及规划，四次请求有本机结算证据 | 不能证明 p21 上所有模型、双模型全流程、API Key 渠道或平台最终扣费 |
| p21 后源码 · `ac24c16`，本次对照至 `9be6a2a` | 项目切换约束、会话状态栏和侧栏调整可在源码定位。多角色对话有最新页面设计 | 未将这些变更记为 p21 成包行为。用量数字、后续 Bot 与跨端功能另验 |
| [冻结设计与增补](regression/design-freeze.md) | 决定各版本应提供哪些能力和拒绝路径。原 506 项加历史 10 项、共创 3 项、终端与手机及云任务 18 项、自托管与云端 Bot 和 Routine 18 项、工作质量与表现 30 项 | 585 是场景索引规模。p21 记录里的 516 项是当时快照，不能追记后续增补已经通过 |

## 当前能做什么

下表按用户工作归类，每行可能关联多个回归状态。代码链接供定位，已执行的测试以对应版本的核验记录为准。

| 用户工作 | 当前可达范围 | 缺口或下一次必须证明的行为 | 定位与复验 |
|---|---|---|---|
| 无账号开始工作 | 默认个人项目、新建或重开会话、无画布本机任务、预览并交付 | 换入口后仍能从四行得到按序三项，查看和验收不重复建单 | [工作区](../apps/desktop/web/shell/projectDesk.tsx) · [V29-T](regression/inherited-tasks.md) |
| 添加材料和整理上文 | 选择、粘贴、拖入文件，选段引用、私人标记和来源定位 | 侧问目前是独立草稿。不能据此宣称隔离执行、完整 Fork 或网页会话已上线 | [选段](../apps/desktop/web/features/chat/conversationSelection.tsx) · [PASTE、DROP、SEL](regression/v0.2.md) |
| 继续对话 | 打开历史、保留消息版本、编辑合格的最后一条本人消息 | 套餐普通问答不自动带入历史。跨会话参考、长会话检索和更正沿 CTX 交付 | [会话存储](../core/agent-storage/src/local_tasks/store/sessions.rs) · [会话契约](v0.2/conversation-context.md) |
| 查看与控制进度 | 任务记录与单项目 Agent 控制台分开。可见真实阶段、证据及部分任务的暂停与继续 | 有画布选择需跨库核对时使用完整刷新。不能把 C2 扩为所有任务和 PTC 回调控制。丢回包只查账 | [控制台](../apps/desktop/web/features/tasks/agentConsole.tsx) · [C1、C2、RUN](regression/v0.2.md) |
| 查看项目与用量 | 当前源码在组装上下文后固定项目。会话状态栏显示两个用量入口 | Token 累计和当前上下文均为占位。后续需分别核对请求回执与组装内容，不能用单轮估计 | [状态栏源码](../apps/desktop/web/features/chat/sessionStatus.tsx) · [页面规格](ui/v0.2/pages/conversation.md) |
| 资料、画布与知识 | 文件夹授权、文件快照、核对摘录、知识引用、画布组织及版本化成果复用 | 上游撤回后能查看获准历史，禁止新复用。强制知识缺失不能继续假定规则已满足 | [资料与知识契约](v0.2/contracts/folders-and-knowledge.md) · [K、W](regression/inherited-base.md) |
| 检查与修改建议 | 本机静态检查、补丁候选、受控 JS 或 TS 函数验证及证据查看 | 不将函数验证扩展成任意工程执行、原目录写回或自动发布。工程能力依封存决定逐项复核 | [工程契约](v0.2/contracts/engineering.md) · [E](regression/inherited-base.md) |
| ChatGPT 套餐工作 | 普通文本、规划及有界的双模型顺序协作有不同路径。协作支持 Astra 规划复核、Sol 执行返工 | 返工上限 0、1、2 对应最多 3、5、7 次请求。按原条件完整复验。顺序协作不能证明多 Bot 已并行运行 | [协作实现](../core/agent-daemon/src/personal/team.rs) · [Alpha.6](v0.2/alpha.6.md) · [C3](regression/v0.2.md) |
| 自选模型与费用 | OpenAI、Claude、Gemini、DeepSeek API Key 配置与受控调用路径。OpenAI 套餐和 API 分开 | Claude、Gemini、DeepSeek 实机仍受阻。OpenAI API 也不能借套餐证据放行。独立 API 单任务最多 6 轮，不能与协作或多步预算相加 | [模型设置](../apps/desktop/web/features/models/customModels.tsx) · [模型契约](v0.2/contracts/personal-models.md) |
| 关闭窗口后继续 | Windows 预览版可为合格的多步计划单独授权后台交接，并接回原记录 | 普通文本、双模型协作、API 任务不继承后台许可。现有多步追加请求最多 6 次、限 10 分钟，不能当作长期例行服务 | [后台交接](../core/agent-daemon/src/desktop/handoff.rs) · [R1-03](regression/v0.2.1.md) |
| 验收并复用 | 打开原证据、整组收下或退回，复用有效成果版本。会话纠错可形成待核对建议，技能另行发布 | 单次反馈不自动提升为长期默认。来源失效后不能绕过撤销。长期成员学习、四域联动另验 | [验收](../core/agent-storage/src/local_tasks/store/outcomes.rs) · [记忆](../core/agent-storage/src/local_tasks/store/memory.rs) · [技能](../core/agent-storage/src/local_tasks/store/learn.rs) |
| 扩展与小工具 | 目录发现、静态登记、按项目启用、分发与画布引用有已接入路径 | MT2-01–04 执行与回填关闭，MT4 提炼仍是设计。区分搜索、挂卡、执行与实际计费 | [扩展目录](v0.2/extension-directory-contract.md) · [小工具](v0.2/mini-tools-contract.md) · [DIR、MT](regression/v0.2.md) |

## 后续版本怎样放行

依[统一顺序](regression/integration.md#统一顺序)推进。旧版设计曾使用不同的版本编号，按[现行归属](regression/integration.md#版本归属)和场景键查找。旧版已有的局部实现仍需保留，不能直接视为新批次已通过。

| 批次 | 计划交付与可观察的放行条件 | 场景与依据 |
|---|---|---|
| V0.2.1 R1 | [R1.0 基线](v0.2.1/r1-implementation.md#基线核对清单)已签核（`bf1226a`）。[R1.1–R1.5 本机取证](v0.2.1/r1-implementation.md#r15-复核入口)覆盖首启、配对、单写入、逐任务执行资格、断线接管、撤销、清单查账、收下与拒收、p21 回接、三语、实例限额及只读历史。修订后进入 R2，[Preview 1 增补](v0.2.1/closeout.md)待独立复核。干净 Windows 与真实跨登录会话隔离仍待补证 | [R1-01–04 与继承集](v0.2.1/acceptance.md#继承与联合验收) · [14 项对应位置](v0.2.1/r1-implementation.md#评审项与验收位置) |
| V0.2.1 R2 | 内部 SDK 先接桌面。多客户端争用只产生一个有效决定，重连先恢复读取。验证通用幂等、订阅回放、多资料实例语言同步、受信端兼容与获准历史派发。CTSK 9 和历史续用已签核离线隔离范围，正式资料默认 8，联网待验 | [R2-01–05、LANG-01–12、CTX-01–06](regression/v0.2.1.md) |
| V0.2.2 B1–B2 | 合并驾驶舱和旧链接，保留无 Bot 路径。建立长期成员、职责和项目绑定，隔离试跑，启用前后独立回读。B2 另验单分派按需装载、闲置无调用和旧代次失效 | [TC、LAUNCH、BOT-01–15](regression/v0.2.2.md)、[WORK-01–05](regression/v0.2.2.md#工作质量与表现) |
| V0.2.2 B3 | 四域学习、技能绑定与撤回已获[本机隔离终验](v0.2.2/b3-acceptance.md)。跨项目派生及正式渠道另验 | [BOT-16–24、49、CTX-07、WORK-06–10](v0.2.2/acceptance.md) |
| V0.2.2 B3.5 | 正式设计，待取证。先核对原条件接续与交付，再对照日常工作和撤除后的人工成本。产品和技术复核均通过后再按 B4 自身条件准入 | [RW-01–12](regression/real-work.md) · [试用与签核](v0.2.2/acceptance.md#b35-真实工作闭环验证) |
| V0.2.2 B4 | 先验证一项高频只读核验，待确认后按权认领。双端确认不重复建单，后台不自动发云请求 | [BOT-25–34、TC-15、WORK-11–12](v0.2.2/acceptance.md) |
| V0.2.2 B5–B6 | 先验工作表现和简化建议，再验可修改愿景、会话内交互预览、Designer、条件检查、独立复核、串行交接与有收益的有限并行。关闭预览不自动派发。B6 按[实例与分派](v0.2.2/acceptance.md#分派与执行实例)复验同一 Bot 多分支、交接和尝试计数 | [BOT-35–48、50–51、TC-16、CTX-08](regression/v0.2.2.md)、[WORK-13–18](regression/v0.2.2.md#工作质量与表现) |
| V0.2.2 AD53 · 跨批次增补 | [资源感知 L1](v0.2.2/resource-change-contract.md) 待实施。原有版本核验和观察失效仅作继承依据。补验无通知的并发提交、固定快照、失权、恢复与无 Bot 路径。禁止静默覆盖，L2、L3 仅预留 | [B1–B6 补充断言](v0.2.2/acceptance.md#资源变更感知) · [矩阵归属](regression/v0.2.2.md#资源变更感知) |
| V0.2.3 本机优先 | [CLI](v0.2.3/terminal-mobile.md) → R3 共用查单基础 → R4 选区与证据 → R5 受限 MCP／SDK。完整 Web 按需补验。各端待取证 | [CLI、R3–R5、CTX-09–10、EDGE-01–02、11–12](regression/v0.2.3.md) |
| V0.2.3 阶段 2 | [手机遥控](v0.2.3/terminal-mobile.md)后移，验证在线控制、撤权和断网拒绝 | [MOB-01–06、EDGE-03–04](regression/v0.2.3.md) |
| V0.2.3 阶段 3–4 | [自托管服务](v0.2.3/self-hosted.md)完成身份核对、隔离、停机和恢复后，再验[云任务](v0.2.3/terminal-mobile.md)。电脑关机时独立受理、查账和验收 | [HOST、CLOUD 各 6 项](regression/v0.2.3.md#host-自托管-cloud-runtime)、[EDGE-05–08](regression/v0.2.3.md#跨端工作质量与表现) |
| V0.2.3 阶段 5 | [云端成员与例行](v0.2.3/cloud-bots.md)单独绑定项目并试跑。验证提醒、限额自动执行、重复触发、撤权和恢复 | [CBOT、CRUN 各 6 项](regression/v0.2.3.md#cbot-云端-bot)、[EDGE-09–10](regression/v0.2.3.md#跨端工作质量与表现) |
| V0.2.3 整版联验 | 补齐各端、撤权、断线、跨端证据和独立委派。阶段号只标技术归属。缺端不能签整版 | [各组共 71 项，含 INT-01–08](regression/v0.2.3.md) |

## 后续研发规划

[V0.2.4 自举](v0.2.4/README.md)与 [V0.3.0 持续迭代](ROADMAP.md#持续自举)尚待专项设计和实测。当前范围见[「检查与修改建议」](#当前能做什么)。D1–D6 是计划批次，不计入已登记场景。工程执行、原目录写回和 Git 交付分别取证，沿用 [E01–E33](regression/sources/engineering.md) 的拒绝与恢复要求。新增平台和动作在实施前按下列规则补验收编号与自动检查。

## 维护规则

[基础场景](regression/inherited-base.md) 144 项、[统一任务](regression/inherited-tasks.md) 101 项、[界面](regression/interactions.md) 49 项、[V0.2.0](regression/v0.2.md) 86 项、[V0.2.1](regression/v0.2.1.md) 27 项、[V0.2.2](regression/v0.2.2.md) 97 项、[V0.2.3](regression/v0.2.3.md) 71 项、[跨版本](regression/cross-version.md) 10 项。行级状态由[回归总表](regression/README.md)维护，本页不另建编号或逐条复制断言。

1. 设计变动先确定继承、增强、迁移、合并、替代、新增、暂缓或退场。保留旧键。改变默认值或去掉入口时写明去向、拒绝行为及回退。
2. 先更新原验收表、对应明细和总表，再刷新本页受影响行。给出源码入口、实际可达范围、待补条件。原型和部分接入始终标清限制。
3. 实测时记录提交与构建、环境、输入、授权、动作数量、回执与结果。失败、阻塞和未测分别保留。相同构建与前置条件的同一证据可以复用。
4. 从仓库根执行 `python -B docs/regression/check.py` 核对八表。另查本页的长期文档链接和汇总，运行验收按[演进规范](regression/evolution.md)与[核验记录](regression/verification.md)分层开展。脚本通过不能证明真实渠道、运行时或业务验收通过。
