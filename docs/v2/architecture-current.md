# Centaurus 当前架构

**v2.9 核心设计 · v2.8 工程封存边界**　[设计决策记录](architecture-decisions.md) · [实施与验收矩阵](implementation-matrix.md) · [封存决议](phase-2/BASELINE.md)

**一套本地核心，两种工作模式，共享持续进化能力。** 新工作从本页进入。补做历史能力时，保留仍有效的用户需求，按当前权限、模块和验收规则接入。

| 要回答的问题 | 当前结论 | 核对依据 |
|---|---|---|
| 按哪一版设计 | [AD30](architecture-decisions.md#ad30-统一任务架构) 确立 v2.9 新任务的对象与执行关系。工程执行沿用 v2.8，其余未修订规则沿用 v2.7 汇总。十个 crate 是目标结构 | [v2.9 总稿](architecture-v2.9.md) · [v2.8 蓝图](architecture-v2.8.md) · [v2.7 全景](architecture-v2.7.md) |
| 目前能体验什么 | [Centaurus v2.8.0-preview.1](phase-2/g0-preview.md) 已接入本机任务、双模式、选定快照补丁、函数验证和个人技能库。现有 Rust 工作区有四个 crate | [桌面范围](phase-1/desktop-modes.md) · [插件预览](phase-1/plugin-preview-272.md) · [Cargo 工作区](../../Cargo.toml) |
| 现在可以推进什么 | 桌面已接入，G0 六项契约和后续离线验证已完成。G1 等待专用环境。工程执行和原目录写回关闭。[独立 UI](../ui/README.md) 的示例审批不产生权限 | [AD27–29](architecture-decisions.md) · [G0 记录](phase-2/g0-verification.md) · [本机验证与缺口](phase-2/local-verification.md) |
| 哪些操作仍关闭 | Docker 工程执行、原目录写回、工具安装均未放行。现有只读索引、导出补丁和选定函数验证继续可用 | [安全评审](phase-2/security-review.md) · [工程验收](phase-2/acceptance.md) |

**当前产品 P0**　按 [AD28](architecture-decisions.md) 优先接入[个人模型](v2.9/personal-models.md)，先完成 ChatGPT 套餐授权、首次主动推理与断开。[P0-A/B 精确契约](v2.9/p0-ab/README.md)已完成[首轮离线检查](v2.9/p0-ab/verification.md)。[P0-C Windows 个人试用](v2.9/p0-c/preview.md)记录一次真实文本推理。[画布工具发现与覆盖修复](v2.9/tool-discovery-preview.md)和[无画布多步执行](v2.9/chatgpt-loop-preview.md)均已进入预览。后者的真实账号多轮表现和用量仍待验证。

**v2.9 已采纳的范围**　项目组织长期工作，会话承载交互，任务驱动执行，画布按需引用，成果独立留存。新建任务从会话开始，自动判断工作方式。新任务统一使用核心记录，基础能力与是否选画布无关。旧 Studio 和项目预览库仍有各自的执行与存储路径。[核心契约](v2.9/task-space.md)规定目标行为，[六阶段清单](v2.9/unification-plan.md)列明差距和验收条件。右栏、Fork 和网页的候选能力继续单独评审。

## 如何裁决冲突

1. **先看决议的范围。** [封存清单](phase-2/BASELINE.md)记录 v2.8 生效范围和实施顺序，优先于四份归档原文中的“评审稿”“建议先做”。保留归档原文及标签 `design/v2.8`。变更封存条款须另开版本并列出重验范围。桌面预览的实施顺序增量见 [AD27](phase-2/g0-preview.md)，只解除 G0 暂缓。[AD29](architecture-decisions.md)补充本机验证范围，G1 实验仍暂缓。
2. **同一问题按最新有效决议处理。** 新任务组织、会话、模式选择、成果与画布关系以 [AD30](architecture-decisions.md#ad30-统一任务架构) 为准。工程执行看 [v2.8 蓝图](architecture-v2.8.md)，字段、事务和恢复以[执行契约](phase-2/project-execution.md)为准，放行还要满足安全评审和验收矩阵。未涉及的内容沿用 [v2.7 不变量](architecture-v2.7.md#12-十一项架构不变量)及相应 Phase 1 契约。文档日期、预览版号、已存在的代码都不能自行扩大权限。
3. **按需求补缺。** 在[决策记录](architecture-decisions.md)查继承、修订、替代或延期，再在[实施矩阵](implementation-matrix.md)查已交付范围与缺口。发现未裁决冲突时保留已授权的低风险路径，阻断有争议的高权限动作，记录待决事项。禁止静默改变任务承诺。
4. **保持历史可读。** 新规则用于新任务或显式修订。读旧成果沿用原版本、依据和结论，重新使用须核对现时授权。旧记录缺少身份、模式或审批时，不从当前界面或画布补猜。

## 一项任务如何贯穿系统

下图是目标职责关系。可选能力按任务装配，实际可用范围见实施矩阵。

```mermaid
flowchart TD
  View["Electron + React · 项目会话、任务中心与可选画布"] --> Main["Electron 主进程 · 可信选择和确认"]
  Main --> Daemon["Rust agent-daemon · 身份、装配与恢复"]
  Daemon --> Kernel["Kernel · 统一任务、上下文、调度、预算与验收"]
  Kernel --> Rules["PolicyGuard · 权限与驻留"]
  Kernel --> Store["Storage · 冻结版本、动作、证据与待投"]
  Kernel --> Model["ModelPort · 按阶段选择获准模型"]
  Kernel --> Tools["ToolEngine · 发现、审批与认领"]
  Tools --> Host["插件宿主 · 受控能力"]
  Tools --> Sandbox["SandboxPort · 强制隔离与限额"]
  Sandbox -.-> Project["可选工程验证 · 当前关闭"]
  Kernel --> Learn["记忆与技能 · 按有效结论分别治理"]
```

| 环节 | 统一规则 | 详细契约 |
|---|---|---|
| 身份与输入 | 无企业账号可使用个人区。工作区隔离身份、数据、模型与凭据。资料、记忆、摘要、日志和派生结果继承最严驻留，`local_only` 禁止远程推理。允许评估外发仍须逐用途授权 | [身份](phase-1/identity.md) · [模型与驻留](phase-1/gateway.md) |
| 目标与分工 | 普通问答保留在会话中。正式任务自动判断 Work / Coding，混合交付拆成不同模式的子任务。Chief 负责拆分和汇总可见进度，Space 确定领域口径，Sub-Executor 执行。每个任务冻结一个模式、目标、输入版本、验收标准和预算。跨模式只交接获准版本 | [任务](phase-1/task.md) · [双模式](phase-1/task-modes.md) |
| 知识与技能 | 核心独立确定适用强制规则及例外，检索插件可推荐可选材料。冻结知识版本并逐项关联证据。个人技能库在同一工作区共享可查看内容，新任务由各项目分别启用版本，旧 Studio 的画布许可保持原范围。导入、启用、引用和获准执行分别处理 | [任务知识](phase-1/task-knowledge.md) · [个人技能库](phase-1/plugins.md#个人技能库) |
| 模型与返工 | 提供方、认证、计费分别绑定。规划和独立审查可选高能力模型，执行、自检和修正可选低成本模型。每轮复核授权，按原标准完整复验，受重试次数和根预算共同约束。禁止静默切换到付费路径 | [授权](phase-1/provider-auth.md) · [审查内核](phase-1/review-runtime.md) |
| 工具与协同 | 核心校验能力、策略、预算与执行权。审批绑定具体动作，持久认领后才派发。PTC 父调用与宿主回调分别记账。Bus 负责投递，接收端重新核权。未知副作用先核对 | [执行协议](phase-1/execution.md) · [协同等级](architecture-v2.7.md#62-协同等级与授权) |
| 交付与学习 | 分列执行状态、逐项证据、验收结论和人工裁决。只有有效接受才形成正向学习信号，撤回须冲销。自动推演仅写 `inferred_ref`，保留人工 `explicit_default`。方法草案、技能发布及工具安装分权 | [经验治理](phase-1/learning.md) · [持久化](phase-1/storage.md) |

## 运行时边界

- **目标结构**沿用 [v2.7 编译依赖](architecture-v2.7.md#81-十个-crate-与编译期依赖)。现有 `agent-proto`、`agent-kernel`、`agent-storage`、`agent-daemon` 逐步分离 Policy、Bus、PTC、Sandbox、Memory 和 Skills。Storage 不依赖 Kernel，不启动模型或执行引擎。两个工作模式共用内核。
- **六个 Turn 端口**为 `ModelPort`、`MemoryPort`、`ContextEngine`、`ToolEngine`、`PolicyGuard`、`SandboxPort`。身份、审计、插件宿主及可选企业适配由 daemon 装配。工程执行归入 SandboxPort 可选能力。启动普通桌面任务不探测、不启动 Docker。
- **插件按需加载**。核心保留授权、动作账本、预算、恢复、验收与强制规则。领域工具、媒体生成、可选检索和 Mini App 界面经过[插件契约](phase-1/plugins.md)接入。插件不得自行签发权限、判定自己通过或直接改核心库。
- **持久化分阶段演进**。现有 [Studio](../../crates/agent-storage/src/studio.rs) 与[审查库](../../crates/agent-storage/src/lib.rs)分开。工程任务以核心库为权威，通过待投记录幂等回填 Studio。新表和恢复流程沿用[工程状态契约](phase-2/project-execution.md#6-状态归属与升级)，禁止假定跨库原子提交或直接对用户旧库执行初始 DDL。

## Coding 的五种承诺

| 用户要求 | 可接受的证据 | v2.8 基线下的处理 |
|---|---|---|
| 解释代码 | 已授权的文件版本、位置与未读范围 | 可用只读索引，明确截断 |
| 交付补丁 | 冻结的选区与输入、候选差异、约定检查 | 可以导出，接受成果不写原目录 |
| 对照函数 | 原版和候选 JS/TS 快照、具名导出与固定用例的实测结果 | 可用现有 QuickJS 验证器，只报告选定范围 |
| 验证工程 | 完整获准输入、依赖与工具链、独立构建及全部必测项的外部可信回执 | G2 未放行，要求工程验证的任务保持受阻。用户显式修订后才可改为只交补丁 |
| 写回原目录 | 已验收版本、独立批准、全依赖复核、合格文件后端和回读回执 | G3 独立关闭。缺少合格条件提交后端时只允许导出 |

**例子。** 新接口必填，旧接口允许留空。若执行方只提交三个通过用例，却没有覆盖旧接口留空，审查必须指出缺项。返工后按原标准复验新旧行为。即使四个函数用例全过，工程未运行和文件未写回仍要分别展示。[E21 的工程夹具](phase-2/acceptance.md#e21-的可重复夹具)另要求两轮共 4 次构建、16 次用例启动及 2 次依赖准备的记录。

## 维护方式

同一次架构变更先标明适用范围与取代关系，再更新本页有效规则、决策记录和实施矩阵。仅实现既有规则时更新矩阵中的入口、证据和缺口即可。复核旧场景的同时检查新边界，例如补齐知识检索仍要验证停用插件后的强制规则，新增模型仍要验证个人区离线启动和禁止隐式计费。
