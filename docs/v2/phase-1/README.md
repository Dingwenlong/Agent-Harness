# Phase 1 精确契约设计

**基线**　[桌面 Agent 架构 v2.1](../architecture-v2.md) 已于 2026-12-12 冻结。本文目录是 Phase 1 的第一版契约草案。变更实现细节可修订本目录，涉及角色、驻留、权限、执行恢复或表数量的架构变化须另行版本化。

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
| Rust | 六个核心 Port、DTO 形状、验收归并、回调与依赖方向 | [签名和类型](contracts.rs) · [端口约束](ports.md) |
| SQLite | 空库初始化、键和约束、任务修订、审批消费、FTS5、审计、SSE 水位 | [可执行 DDL](schema.sql) · [事务与恢复](storage.md) |
| 底座 | 模型路由、流式响应、工具批次、错误、登录态及异步审计 | [Gateway 适配](gateway.md) · [离线向量](gateway-fixtures.json) |
| 本机 | QuickJS Wasm Guest ABI、受控宿主桥、单实例、RPC、确认、回放和咨询 | [执行协议](execution.md) |

**落地顺序**。先实现一个只读任务，从 `task.submit` 贯通冻结条件、工具回执、验证、结果卡片和重连快照。然后接入模型流、PTC 与审批。最后开启多线并发和经验更新。每一步都先完成当前数据来源的驻留校验。

## 验证与范围

下列检查可以在本目录独立运行。存储检查使用内存或临时 SQLite 文件，Gateway 用例只读取同目录夹具。Rust 命令将元数据写到操作系统临时目录。不要把建表脚本直接用于已有工作区。

```powershell
python -B check_tasks.py
python -B check_storage.py
python -B check_gateway.py
rustc --edition=2021 --crate-type=lib --emit=metadata -Dwarnings contracts.rs --out-dir ([System.IO.Path]::GetTempPath())
```

| 检查 | 已定义的验证范围 | 仍需实现后验证 |
|---|---|---|
| [任务与经验](check_tasks.py) | 40 份覆盖率、证据绑定与防重复、验收优先级、降权及恢复、文件 WAL 重开与过期写入 | 真实检查器、主观验收并发、跨线安全投影与纠错交互 |
| [存储](check_storage.py) | 15+2 初始化、父子账本、批准消费、发布版本、FTS5、审计与回放隔离 | 强杀恢复、文件系统原子切换及 Windows 实际权限 |
| [模型替身](check_gateway.py) | 路由、合法及异常事件流、异步审计白名单 | 真实底座的认证、事件协议、取消、计费和审计确认 |
| Rust 类型检查 | 仅检查单文件参考签名、数据类型和归并函数能通过编译器类型检查 | 十个 crate 的实际装配、序列化生成、异步运行与端到端验收 |

蓝图 §8.3 的 M01–M05、A01–A12 仍为产品退出条件。离线契约用例不能替代真实运行。首轮预算和学习阈值均为可调整的验证参数，尚未通过生产数据校准。
