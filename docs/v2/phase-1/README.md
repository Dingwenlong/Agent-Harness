# Phase 1 精确契约设计

**当前设计**　面向[架构 v2.2](../architecture-v2.2.md)，个人独立使用和可选企业接入共享同一套任务、工具与学习契约。[v2.1 冻结蓝图](../architecture-v2.md)与[初版契约快照](https://github.com/Dingwenlong/Agent-Harness/tree/9becf2431e39abe4a84c945f131b9d5c97c4650e/docs/v2/phase-1)可分别查阅。

**先选工作区，再确认模型和用量来源。** 个人区在本机建立稳定身份。MVP 提供 ChatGPT 套餐授权、OpenAI 和 Google Gemini API Key、兼容接口、受控本机推理及稍后配置。服务商、认证方式和计费来源分别绑定。套餐受限时不自动切换到付费 API。企业登录不影响个人资产，`local_only` 始终禁止远程推理。

## 先看一条任务如何结束

用户要求汇总 40 份报表。Space 冻结输入清单，Sub-Executor 返回 38 份成功回执和 2 份加密失败回执。报告已经生成，检查器将执行状态记录为 `completed`，验收结论记录为 `partial`。Chief 只展示授权范围内的进度和缺口。用户可以补齐输入，或明确修改范围后重新验收。输入缺失不会给技能记负分。

| 阶段 | 决策与责任人 | 对应契约 |
|---|---|---|
| 理解目标 | Chief 提出任务，Space 明确领域口径。Harness 固定 `TaskAcceptance` 和允许的来源。 | [任务验收与角色](task.md) |
| 执行 | Kernel 逐次授权、认领、结算，独立保存 `ExecutionEvidence`。 | [执行、审批与进程通信](execution.md) |
| 评估 | Kernel 内的 Validator 校验事实，主观条件由用户裁决。写入独立的 `OutcomeEvaluation`。 | [验证与归并](task.md) |
| 复用 | 沿证据归因、去重、撤回和重算。反复纠正只提出修改建议，发布需另行批准。 | [经验治理](learning.md) |

三个新增对象直接归属于任务。Validator 是 Kernel 内部逻辑，Chief 不参与逐步业务验证。保留三层角色、十个 crate、15 张普通表与 2 张 FTS5。首版沿用 `tasks`、`feedback_events`、`evidence_candidates`、`audit_logs` 和既有版本表，无需额外服务。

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

下列检查可以在本目录独立运行。身份检查复用本目录的模型路由夹具，存储检查使用内存或临时 SQLite 文件。Rust 命令将元数据写到操作系统临时目录。不要把建表脚本直接用于已有工作区。

```powershell
python -B check_identity.py
python -B check_tasks.py
python -B check_storage.py
python -B check_gateway.py
python -B check_provider_auth.py
rustc --edition=2021 --crate-type=lib --emit=metadata -Dwarnings contracts.rs --out-dir ([System.IO.Path]::GetTempPath())
```

| 检查 | 已定义的验证范围 | 仍需实现后验证 |
|---|---|---|
| [身份状态](check_identity.py) | 无账号首启、身份稳定性、企业绑定、凭据及代次变化 | 原生凭据窗口、OS 保护、真实 SSO 和撤权 |
| [任务与经验](check_tasks.py) | 40 份覆盖率、证据绑定与防重复、验收优先级、降权及恢复、文件 WAL 重开与过期写入 | 真实检查器、主观验收并发、跨线安全投影与纠错交互 |
| [存储](check_storage.py) | 15+2 初始化、父子账本、批准消费、发布版本、FTS5、审计与回放隔离 | 强杀恢复、文件系统原子切换及 Windows 实际权限 |
| [模型替身](check_gateway.py) | 七种组合、计费切换、缓存与重试、响应流和审计投影 | 真实模型端点、企业登录与治理回执 |
| [服务商授权](check_provider_auth.py) | 回调绑定、授权范围、凭据轮换、套餐与 Gemini 请求投影 | 本应用接入资格、系统浏览器、真实签名验证、账户撤权及两家用量账单 |
| Rust 类型检查 | 仅检查单文件参考签名、数据类型和归并函数能通过编译器类型检查 | 十个 crate 的实际装配、序列化生成、异步运行与端到端验收 |

v2.2 §8.3 的 M01–M05、A01–A12、I01–I07 和 B01–B07 为产品验收场景。个人独立运行与企业接入分别记录验收证据。离线契约用例不能替代真实运行。首轮预算和学习阈值均为可调整的验证参数，尚未通过生产数据校准。
