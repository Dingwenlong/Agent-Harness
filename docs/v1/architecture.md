# 桌面 Agent 系统架构设计（Architecture）

> **基线版本**：主规格 v20（`API-001 v6` ~ `API-008 v6`，双评审冻结签字版）
>
> **文档定位**：从系统工程视角完整理清**本系统自身**的运行拓扑、分层边界、五角色协作模型、核心控制流与数据流、双轨持久化体系、安全与数据驻留边界、崩溃恢复顺序及代码组织蓝图。
>
> **配套文档**：业务原纲见 [Design_v2.txt](../v2/Design_v2.txt)，冻结接口契约与 SQLite DDL 见 [主规格文件 v20](../桌面Agent最小设计/主规格文件.md)，七大协作主链路可对照 [角色时序图](../角色时序图/角色时序图.html)。

---

## 1. 系统定位与总体蓝图

本系统是一个 **Local-First（本地优先）、单用户、强治理的多领域桌面 Agent 系统**：

- **运行底座**：基于 DeepSeek Harness（DSH）的 Cordis 微内核与 Electron / Web UI Slots，将常驻 **DSH Server / Daemon** 作为唯一的后台网关与执行宿主。
- **组织形态**：在单机桌面内构建「**Boss（后台巡检总控）/ Leader（领域管家）/ Worker（领域专员）/ Jobber（一次性沙箱杂役）/ Nanny（后台记忆与技能学习者）**」五角色受控协作体系，按领域（如财务、法务、研发、日常）实施硬隔离。
- **核心设计目标**：前台会话按领域使用偏好、技能与知识，后台按任务授权执行巡检与整理。工具执行、模型外发和桌面控制分别受 §7 的策略约束，重启后按 §9 的顺序恢复。

### 1.1 系统总体架构图

```mermaid
flowchart TB
    subgraph Surfaces["一、入口层 Entry Surfaces（多端收敛至同一守护进程）"]
        UI["Electron / Web UI 瘦客户端 (DSH Slots)"]
        WeCom["企业微信长连接 (@wecom/aibot-node-sdk)"]
        Remote["Agents Anywhere 远端设备 (LAN TLS / Tailscale)"]
        Sched["DSH 常驻调度器 (Heart Beat / Nightly Dream)"]
    end

    subgraph Daemon["二、核心宿主 Persistent DSH Server / Daemon (Unified Background Gateway)"]
        subgraph Plugins["Cordis 瘦适配插件层 (8 个 dsh-plugin-*)"]
            P1["dsh-plugin-boss-nanny"]
            P2["dsh-plugin-role-orchestrator"]
            P3["dsh-plugin-skill-learning"]
            P4["dsh-plugin-boss-heartbeat"]
            P5["dsh-plugin-runtime-sandbox"]
            P6["dsh-plugin-model-router"]
            P7["dsh-plugin-dream-knowledge"]
            P8["dsh-plugin-remote-cua"]
        end

        subgraph Cores["纯 TypeScript 业务核心层 (8 个 @agent/*-core，零 Cordis 依赖)"]
            C2["role-orchestrator-core (API-002 v7)"]
            C1["boss-nanny-core (API-001 v6)"]
            C3["skill-learning-core (API-003 v7)"]
            C7["dream-knowledge-core (API-007 v8)"]
            C4["boss-heartbeat-core (API-004 v7)"]
            C5["runtime-sandbox-core (API-005 v6)"]
            C6["model-router-core (API-006 v9)"]
            C8["remote-cua-core (API-008 v6)"]
        end
    end

    subgraph Backends["三、持久化、安全与外部执行面"]
        SQLite["SQLite boss_profile.db (48 STRICT 表 + 2 CJK FTS5 + 20 触发器)"]
        FS["本地三区文件系统 (skills/ 与 knowledge/ + 只读导出视图)"]
        Vault["OS 原生凭据库 (Windows DPAPI / macOS Keychain / libsecret)"]
        Sandbox["执行沙箱后端 (Local OS ACL / Docker / 预留 E2B & SSH)"]
        LLM["多厂商模型端点 (OpenAI / Anthropic / Gemini v1beta / local_loopback)"]
        CUA["桌面视觉与键鼠驱动 (ctx.computerUse + OS 低级急停钩子)"]
    end

    UI --> Plugins
    WeCom --> P4
    Remote --> P8
    Sched --> P4
    Sched --> P7

    P1 --> C1
    P2 --> C2
    P3 --> C3
    P4 --> C4
    P5 --> C5
    P6 --> C6
    P7 --> C7
    P8 --> C8

    Cores --> SQLite
    C3 --> FS
    C7 --> FS
    C1 --> FS
    C4 --> FS
    C6 --> Vault
    C5 --> Sandbox
    C6 --> LLM
    C8 --> CUA
```

### 1.2 六大架构不变量（Architectural Invariants）

| 架构不变量 | 工程定义 | 守护边界 |
| --- | --- | --- |
| **1. 单守护进程，多端收敛** | DSH Server / Daemon 承担调度和执行，关闭客户端后后台作业继续运行。 | 各入口共用策略引擎、租约和日预算。需要原子提交的跨包调用由外层用例显式传递同一写事务（§3.1）。 |
| **2. 洋葱分层，核心零框架依赖** | 8 个 `@agent/*-core` 为纯 TypeScript 业务包，严禁引用 Cordis / Electron；8 个 `dsh-plugin-*` 仅做薄适配（事件监听、工具注册、UI Slots、生命周期挂载）。 | 全部核心状态机与安全断言可脱离 UI 与框架直接运行于 Node + SQLite 单测；未来切换宿主仅换适配层。 |
| **3. 缓存友好型分层上下文** | 静态领域段（`systemPrompt.section`）+ 仅在 Turn 起点做哈希差异更新的 `PromptContext` + 三层渐进式技能目录（Level 0/1/2）+ 非授权型知识工具返回。 | 单轮多步 Tool Loop 冻结上下文快照，保住模型 Prefix Cache；原生消息赞/踩严格不直进模型上下文。 |
| **4. Deny-Wins 与权限单调收缩** | 五角色严格受 `depth <= 2` 与 5 层 Deny-Wins 策略守卫约束；父派子权限只能相等或收紧；后台批准的写动作由独立 `depth = 0, parent_session_id = NULL` 执行根承接。 | 只读 Boss 绝不提权；跨领域 `consult_leader` 锁死单跳只读；模型已提交工具参数绝不被静默改写。 |
| **5. 双轨本地存储与数据库硬兜底** | 结构化状态、偏好画像、审批与用量账本以 **SQLite（`boss_profile.db`）** 为权威；技能与知识正文以**本地三区 Markdown 文件系统**为权威（激活即冻结只读归档快照）。 | 48 张 `STRICT` 表、2 张 CJK FTS5 虚表、显式 `NOT NULL` 主键、复合外键与 20 个触发器把关键不变量下沉到数据库引擎层。 |
| **6. 分用途的数据驻留** | `local_only` 领域的沙箱和知识向量遵循本地边界；`global` 与 `local_only` 默认禁止采集屏幕和 AX。 | 普通文本按会话锁定的厂商及端点策略路由。缺省厂商名单允许使用已配置的云模型；仅限本机推理时须配置 `['local_loopback']`。各类数据的准入条件见 §7.1。 |

---

## 2. 进程拓扑与多入口收敛（Runtime Topology & Entry Surfaces）

系统运行时只有**一个常驻权威核心进程（DSH Daemon）**，对外承接五类输入面，所有外部交互在进入核心包前都会完成身份归一化与边界标记：

| 入口面 | 承载方式与协议 | 接入插件 | 身份标注与治理边界 |
| --- | --- | --- | --- |
| **桌面端 Electron / Web UI** | DSH Web Client Slots（侧栏、审批抽屉、交付物卡片操作槽、Toast 撤销条、设置页、红框浮层） | 全部 8 个 `dsh-plugin-*` | `actor = 'human'`、`actor_origin = 'desktop_local'`；触发显式指令、交付物「采用此版」、赞/踩、`/learn`、`/dream`、`/<slug>`、审批与本机高危确认。 |
| **企业微信智能机器人** | WebSocket 主动长连接（`wss://openws.work.weixin.qq.com`，免公网 IP，30s `ping` 保活、指数退避重连） | `dsh-plugin-boss-heartbeat` | 投递巡检报告与审批模板卡片；审批回调须校验 `allowedUserIds` 白名单，5 秒内更新置灰卡片并与桌面端双向同步。 |
| **Agents Anywhere 远端设备** | LAN TLS / Tailscale 私人组网，预留 E2EE 中继 | `dsh-plugin-remote-cua` | 本机签发配对码时固定 `target_access_level`（默认 `host_equivalent`）。`read_only_monitor` 仅可查看进度、列表和审计；`host_equivalent` 可发送消息、审批、改普通配置及发起 CUA。每次请求验证设备签名、时窗和 Nonce；本机专属动作见 §7.2。 |
| **DSH 常驻定时排程** | DSH `schedule` 子系统（`at / every / daily / cron`） | `dsh-plugin-boss-heartbeat`、`dsh-plugin-dream-knowledge` | 驱动两阶段 Boss Heart Beat 巡检（先零 Token 预检，命中才唤醒）与夜间低峰 AutoDream；后台会话消息统一标 `actor = 'agent'`，不误触人类偏好采集。 |
| **外部本地文件系统编辑** | Obsidian / VS Code / 手工拷贝 `agentskills.io` 技能包 | `dsh-plugin-skill-learning`、`dsh-plugin-dream-knowledge` | 启动与手动触发 `syncFromFilesystem()` 增量对账；发现未登记人工编辑时先升版落盘新归档快照，绝不覆盖用户保存。 |

---

## 3. 洋葱分层、依赖图与代码归属映射

### 3.1 核心包依赖有向无环图（Package Dependency DAG）

下图表示静态包依赖，箭头由被依赖包指向使用方。`@agent/shared-foundation` 提供 SQLite 连接、事务、时钟与分词。各包保有自己的表和写入服务，运行期间相互需要的接口在 Daemon 装配时注入。

```mermaid
flowchart LR
    Shared["@agent/shared-foundation (SQLite/WAL/CJK 分词/错误码/时钟)"]

    C6["@agent/model-router-core (API-006 v9)"]
    C1["@agent/boss-nanny-core (API-001 v6)"]
    C2["@agent/role-orchestrator-core (API-002 v7)"]

    C3["@agent/skill-learning-core (API-003 v7)"]
    C5["@agent/runtime-sandbox-core (API-005 v6)"]
    C7["@agent/dream-knowledge-core (API-007 v8)"]

    C4["@agent/boss-heartbeat-core (API-004 v7)"]
    C8["@agent/remote-cua-core (API-008 v6)"]

    Shared --> C6
    Shared --> C1
    Shared --> C2

    C1 --> C3
    C2 --> C3
    C6 --> C3

    C2 --> C5
    C6 --> C5

    C1 --> C7
    C2 --> C7
    C6 --> C7

    C1 --> C4
    C2 --> C4
    C3 --> C4
    C5 --> C4
    C6 --> C4

    C2 --> C8
    C4 --> C8
    C6 --> C8
```

**运行时装配与事务归属**

宿主将 API-002 的可信会话查询注入画像与模型路由，将 API-006 的模型调用注入 Nanny，并在 Turn 起点向 API-001 取偏好快照。API-007 的排程与晨报由适配层桥接 API-004。这样可以沿业务方向调用，同时保持上图的静态导入方向。

外层用例通过 `shared-foundation` 开启 SQLite 写事务，并把绑定同一连接的事务上下文传给各表所属服务。只有外层用例可以提交或回滚。参与服务复用该上下文，外部执行器和网络调用在提交成功后才启动。

| 用例与事务发起方 | 同一事务内的写入 | 故障验收 |
| --- | --- | --- |
| 审批认领 · API-004 Runner | `BEGIN IMMEDIATE` 后调用 API-002 预建独立执行根，再条件认领原审批、绑定执行者并更新任务租约代次。 | 认领影响 0 行或租约更新失败时整体回滚。库中没有多出的执行根，驱动调用次数为 0。 |
| 预算预留与结算 · API-006 | 有 `budgetRunId` 时，API-006 写每次尝试的预留，通过注入的 `BudgetLedgerHook` 让 API-004 在同一事务更新对应日期的日账本。结算时将用量记录、预留状态和日账本变化一起提交。 | 在逐笔写入后让日账本更新失败，核对两边均未变化。成功后重复结算同一尝试，日用量只增加一次。 |
| 技能发布 · API-003 | 归档快照准备好后，API-003 提交版本、活动指针及 FTS 投影，通过 API-001 的 `syncSkillMemoryPointer` 在同一事务维护 `skill_sop`。 | 指针更新失败时回滚上述数据库写入，重启由发布意图恢复；偏好版本保持原值。 |

### 3.2 子系统与代码归属总表

| 规格编号与版本 | 纯业务核心包（零 Cordis） | DSH 适配插件 | 核心服务接口 | DSH 关键挂载点 | 数据库对象（表 / 触发器） | 本地目录归属 |
| --- | --- | --- | --- | --- | --- | --- |
| [API-001 v6](../桌面Agent最小设计/Nanny%20学习与%20Boss%20画像.md) | `@agent/boss-nanny-core` | `dsh-plugin-boss-nanny` | `FeedbackIngestService`、`NannyQueueWorker`、`BossProfileService` | `ctx.systemPrompt.context`、Deliverables Slot、Feedback 订阅、Toast / Sidebar Slots | 7 STRICT 表 / 0 触发器 | 单向导出 `exports/Soul.md` |
| [API-002 v7](../桌面Agent最小设计/角色编排与领域隔离.md) | `@agent/role-orchestrator-core` | `dsh-plugin-role-orchestrator` | `DomainPackRegistry`、`RoleSessionService`、`DelegationOrchestrator`、`PolicyGuardEngine`、`DomainCodeHook` | `subagent.maxDepth = 2`、`ctx.systemPrompt.section`、`ctx.permissionPresets`、Tool Pre-Exec Hook、Session Archive | 5 STRICT 表 / 0 触发器 | 领域包配置 `domains/` |
| [API-003 v7](../桌面Agent最小设计/技能记忆与%20Learning%20Loop.md) | `@agent/skill-learning-core` | `dsh-plugin-skill-learning` | `SkillRegistryService`、`SkillLearningWorker`、`SkillExecutionTracker` | `ctx.skills` Provider、`/learn` & `/<slug>` 命令、草稿审批卡与技能管理侧栏 | 5 STRICT 表 + 1 FTS5 / 0 触发器 | `skills/{drafts,active,archive}/` |
| [API-004 v7](../桌面Agent最小设计/Boss%20Heart%20Beat%20与消息网关.md) | `@agent/boss-heartbeat-core` | `dsh-plugin-boss-heartbeat` | `ScheduleRegistryService`、`HeartBeatRunner`、`NotifyGatewayService`、`NotifyChannelAdapter` | DSH `schedule` 子系统、`WeComWsAdapter` 常驻服务、Approval Inbox 侧栏 | 6 STRICT 表 / 0 触发器 | 单向导出 `exports/HEARTBEAT.md` |
| [API-005 v6](../桌面Agent最小设计/运行环境与沙箱路由.md) | `@agent/runtime-sandbox-core` | `dsh-plugin-runtime-sandbox` | `RuntimeRouterService`、`SandboxLifecycleManager`、`ExecutionBackendAdapter` | `ctx.shell` + `ctx.fs` 成组替换、`dsh-sandbox-policy`、`dsh-sandbox-windows-acl`、`dsh-timeout` | 4 STRICT 表 / 0 触发器 | 溢出日志 `spill/`、沙箱工作区 |
| [API-006 v9](../桌面Agent最小设计/多模型路由与凭据治理.md) | `@agent/model-router-core` | `dsh-plugin-model-router` | `SecretVaultService`、`OAuthSessionManager`、`ModelRouterService`、`ProviderAuthCapabilities` | DSH 模型 Provider、`ctx.secretVault`、本地 OAuth 回环监听、Settings UI | 6 STRICT 表 / 9 触发器 | OS 原生凭据库密文区 `vault/` |
| [API-007 v8](../桌面Agent最小设计/Dream%20Memory%20与知识库.md) | `@agent/dream-knowledge-core` | `dsh-plugin-dream-knowledge` | `KnowledgeLibraryService`、`HybridSearchEngine`、`DreamConsolidator`、`ExternalKnowledgeProvider` | `knowledge_search/read/summarize` 工具、`/dream` 命令、知识库与晨间审阅 UI | 8 STRICT 表 + 1 FTS5 / 5 触发器 | `knowledge/{active,sources,archive,recovery}/` |
| [API-008 v6](../桌面Agent最小设计/远程控制与桌面视觉控制.md) | `@agent/remote-cua-core` | `dsh-plugin-remote-cua` | `RemotePairingService`、`RemoteTransportAdapter`、`ComputerUseController` | `ctx.computerUse` Provider、OS 低级键鼠急停钩子、桌面红框浮层、安全隧道服务 | 7 STRICT 表 / 6 触发器 | 远程审计与状态（归 DB） |

### 3.3 规划 Monorepo 目录蓝图（阶段一工程结构）

```text
desktop-agent/
├── docs/
│   └── architecture.md                      # 本文档：系统总架构设计
├── 桌面Agent最小设计/                         # 冻结接口基线（主规格 v20 + API-001 ~ API-008）
├── 角色时序图/                                # 7 张协作场景 SVG + Mermaid 源文件
├── packages/
│   ├── shared/
│   │   └── foundation/                      # @agent/shared-foundation：SQLite 连接与迁移器、CJK 2+1-gram 分词、错误码、时钟
│   ├── core/                                # 8 个零 Cordis 纯 TypeScript 业务核心包
│   │   ├── boss-nanny-core/                 # API-001
│   │   ├── role-orchestrator-core/          # API-002
│   │   ├── skill-learning-core/             # API-003
│   │   ├── boss-heartbeat-core/             # API-004
│   │   ├── runtime-sandbox-core/            # API-005
│   │   ├── model-router-core/               # API-006
│   │   ├── dream-knowledge-core/            # API-007
│   │   └── remote-cua-core/                 # API-008
│   └── plugins/                             # 8 个薄 Cordis 适配插件（事件绑定、工具裁剪、UI Slots）
│       ├── dsh-plugin-boss-nanny/
│       ├── dsh-plugin-role-orchestrator/
│       ├── dsh-plugin-skill-learning/
│       ├── dsh-plugin-boss-heartbeat/
│       ├── dsh-plugin-runtime-sandbox/
│       ├── dsh-plugin-model-router/
│       ├── dsh-plugin-dream-knowledge/
│       └── dsh-plugin-remote-cua/
├── apps/
│   └── desktop-daemon/                      # 统一宿主装配入口：按阶段装配插件和恢复入口，承载 DSH Daemon 与 Electron 客户端壳
└── tests/
    ├── sqlite-schema-invariants/            # 48 STRICT 表 + 2 FTS5 + 20 触发器全反例回归套件
    └── integration-flows/                   # 跨核心包端到端契约、DPAPI 边界与崩溃故障注入测试
```

---

## 4. 五角色组织模型与核心执行循环

### 4.1 五角色职责与权限边界矩阵

系统把全部智能体活动收口为五类明确的角色，由 `RoleSessionService` 锁定会话元数据，由 `PolicyGuardEngine` 在每次工具调用前硬校验：

| 角色 | 会话深度与父子关系 | 权限预设边界 | 模型路由槽位 | 委派与协作能力 | 可见画像 / 技能 / 知识范围 |
| --- | --- | --- | --- | --- | --- |
| **Boss（巡检根）** | `depth = 0`，隔离后台会话（`createdByActor = 'system'`） | 恒定 `read-only` | `boss_patrol` | 仅可派发一级只读 `Jobber consultant`；不可直接派发可写工单 | 读适用画像；服务端强制仅暴露 `active + read_only` 技能；只读检索目标域知识 |
| **Approved Action Root（Runner 专用 Jobber）** | `role='jobber', depth=0, parent_session_id=NULL`，由 `createApprovedActionSession` 创建 | `workspace-write` 限于冻结目标或任务预授权范围 | `jobber_fast`（含 CUA 视觉观察时同会话并绑 `vision_computer_use`） | 执行本次获权动作，回写后归档 | 执行时复核任务修订、会话与租约代次；涉及技能时复核冻结版本与整包摘要。 |
| **Leader（领域管家）** | `depth = 0`，前台用户领域根会话 | 按 `DomainPackManifest` 锁定 | `leader_default` | 可见 `delegate_worker`、`dispatch_jobber`、`consult_leader`（单跳） | 仅自身 `domain + global` 静态领域段、偏好画像、技能目录与知识检索 |
| **Worker（领域专员）** | 用户直连为 `depth=0`，Leader 委派为 `depth=1` | 直连按创建时的领域预设锁定；委派时继承或收紧父权限 | `worker_default` | 可派 Jobber，可在 `hop=0` 时跨域咨询 | 直连未选领域只读 `global` 偏好；已选或继承领域时加载本域与 `global`。 |
| **Jobber（一次性杂役）** | 普通派工的深度为父级加一。Leader、直连 Worker 或巡检 Boss 直派为 1，受委派 Worker 再派为 2 | `executor` 在目标路径内执行；`consultant` 固定只读；`housekeeper` 必须有非空 `targetPaths`，删除／覆盖默认 `ask` | `jobber_fast` | 叶节点，结果回写后归档并销毁关联沙箱 | 仅使用工单短期记忆；巡检 Boss 直接派工限只读 Consultant。 |
| **Nanny（后台偏好学习）** | `NannyQueueWorker` 按反馈游标串行消费 | 经 API-001 事务维护证据和偏好，无终端工具 | `nanny_extract` | 后台学习队列 | 采集 Leader / Worker 会话的人类反馈。技能草案由独立的 `SkillLearningWorker`（`skill_learning`）生成，夜间整理由 `DreamConsolidator`（`dream_consolidate`）执行。 |

### 4.2 前台单轮对话（Turn）与异步学习闭环

```mermaid
sequenceDiagram
    participant H as 人类
    participant D as Daemon Turn 编排器
    participant P as API-002 策略引擎
    participant N as API-001 画像与追踪
    participant M as API-006 路由
    participant J as 工具执行日志
    participant T as 已启用的工具适配器

    opt 独立的采用或赞踩事件
        H->>D: 提交交付物或消息反馈
        D->>N: ingest 持久化反馈并唤醒异步队列
        D-->>H: 返回接收回执，本事件结束
    end
    H->>D: 新一轮会话消息
    opt 消息符合直接人类反馈门控
        D->>N: ingest 幂等入队
    end
    D->>N: resolveTurnContext，冻结本轮偏好及 contextHash
    D->>D: 载入当前角色可见的 Level 0 技能目录
    loop 每个模型步骤，直到得到最终回复或本轮挂起
        D->>N: 每次实际请求时由 dsh-plugin-boss-nanny 记录 sessionId、turnId、stepIndex 和画像快照
        D->>M: invokeChat，传冻结上下文和已配对的工具结果
        M-->>D: 助手消息或参数完整的 CanonicalToolCall 列表
        alt 模型给出最终回复
            D-->>H: 最终回复与交付物
        else 模型请求工具
            loop 按 toolCallId 处理每个调用
                D->>P: 以真实会话和原始参数求值
                opt 最终为 ask 且尚无适用批准
                    D-->>H: 请求确认，等待期间挂起
                    H-->>D: 返回决议
                    D->>P: 核对原动作、决议和当前策略
                end
                alt 允许执行且能力就绪
                    D->>J: 按逻辑步骤与 toolCallId 查找或认领执行记录
                    alt 已有 completed
                        J-->>D: 取回原执行号及对应结果
                    else 已派发且外部副作用结果未知
                        D-->>H: 挂起本轮，按原执行号核对
                    else 新调用
                        D->>J: 持久化 toolExecutionId 与 dispatched
                        D->>T: 发出该次工具动作
                        alt 执行方确认成功或失败
                            T-->>D: 返回对应工具结果
                            D->>J: 持久化 completed 与可回读结果
                        else 断连且无法确认外部结果
                            D-->>H: 保留 dispatched，挂起本轮待核对
                        end
                    end
                else 策略拒绝、人工拒绝或能力未就绪
                    D->>D: 为原 toolCallId 生成明确的错误结果
                end
            end
            D->>D: 本轮可继续且各调用结果齐全时，按 toolCallId 回填并推进 stepIndex
        end
    end
```

**日志归属与恢复。** `desktop-daemon` 的 Turn 编排器负责工具执行日志，将派发事件和完成回执写入宿主私有的会话日志并等待耐久写入。对同一 `(sessionId, turnId, logicalStepId, toolCallId)` 串行查找或认领，首次派发前绑定稳定的 `toolExecutionId`、工具名和规范参数摘要；并行调用分别关联自己的结果。派发记录写入失败就停止派发。完成事件保存可回读的 `CanonicalToolResult` 或其受控结果引用，成功持久化后才向下一次推理提供结果。密钥明文、临时截屏及未经脱敏的 AX 内容不得进入持久日志。

启动恢复与同一步骤重试都先读取原执行记录。恢复时用相同的会话、回合、逻辑步骤与调用号找回 `toolExecutionId`，核对参数摘要后，已有 `completed` 时复用原结果；仅有 `dispatched` 时，先按执行号查询回执。结果未知的外部副作用挂起并通知人工核对；只读操作或可由执行方按原执行号安全去重的操作，按工具契约续办。前台普通模型调用记录用量；带 `budgetRunId` 的后台调用才按 §3.1 预留 Boss 预算。

### 4.3 四层缓存友好型上下文装配

为了在不破坏厂商 **Prefix Cache** 的前提下实现精准隔离与热更新，单个会话在 `agent.ctx` 作用域内将上下文严格划分为四层：

| 层级 | DSH 挂载通道 | 更新时机 | 装载内容 | 隔离与安全约束 |
| --- | --- | --- | --- | --- |
| **Layer 0 · 静态领域基座** | `ctx.systemPrompt.section` | 会话创建时锁定，全程静态 | 角色身份、领域包静态规则、安全红线 | 按 `domain` 就近作用域隔离，并行多领域会话零串味。 |
| **Layer 1 · Next Turn 偏好快照** | `ctx.systemPrompt.context` | 新 Turn 按真实领域、`taskType`、`conditions` 筛选适用的活跃记忆，以 `profileVersion` 和排序后的记忆计算 `contextHash`，与该会话的 `previousContextHash` 比较 | `explicit_default` 与 `inferred_ref` | 哈希变化时注入增量，本轮所有模型步骤沿用冻结快照。即使画像版本相同，切换到对客任务也须重新筛选。 |
| **Layer 2 · 三层渐进式技能** | `ctx.skills` Provider | 随技能激活/归档变动 | Level 0 仅目录元数据；按需加载 Level 1 正文与 Level 2 `references/scripts` | 服务端按真实 `(role, domain)` 强制校验；巡检 Boss 恒限 `active + read_only`；永不暴露 `drafts/`。 |
| **Layer 3 · 按需知识检索结果** | `knowledge_search / read` Tool | 工具调用动态返回 | 命中片段、`supplementContext` 补充说明与引用行号 | 返回头硬标 `usableAsAuthority: false`，防止文档内容夹带指令窃取工具执行权。 |

### 4.4 两大关键控制流：单跳协作与后台审批恢复

1. **跨领域单跳协作（`consult_leader`）**：当 `finance` 领域需要咨询 `law` 领域时，只能发起 `hop = 1` 的受控咨询；被咨询方回合中自动裁剪 `consult_leader` 与 `delegate_worker` 工具并禁用写权限，从结构上杜绝递归调用风暴与跨领域借壳写入。
2. **后台 Heart Beat 巡检与审批恢复（无死锁、不提权）**：

```mermaid
flowchart LR
    T["DSH schedule 触发 Tick"] --> Lock{"已有未终结 run？"}
    Lock -- 是 --> Skip["返回 holdingRunId"]
    Lock -- 否 --> Pre["零 Token 预检，跳过 deniedReadSubpaths"]
    Pre -- 无变化 --> Noop["记录 skipped_noop，释放占位"]
    Pre -- 命中 --> Budget{"日 Token 或运行次数已达限额？"}
    Budget -- 是且非P0 --> Off["skipped_budget_exceeded，发送去重告警，释放占位"]
    Budget -- 未达限额或P0 --> Patrol["创建隔离只读 Boss，后台尝试关联 budgetRunId"]
    Patrol -- "仅需汇报" --> Notify["按优先级与静默规则推送桌面/企微，释放占位"]
    Patrol -- "拟写操作命中 ask" --> Pause["暂停并释放 300s 租约，保留 active_run_id 占位，冻结 job_revision 与技能三元组"]
    Pause --> Approve["桌面端或企微审批卡片 (WHERE status=pending 原子决议)"]
    Approve -- "拒绝" --> Reject["status=rejected, execution_status=not_started，释放占位"]
    Approve -- "批准" --> Claim["BEGIN IMMEDIATE 同事务: 先预建 depth=0 执行根，再条件认领 queued -> executing"]
    Claim --> Exec["独立执行根持 RunnerApprovedGrant 完成动作并幂等回写 executed，释放占位"]
```

- **双轨 `RunnerApprovedGrant` 边界**：
  - `single_approval`：仅满足该冻结审批单原动作的一次性 `ask`。
  - `explicit_auto_write`：仅放行已授权目录与动作清单内的 `workspace_write / skill_script` 默认写确认（由 Runner 复核 `job_revision` 与授权范围后直接经 `createApprovedActionSession` 启动独立 `depth = 0` 执行根，完毕立即归档并释放占位）；`external_action`、`computer_use:*` 及领域显式 `ask` 一律仍须逐笔审批。
  - 恢复器遇到失租的 `executing` 时，将非幂等且回执未知的外部动作置 `uncertain_needs_review` 并通知人工核对。显式幂等动作先归档旧执行根，核对 `job_revision` 和 `expires_at` 后清除旧绑定、重新入 `queued`，下一次认领取得新代次。两条授权路径均保留全部 `deny`。

---

## 5. 双轨记忆、技能与知识库体系

本系统按**数据形态、修改频率与治理风险**将长期记忆拆分为四层互补轨道，每层有唯一权威源（SSOT）与清晰的回滚语义：

```mermaid
flowchart LR
    subgraph Sources["信号与内容输入"]
        H["人类显式指令 / 交付物采用 / 赞踩 (actor = human)"]
        S["高价值成功轨迹 / 本地操作手册 (/learn)"]
        K["用户笔记 / 导入原件 / 外部只读知识源"]
    end

    subgraph L2["L2 长期情景偏好 (API-001 SQLite SSOT)"]
        Q["NannyQueueWorker 串行证据聚合"]
        BM["boss_memories (episodic_preference)"]
        Soul["单向可读视图 exports/Soul.md"]
        Q --> BM --> Soul
    end

    subgraph L3["L3 过程性技能记忆 (API-003 Markdown SSOT)"]
        SL["SkillLearningWorker (Reflect -> Crystallize -> Refine)"]
        Dr["skills/drafts/ (待人类审批)"]
        Ac["skills/active/ + archive/vN/ (不可变快照)"]
        Ptr["boss_memories (skill_sop 轻量指针)"]
        SL --> Dr --> Ac --> Ptr
    end

    subgraph Know["领域知识库与 AutoDream (API-007 Markdown SSOT)"]
        KD["knowledge/active + sources + archive/vN/"]
        Idx["HybridSearch (共享 CJK FTS5 + 可插拔 sqlite-vec RRF)"]
        Dream["AutoDream 四阶段 (Orient -> Gather -> Consolidate -> Prune)"]
        Prop["dream_proposals (高危变更改为晨间审阅提案)"]
        KD --> Idx
        KD --> Dream
        BM -.-> Dream
        Dream --> Prop
    end

    H --> Q
    H -.-> SL
    S --> SL
    K --> KD
```

### 5.1 五项核心一致性机制

1. **偏好回滚严格隔离 `skill_sop` 指针**：`boss_memories` 同时存放 `episodic_preference` 与 `skill_sop`，但 `API-001` 的版本快照（`profile_versions`）、单条撤销与整版回滚严格限定 `memory_type = 'episodic_preference'`；`skill_sop` 指针由 `API-003` 通过显式非空复合外键 `(boss_memory_id, boss_memory_type = 'skill_sop')` 独立维护。
2. **技能草案冻结与激活即归档（`API-003`）**：审批生效前先冻结 `drafts/` 完整原包至不可变副本并校验 `expectedBundleSha256`（杜绝预览后附件被暗改），再一次性写入只读 `archive/v<N>/` 快照并原子切入 `active/`；外部手工修改 `active/` 时，`syncFromFilesystem` 自动升版归档，永不污染历史快照。
3. **中文短词零依赖 FTS5 检索（`API-003` & `API-007`）**：在 `@agent/shared-foundation` 内置确定性 `cjkNormalizeForFts`（CJK 2-gram + 1-gram 词元展开），配合 SQLite 内置 `unicode61` 驱动 `skill_fts` 与 `knowledge_chunks_fts`。技能投影由 API-003 在发布或同步事务中更新，知识投影由分块表的插入、更新和删除触发器维护。在无向量扩展或 `local_only` 禁云端 Embedding 时仍精准命中两字短词（如 `"报销"`、`"发票"`）。
4. **知识文档并发写入与补充说明（`API-007`）**
   - API-007 为 UI、Dream、外部编辑监听和启动恢复提供同一写入入口。在唯一 Daemon 内，新建按工作区规范化的 `(domain, slug)` 取得文档写锁，修订或归档先将 `docId` 解析到同一键。重命名和多文档操作按规范化路径顺序获取所有涉及的锁，持有到提交或补偿结束。
   - 在锁内处理 `operation_id`。同号先比 `canonical_request_sha256`，不同摘要返回 `ERR_OPERATION_ID_CONFLICT`，已提交则回读回执，处理中则返回 `ERR_OPERATION_IN_PROGRESS` 和已有 `intent_id`。新操作先检查目标是否有未决写意图，再在锁内核验权威活动版本及磁盘摘要（新建时核验目标不存在），再分配版本，在同一短事务写入 `knowledge_write_intents` 并预认领 `knowledge_operations`。提交后才创建归档和更新正文，触盘前再核对文件摘要。后到的不同号请求必须重新验版，若仍基于已失效的内容摘要则返回 `ERR_DOC_STALE_CONFLICT`。
   - 文件监听事件也要排队。获得锁后磁盘与已提交摘要相同则跳过；仍有未决意图的目标由恢复器先处理。重启从意图的 `target_ref` 和批次对象清单恢复占用，`conflict_needs_review` 涉及的路径保留给人工处理，普通同步跳过这些文件。Daemon 内的文档锁只协调系统写入，外部编辑器并发保存仍按文件摘要和 §5.1 的平台回滚规则处理。
   - 验收时用两个不同操作号从同一 v1 并发修订同一文档，并在第一次写入时触发文件监听。验证只有一份 v2 归档，后到请求因旧摘要失败，监听回声不产生 v3。补充说明按 `(target_doc_id, pinned_target_version, pinned_target_sha256)` 引用历史版本，回读时报告漂移。
5. **AutoDream 互斥、CAS 条件写与 OS 排他门控回滚（`API-007`）**：
   - 全域与单域 Dream 运行通过触发器和租约互斥。API-001 在共享写边界内按 `row_version` 和当前类型复核，自动合并仅限 `inferred_ref`，清理仅限满足条件的弱证据；对 `explicit_default` 的改动和高影响冲突进入 `dream_proposals` 供人类审阅。
   - `rollbackDreamRun` 修改第一篇 `active/` 前执行 OS 排他门控：**Windows** 持 `CreateFileW(dwShareMode = 0)` 排他句柄写入并记 `write_progress.log`，崩溃恢复发现任一未闭合 `BEGIN_WRITE` 即保守保留整批现存字节、导出完整备份与计划版至 `knowledge/recovery/<dream_run_id>/` 并转 `conflict_needs_review`；**POSIX**（仅建议锁 `flock`）零修改 `active/` 直接输出恢复副本供人工合并，彻底杜绝覆盖人工保存。

### 5.2 本地工作区目录布局（`<workspace_data>/`）

```text
<workspace_data>/
├── boss_profile.db                         # 唯一 SQLite 权威库 (STRICT + WAL + 双 CJK FTS5 + 20 触发器)
├── domains/                                # 声明式领域包清单 (DomainPackManifest)
├── skills/                                 # API-003 技能正文权威源 (兼容 agentskills.io)
│   ├── drafts/<domain>/<slug>/SKILL.md     # 待审批草案（绝不对模型可见）
│   ├── active/<domain>/<slug>/             # 已激活技能（含可选 references/ 与 scripts/）
│   └── archive/<domain>/<slug>/v<N>/       # 激活即冻结的只读不可变快照
├── knowledge/                              # API-007 知识正文权威源 (兼容 Obsidian / Git)
│   ├── active/<domain>/<slug>.md           # 当前生效知识笔记
│   ├── sources/<domain>/<source_id>/       # 受控导入原件只读副本
│   ├── archive/<domain>/<slug>/v<N>/       # 激活即冻结的只读不可变快照
│   └── recovery/<dream_run_id>/            # 冲突/崩溃或 POSIX 降级时的无损恢复导出目录
├── exports/                                # SQLite 单向可读导出视图（严禁反向覆写 DB）
│   ├── Soul.md                             # API-001 画像只读视图
│   └── HEARTBEAT.md                        # API-004 排程与风控只读视图
├── vault/                                  # API-006 Windows DPAPI CurrentUser 密文区 (ACL 仅限当前用户)
├── runtime/
│   └── tool-journal.jsonl                  # desktop-daemon 宿主私有工具执行日志（独立于 boss_profile.db 50 表）
└── spill/                                  # API-005 超限终端输出溢出文件目录
```

---

## 6. 多模型路由、统一凭据库与沙箱执行

### 6.1 多模型路由与合规凭据池（`API-006 v9`）

- **四类 Provider 与合规分层**：原生支持 `openai`、`anthropic`、`google_gemini`（`v1beta`）及 `local_loopback`（本地模型 / 本地 Embedding / 本地视觉，`secretRef: string | null`）。首版三家云厂商统一以**官方 API Key 多 Key 轮换池**为必达基线；OAuth 仅按厂商合规声明插件化启用，**数据库 `CHECK` 显式禁止 Anthropic 走第三方 Claude.ai 订阅 OAuth**。
- **九大独立角色槽位**：`boss_patrol`、`leader_default`、`worker_default`、`nanny_extract`、`skill_learning`、`dream_consolidate`、`jobber_fast`、`vision_computer_use`、`embedding_default`，各自绑定主模型、降级链与预算约束。
- **粘性与容错。** 每个 `(session_id, route_slot)` 独立绑定。429 时在同厂商换健康凭据；符合降级条件时按 `fallbackChain` 选择允许的候选。每把凭据及重定向目的地都复核允许的厂商（`[]` 全拒）、端点与能力；视觉流量另查 `screenCaptureEgress`。仅在工具调用历史可完整移交时切换，已输出内容后断流则结束本次流。
- **OAuth 原子换槽与三态自愈**：出网刷新前经 `reserveRefreshSecretSlotInternal` 单事务原子吊销旧失败槽并预留 `vault:oauth:<cred>:v<N+1>:<attemptId>`（消除同版本主键冲突与崩溃空档），`oauth_token_version` CAS 切指针，重启按三态恢复。
- **用量归属。** 模型调用按 `(logical_call_id, attempt_id)` 记录每次尝试的用量。带 `budgetRunId` 的后台尝试使用 §3.1 的预留与结算事务；断流且实耗未知时保持 `held_unknown_usage`，24 小时仍未取得上游回执则按 `max(localTokenizerEstimate, reserved_tokens)` 计提。工具结果的去重和恢复由 §4.2 的 Turn 编排器负责。

### 6.2 全系统 OS 原生凭据库（`SecretVaultService`）

- **OS 原生托管**：Windows DPAPI（`CryptProtectData` `CurrentUser` 作用域，明确定义同用户关窗后台、注销/未登录、异服务账户三种 Headless 边界）、macOS Keychain、Linux `libsecret`。
- **只写不读客户端边界**：桌面 Web UI 与远端设备永不接收凭据明文，脱敏预览串由 Vault 内部生成；明文仅在 Daemon 同进程内存内按需解密交付给下游消费者。
- **凭据引用与吊销。** 四个消费者各自以类型和引用组成复合外键。企微和 E2B 等可选引用按各自约束成对留空；可信服务每次取密钥都核对用途及 `active` 状态。四类消费者的八个 `INSERT / UPDATE` 触发器阻止绑定非活跃密钥或重新启用失效配置。
- 吊销事务中的 `trg_secret_revoke_cascade` 禁用关联的模型凭据、SSH 目标和 E2B 运行档案。企微配置可保留已吊销的引用。提交后，Vault 通知服务层清除密钥缓存，企微网关断开现有长连接、停止使用该引用重连，并将通知转给 `desktop_inbox`；沙箱适配层关闭 SSH 通道并禁止新 E2B 分配。验收同时观察数据库状态、已有连接及下一条通知的实际去向。

### 6.3 运行环境与沙箱路由（`API-005 v6`）

- **首批落地 `Local + Docker`**，同一 `ExecutionBackendAdapter` 契约预留 `E2B` 与 `SSH` 扩展。
- **`ctx.shell + ctx.fs` 成组替换**：确保子会话文件操作与终端执行始终落在同一沙箱世界；同会话仅在 7 项服务端派生 `ResolvedRuntimePlan` 边界完全兼容时复用沙箱，会话归档立即触发销毁。
- **Fail-Closed 与内核级路径下沉**：
  - `local_only` 的 `skill_script` 和 `untrusted_code` 强制路由 Docker，`networkMode='none'`。API-005 未装配或 Docker 不可用时返回 `ERR_SANDBOX_UNAVAILABLE`；绑定 `ctx.shell + ctx.fs` 前终止调用。
  - `deniedWriteSubpaths / deniedReadSubpaths` 规则分别下沉至 Windows ACL（`@deepseek-ai/dsh-sandbox-windows-acl`）与 Docker `:ro` 子挂载／排除挂载层；若声明式通配规则无法在沙箱层无损表达则 Fail-Closed 返回 `ERR_POLICY_NOT_ENFORCEABLE_IN_SANDBOX`；预检扫描同步跳过 `deniedReadSubpaths`。
  - 整单 `timeoutSec` 为绝对截止线，单命令超时取剩余毫秒与后端上限的较小值（绝不反向延长剩余期限），`stdout / stderr` 分流限流并按需写入 `spill/`。

---

## 7. 安全治理、数据驻留与远程桌面控制

### 7.1 跨域安全与数据驻留矩阵

| 防护面 | 服务端策略来源 | `local_only` / `global` 的默认行为 | 执行位置 |
| --- | --- | --- | --- |
| **工具与文件权限** | API-002 依次求值：① 内置硬护栏，② 父会话继承的 `deny`，③ 领域 `toolRules`（按优先级匹配，冲突取 `deny > ask > allow`），④ 只可收紧的 `DomainCodeHook`，⑤ 会话锁定的 `PermissionPreset` | 子会话仅在父级许可范围内运行；`global` 使用内建只读基线 | 五层求值后，最终 `deny` 直接拒绝，最终 `ask` 才进入确认或 §4.4 的 Runner 授权校验。记录 `policy_audit_logs`，路径拒绝同步下沉到沙箱。 |
| **命令与沙箱外发** | `dataResidency`、任务可信度、档案及 `allowedSshAliases` | 可信内置工具使用本机 OS 沙箱；技能脚本及不受信代码强制无网 Docker。禁止 E2B；`remote_ops` 另需领域 SSH 别名与人工登记的主机同时匹配，`global` 的别名列表默认为空 | API-005 在创建或复用沙箱前校验计划，无法满足即拒绝。 |
| **知识向量与外部检索** | 文档权威域与查询所属域各自的 `dataResidency` | 文档分块与查询文本仅进入本地 Embedding 或纯本地 FTS5；云端外部检索源也不接收查询 | API-007 在检索、写入、同步、重建及 Dream 入口校验，API-006 在 Embedding 发送前复核。 |
| **普通文本模型** | 锁定的 `allowedModelProviders`、`allowedModelBaseUrls` 及请求所需能力 | 省略厂商名单允许全部已配置厂商，包括官方云端；`[]` 拒绝全部；`['local_loopback']` 仅允许经验证的本机回环。自定义代理需另获端点授权 | API-006 对主选、已有绑定、override、同池换 Key、fallback 及重定向的实际目的地复核。 |
| **屏幕截图与 AX** | 独立的 `screenCaptureEgress` | `local_only` / `global` 默认 `forbidden`，采集前即拒绝。`cloud_allowed` 默认 `local_vision_only`；只有显式 `approved_cloud_vision` 才允许云视觉 | 捕获、AX 提取和每次视觉 fallback 均检查；获准外发时还须校验厂商与端点、拦截敏感窗口、遮蔽图像并脱敏 AX。 |

### 7.2 远程接管与 Computer Use 安全状态机（`API-008 v6`）

```mermaid
stateDiagram-v2
    [*] --> Idle: 无活跃 CUA 租约
    Idle --> ActiveLease: 申请全机独占租约 (idx_cua_single_active_lease)
    note right of ActiveLease
        后台来源须由触发器核验:
        approval = approved + executing
        + 匹配 executor_session_id + lease_generation
    end note
    ActiveLease --> WaitingConfirm: 命中高危动作 (密码/删除/支付/发消息)
    WaitingConfirm --> ActiveLease: 一次性票据 confirmed -> consumed (本机强制类拒远端确认)
    ActiveLease --> Released: 正常归还 / 父审批终结或改派 (trg_approval_end_revoke_cua_leases)
    ActiveLease --> Interrupted: 硬件急停 Ctrl+Alt+Esc 或晃动鼠标 (<100ms) / 远端设备被吊销
    WaitingConfirm --> Interrupted: 硬件急停 / 票据过期 / 设备吊销
    Released --> [*]
    Interrupted --> [*]
```

- **设备身份与授权。** 服务端从实际报文重算签名载荷，`remote_request_nonces` 保留至 `max(serverReceivedAt, requestTimestamp) + 60s`。本机配对时绑定设备公钥、操作人及 §2 的权限等级；`read_only_monitor` 的审批请求直接拒绝，`host_equivalent` 的审批以绑定主体和设备记入 `agents_anywhere` 通道。调整企微审批名单、降低安全策略及确认 `local_only_mandatory` 动作均须在本机进行。本机吊销设备后同步终止该设备的活跃租约，撤销排队输入及未交付截图访问权，并在 `<1s` 内断开该设备全部传输连接。
- **审计来源分域**：`remote_control_audit` 按 `actor_origin` 区分 `remote_device`、`desktop_local`、`approved_background`、`unknown_remote`，既允许未知设备拒登以 `device_id = NULL` 留痕，也允许合法本机高危动作无 `device_id` 完整关联租约与确认票据。

---

## 8. 持久化全景（`boss_profile.db`）

全系统共用单个本机 SQLite 权威库 `boss_profile.db`（启动强制 `PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;`）：

- **经 SQLite 3.49.1 实测的基线规模**：**48 张 `STRICT` 普通表 + 2 张 FTS5 虚表 = 50 张表**、**20 个数据库触发器**、**0 个可空 `TEXT` 主键**，重复执行全套 DDL 幂等通过，`integrity_check = ok`，`foreign_key_check = 0`。
- **全库统一 DDL 防御准则**：
  1. 全量 `STRICT` + 显式 `TEXT PRIMARY KEY NOT NULL`。
  2. 所有含可空列的 `CHECK` 与复合外键均在引用非空分支显式补 `IS NOT NULL`，封堵 SQL 三值 `NULL` 与 `MATCH SIMPLE` 逃逸。
  3. 身份与渠道标识非空检查统一使用 `trim(col, ' ' || char(9, 10, 13, 12288))`，拦截制表符、换行与中文全角空格。
  4. 双向活动版本指针（`knowledge_docs <-> knowledge_doc_versions`）使用 `DEFERRABLE INITIALLY DEFERRED` 在 `COMMIT` 时强验证。

| 子系统 | 表清单（共 50 张） | 触发器清单（共 20 个） |
| --- | --- | --- |
| **API-001 偏好与反馈（7）** | `feedback_events`、`evidence_candidates`、`candidate_evidence_links`、`boss_memories`、`memory_evidence_links`、`profile_versions`、`llm_request_traces` | 无（串行 Worker + `row_version` CAS） |
| **API-002 角色与领域（5）** | `domain_packs`、`role_sessions`、`delegation_records`、`leader_consultations`、`policy_audit_logs` | 无（复合外键锁领域包版本与根会话） |
| **API-003 技能学习（5+1）** | `skills`、`skill_versions`、`skill_learning_jobs`、`skill_learning_cursors`、`skill_executions`、`skill_fts [FTS5]` | 无（表达式唯一索引去重 + 复合外键锁 `skill_sop` 与归档） |
| **API-004 心跳与审批（6）** | `heartbeat_global_config`、`heartbeat_jobs`、`heartbeat_runs`、`approval_requests`、`notify_deliveries`、`boss_budget_ledger` | 无（双向状态对 CHECK + 单开票唯一索引 + 冻结技能三元组外键） |
| **API-005 沙箱与执行（4）** | `runtime_profiles`、`ssh_targets`、`sandbox_instances`、`command_executions` | 无（`(profile_id, backend_type)` 与 `(instance_id, session_id, backend_type)` 复合外键） |
| **API-006 模型与凭据（6）** | `secret_references`、`model_credentials`、`model_routing_profiles`、`session_model_bindings`、`model_usage_ledger`、`boss_budget_reservations` | **9 个**：吊销级联禁用模型／SSH／E2B 绑定记录，模型／SSH／E2B／企微各有两条绑定检查。企微断连与 Inbox 接管由 §6.2 的服务层执行。 |
| **API-007 知识与 Dream（8+1）** | `knowledge_docs`、`knowledge_doc_versions`、`knowledge_write_intents`、`knowledge_operations`、`knowledge_supplements`、`knowledge_chunks`、`knowledge_chunks_fts [FTS5]`、`dream_runs`、`dream_proposals` | **5 个**：`knowledge_chunks_fts` 全列同步 3 触发器（`ai/ad/au`）+ `dream_runs` `*` 与单域互斥 2 触发器（`ins/upd`） |
| **API-008 远程与 CUA（7）** | `remote_devices`、`remote_pairing_tokens`、`remote_request_nonces`、`computer_use_policies`、`computer_use_leases`、`cua_action_confirmations`、`remote_control_audit` | **6 个**：设备吊销级联与 `INSERT/UPDATE` 防复活 3 触发器 + 后台审批准入 `INSERT/UPDATE` 2 触发器 + `trg_approval_end_revoke_cua_leases` 父审批终结撤租约触发器 |

---

## 9. 守护进程启动、崩溃恢复与对账顺序

以下是全量装配时的恢复顺序。阶段一和阶段二按 §10.2 只执行已装能力的步骤；共享步骤中仅运行已装插件的任务。宿主先恢复工具执行日志，再允许会话续办。每个入口只在自身及其依赖恢复就绪后注册，能力缺失或恢复失败时关闭相应入口；未决动作保持待核。

```mermaid
flowchart TD
    S1["Step 1: 按 API 顺序迁移全库，启用 WAL 与外键，读取宿主工具执行日志"]
    S2["Step 2: API-006 SecretVaultService 健康检查 + OAuthSessionManager.reconcilePendingRefreshes()"]
    S3["Step 3: API-002 RoleSessionService.reconcileOrphans() 清理孤儿未归档 Jobber 会话"]
    S4["Step 4: API-005 SandboxLifecycleManager.reconcileOrphans() 清理孤儿 Docker 容器"]
    S5["Step 5: API-003 SkillRegistryService.reconcilePendingPublishAndDrafts() 恢复中断的技能发布"]
    S6["Step 6: API-007 KnowledgeLibraryService.reconcilePendingIntents() 恢复中断的知识写盘与 Dream 回滚意图"]
    S7["Step 7: 已启用的技能或知识源分别对账，在未决冲突路径之外更新索引"]
    S8["Step 8: API-004 HeartBeatRunner.reconcileExpiredAndOrphans() 清理过期审批、失效租约与保守预算"]
    S9["Step 9: API-008 ComputerUseController 清理过期/孤儿 CUA 租约并挂载 OS 低级急停钩子"]
    S10["Step 10: 仅启动依赖已就绪的队列、排程、网关和客户端入口"]

    S1 --> S2 --> S3 --> S4 --> S5 --> S6 --> S7 --> S8 --> S9 --> S10
```

| 顺序关键点 | 为什么必须严格保序？ |
| --- | --- |
| **Step 2 先于全部业务模块** | 探测 DPAPI/Keychain 可用性（区分 Headless 注销态）并收口中断的 OAuth 分代刷新，避免后续模型调用、企微网关与 SSH/E2B 读到不一致凭据态。 |
| **Step 3 先于 Step 4** | 先完成孤儿 Role Session 归档，再对照存活容器清理僵尸 Docker 实例，确保会话与容器生命周期一一对齐。 |
| **Step 5、6 先于对应的 Step 7** | 先恢复技能发布和知识写意图，再扫描各自的文件。遇到未闭合 `BEGIN_WRITE` 的批次，保留 `active/` 字节并导出备份和计划版；Step 7 跳过其冲突路径，直到人工完成处理。 |
| **Step 8、9 先于对应的 Step 10** | Heartbeat 在运行占位、审批及预算恢复后开启，CUA 在租约和急停钩子就绪后开放。前台会话恢复时按 §4.2 处理已派发工具；故障验收在外部动作已生效、`completed` 尚未保存时终止进程，重启应定位原执行号并进入核对，外部动作只发出一次。 |

---

## 10. 扩展接口与分阶段落地路线

### 10.1 六大一等扩展口（Extension Seams）

系统把随业务与生态演进最频繁变化的边界收敛为六个稳定 TypeScript 接口，新增适配无需改动任何核心状态机：

| 扩展接口 | 所在核心包 | 首版内置实现 | 后续平滑扩展 |
| --- | --- | --- | --- |
| `DomainCodeHook` | `@agent/role-orchestrator-core` | 无状态领域钩子（只可进一步收紧策略，不可放宽） | 财务/法务/研发等定制领域审计器 |
| `ExecutionBackendAdapter` | `@agent/runtime-sandbox-core` | `LocalBackendAdapter`、`DockerBackendAdapter` | `E2bBackendAdapter`、`SshBackendAdapter` |
| `NotifyChannelAdapter` | `@agent/boss-heartbeat-core` | `DesktopNotifyAdapter`、`WeComWsAdapter` | 飞书机器人、邮件、短信通知通道 |
| `ProviderAuthCapabilities` | `@agent/model-router-core` | `OpenAI`、`Anthropic`、`GoogleGemini(v1beta)`、`LocalLoopback` | 企业网关代理、更多合规厂商与本地推理（Ollama / vLLM） |
| `ExternalKnowledgeProvider` | `@agent/dream-knowledge-core` | 本地只读文件源与 `knowledge-hub` 桥接 | 企业 Wiki / Notion / 外部 Obsidian Vault 只读挂载 |
| `RemoteTransportAdapter` | `@agent/remote-cua-core` | `LanTlsTransportAdapter`、`TailscaleTransportAdapter` | `E2eeCloudRelayAdapter`（端到端加密云中继） |

### 10.2 三阶段研发与验收路线

每阶段累积启用上一阶段的能力。第一阶段就迁移全部 50 张表和 20 个触发器，组件是否可调用由装配和恢复状态决定。

| 阶段 | 已装能力与必需恢复步骤（§9） | 可开放的入口 | 退出验收 |
| --- | --- | --- | --- |
| **一 · 内核与前台** | API-001/002/003/006；步骤 1、2、3、5、7（仅技能）、10（前台及学习队列） | 本机对话、技能草案生成／批准、只读加载、模型配置。API-005 尚未就绪，工具目录隐藏脚本执行，服务端直接调用同样返回 `ERR_SANDBOX_UNAVAILABLE`。Heartbeat、知识库、远控及 CUA 保持关闭。 | 验证建库基线、三家真实授权推理和记账、同账户关窗后 DPAPI 可用。采用交付物驱动学习，切换对客条件能更新 `contextHash`；已激活技能的脚本启动数为 0。验证 §4.2 多步工具回合和重启续办，并对普通文本分别测试名单省略、空数组、仅本机三种目的地。 |
| **二 · 后台、沙箱与知识库** | 新增 API-004/005/007；增加步骤 4、6、7 的知识部分及 8，随后在步骤 10 启用后台入口 | 沙箱就绪后开放脚本；开放巡检、企微审批、知识读写和夜间 Dream。远程接管和 CUA 保持关闭。 | 父会话禁写、子领域允许且已有批准时仍拒绝，文件不变。受限域脚本使用断网 Docker，Docker 不可用时脚本执行次数为 0；验证 §3.1 的审批与预算失败回滚、§5.1 同目标并发写、§6.2 吊销企微后转 Inbox，以及 Windows D2 中断时保留人工文件。 |
| **三 · 远程与视觉控制** | 新增 API-008；执行全量恢复，步骤 9 完成后才在步骤 10 注册远端和 CUA 入口 | LAN TLS / Tailscale、可信远端审批、桌面观察与受控键鼠动作 | 验证 ±60s 时间窗防重放、只读设备不能审批、全权设备不能确认本机强制类动作；默认 `local_only` 域无截图或 AX 外发，父审批终结即撤租约，热键或抢鼠在 `<100ms` 内中断驱动。 |

---

## 11. 规格与图谱索引

- **顶层业务总纲**：[Design_v2.txt](../v2/Design_v2.txt)
- **冻结接口主规格**：[主规格文件.md（v20）](../桌面Agent最小设计/主规格文件.md)
- **七大协作时序图**：[角色时序图.html](../角色时序图/角色时序图.html)
- **八份子规格详单**：
  - [API-001 Nanny 学习与 Boss 画像（v6）](../桌面Agent最小设计/Nanny%20学习与%20Boss%20画像.md)
  - [API-002 角色编排与领域隔离（v7）](../桌面Agent最小设计/角色编排与领域隔离.md)
  - [API-003 技能记忆与 Learning Loop（v7）](../桌面Agent最小设计/技能记忆与%20Learning%20Loop.md)
  - [API-004 Boss Heart Beat 与消息网关（v7）](../桌面Agent最小设计/Boss%20Heart%20Beat%20与消息网关.md)
  - [API-005 运行环境与沙箱路由（v6）](../桌面Agent最小设计/运行环境与沙箱路由.md)
  - [API-006 多模型路由与凭据治理（v9）](../桌面Agent最小设计/多模型路由与凭据治理.md)
  - [API-007 Dream Memory 与知识库（v8）](../桌面Agent最小设计/Dream%20Memory%20与知识库.md)
  - [API-008 远程控制与桌面视觉控制（v6）](../桌面Agent最小设计/远程控制与桌面视觉控制.md)
