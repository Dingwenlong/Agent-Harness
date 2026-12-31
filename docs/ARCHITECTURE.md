# Centaurus 系统架构

[产品](PRODUCT.md) · [领域模型](DOMAIN.md) · [使用体验](EXPERIENCE.md) · [系统架构](ARCHITECTURE.md) · [能力与证据](CAPABILITY-MATRIX.md)

**当前**是 Electron 桌面宿主与 Rust `agent-daemon` 配合工作的本机系统。**目标**是一个可独立运行、可被多个客户端复用的 Rust Runtime。现有 daemon、私有通信与 Windows 后台交接是迁移起点。独立发行、内部 SDK、浏览器和外部接口各有放行条件。

## 架构图谱

从[系统全景](../.arch/context.mmd)开始。每张图用 `@scope` 标注范围，`@source` 给出仓库相对路径。首版在本地开发基线 `0336297` 核对，图谱分支以 `afecdfe` 为基础，不含并行开发中的 B2 实现。B2 单成员委托按契约展示，CTSK 10 仅列候选模式和隔离演练。开关、版本与验收状态以[能力与证据](CAPABILITY-MATRIX.md)及各批实施记录为准。

| 想核对的问题 | 阅读路径 |
|---|---|
| 会话、画布和驾驶舱看到的是同一项工作吗？ | [项目对象与引用](../.arch/domain.mmd) → [驾驶舱归组](../.arch/flow-cockpit.mmd) → [从目标到验收](../.arch/flow-delivery.mmd) |
| 哪个进程持有写入权？数据存在哪里？ | [两种宿主](../.arch/runtime/context.mmd) → [Rust 依赖](../.arch/runtime/impl/class-crates.mmd) → [任务与内容存储](../.arch/runtime/impl/flow-data.mmd) |
| 中断后怎么处理？执行完成是否代表通过？ | [本机执行](../.arch/task/flow.mmd) → [状态和尝试](../.arch/task/impl/state-local.mmd) → [认领与重连](../.arch/task/impl/seq-dispatch.mmd) → [核账与验收](../.arch/task/impl/flow-verdict.mmd) |
| 模型能收到什么？经验如何复用？ | [出站条件](../.arch/security/flow.mmd) → [套餐和 API 多步执行](../.arch/security/impl/flow-rounds.mmd) → [记忆来源](../.arch/memory/flow.mmd) → [技能发布](../.arch/memory/impl/flow-skill.mmd) |
| 单成员如何接单？哪些仍在规划？ | [B2 本机清单](../.arch/bot/flow.mmd) → [B3 隔离验证](v0.2.2/b3-acceptance.md) → 后续设计：[B3.5–B6](../.arch/roadmap/flow-bots.mmd) → [多端实施顺序](../.arch/roadmap/flow-clients.mmd) → [遥控与云任务](../.arch/roadmap/flow-cloud.mmd) |
| 稳定版怎样开发下一版？ | [自举流程图](../.arch/roadmap/flow-developer.mmd) · [V0.2.4 隔离与验收](v0.2.4/README.md) · [V0.3.0 持续自举](ROADMAP.md#持续自举)。仅属规划，沿用[工程封存条件](v0.2/contracts/engineering.md) |

**维护方式。** 用支持 Mermaid 的编辑器打开 `.mmd`，也可直接读取文本。修改边界时保留未变化的节点 ID，复核上游跳转、失败分支和来源。评审意见可在图末以 `%% @review` 和 `%% @reply` 关联节点，任务授权和验收仍在原系统完成。`roadmap/` 存放已纳入设计的内容，临时方案在 `.arch/.evolve/` 隔离，不进入版本库。

已安装 Codex 适配版 `arch-modeling` 时，可在仓库根目录运行以下命令。校验使用本机 Python、Playwright 和 Chromium。加上 `--html` 和新的输出文件路径可生成离线快照，快照不随图源自动更新。候选方案另加 `--proposal` 和方案标识。

```powershell
$codexHome = if ($env:CODEX_HOME) { $env:CODEX_HOME } else { Join-Path $HOME '.codex' }
python -X utf8 -B "$codexHome/skills/arch-modeling/scripts/arch_diagram_check.py" --root .
```

## 现行桌面

```mermaid
flowchart TD
    UI[React 工作区与任务视图] --> Bridge[受限 preload 与 IPC]
    Bridge --> Main[Electron 主进程]
    Main --> Native[原生选择与可信确认]
    Main -->|私有通道| Agent[Rust agent-daemon]
    Agent --> Kernel[任务编排与受控执行]
    Agent --> Personal[个人模型与授权]
    Kernel --> Local[本机工具]
    Kernel --> Store[agent-storage]
    Personal --> Store
    Personal -->|按渠道核权| Model[已授权模型服务]
    Store --> Task[(CTSK 任务库)]
    Store --> Content[(内容库)]
```

图示职责和数据去向，具体调用与事务以源文件为准。Windows x64 内部基线为 Alpha.6-p21，私有协议 `task_space_v1`，任务库 CTSK 8。版本号、构建摘要、协议和库结构分别核验。详见[收口证据](v0.2/beta.md)。

### 现有边界与代码入口

| 边界 | 已承担的工作 | 变更时先看 |
|---|---|---|
| React 与 TypeScript | 项目、会话、草稿、输入预览与任务投影。客户端只展示有权看到的状态 | [工作区](../apps/desktop/web/shell/projectDesk.tsx)、[套餐对话](../apps/desktop/web/features/chat/homeChat.tsx)、[控制台](../apps/desktop/web/features/tasks/agentConsole.tsx) |
| Electron 主进程 | 窗口隔离、受限 IPC、启动和接回 daemon、原生交互与现行控制确认。渲染器不持厂商密钥或任意系统权限 | [主进程](../apps/desktop/electron/main.ts)、[桥接](../apps/desktop/electron/preload.ts)、[通信](../apps/desktop/electron/runtime/daemon.ts)、[暂停与继续](../apps/desktop/electron/tasks/dispatch.ts) |
| Rust 入口 | 当前有 `desktop`、Windows `desktop-resident`、`local-tasks`、`workspace` 等入口。打包的 Windows 版本有受限后台交接，不能据此推定已提供通用多端服务 | [启动与构建声明](../core/agent-daemon/src/main.rs)、[桌面宿主](../core/agent-daemon/src/desktop.rs)、[后台交接](../core/agent-daemon/src/desktop/handoff.rs) |
| 任务与模型事实 | `project-tasks/tasks.sqlite3` 是权威任务库，保存任务、会话、模型请求与回执等。新执行不能写入旧任务链路 | [任务存储](../core/agent-storage/src/local_tasks/store.rs)、[模型账本](../core/agent-storage/src/local_tasks/store/model.sql)、[派发](../core/agent-storage/src/local_tasks/store/dispatch.rs) |
| 内容与旧数据 | `content/content.sqlite3` 保存画布、资料、知识与相关归属。旧数据按来源映射、历史读取和未决结算处理 | [内容存储](../core/agent-storage/src/studio/content.rs)、[存储契约](v0.2/contracts/storage.md)、[AD30、AD31](v0.2/architecture-decisions.md) |

### Rust 实际依赖

按[当前 Cargo 工作区](../Cargo.toml)列出内部生产依赖。这里的模块职责不要求一项能力拆成一个 crate。

| crate | 直接依赖的内部 crate | 主要职责 |
|---|---|---|
| [agent-proto](../core/agent-proto/Cargo.toml) | 无 | 共享数据结构、计划与证据、回执及协议类型 |
| [agent-local-tools](../core/agent-local-tools/Cargo.toml) | proto | 受控本机操作与输出 |
| [agent-storage](../core/agent-storage/Cargo.toml) | proto | 事务、状态、版本、来源与恢复。local-tools 仅用于开发测试 |
| [agent-kernel](../core/agent-kernel/Cargo.toml) | proto、local-tools、storage | 任务编排、路由、预算、工具调用与验收逻辑 |
| [agent-daemon](../core/agent-daemon/Cargo.toml) | proto、kernel、storage | 实例、进程入口、项目请求、个人模型渠道、授权及出站 |

新增能力先判断能否复用以上边界。存储层不反向依赖内核或桌面端。插件可承载专业工具与界面，权限裁决、执行记录、恢复与验收留在核心。企业适配保留独立边界，个人区启动不依赖企业登录。历史架构中的 crate 划分、离线 DDL 和接入草案不代表当前构建。

## 每次动作共同遵守的约束

1. **先核身份，再查数据。** 先确定资料实例、主体、项目与来源。对适用的客户端、任务、绑定、工具、版本和动作取授权交集。拒绝优先。搜索、计数、错误提示、日志和导出同样受约束。
2. **准备不产生外部效果。** 冻结目标、输入版本、可见范围、验收条件、模型与计费路径。模型选择、工具搜索、画布挂卡和预览都不代表可执行。实际调用前再次核权。
3. **分开驻留与授权。** `local_only` 及受限衍生内容禁止外发。混合输入继承最严格约束。个人区的 `sync_to_platform` 只允许继续评估授权。账号关联、套餐、API Key 与外部披露分别核对。未授权时不自动降级到其他付费渠道。
4. **先认领，后执行，再结算。** 按动作适用条件核销批准、预占预算、记录认领。外部调用在事务外发生。回执丢失先按原键查账，不能证明效果时进入待核对。使用量未知保留未知。停止新派发不抹掉已发请求。
5. **验收绑定原版本。** 每个新候选按完整条件复验。模型意见、可核实证据和本人裁决分别记录。复用、发布及学习再次核对原验收和来源。修订失效后先阻断复用，再重建投影。
6. **会话默认独立，资源变更可感知，协作需要授权，冲突不得静默覆盖。** 按 [AD53](v0.2.2/resource-change-contract.md)，Runtime 在本次授权内记录实际依赖，通知只使旧观察失效。使用前核对来源，写入方在提交时比较目标版本。无法保证所需条件时阻断相关动作。资源感知 L1 不授予动作权限，L2、L3 仅预留。

以上是设计与迁移必须满足的行为。各路径实际覆盖见[能力表](CAPABILITY-MATRIX.md)。例如现有 C2 不覆盖通用 PTC 回调恢复，不能因外层工具有回执就开放内层重放。

## 已冻结的演进方向

追溯设计时先找决策，再按交付版本看实现。[AD01–31](v0.2/architecture-decisions.md)保留历次取舍及项目统一方案。[AD32、33](v0.2/architecture-v0.2.md)界定小工具和扩展目录。[AD38 与 AD42 内部部分](v0.2.1/architecture-v0.2.1.md)先于[AD34–37](v0.2.2/architecture-v0.2.2.md)交付，最后是[AD39–41 与 AD42 外部部分](v0.2.3/architecture-v0.2.3.md)。编号表示登记顺序，实施依赖以[现行总纲](regression/integration.md)为准。

| 责任 | V0.2.1 先建立 | V0.2.2 与 V0.2.3 如何使用 |
|---|---|---|
| 启动与写入权 | R1 一份资料只允许一个任务写入方。分开独立空根、已核验桌面首启、完整旧库和异常资料，打开失败不另建空库。无 Electron 运行本机清单，再让原桌面接回 | B1 保留原对象定位。R3 由同一 Runtime 提供本机 Web。客户端关闭不改变任务身份 |
| 执行资格 | 两种入口共用 Rust 运行裁决，换项目或释放执行会话先撤原归属。每次认领核验前台或独立后台许可。本人接管只限可证明未执行的剩余步骤。观察者、另一项目窗口或服务存活都不能替原任务续期 | B4 分别核对服务运行、规则触发、动作执行。只允许明确批准的本机自动动作，后台例行零自动云请求 |
| 可信决定 | Rust 签发、校验并原子核销一次性挑战。桌面原生或已验证的 Lite 确认端呈现真实目标、费用与后果，采集本人操作 | 绑定单一目标类型和修订。待核准的任务意图与例行发生无需虚构 Task。运行控制、整组验收和配置启用各有独立目标。C2 挑战最长 120 秒 |
| 内部客户端契约 | R2 内部 TypeScript SDK 提供配对、范围、意图、操作回执、有限订阅与恢复。未实现的写能力不通告 | B2–B6 分批接入成员、职责版本、绑定、分派、记忆、学习、例行、发生与 Designer。R5 对外只开放已授权子集 |
| 软件语言与历史 | 应用级偏好统一修订，支持简中、英文、繁中。冻结已打开审批的语言和原文。R1 先本机找回，R2 对获准历史做发送前复核 | B3 更正与长会话来源复核，B6 隔离复核者上下文，R3–R5 重新核权。旧记录不自动获得外发资格 |

**成员与执行实例。** [AD34](v0.2.2/architecture-v0.2.2.md#bot-与-agent)在同一 Rust Runtime 内按需运行 Agent。Kernel 按分派隔离上下文和工具范围，执行资格由原运行与认领代次裁决。闲置 Bot 不占专属工作线程或模型连接。并行增加分派，重建复用原账，费用与证据落在实际尝试。详见[执行与恢复](v0.2.2/bot-agent-contract.md#执行与恢复)。

### AD54 真实工作闭环验证

B3 后由同一 Rust Runtime 按原项目、任务修订和目的组装最少依据。原动作账确定能否继续，原验收条件核对候选和证据。桌面只展示获准投影。手工交接不创建外部适配器、第二份账本或常驻执行者。六项减负设计与 [B3.5 放行条件](v0.2.2/b3.5-real-work.md)共同约束例行和协作扩展。现有 B3 本机隔离结论与 B4 评审稿均不能替代真实试用。

### 请求恢复与客户端隔离

- **操作键按范围隔离。** 软件语言用 Application，资料实例和成员整体管理用 Workspace，任务与委派用 Project。再绑定已验证的登记、规范动作和操作键。同键同摘要回原状态，异参拒绝。不同端争用同一对象时，以对象修订和当前动作状态决定唯一有效变更。
- **首次回复丢失。** 受信客户端首发前保存最小查账定位，服务端在外部效果前持久化受理与原申请关联。按原登记、作用域和操作键查单。新连接重新取快照，不能转移旧挑战。不得用新操作键“试一遍”。例行发生键独立于客户端重试键。
- **界面重连。** 变更通知只用于刷新。授权代次、来源、连接或游标不再匹配时清理私有投影，重核后仅恢复读取。关闭视图释放本端订阅，不能停止其他端已获准的工作。撤权先阻断再持久化，回读确认后才报告完成。异常重启先核实登记。
- **接入顺序。** [V0.2.3](v0.2.3/README.md#实施顺序)先验 CLI 与 R3 共用的受限查单基础，再验 R4 本地 VS Code 显式选区、R5 标准流 MCP 与外部 SDK 独立登记。只读、工具、委派逐项核权。完整 R3 Web 按需跟进，本机同源 SSE 仅开放获准单项目。手机通过电脑主动出站通道控制本机。[自托管实例](v0.2.3/self-hosted.md)先验身份、隔离和恢复，再受理云任务及[云端长期工作](v0.2.3/cloud-bots.md)。任务有唯一写入方，禁止同步本机数据库或复用本机费用许可。外部端不得读取私人历史、代签批准或递归委派。

### 工作质量与执行资格

V0.2.2 [AD49–51](v0.2.2/architecture-v0.2.2.md#ad49-工作证据与进展)在原任务上区分执行、业务效果、证据与人工验收。按具体动作核定自主权，检测无进展并保留交接依据。学习结果由后续任务检验，Bot「工作表现」只读聚合原记录。

V0.2.3 [AD52](v0.2.3/architecture-v0.2.3.md#ad52-跨端工作质量与执行资格)让六个阶段沿用同一口径。执行地保存权威事实，终端、手机和外部客户端仅取得授权范围内的投影。云端独立核定资格，本机经验和授权均不自动转入。

## 实施和回退

[R1 本机取证](v0.2.1/r1-implementation.md#r15-复核入口)与 [R2 隔离收口](v0.2.1/r2-implementation.md#签核与后续验证)按各自构建查证。独立任务须证明唯一写入、受控提交、接管、丢包查单和本人验收。原 p21 仍从任务、成果与执行证据核对，新协议回执按原登记查。[B3 终验](v0.2.2/b3-acceptance.md)限本机隔离环境。B3.5 不改变默认建库或开关，真实渠道和正式迁库分别签核。

按动作切换，保留现行兼容路径，禁止双写或双发。失效时停新认领，核对已提交 WAL、旧授权与未决回执。存在新外部效果时保留新账本，不能用旧副本覆盖。验证依据按[现行控制台](v0.2/agent-console-contract.md)、[Runtime 契约](v0.2.1/runtime-contract.md)、[成员职责](v0.2.2/architecture-v0.2.2.md)、[接入契约](v0.2.3/client-contract.md)和[联合验收](v0.2.3/acceptance.md)追溯。
