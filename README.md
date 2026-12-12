# Agent Harness

桌面 Agent 的架构蓝图与 Phase 1 契约设计。Electron、React 和 TypeScript 提供交互，常驻的 Rust `agent-daemon` 管理工作线、工具执行、记忆和恢复。

**[架构 v2.1（已冻结）](docs/v2/architecture-v2.md)** · **[Phase 1 契约与验证入口](docs/v2/phase-1/README.md)**

## 一项任务如何验收

用户要求汇总 40 份报表，其中 2 份加密。即使已经生成报告，系统仍应显示「已交付，覆盖 38/40」。执行状态为 `completed`，验收结论为 `partial`。用户可以补齐输入或确认调整范围。缺少解密权限不会降低技能评分。

| 关注点 | 设计与样本 |
|---|---|
| 谁拆解任务、谁核验证据、谁做主观裁决 | [任务验收与角色分工](docs/v2/phase-1/task.md) |
| 如何处理反复纠错、失效技能和闲置偏好 | [经验治理](docs/v2/phase-1/learning.md) |
| 工具如何授权，脚本中断后如何续办 | [执行与恢复协议](docs/v2/phase-1/execution.md) |
| 模型请求如何按来源选择推理端点 | [Gateway 适配](docs/v2/phase-1/gateway.md) |
| Rust 模块如何协作 | [Port 与 DTO](docs/v2/phase-1/ports.md) · [Rust 签名](docs/v2/phase-1/contracts.rs) |
| 如何存储任务、审批、记忆及待投事件 | [事务契约](docs/v2/phase-1/storage.md) · [SQLite DDL](docs/v2/phase-1/schema.sql) |

## 本地验证

在仓库根目录使用 Python 3 和支持 JSON、FTS5 的 SQLite 运行以下离线检查。

```shell
python -B docs/v2/phase-1/check_tasks.py
python -B docs/v2/phase-1/check_storage.py
python -B docs/v2/phase-1/check_gateway.py
```

当前交付包含设计、类型样本、建表脚本和契约测试。完整桌面运行时与真实平台联调仍待实现。

## 历史资料

[早期架构](docs/v1/architecture.md)、[主规格 v20](docs/桌面Agent最小设计/主规格文件.md)、[旧版 API 拆分](docs/v2/minimal-api-breakdown.md) 和[角色时序图](docs/角色时序图/)用于追溯设计背景。当前角色、运行时、数据模型和阶段范围以 v2.1 为准。
