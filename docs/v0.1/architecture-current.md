# Centaurus 当前架构

**[V0.1 Beta 现行总稿](architecture-v0.1.md)**　[决策记录](architecture-decisions.md) · [实施与验收矩阵](implementation-matrix.md) · [分页设计](../ui/v0.1/README.md) · [交互细则](../ui/v0.1/workspace-spec.md) · [历史归档](../archive/README.md)

**V0.1 Beta（`0.1.0-beta.1`）** 使用本机个人工作区，离线可管理资料和使用内置工具。项目组织会话，首页和画布选区共用任务服务，成果独立留存。[V0.2](../v0.2/README.md) 为后续版本。

[V0.2.2 长期委托方案](../v0.2.2/README.md)沿用统一任务和项目授权。Bot 身份、例行调度、持续改进尚待实施，现行任务、权限和后台运行边界保持不变。

[主窗口](../../apps/desktop/web/shell.tsx)左上角在 Centaurus 后显示带 1px 描边的 `Beta v0.1.0` 标签。主导航依次为「新对话」「任务记录」「资料库」「扩展中心」。项目树管理会话、项目规则和可选画布，底部提供「个人空间」与「设置」。[桌面实施矩阵](implementation-matrix.md#当前运行时)列出可用入口与限制。

| 要核对的范围 | 生效依据 |
|---|---|
| 对象、任务和验收 | [AD30](architecture-decisions.md#ad30-统一任务架构) 与[核心契约](contracts/task-space.md) |
| 进程、数据、云端模型和学习 | [AD31](architecture-decisions.md#ad31-统一运行时与学习边界) 与[当前实现及缺口](implementation-matrix.md#当前运行时) |
| 工程执行与写回 | [封存决议](../v2/phase-2/BASELINE.md)与[本机验证](../v2/phase-2/local-verification.md)。G1 等待专用环境，G2、G3 关闭 |
| 仍未放行 | 在线网页、真实 Fork、第三方脚本、工具安装与企业接管。设计稿和离线用例不授予权限 |

## 如何裁决冲突

1. **先看决议的范围。** [封存清单](../v2/phase-2/BASELINE.md)记录 v2.8 生效范围和实施顺序，优先于四份归档原文中的“评审稿”“建议先做”。保留归档原文及标签 `design/v2.8`。变更封存条款须另开版本并列出重验范围。桌面预览的实施顺序增量见 [AD27](../archive/v2/phase-2/g0-preview.md)，只解除 G0 暂缓。[AD29](architecture-decisions.md)补充本机验证范围，G1 实验仍暂缓。
2. **同一问题按最新有效决议处理。** AD30 决定工作对象和验收，AD31 决定当前运行边界。工程字段、事务和恢复以[执行契约](../v2/phase-2/project-execution.md)为准，放行还要满足安全评审和验收矩阵。历史总稿只作溯源，沿用的条款以现行决议和专项契约为准。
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
| 身份与输入 | 无企业账号可使用个人区。工作区隔离身份、数据、模型与凭据。资料、记忆、摘要、日志和派生结果继承最严驻留，`local_only` 禁止远程推理。允许评估外发仍须逐用途授权 | [身份](../v2/phase-1/identity.md) · [模型与驻留](../v2/phase-1/gateway.md) |
| 目标与分工 | 普通问答保留在会话中。正式任务自动判断 Work / Coding，混合交付拆成不同模式的子任务。Chief 负责拆分和汇总可见进度，Space 确定领域口径，Sub-Executor 执行。每个任务冻结一个模式、目标、输入版本、验收标准和预算。跨模式只交接获准版本 | [任务](../v2/phase-1/task.md) · [双模式](../v2/phase-1/task-modes.md) |
| 知识与技能 | 核心独立确定适用强制规则及例外，检索插件可推荐可选材料。冻结知识版本并逐项关联证据。个人技能库在同一工作区共享可查看内容，新任务由各项目分别启用版本，旧 Studio 的画布许可保持原范围。导入、启用、引用和获准执行分别处理 | [任务知识](../v2/phase-1/task-knowledge.md) · [个人技能库](../v2/phase-1/plugins.md#个人技能库) |
| 模型与返工 | 提供方、认证、计费分别绑定。规划和独立审查可选高能力模型，执行、自检和修正可选低成本模型。每轮复核授权，按原标准完整复验，受重试次数和根预算共同约束。禁止静默切换到付费路径 | [授权](../v2/phase-1/provider-auth.md) · [审查内核](../v2/phase-1/review-runtime.md) |
| 工具与协同 | 核心校验能力、策略、预算与执行权。审批绑定具体动作，持久认领后才派发。PTC 父调用与宿主回调分别记账。Bus 负责投递，接收端重新核权。未知副作用先核对 | [执行协议](../v2/phase-1/execution.md) · [协同等级](../archive/v2/architecture-v2.7.md#62-协同等级与授权) |
| 交付与学习 | 分列执行状态、逐项证据、验收结论和人工裁决。只有有效接受才形成正向学习信号，撤回须冲销。自动推演仅写 `inferred_ref`，保留人工 `explicit_default`。方法草案、技能发布及工具安装分权 | [经验治理](../v2/phase-1/learning.md) · [持久化](../v2/phase-1/storage.md) |

## 运行时边界

- **桌面进程。** [Electron 主进程](../../apps/desktop/electron/daemon.ts)按配置目录连接一个[常驻 daemon](../../crates/agent-daemon/src/desktop.rs)，在同一私有连接上区分 tasks、personal、studio。Windows 试用包通过本机命名管道重连。已明确授权后台运行的 ChatGPT 项目计划可在 Electron 退出后按原预算继续。普通文档租约随断开失效。daemon 崩溃或结果未知时先核账，禁止自动重发。独立 CLI 仅作兼容和验证。
- **编译边界。** [五个 crate](../../Cargo.toml)中，agent-proto 定义消息，agent-local-tools 做本机计算，agent-storage 管理任务持久化，agent-kernel 决定编排、投影、工具策略与验收，agent-daemon 装配适配器、可信输入和恢复。模型、记忆、上下文、工具、策略、沙箱是逻辑端口，无须按端口数拆进程。
- **一个任务事实源。** `project-tasks/tasks.sqlite3`（CTSK 6）保存项目、会话、唯一 `personal_home`、任务、模型账本、审批、工具动作与学习记录。旧 `agent_local.db`（CTPA）只读导入，保留来源和旧身份。默认绑定不限制云模型使用范围，其他项目与会话必须显式授权。[迁移契约](../v2/phase-1/storage.md)
- **内容与历史。** 旧 `studio.sqlite3` 仅作只读来源。`content/content.sqlite3` 管资料、画布投影及旧任务查阅和未决结算，不接收新 Studio 作业；通过兼容附属表 `board_spaces` / `asset_spaces`（已有旧库在写入打开时原地平滑补建）记录项目归属，支持各项目独立画布与资料空间，历史未绑定画布仍严格限定在 `personal_home`，跨项目放入画布在 SQLite 事务层拒绝。内容库和任务库之间凭版本与回执核对，禁止假定跨库原子提交。
- **模型与学习。** [个人模型](contracts/personal-models.md)经 Rust 核权、外发和结算。ChatGPT 套餐与 OpenAI、Claude、Gemini、DeepSeek 四家 API Key 分开授权和计费。凭据由 Windows DPAPI 保护。普通文本发送前展示当前会话已授权的偏好及单独审阅的技能提示，摘要和技能原文留在本机。左下角「个人空间」经 `personal.memory` 管理本机属主级个人记忆与回答默认值，与会话级[记忆与技能](../v2/phase-1/learning.md)分别治理，均默认留在本机，技能脚本关闭。
- **资料和扩展。** [资料库](../../apps/desktop/web/ProjectOutcomes.tsx)分为「文件与成果」「知识笔记」。个人通用知识通过审核且来源仍有效时才跨项目可见，原文件权限不变。扩展中心仅导入静态内容，外部 Skill 按画布启停，内置工具另受项目规则约束。
- **知识与预算。** [强制规则](contracts/folders-and-knowledge.md)要求容量不足时阻断并提示。当前已区分项目必含文字和可选知识推荐，完整逐条解析待验。[Fork 契约](contracts/workspace-contracts.md)要求分支限额和主线保留量，尚未开放真实分支。

## Coding 的五种承诺

| 用户要求 | 可接受的证据 | v2.8 基线下的处理 |
|---|---|---|
| 解释代码 | 已授权的文件版本、位置与未读范围 | 可用只读索引，明确截断 |
| 交付补丁 | 冻结的选区与输入、候选差异、约定检查 | 可以导出，接受成果不写原目录 |
| 对照函数 | 原版和候选 JS/TS 快照、具名导出与固定用例的实测结果 | 可用现有 QuickJS 验证器，只报告选定范围 |
| 验证工程 | 完整获准输入、依赖与工具链、独立构建及全部必测项的外部可信回执 | G2 未放行，要求工程验证的任务保持受阻。用户显式修订后才可改为只交补丁 |
| 写回原目录 | 已验收版本、独立批准、全依赖复核、合格文件后端和回读回执 | G3 独立关闭。缺少合格条件提交后端时只允许导出 |

**例子。** 新接口必填，旧接口允许留空。若执行方只提交三个通过用例，却没有覆盖旧接口留空，审查必须指出缺项。返工后按原标准复验新旧行为。即使四个函数用例全过，工程未运行和文件未写回仍要分别展示。[E21 的工程夹具](../v2/phase-2/acceptance.md#e21-的可重复夹具)另要求两轮共 4 次构建、16 次用例启动及 2 次依赖准备的记录。

## 维护方式

同一次架构变更先标明适用范围与取代关系，再更新本页有效规则、决策记录和实施矩阵。仅实现既有规则时更新矩阵中的入口、证据和缺口即可。复核旧场景的同时检查新边界，例如补齐知识检索仍要验证停用插件后的强制规则，新增模型仍要验证个人区离线启动和禁止隐式计费。
