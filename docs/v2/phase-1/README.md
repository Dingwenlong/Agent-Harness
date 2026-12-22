# Phase 1 精确契约设计
**[V0.1 Beta 现行总稿](../../v0.1/architecture-v0.1.md)**　当前实现范围先看 [AD31](../../v0.1/architecture-decisions.md#ad31-统一运行时与学习边界) 和[实施矩阵](../../v0.1/implementation-matrix.md#当前运行时)。下列版本记录保留当时范围。现行凭据、编排、任务库与本机学习分别见[端口](ports.md)、[执行](execution.md)、[存储](storage.md)和[学习](learning.md)。旧版 DDL 和模型包不用于当前桌面启动。
**[Phase 2 设计已封存](../phase-2/BASELINE.md)**　[v2.8 工程执行与隔离验证](../../archive/v2/architecture-v2.8.md)沿用 Phase 1 的权限、工具账本与验收规则。参见[执行契约](../phase-2/project-execution.md)、[安全评审](../phase-2/security-review.md)和[验收 E01–E33](../phase-2/acceptance.md)。本次未改变 Phase 1 运行协议。

**v2.7 设计增量**　[轻量运行时与插件化能力架构](../../archive/v2/architecture-v2.7.md)按需加载扩展，保留统一权限、状态与验收。[插件契约草案](plugins.md)说明清单、能力发现、资源控制、迁移及生态兼容。参见 [P01–P20](../../archive/v2/architecture-v2.7.md#811-插件建设顺序与验收)与[性能验证](../../archive/v2/architecture-v2.7.md#812-轻量发行与性能验证)。[v2.7.0 桌面预览](../../archive/v2/phase-1/plugin-preview.md)已实现首个静态插件、本地管道命令、来源记录与增量进度。[v2.7.1](../../archive/v2/phase-1/plugin-preview-271.md)新增受限 Wasm 海报排版、启停状态迁移、模型包校验与进程回收。[v2.7.2](../../archive/v2/phase-1/plugin-preview-272.md)新增个人技能库、按画布授权的版本选择及本机文件夹连接。完整插件生命周期仍为设计目标。

**v2.6 设计增量**　[知识驱动的任务执行与验收](../../archive/v2/architecture-v2.6.md)沿用 v2.5 定版的 Work 与 Coding 双模式。[任务知识契约草案](task-knowledge.md)定义适用规则、任务知识快照、逐项证据和纠错边界。[K01–K20](../../archive/v2/architecture-v2.6.md#810-知识驱动的任务验收)是待实现的验收场景，当前 Rust、RPC、DDL 和桌面命令保持原有契约。

**产品蓝图**　[v2.5 Work 与 Coding](../../archive/v2/architecture-v2.5.md)在共享内核上引入两种任务模式。[任务模式契约](task-modes.md)说明预览与提交、模式冻结、依赖绑定及兼容迁移。Phase 1 对应 [D01–D12](../../archive/v2/architecture-v2.5.md#89-双模式建设顺序与验收)，D13–D15 依赖 Phase 2 的隔离执行。[桌面预览](desktop-modes.md)已在本地管道和 Studio 库实现任务预览、提交、逐项交付、前置引用和撤回。Coding 的[项目工作区](desktop-modes.md#项目工作区)支持只读目录索引、符号跳转和选定快照导入。带模型的预览包还可自动定位单行或从选定范围[生成多文件补丁](desktop-modes.md#多行和多文件)，支持独立审查、限次返工和人工验收。可选[函数隔离验证](desktop-modes.md#函数隔离验证)在内存中编译 JS/TS 快照，用 QuickJS WebAssembly 复验固定用例。仓库级构建与测试仍未开放。完整 RPC 和跨工作线编排仍待实现。

**v2.4 工作空间**　[个人智能工作空间](../../archive/v2/architecture-v2.4.md)沿用本目录的执行与验收基线。桌面原型的[知识原子](knowledge-atoms.md)和 Studio 库单独记录版本。完整的[持久状态](../../archive/v2/architecture-v2.4.md#76-工作空间的持久状态与恢复)与[场景 W01–W15](../../archive/v2/architecture-v2.4.md#86-工作空间建设顺序与验收)仍需逐项核验。

**契约基线**　面向[架构 v2.2](../../archive/v2/architecture-v2.2.md)，个人独立使用和可选企业接入共享同一套任务、工具与学习契约。[v2.1 冻结蓝图](../../archive/v2/architecture-v2.md)与[初版契约快照](https://github.com/Dingwenlong/Agent-Harness/tree/9becf2431e39abe4a84c945f131b9d5c97c4650e/docs/v2/phase-1)可分别查阅。

**v2.3 增量**　[多模型协同与迭代验收](../../archive/v2/architecture-v2.3.md#47-多模型协同与迭代验收)已有[可执行的 Rust 内核与离线测试](review-runtime.md)。本目录保留 v2.2 的基础契约，新增用途、循环和预算按 v2.3 增量执行。原始 DDL 与升级脚本按顺序使用。

**先选工作区，再确认模型和用量来源。** 个人区在本机建立稳定身份。MVP 提供 ChatGPT 套餐授权、OpenAI 和 Google Gemini API Key、兼容接口、受控本机推理及稍后配置。服务商、认证方式和计费来源分别绑定。套餐受限时不自动切换到付费 API。企业登录不影响个人资产，`local_only` 始终禁止远程推理。

## 先看一条任务如何结束

用户要求汇总 40 份报表。Space 冻结输入清单，Sub-Executor 返回 38 份成功回执和 2 份加密失败回执。报告已经生成，检查器将执行状态记录为 `completed`，验收结论记录为 `partial`。Chief 只展示授权范围内的进度和缺口。用户可以补齐输入，或明确修改范围后重新验收。输入缺失不会给技能记负分。

| 阶段 | 决策与责任人 | 对应契约 |
|---|---|---|
| 理解目标 | Chief 提出任务，Space 明确领域口径。Harness 固定 `TaskAcceptance` 和允许的来源。 | [任务验收与角色](task.md) |
| 执行 | Kernel 逐次授权、认领、结算，独立保存 `ExecutionEvidence`。 | [执行、审批与进程通信](execution.md) |
| 评估 | Kernel 内的 Validator 校验事实，主观条件由用户裁决。写入独立的 `OutcomeEvaluation`。 | [验证与归并](task.md) |
| 复用 | 沿证据归因、去重、撤回和重算。反复纠正只提出修改建议，发布需另行批准。 | [经验治理](learning.md) |

基础契约的验收、证据和结论直接归属于任务。Validator 是 Kernel 内部逻辑，Chief 不参与逐步业务验证。保留三层角色、十个 crate、15 张普通表与 2 张 FTS5。首版沿用 `tasks`、`feedback_events`、`evidence_candidates`、`audit_logs` 和既有版本表，无需额外服务。

## 实现入口

| 接口面 | 权威内容 | 交付文件 |
|---|---|---|
| 身份 | 首启、绑定、配置、凭据轮换、工作区切换及旧库处理 | [身份与凭据](identity.md) |
| Rust | 六个 Turn 核心端口、身份及路由接口、DTO、验收与回调 | [签名和类型](contracts.rs) · [端口约束](ports.md) |
| SQLite | 空库初始化、键和约束、任务修订、审批消费、FTS5、审计、SSE 水位 | [可执行 DDL](schema.sql) · [事务与恢复](storage.md) |
| 模型 | 个人套餐与 API 项目、受控本机、企业 Gateway、流式响应及审计 | [模型路由](gateway.md) · [离线向量](gateway-fixtures.json) |
| 授权与计费 | ChatGPT 授权、用量、撤销和工具适配，Google Gemini Key 直连 | [服务商协议](provider-auth.md) |
| 本机 | QuickJS Wasm Guest ABI、受控宿主桥、单实例、RPC、确认、回放和咨询 | [执行协议](execution.md) |

**落地顺序**。先在无企业配置的环境下完成个人首启、只读任务、验证和快照。接入个人模型、受控本机推理、PTC 和审批，再验证企业 SSO、模型与审计适配，最后验证切换、撤权和隔离。企业协议待确认时仍可推进个人产品。

## 验证与范围

下列检查可以在本目录独立运行。身份检查复用本目录的模型路由夹具，存储检查使用内存或临时 SQLite 文件。Cargo 从上级目录识别工作区，默认将产物写入仓库根目录的 `target/`。不要把建表脚本直接用于已有工作区。

```powershell
python -B check_identity.py
python -B check_tasks.py
python -B check_storage.py
python -B check_gateway.py
python -B check_provider_auth.py
cargo test --locked --workspace --all-targets
cargo run --locked -p agent-daemon -- review-demo
```

| 检查 | 已定义的验证范围 | 仍需实现后验证 |
|---|---|---|
| [身份状态](check_identity.py) | 无账号首启、身份稳定性、企业绑定、凭据及代次变化 | 原生凭据窗口、OS 保护、真实 SSO 和撤权 |
| [任务与经验](check_tasks.py) | 40 份覆盖率、证据绑定与防重复、验收优先级、降权及恢复、文件 WAL 重开与过期写入 | 真实检查器、主观验收并发、跨线安全投影与纠错交互 |
| [存储](check_storage.py) | 15+2 初始化、父子账本、批准消费、发布版本、FTS5、审计与回放隔离 | 强杀恢复、文件系统原子切换及 Windows 实际权限 |
| [模型替身](check_gateway.py) | 七种组合、计费切换、缓存与重试、响应流和审计投影 | 真实模型端点、企业登录与治理回执 |
| [服务商授权](check_provider_auth.py) | 回调绑定、授权范围、凭据轮换、套餐与 Gemini 请求投影 | 本应用接入资格、系统浏览器、真实签名验证、账户撤权及两家用量账单 |
| [Rust 运行时](review-runtime.md) | 编译参考签名、四个 crate 和 R01–R10 对应的离线场景，覆盖并发预留、重启、审查、返工、预算续办及人工裁决 | 真实模型、产品授权、桌面 UI 和常驻服务的端到端验收 |

v2.2 §8.3 的 M01–M05、A01–A12、I01–I07 和 B01–B07 为产品验收场景。个人独立运行与企业接入分别记录验收证据。离线契约用例不能替代真实运行。首轮预算和学习阈值均为可调整的验证参数，尚未通过生产数据校准。
