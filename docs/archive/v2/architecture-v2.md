# 桌面 Agent 系统架构设计 v2

> **v2.1 · 已冻结（2026-12-12）**　[Phase 1 精确契约](../../v2/phase-1/README.md) 以本版为基线，细化 Rust Port 与 DTO、SQLite DDL、Gateway 适配及故障验收。后续架构变更另行版本化。
>
> 本文定义产品边界、权限、执行与恢复语义。实现状态以测试结果为准。[主规格 v20](../../桌面Agent最小设计/主规格文件.md) 和 [架构 v1](../../v1/architecture.md) 仅供查阅历史安全反例，不继承旧运行时、角色体系与表结构。

## 1. 系统定位与总体蓝图

用户通过 AI Chief 发起任务，按领域或项目进入 `/space`，在 `/library` 查看产物和处理审批。Electron + React + TypeScript 提供交互。常驻的 Rust 单二进制 `agent-daemon` 独立管理任务、权限、记忆及恢复。

系统从三个方面衡量效率。用稳定上下文、按需工具披露和 PTC 减少模型往返，用异步执行和集中审批减少用户打断，用可撤销偏好与可复用技能积累经验。所有优化受同一套数据驻留和权限规则约束。

### 1.1 四平面全景架构图

下图箭头表示运行时请求或数据流。编译期依赖方向见 §8.1。

```mermaid
flowchart TB
    UI["Plane 1 · Chief / Space / Library<br/>React 通过受限 IPC 访问 Electron 主进程"]
    subgraph Daemon["本机 agent-daemon"]
        K["Plane 2 · Kernel<br/>Turn 与工具编排"]
        Mem["Plane 3 · 记忆与技能<br/>独立版本与授权"]
        Bus["Plane 4 · InProcessBus<br/>派单与单跳咨询"]
        Guard["PolicyGuard 与 Storage<br/>权限、驻留、审批与执行账本"]
        VM["PTC · QuickJS on Wasmtime<br/>宿主回调逐次认领"]
        FS["Sandbox<br/>受控文件操作"]
        Exit["发送前复核<br/>来源与目的地"]
        K <--> Mem
        K <--> Bus
        K --> Guard
        Guard --> VM
        Guard --> FS
        Guard --> Exit
        VM -->|宿主请求| K
    end
    UI -->|本机 RPC / SSE| K
    Exit --> Local["受控本机推理"]
    Exit --> Platform["公司私有底座<br/>Model Gateway 与登录、异步审计"]
```

### 1.2 六大架构不变量

| 不变量 | 约束 |
|---|---|
| 1. 本机微内核 | 十个 Rust crate 组成无环依赖图。daemon 负责装配，窗口关闭不改变任务所有权。 |
| 2. 底座最小接入 | 首版只接 Model Gateway 和 Security & Governance 的登录态、异步审计。其余五项保留本地实现或薄端口。 |
| 3. 驻留沿来源继承 | 默认 `sync_to_platform`。工作线或单条记忆可收紧到 `local_only`，所有派生物及发送尝试继承来源约束。 |
| 4. 效率服从权限 | 静态前缀、压缩、缓存、`tool_search`、PTC 和非对称路由均不得扩大可见范围或降低驻留等级。 |
| 5. 先授权与记账，再执行 | 所有工具、PTC 回调、派单都经过 Deny-Wins 与持久认领。不得静默改参。未知外部副作用禁止自动重发，沙箱不可用时拒绝执行。 |
| 6. 协议单一来源 | `agent-proto` 定义标识、事件、跨端 DTO、协议版本和错误码，由 `ts-rs` 导出 TypeScript 类型。服务端仍执行输入及权限校验。 |

---

## 2. 桌面端与公司私有底座边界

### 2.1 七项已有能力

| 底座能力 | Phase 1 责任边界 | 后续演进 |
|---|---|---|
| Model Gateway | `ModelPort` 默认使用 `PlatformGatewayClient`，统一流式响应、工具调用、计费与错误映射。另备受控本机推理适配口，遵守 §2.2。 | 扩展模型及路由策略 |
| Security & Governance | 复用底座用户登录态 Token，异步上报合规审计。实时决策、审批、撤销在本机完成。 | 企业审批和配额策略 |
| Agent Runtime | `ExecutionTarget` 仅启用 `Local`，预留 `RemoteRuntime`。 | 只卸载允许远程执行的任务 |
| Skills Registry | `SkillProvider` 管理本地三区和版本。 | Phase 2 引入拉取、审核与发布适配器 |
| Tool / MCP Registry | `ToolRegistry` 仅启用内置受控工具。保留本地 MCP 接口，首版不从 `mcp.json` 启动进程或连接任意服务。 | Phase 2 接入受控本地及企业 MCP |
| Knowledge Management | `KnowledgeProvider` 预留企业知识只读检索口，与个人画像分开。 | Phase 2 按需挂载 |
| Agent Registry | 本地静态寻址，预留 `platform::agent:<id>`。 | Phase 3 发现团队及跨人 Agent |

个人记忆与进化服务是 Phase 3 的候选新增能力。Phase 1 的个人记忆全部由 `LocalSqliteMemoryProvider` 保存。`sync_to_platform` 表示允许按用途接入底座，首版不上传个人记忆库。

### 2.2 数据来源、访问权与驻留

daemon 为请求、消息、工具参数和结果、事件、资源及其派生物生成 `DataScope`。最小字段为 `owner_id`（租户与用户）、`source_spaces`、`source_refs`（含版本）、`privacy_mode`、`policy_revision`。引用可指向本地不可变的来源记录。客户端和模型不能自报更宽的权限。

- 新工作线和未标记的普通数据默认 `sync_to_platform`。用户可按工作线或单条记忆标记 `local_only`。已有数据缺失来源、归属不符或无法验证时，阻断读取和外发。
- 聚合时合并来源，任一来源为 `local_only` 则整份派生结果为 `local_only`。读取者必须获得全部来源对应的访问授权。无法同时满足时拆成独立结果或拒绝。
- 摘要、标题、文件名、参数、错误、压缩快照、嵌入、FTS、技能草案、交付物、引用和缓存均继承来源。删字段、改写或生成摘要不能自行降级。
- daemon 在组装上下文前筛选权限，在每次实际发送前按最新来源和目的地复核。工具结果进入下一步、模型重试、切换端点、后台复盘及断网补发均重新计算。来源限制收紧时停止后续发送，失效相关缓存、索引投影与待发项，已有派生物不得因来源放宽自动降低驻留等级或扩权。
- 已经外发的内容无法保证撤回。用户收紧驻留限制时向用户列明已有外发范围，按底座能力单独发起删除或撤回并记录结果，不发送新敏感内容。

| 有效范围 | 模型与工具 | 存储、审计及外部共享 |
|---|---|---|
| `sync_to_platform` | 可按策略走 Gateway 或本机模型。工具仍受工作线和任务权限限制。 | 本地存储，平台审计仅白名单字段。未来同步按账户和用途授权。 |
| `local_only` 或混合结果 | 只允许经验证不转发、不遥测内容的本机模型与受控本地工具。禁止 Gateway、远程推理、联网工具及远端缓存。 | 只保留本地数据和本地审计。禁止平台上报、同步、跨端搜索和外部 Agent 访问。单文件授权例外见 §6.2。 |

本机推理能力按部署配置提供。无法确认本机端点的驻留保证时视为不可用。前台返回 `ERR_LOCAL_MODEL_REQUIRED`，后台任务标记受阻并可在能力恢复后重新预检。禁止静默转向 Gateway。已发往平台的会话上下文或缓存句柄不得沿用到本机敏感推理，反向切换必须从合规来源重新装配。

### 2.3 Chief、交付物与审计的四个出口

| 路径 | 执行规则 |
|---|---|
| Chief 首轮及汇总 | 首次推理前由本机入口确定目标线与输入范围。范围未决时禁止发送原文给 Gateway 分类。模型读取混合原文后拆出的子请求仍限本机。只有用户独立指定、可确认无敏感来源的研发输入才可走 Gateway。不能确认时请用户分线输入。 |
| `/library` 与反馈 | 用户可在本机并列查看已授权卡片。模型按自身授权读取投影。敏感摘要、卡片标题、路径和文件引用不得随主对话自动注入下一轮远程上下文。采用、赞踩、`/learn` 回到来源线。 |
| 异步审计与观测 | 本机按最小必要原则留存决策证据，禁止记录密钥。独立的 `PlatformAuditEvent` 只允许普通事件的随机事件 ID、工具类别、决策、耗时区间及错误码。禁止正文、业务标识、参数、路径、堆栈及任意透传字段。敏感事件不生成平台待发项。 |
| 推理及后台任务 | Chief、Space、Sub-Executor、压缩、摘要、两种进化模式和技能提炼统一经过 `ModelPort` 发送检查。价格和性能只能在允许的端点中排序。 |

例如，财务和研发并行时，Chief 的本机界面可同时显示两张完成卡片。财务内容留在财务线。需要把两份结果合成一段文字时，合并任务必须有两边的读授权并在本机推理，结果继续保留 `local_only`。

---

## 3. 注意力平面与三层角色模型（Plane 1）

### 3.1 三层运行时模型

| 角色与寻址 | 职责 | 权限上限 |
|---|---|---|
| AI Chief · `agent:chief` | 长程主对话，拆分目标、并行派单、汇总进度。只在完成、异常或需决策时提醒用户。 | 默认只读调度，不直接读写受保护目录。派单沿用用户对目标线的明确授权，不能凭 Chief 身份访问目标线原文。 |
| Space Agent · `agent:space/<space_id>` | 领域或项目会话，维护目录、画像、技能、摘要与项目产物。 | 受本线 `SpaceManifest` 和任务授权限制。跨线仅走 §6.2 单跳只读咨询。 |
| Sub-Executor · `agent:sub/<exec_id>` | 执行一次性、高噪声或多步工作，回传结构化摘要及产物引用。完成后归档、释放临时资源。 | 权限不超过父任务和所属线，禁止再委派。先保存结果和待核对证据，再清理执行环境。Phase 2 才开放 `agent:ext/<alias>`。 |

HeartBeat、Cron、One-Shot 属于 Phase 2 的触发源。后台获批写动作可建立独立执行根，但必须绑定原任务、授权来源及更窄的操作范围，禁止通过更换执行根解除限制。

### 3.2 两级工作线与三个交互入口

- **领域模板**定义默认目录、隐私建议、工具规则与推荐技能。`finance` 可建议 `local_only`，由用户确认。项目工作线从模板生成独立的配置版本，归档摘要继续继承原线驻留。
- **AI Chief 主对话**展示已授权任务和本机聚合视图。跨线任务在本机确定输入来源，无法安全拆分时引导用户分线输入。
- **`/space` 工作线视图**维护独立上下文和任务。会话绑定账户、空间与权限上限，切换视图不转移模型上下文。
- **`/library` 与审批箱**可以按来源查看文件、采用版本、赞踩或发起审批。反馈绑定 `event_id`、`space_id`、对象 ID 和不可变版本摘要。daemon 根据可信会话派生主体并验证对象归属，忽略客户端自报的 `actor`。采用、反馈与批准是三类独立动作。

### 3.3 五层权限求值

依次检查内置硬限制、父任务及委派授权上限、工作线规则、任务或咨询专属限制、会话锁定权限。任一层拒绝即终止，冲突按 `deny > ask > allow` 处理。动作未知、无适用授权或无法强制执行时拒绝。批准只满足当前请求的 `ask`，不能覆盖 `deny`。

磁盘 `SpaceManifest` 经校验后作为新修订导入 `spaces`，数据库已提交版本为运行时权威。存量会话按启动上限与当前权限的交集执行。收紧立即生效，放宽须重新授权。工具发现、执行、资源解引用及审批后派发均检查有效权限。

---

## 4. 执行内核与工具编排（Plane 2）

### 4.1 Turn 的六个核心端口

`agent-kernel` 驱动 Turn，`agent-daemon` 注入实现。每个 trait 只有一个定义位置。技能、协同、事务和底座预留口按 §8.1 独立装配。

| 端口 | 定义 crate | 首版实现与边界 |
|---|---|---|
| `ModelPort` | `agent-kernel` | 统一流式响应、工具调用及错误，携带用途与 `DataScope`。daemon 装配 Gateway 和受控本机适配器，发送前复核驻留。 |
| `MemoryPort` | `agent-memory` | 本地 `CompositeMemoryProvider`，按来源过滤与版本写入。 |
| `ContextEngine` | `agent-kernel` | 稳定前缀、上下文快照、分段压缩及预算。 |
| `ToolEngine` | `agent-kernel` | 管理工具注册、披露、策略求值、审批和认领。`agent-ptc` 仅定义 VM 与 `HostCall` 接口。 |
| `PolicyGuard` | `agent-policy` | 纯决策，返回许可、限制和原因。审计和派发由编排层提交。 |
| `SandboxPort` | `agent-sandbox` | 受控文件操作与执行能力检查。任意 shell、进程和技能脚本首版关闭。 |

### 4.2 三类效率与上下文装配

1. **Token 效率**。Layer 0 安全与领域前缀在同一策略版本内稳定。Layer 1 在 Turn 起点按 `contextHash` 增量装配画像。Layer 2 装入近期摘要。缓存键至少区分账户、工作线、来源权限与隐私修订、画像版本、模型端点和工具集。命中后仍复核授权。压缩旧段时保留已验证步骤、失败约束和可访问的产物引用，压缩结果继承来源。
2. **注意力效率**。Chief 和 Space 可选强推理模型，Sub-Executor、摘要和压缩可选低成本模型。长输出落入受控 `/library`，对话只呈现授权摘要。按任务合并完成、失败、需审批三类提醒。
3. **经验复用**。技能按目录、正文、附件逐级加载。采用成果、成功任务、`/learn` 及验证过的 PTC 脚本仅能生成草案。技能附件不得借 `run_code` 自动执行。

`tool_search` 在当前授权范围内返回最少的工具名、版本和 Schema。披露不产生授权。收齐并验证完整的流式工具参数后才可冻结请求，禁止执行增量片段或静默改写参数。

### 4.3 Turn、工具与审批时序

下图中的执行认领过程同时适用于外层 `run_code` 和每个内层宿主请求。VM 在首次 `ask` 时退出，审批后的独立续办规则见 §4.4。

```mermaid
sequenceDiagram
    participant UI as Electron
    participant K as Kernel
    participant P as PolicyGuard
    participant J as Storage
    participant M as ModelPort
    participant E as 工具或 PTC
    UI->>K: 提交任务与来源引用
    K->>J: 保存任务和输入，读取授权快照
    loop 每个推理步
        K->>P: 合并来源，检查用途和可用端点
        alt 无合规推理端点
            K->>J: 持久化受阻状态及通知，停止本轮
        else 路由允许
            K->>M: 发送前复核并使用合规端点
            M-->>K: 最终答复或完整工具请求
            alt 最终答复
                K->>J: 原子提交答复、任务状态及待投事件
                J-->>K: 提交成功，事件可回放
                K-->>UI: 提交后经 SSE 通知
            else 工具请求
                K->>J: 按稳定身份认领或读取既有状态
                K->>P: 校验原参数、当前权限与结果可见性
                alt 已有不可再次派发的记录
                    K->>K: 按当前权限复用、等待或核对
                else 拒绝
                    K->>J: 保存拒绝结果与本地审计
                else 需要审批
                    K->>J: 原子保存待批动作、审批和通知
                    K-->>UI: 提交后显示审批，结束当前 VM
                    UI->>K: 确认或拒绝冻结的动作
                else 允许
                    K->>J: 提交 dispatched 及审计
                    K->>E: 提交成功后才执行
                    E-->>K: 结果或引用
                    K->>J: 提交实际执行状态及事件
                end
            end
        end
    end
```

### 4.4 父子账本与恢复规则

模型返回后，先持久化 Turn、推理步、调用顺序、原始 `tool_call_id` 与冻结计划。重启从计划恢复，不重新向模型索取一组新 ID 覆盖旧动作。跨 Agent 派单也作为受控动作记账。

| 账本行 | 稳定身份与约束 |
|---|---|
| 根调用 | `execution_id` 为主键。根行以 `(session_id, turn_id, step, tool_call_id)` 建部分唯一索引，父 ID 与序号均为空。`run_code` 另存脚本内容引用、`script_hash`、VM 和工具集版本。 |
| 宿主回调 | 子行以 `(parent_execution_id, call_ordinal)` 建部分唯一索引，序号从 1 递增。两列必须同时非空，复合外键约束同账户、同执行空间的父行。循环中的相同参数也逐次记账。 |
| 所有调用 | 保存原请求、工具版本、规范化参数及资源版本的 `request_hash`、来源、策略修订、状态、稳定 `idempotency_key`、结果或不可变 `result_ref`。摘要用于比对，身份相同但摘要不同即拒绝。 |

1. **认领**。先落 `planned`。并发请求只允许一个持有者推进。重启后只有能确认从未派发的 `planned` 记录可重新认领并按当前策略求值。直接放行和审批续办都要在提交派发前重验。每个子动作独立写账，父行持有执行进度，禁止在 VM 或外部 I/O 期间持有数据库事务。
2. **待批**。`planned → pending_approval` 时同事务写 `approvals` 和通知。审批绑定经验证的主体、空间、执行 ID、原参数摘要、工具及目标版本、策略修订和期限。可信确认将审批从 `pending` 条件更新为 `approved`，对应动作仍为 `pending_approval`，等候同事务消费与派发。拒绝、过期、版本不符分别持久化，旧批准不能沿用。
3. **派发**。在短写事务内校验最新权限及批准，必要时将 `approved → consumed`，同时将对应操作条件更新为 `dispatched`，记录审计及待投事件。每个条件更新必须恰好命中一行，否则整体回滚。提交后才允许按冻结参数执行，目标对象在使用时再次核对。
4. **完成**。保存可复用的精确结果或不可变引用后置 `completed`。复用前校验当前读取权限和摘要。结果丢失、损坏或已不可见时明确报错，禁止通过重做外部动作重建结果。
5. **恢复**。支持下游幂等时沿用原键查证或按已确认的幂等契约恢复。派发后结果未知且无可靠证明时转 `needs_review`，阻断关联任务自动续跑、换 ID 重试或模型重新规划同一动作。人工核对记录操作人、依据和结论。不得声称任意外部系统都能恰好执行一次。

**PTC 首版只允许串行、只读回调。** 父调用是编排容器，状态按子账本归并。禁止仅凭外层 `dispatched` 重跑脚本。

| 中断点 | 父子状态与下一步 |
|---|---|
| 第 n 次回调触发 `ask` | 子行待批，父行置 `suspended` 并销毁 VM。保留前 n−1 次已完成结果。批准后仅执行第 n 次冻结回调，父行以 `partial` 结束，将已授权的部分结果交还模型决定下一步。不得从头执行脚本。 |
| 审批被拒或过期 | 子行置 `denied` 或 `expired`。父行记录部分完成及原因，未启动的回调不再派发。 |
| 超限、取消或崩溃 | 撤销后续派发资格，核对在途子行。已确认无副作用的中断标记 `interrupted`，有未知副作用则父子进入 `needs_review`。已完成子行不丢弃。 |
| 正常结束 | 所有子行均已结算，父行保存最终汇总或受控引用，再置 `completed`。 |

### 4.5 PTC 运行时与宿主能力

Phase 1 采用 **Wasmtime 承载固定版本的 QuickJS Wasm 模块**。模型只提交短 JS 源码。构建时固定 Guest 构件、摘要及 ABI，随单二进制内嵌。禁止加载模型提供的 Wasm、原生模块或不可信预编译缓存。首版不并行维护原生 `rquickjs` 路径。

- **构建**。Windows 首发目标为 `x86_64-pc-windows-msvc`，锁定 Rust、MSVC、Wasmtime 特性、Guest 构建工具与版本。验证干净环境构建、打包启动及 Guest 导入表。仅提供受控宿主桥和必需的无权限运行时函数，禁止环境变量、文件系统、网络、进程与通用 WASI 能力。
- **调度**。每次调用使用独立的 Store 和实例，仅复用可信编译模块。由有界执行池承载，异步 Host Function 通过类型化 `HostCall` 交给 Kernel。等待宿主时让出 Tokio 工作线程，不跨等待持有数据库事务或需要回调重新获取的锁。禁止并行回调和递归 `run_code`。
- **预算**。Fuel 限制 Wasm 指令成本，独立时钟推进 Epoch 并设置墙钟期限。分别限制线性内存、表、实例数、栈、JS 输入、回调次数、宿主超时、累计返回字节和落盘量。Fuel 不计宿主 I/O，Store 限额不覆盖 Rust 分配。不能仅依赖 Tokio 超时或取消阻塞任务。
- **输出**。宿主只接收已注册只读工具的结构化调用。大结果由 daemon 在配额内写入隔离的 `library/` 并返回受控引用。挂起或终止后拒绝该执行实例的迟到调用。

### 4.6 文件与进程边界

Windows ACL 保护账户目录。同一用户下各条工作线还须通过 `SandboxPort` 限制能力。只开放受控枚举、读取、检索，以及由普通工具按授权原子写入交付物。PTC 不直接写文件。

以获准根目录和对象身份为依据，在实际操作的句柄上校验最终位置与目标版本。阻断越界重解析点、目录联接、无法核实归属的硬链接及校验后替换。不得按原路径重新打开已校验对象。数据库、凭据区、治理目录和其他工作线数据不因上层目录获批而开放。

无法可靠执行约束时返回 `ERR_SANDBOX_UNAVAILABLE`。任意 shell、进程启动、技能附件脚本和任意 MCP 执行在首版统一关闭。Phase 2 的 Docker 环境不可用时仍拒绝执行。

---

## 5. 记忆与自进化平面（Plane 3）

### 5.1 CompositeMemoryProvider 与四个方法

`agent-kernel` 通过 `MemoryPort` 访问个人记忆。隐私路由同时约束请求输入、召回条目和返回结果。即使在普通工作线，单条敏感记忆也受 §2.2 保护。

| 方法 | 责任 |
|---|---|
| `record_event` | 按事件 ID 幂等接收可信来源的反馈和会话事件，保留来源与版本。 |
| `build_turn_context` | 在同一读快照中生成授权画像、近期摘要、`contextHash` 和实际来源。 |
| `search_memory` | 按账户、工作线和用途检索，回查有效版本、授权及驻留后才返回片段。 |
| `manage` | 显式设置、查看历史、撤销、回滚、修改驻留及受限的后台结果提交。区分人类命令与自动任务。 |

Phase 1 两种驻留模式均使用 `LocalSqliteMemoryProvider`。Phase 3 仅为可同步数据挂接 `PlatformMemoryProvider` 与离线缓存。敏感查询内容不得发送到远程检索服务。

### 5.2 双模式进化与证据

| 模式 | 触发与模型选择 | 写入限制 |
|---|---|---|
| `hybrid`（默认） | 显式偏好即时处理。会话空闲或结束后做轻量复盘，在合规端点中优先选择低成本模型。 | 仅明确的人类设置可写 `explicit_default`。采用、赞踩先写证据，至少两次独立、一致的证据才可形成 `inferred_ref`。会话摘要单独保存。 |
| `deep_dialectic`（可切换） | 在 `hybrid` 基础上每 `dialectic_cadence` 轮执行有轮数、时间及 Token 上限的后台推演。 | 自动推演只写带来源的 `inferred_ref`，遵守同一证据、撤销和作用域规则，不得改写或压过 `explicit_default`。 |

按事件 ID 去重，同一交付物版本上的重复点击不累计为独立证据。反馈确认前先持久化 `feedback_events` 和待处理事件。下一轮使用已提交画像，首次赞踩只增加证据。复盘或推演根据冻结的输入版本生成请求，由 Kernel 调用模型，Memory 校验结果后才应用。

### 5.3 偏好快照、回滚与撤销

`memories` 按账户、作用域、槽位和稳定 `memory_id` 组织版本。内容版本追加保存，记录 `revision`、`profile_revision`、前序版本、来源、规则等级、状态与证据。作用域的画像修订在同一写事务内递增，每一记忆只有一个当前头。单值槽位按显式优先选出有效值，多值槽位按稳定条目标识叠加。

- **快照**按画像修订取各条目当时的最后版本。回滚在一个事务中追加恢复版本，对目标快照之后才出现的条目追加撤销记录。操作不改变技能、审批或驻留上限。
- **撤销**保存作用域、槽位与规范值对应的抑制记录。自动任务不得复活被撤销结论，只有明确的人类操作能解除抑制。
- **迟到写入**用来源版本、当前头及隐私修订做条件更新。快照过期、证据撤回或规则冲突时丢弃结果或重新计算。变更时更新 `contextHash` 与 FTS，失效受影响的摘要和压缩缓存，避免旧结论重新进入上下文。

### 5.4 技能发布与版本归档

`SkillProvider` 管理兼容 `agentskills.io` 的 Markdown 技能包，与记忆只通过采用或成功事件联动。`skills` 每个 `(owner_id, space_id, slug, version)` 一行。版本号不复用，同一技能只能有一个活动版本。

1. `draft → frozen`。生成草案并冻结全包文件清单和内容摘要，包括附件。草案不可直接供模型加载。
2. `frozen → approved`。用户批准指定包摘要、目标版本及预期旧活动头。内容或旧头变化必须重新审批。
3. `approved → publishing`。在同一事务消费批准并保存发布意图，记录 `publish_id`、`approval_id`、`package_hash`、旧头和 `archive_ref`。提交后才准备只读归档并验证摘要。
4. `publishing → active`。确认归档、权限和预期旧头后，在同一事务把旧头置 `archived`、新头置 `active`，更新 `skill_fts` 与通知。随后刷新 `active/` 工作副本。

归档保存批准过的内容，数据库确定当前生效版本。读取时校验归档和活动头。重启先按发布意图恢复，再对账工作副本。摘要不符、旧头冲突或归档损坏时阻断加载并保留核对记录。外部改动只能提出新草案。回滚技能也需重新确认目标版本，不影响偏好历史。

---

## 6. 跨 Agent 协同总线（Plane 4）

### 6.1 寻址、六类事件与 Mods

Agent 标识见 §3.1。另预留 `platform::agent:<id>`。资源采用 `resource:deliverable/<id>`、`resource:file/<ref>`、`resource:tool/<name>`。解析引用时检查账户、来源线、任务授权、动作、版本及有效期，持有 URI 本身不产生权限。

六类协同事件为派单 `task.assign`、进展 `task.progress`、产物 `task.artifact`、咨询 `task.consult / task.reply`、审批 `approval.request / approval.decision`、终态 `task.complete / task.failed`。`EventEnvelope` 包含协议版本、`event_id`、`trace_id`、`task_id`、发送方、接收方、任务修订、`DataScope` 及类型化载荷。追踪 ID 不作为幂等键。

```mermaid
flowchart TD
    E["EventEnvelope"] --> A["AuthAndPolicyMod · 授权与来源"]
    A -->|拒绝| N["拒绝结果与本地审计"]
    A -->|允许| R["AuditJournalMod · 认领与审计计划"]
    R --> W["WorkspaceMod · 任务与交付绑定"]
    W --> C["短事务 · 状态、审计、待投记录"]
    C --> T["提交后唤醒 Transport"]
    T --> D["接收端复核与幂等应用"]
```

三个阶段由 Kernel 按固定顺序执行，普通插件不能移除、跳过或修改安全决策。拒绝分支只记录必要审计、拒绝结果及授权通知。Phase 1 的 `WorkspaceMod` 仅维护必要关联，不新增共享看板服务。

### 6.2 协同等级与授权

| 等级 | 范围 | 启用阶段 |
|---|---|---|
| Level 1 · `InProcessBus` | 本机 Chief、Space、Sub-Executor 和单跳只读咨询，使用有界 Tokio 通道唤醒。 | Phase 1 |
| Level 2 · `LocalBridgeTransport` | 经授权桥接本机 Codex、Claude Code 等外部 Agent。 | Phase 2 |
| Level 3 · `PlatformRelayTransport` | 经底座发现、跨人及跨端协作。 | Phase 3 |

**单跳咨询**由 daemon 创建任务，绑定 `root_task_id`、调用线、目标线、用途、允许返回的字段、工具上限、`read_only=true`、`hop_remaining=0`、驻留和期限。目标方只在本线获准范围内取数，再与咨询授权取交集。不得合并双方目录权限。结果经过目标方返回授权和接收方读取检查，超时终止后续派发。

咨询上下文禁止写入业务资源、二次咨询、再派单、建立新执行根或借 PTC 与 `tool_search` 恢复被裁掉的权限。守护进程仍可记录必要账本及审计。

**外部 Agent 默认禁读敏感数据**。Level 2 和 Level 3 均禁止传递 `local_only` 工作线上下文、摘要、目录或库权限。唯一例外是人类知情确认一次指定文件的只读交付，绑定任务、接收方、不可变文件版本及摘要、有效期和一次性消费记录。交付前复核目标及策略，确认接收端可强制只读、禁止转发和模型推理。无法验证时拒绝。仅交付该文件，禁止随附工作线上下文。该授权不改变原始驻留等级，也不授权模型推理、审计外发或后续同步。

### 6.3 可靠投递与消费

- 任务及审批状态、交付索引、本地审计、相关 `event_outbox` 记录在同一 SQLite 事务提交。派单的发送意图与工具账本关联。首次接收创建任务，后续更新按预期任务修订条件写入。
- 每个 `(event_id, destination, audience)` 只有一条投递记录，分别保存合规载荷、状态、重试和保留规则。本地消费标记与业务变更同事务提交。出现重复时复用已提交结果，不能因已写审计就认为业务处理完成。
- Tokio 通道只负责唤醒。启动和定期扫描补投未完成项。外部接收端若支持幂等则按稳定 ID 去重，网络 ACK 丢失不得触发业务工具重做。
- 发送前验证当前账户、授权、驻留及目标。失败采用有上限的退避，超限转待处理并告警。队列满时施加背压。无法持久化必要记录时拒绝新副作用。平台审计确认不得删除 UI 回放或本地消费记录。

---

## 7. 本地持久化、进程通信与崩溃恢复

### 7.1 SQLite 模型（15 张普通表 + 2 张 FTS5）

`agent_local.db` 使用 `rusqlite` 的 bundled SQLite。启用 WAL，写连接使用 `synchronous=FULL`。每个连接在事务外设置并回读 `foreign_keys=ON`。普通表采用 `STRICT`，主键显式非空，复合关系按业务要求检查列同时为空或同时非空。账户与空间参与跨表归属校验。迁移后校验外键与关键唯一约束。

| 归属 | 普通表 | 关键状态与权威来源 |
|---|---|---|
| 工作线与会话（4） | `spaces`、`sessions`、`messages`、`context_compactions` | 生效配置修订、权限上限、流的回放水位、消息及冻结调用计划、带来源的压缩快照。 |
| 任务与执行（3） | `tasks`、`tool_journal`、`deliverables` | 跨线任务树、根与子调用、不可变结果引用、交付版本及 SHA-256。 |
| 个人记忆（4） | `feedback_events`、`evidence_candidates`、`memories`、`session_summaries` | 去重反馈、独立证据、偏好版本与抑制记录、工作线摘要。 |
| 技能与治理（4） | `skills`、`approvals`、`audit_logs`、`event_outbox` | 技能版本及发布意图、一次性批准、只追加本地审计、按目的地独立投递与回放。 |

`memories_fts`、`skill_fts` 为两张 CJK 2-gram 与 1-gram FTS5 虚表，统计不含 SQLite 内部影子表。只索引当前可检索版本，随权威数据事务更新或从权威源重建。检索按账户和工作线约束，返回标题、命中片段及计数前复核权限。索引失效时禁止使用旧投影。

**两张跨模块表的最低契约**

- `tasks` 保存 `task_id`、`root_task_id`、`parent_task_id`、账户、空间、会话、任务授权、状态、`revision`、`result_ref`。状态涵盖排队、执行、待批、受阻、待核对、完成、失败和取消。会话关闭不等于任务结束。任务树聚合保留各子任务的独立结果与驻留。
- `event_outbox` 保存 §6.3 的投递身份、`DataScope`、受限载荷或引用、状态、尝试次数、下次重试时间、确认时间及必要的流序号。审计发送状态独立于只追加的 `audit_logs`。SSE 按回放窗口清理，其他目的地按确认和幂等保留期清理。不得丢弃仍需恢复的记录。

**Phase 3 同步兼容性**。未来可同步实体从首版使用稳定 `entity_id`、`revision`、`base_revision`、`operation_id`、`origin_device_id`、`deleted_at` 墓碑与 `privacy_mode`。现有稳定主键可充当实体 ID。修订标识能区分不同设备并发产生的版本。保留共同基线与冲突分支，不使用本机时钟决定胜负。

接入时再增加按账户和数据流分区的同步游标。接收操作去重、落库与推进游标同事务完成。显式规则优先，显式并发冲突交由用户裁决，撤销和删除不得被旧副本自动复活。敏感记录及其派生物排除在同步集合外。同步游标不复用本机 SSE 序号。

### 7.2 本地目录与数据归属

```text
<workspace_data>/
├── agent_local.db                     # 持久状态及可重建索引
├── spaces/                            # 模板与待导入清单
├── skills/
│   ├── drafts/<space>/<slug>/         # 待批准草案
│   ├── active/<space>/<slug>/         # 可恢复的活动副本
│   └── archive/<space>/<slug>/v<N>/   # 已校验的不可变版本
├── library/                           # 按账户、空间与版本隔离的产物及溢出文件
└── vault/                             # Windows DPAPI CurrentUser 保护的登录凭据
```

数据根按本机用户及底座账户隔离，内容路径使用受控标识。凭据区不保存本地 RPC 明文 Token。文件和数据库不能跨介质原子提交，涉及文件的变更先记录意图、准备并校验内容，再提交可见指针。中断时按意图对账，不能把目录中新增的文件直接视为已批准产物。

### 7.3 启动与恢复（Step 0 至 Step 5）

```mermaid
flowchart TD
    S0["0 · 按用户与数据根身份争取排他锁"] --> O{"持有锁"}
    O -->|否| Attach["仅附着既有实例或报告启动中"]
    O -->|是| S1["1 · 开库、迁移、约束和凭据检查"]
    S1 --> S2["2 · 恢复任务、父子账本、待批与待投记录"]
    S2 --> S3["3 · 保全证据，回收孤儿执行环境"]
    S3 --> S4["4 · 恢复发布意图，对账归档、交付物与 FTS"]
    S4 --> S5["5 · 启动总线、队列与 RPC，发布就绪状态"]
```

- **Step 0**。daemon 按 OS 用户及规范化数据根的真实文件身份持有全生命周期排他锁，防止别名路径产生双实例。未获锁者不得开库迁移、调度或清理。既有实例未就绪时有界等待并重试附着，不得绕过锁。Electron 单实例限制只改善启动体验。
- **Step 1–2**。校验凭据归属，登录失效时暂停平台请求。按子行先于父行的顺序处理 §4.4 的各个断点。校验待批期限与权限，恢复可证明安全的待办。未知副作用进入人工核对。恢复扫描本身不触发新的外部动作。
- **Step 3–4**。先保留在途证据、不可变结果及必要归档，再清理可确认无主的资源。发布恢复遵守 §5.4。关键约束或权限无法验证时停止相关能力，不得开放未通过校验的执行入口。
- **Step 5**。恢复完成后才开放服务、恢复合规异步工作并通知 UI。关闭窗口只销毁界面，Electron 主进程持有托盘。退出桌面端移除托盘，daemon 独立存活。显式停止 daemon 时停止新派发、结算在途动作并释放锁。

### 7.4 随机端口、身份与 Electron 隔离

1. 唯一 daemon 绑定 `127.0.0.1:0` 并持有监听套接字。每次启动生成新的 `instance_epoch` 和高熵本地认证材料。通过限定登录会话 ACL、拒绝远端且双向验证对端进程身份的命名管道，把就绪端口、协议版本、实例代次和短期凭据交给获准主进程。仅凭同一用户身份或端口号不签发凭据。
2. Electron 主进程代理 RPC 与 SSE，通过认证头携带本地凭据。daemon 校验实例、令牌、来源和请求权限。拒绝浏览器跨源访问。令牌不进入 URL、命令行、发现文件、日志、渲染进程或网页存储。底座登录 Token 与本地连接凭据分开，前者由 daemon 管理。换代、过期或认证失败时重新握手。
3. 渲染器启用 `contextIsolation=true`、`sandbox=true`、`nodeIntegration=false`，限制导航、窗口和内容来源。preload 仅暴露逐项业务方法。主进程验证发送窗口、主 Frame、来源及参数，禁止通用 RPC、任意文件访问和通用批准接口。对不可信交付物做隔离预览。
4. 高危审批由主进程根据审批 ID 向 daemon 读取冻结详情，在可信原生界面确认目标、范围及摘要。确认绑定本次挑战及期限，daemon 再按 §4.4 消费。渲染器发起请求不能证明用户批准。账户切换时终止旧订阅，冻结旧账户待发任务并清空界面缓存。

### 7.5 SSE 断线续传与一致性快照

恢复目标为已提交的任务、消息、审批、交付物及其权限状态。流式 Token 可合并或丢弃，最终答复以持久化消息为准。

- 每条授权流绑定账户、工作线和权限修订。`spaces` 或 `sessions` 持久化 `head_seq` 与 `trimmed_through`。业务事务内递增序号、保存状态和对应 UI 事件。裁窗与推进已裁水位同事务，不能通过剩余事件的最大值推断水位。
- 主进程按流持有 `Last-Event-ID`，包含实例代次、流标识和已应用序号。Chief 聚合使用分流游标，禁止把不同空间的序号直接比较。游标仅在状态成功应用后推进。
- 同代次、同授权流且 `trimmed_through ≤ cursor ≤ head_seq` 时顺序补发后续事件。主进程去重并检测缺口。回放和实时发送都要按当前权限过滤。
- 窗口无旧状态、游标越窗、实例换代、权限变化或发现缺口时，清理失效投影，在同一读事务取得授权快照与水位 `H`。先应用快照，再从持久记录追赶 `seq > H`，连续后转实时订阅。追赶期间再次越窗则重新获取快照。

---

## 8. 工程目录与分阶段路线

### 8.1 十个 crate 与编译期依赖

```text
agent-os/
├── crates/
│   ├── agent-proto/      # 标识、DataScope、事件、RPC DTO、协议版本、错误码
│   ├── agent-storage/    # SQLite、事务、迁移、FTS5、DPAPI
│   ├── agent-policy/     # 五层权限、驻留决策和受限授权
│   ├── agent-bus/        # Transport、EventMod、InProcessBus
│   ├── agent-ptc/        # Wasmtime、QuickJS Guest、HostCall、执行预算
│   ├── agent-sandbox/    # 受控文件操作与进程能力
│   ├── agent-memory/     # MemoryPort、证据、版本、推演请求及条件写入
│   ├── agent-skills/     # SkillProvider、包冻结、发布意图与归档
│   ├── agent-kernel/     # Turn、ModelPort、上下文、工具编排与事务协调
│   └── agent-daemon/     # 装配、Gateway 与本机适配器、队列、恢复、RPC/SSE
└── apps/desktop/
    ├── electron/         # 主进程、preload、托盘、启动或附着 daemon
    └── web/              # React、生成的 TypeScript 类型与授权视图
```

下图实线方向为**被依赖方 → 使用方**，例如 `Memory --> Kernel` 表示 Kernel 的 Cargo 清单引用 Memory。虚线仅表示类型生成或进程通信。实际直接依赖须在各自 `Cargo.toml` 中声明。

```mermaid
flowchart LR
    Proto["agent-proto"]
    Storage["agent-storage"]
    Policy["agent-policy"]
    Bus["agent-bus"]
    PTC["agent-ptc"]
    Sandbox["agent-sandbox"]
    Memory["agent-memory"]
    Skills["agent-skills"]
    Kernel["agent-kernel"]
    Daemon["agent-daemon"]
    Desktop["apps/desktop"]
    Proto --> Storage
    Proto --> Policy
    Proto --> Bus
    Proto --> PTC
    Proto --> Sandbox
    Proto --> Memory
    Proto --> Skills
    Proto --> Kernel
    Proto --> Daemon
    Storage --> Memory
    Storage --> Skills
    Storage --> Kernel
    Storage --> Daemon
    Policy --> Sandbox
    Policy --> Kernel
    Policy --> Daemon
    Bus --> Kernel
    Bus --> Daemon
    PTC --> Kernel
    PTC --> Daemon
    Sandbox --> Kernel
    Sandbox --> Daemon
    Memory --> Kernel
    Memory --> Daemon
    Skills --> Kernel
    Skills --> Daemon
    Kernel --> Daemon
    Proto -.-> Desktop
    Daemon -.-> Desktop
```

- **模型调用**。Memory 和 Skills 生成结构化任务请求，Kernel 经 `ModelPort` 推理后交回对应模块验证。后台工作使用同一编排路径，禁止下层回引 Kernel 或自行连底座。
- **工具回调**。PTC 定义 `HostCall`，Kernel 实现受控桥。VM 不依赖 ToolEngine、策略库或账本实现。Sandbox 校验受限授权和实际文件对象，不能扩大授权。
- **总线与事务**。Bus 定义管线接口与传输。Kernel 实现 §6.1 的强制阶段并协调同一工作单元，Policy 只返回决策，Storage 提供原子持久化。Bus、Policy 不各自写审计，接收方通过命令进入 Kernel。
- **装配**。daemon 注入适配器，负责调用顺序及生命周期。协议生成和运行时 RPC 不构成 Rust 反向依赖。CI 用 Cargo 实际依赖图检查禁止边，分别验证 Windows 目标与功能组合。

### 8.2 三阶段演进路线

| 阶段 | 交付范围 | 退出条件 |
|---|---|---|
| Phase 1 · 最小闭环 | 三个桌面入口、常驻 daemon、Gateway 与登录审计、受控本机推理适配口、缓存与压缩、`tool_search`、只读 PTC、双模式本地记忆、三区技能、Level 1 总线与单跳咨询。 | §8.3 主流程和故障场景均有可重复证据。 |
| Phase 2 · 隔离执行与本机协作 | 无网 Docker 技能脚本、Level 2 桥接、HeartBeat 与 Cron、企微审批、受控 MCP、Skills Registry 与企业知识检索。 | Docker 缺失时拒绝执行，外部 Agent 默认禁读敏感内容，跨端审批满足同等绑定与一次性消费要求。 |
| Phase 3 · 个人记忆服务与组织协作 | 个人记忆和工作线漫游、Agent Registry、Level 3 跨端协同，按需扩展远程控制及 Computer Use。 | 同步冲突、撤销、驻留变更及跨人权限测试通过。桌面接管另验独占租约和 `<100ms` 急停。 |

### 8.3 Phase 1 验收场景

主流程须在 Windows 干净构建后完成。使用可观测的测试端点验证每次实际发送，使用受控工具替身注入中断。不得为测试未知副作用而解锁 PTC 写权限。

| 编号 | 场景 | 通过条件 |
|---|---|---|
| M01 | Chief 一次发起财务与研发两线任务 | 有合规本机模型时，两线并行完成且产物进入各自授权的 `/library` 视图。 |
| M02 | 一次 `run_code` 遍历筛选多个文件 | 只回有界汇总或受控引用，越权工具和越界路径被拒绝。 |
| M03 | 设置偏好、采用、赞踩与切换进化模式 | 显式设置下一轮生效。首次隐式反馈只记证据，达到独立证据门槛后形成可撤销参考，两个模式均不覆盖显式规则。 |
| M04 | `/learn` 提炼草案并批准 | 已批准版本可检索和加载，归档摘要一致，技能脚本仍拒绝执行。 |
| M05 | 关闭窗口后继续执行并重新打开 | daemon 独立推进，任务状态、结论与需处理审批可恢复。 |
| A01 | 混合敏感输入、Chief 汇总、再次对话及采用交付物 | 自第一次请求起，Gateway、审计和研发上下文均无财务内容、路径、标题或派生摘要。 |
| A02 | 普通线召回敏感记忆，切换模型或后台复盘 | 整次敏感推理走本机，无合规模型时明确受阻。独立普通任务仍可执行。 |
| A03 | 断网、普通线切换为 `local_only`、审计恢复重试 | 待发项被重新检查，敏感数据没有外发。平台确认不影响 UI 回放。 |
| A04 | 第三次宿主回调触发审批，重复确认并重启 | 前两次不重做，第三次最多消费一次批准，父调用报告部分结果，不重跑脚本。 |
| A05 | 模拟外部工具已成功、本地结果未提交即强杀 | 重启无可靠证明时置 `needs_review`，换调用 ID 或自动重规划不能重复执行。 |
| A06 | 待批期间替换文件、收紧策略或伪造批准主体 | 旧批准失效，未获可信确认不得派发，渲染器拿不到 Token。 |
| A07 | 两个 daemon 同时启动，使用同一目录的不同路径 | 仅一方执行迁移、恢复与调度。另一方可信附着或报告等待，换代后旧凭据失效。 |
| A08 | 断线、重复事件、回放越窗及快照期间继续写入 | 去重无遗漏，按快照水位追赶，权限收紧后旧视图被移除。 |
| A09 | 撤销后推演结果迟到，技能发布各阶段强杀 | 旧推演不复活，回滚不影响技能，发布恢复后只有一个有效头且内容与 FTS 一致。 |
| A10 | PTC 死循环、内存增长、宿主超时或输出超限 | 触发对应预算，停止新回调，保留已完成记录，daemon 仍可处理其他任务。 |
| A11 | 咨询时经工具发现、PTC、资源引用尝试再派单或写入 | 各入口均拒绝，任务不能越过单跳或扩张可见目录。 |
| A12 | 待投事务提交后、通道唤醒前强杀 | 重启补投，重复消息只应用一次，审计记录不掩盖未完成的业务动作。 |

### 8.4 效率观测

`request_traces` 是受 §2.3 约束的 `tracing` 事件，按需在本地聚合，不增加业务表。观测 Token 缓存命中率、压缩比、PTC 减少的模型往返，后台完成率、人工打断次数、一次采纳率，以及技能沉淀和跨会话复用。敏感事件不得通过指标标签、异常详情或追踪导出绕过驻留规则。

---

## 9. 参考文档索引

- [原始业务需求总纲](../../v2/Design_v2.txt) 与 [七大协作场景时序图](../../角色时序图/角色时序图.html) 用于追溯业务场景。
- [主规格文件 v20](../../桌面Agent最小设计/主规格文件.md)、[旧版单机架构](../../v1/architecture.md) 和 [旧版 API 拆分](../../v2/minimal-api-breakdown.md) 仅作历史参考。权限、驻留、执行、表结构、阶段划分和验收以本文为准。
- PTC 的资源预算依据 [Wasmtime 执行配置](https://docs.rs/wasmtime/latest/wasmtime/struct.Config.html)、[资源限制](https://docs.rs/wasmtime/latest/wasmtime/trait.ResourceLimiter.html) 与 [Tokio 超时语义](https://docs.rs/tokio/latest/tokio/time/fn.timeout.html)。
- 本机进程边界参考 [Electron 安全指南](https://www.electronjs.org/docs/latest/tutorial/security)、[Windows 命名管道权限](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights) 与 [Windows 文件链接](https://learn.microsoft.com/en-us/windows/win32/fileio/hard-links-and-junctions)。
- 数据库与事件恢复参考 [SQLite WAL](https://sqlite.org/wal.html)、[外键约束](https://sqlite.org/foreignkeys.html)、[FTS5](https://sqlite.org/fts5.html) 与 [SSE 规范](https://html.spec.whatwg.org/multipage/server-sent-events.html)。
