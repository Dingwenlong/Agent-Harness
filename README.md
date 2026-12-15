# Agent Harness

桌面 Agent 的架构蓝图与 Phase 1 契约设计。个人区首次启动无需企业账号，可连接 ChatGPT 套餐、使用 OpenAI 或 Google Gemini API Key、接入兼容服务、选择本机模型或稍后配置。企业区使用独立的 SSO 和 Gateway。两者共用 Electron + React + TypeScript 客户端与 Rust `agent-daemon`，数据和凭据分别保存。

**[架构 v2.2 设计稿](docs/v2/architecture-v2.2.md)** · **[工作区身份与模型授权](docs/v2/phase-1/identity.md)** · **[Phase 1 契约与验证入口](docs/v2/phase-1/README.md)**

## 一项任务如何验收

用户要求汇总 40 份报表，其中 2 份加密。即使已经生成报告，系统仍应显示「已交付，覆盖 38/40」。执行状态为 `completed`，验收结论为 `partial`。用户可以补齐输入或确认调整范围。缺少解密权限不会降低技能评分。

| 关注点 | 设计与样本 |
|---|---|
| 谁拆解任务、谁核验证据、谁做主观裁决 | [任务验收与角色分工](docs/v2/phase-1/task.md) |
| 如何处理反复纠错、失效技能和闲置偏好 | [经验治理](docs/v2/phase-1/learning.md) |
| 工具如何授权，脚本中断后如何续办 | [执行与恢复协议](docs/v2/phase-1/execution.md) |
| 个人工作区如何使用 ChatGPT 套餐或 Gemini API Key | [模型授权、额度和计费](docs/v2/phase-1/provider-auth.md) |
| 模型提供方、认证方式与计费来源怎样组合 | [七种允许组合与路由规则](docs/v2/phase-1/gateway.md) |
| Rust 模块如何协作 | [Port 与 DTO](docs/v2/phase-1/ports.md) · [Rust 签名](docs/v2/phase-1/contracts.rs) |
| 如何存储任务、审批、记忆及待投事件 | [事务契约](docs/v2/phase-1/storage.md) · [SQLite DDL](docs/v2/phase-1/schema.sql) |

## 本地验证

在仓库根目录使用 Python 3 和支持 JSON、FTS5 的 SQLite 运行以下离线检查。

```shell
python -B docs/v2/phase-1/check_identity.py
python -B docs/v2/phase-1/check_tasks.py
python -B docs/v2/phase-1/check_storage.py
python -B docs/v2/phase-1/check_gateway.py
python -B docs/v2/phase-1/check_provider_auth.py
```

当前交付包含设计、类型样本、建表脚本和契约测试。完整桌面运行时与真实平台联调仍待实现。

## 版本与历史资料

[v2.1 冻结蓝图](docs/v2/architecture-v2.md) 保持原文。配套的[初版 Phase 1 契约](https://github.com/Dingwenlong/Agent-Harness/tree/9becf2431e39abe4a84c945f131b9d5c97c4650e/docs/v2/phase-1)可按提交查阅。当前契约面向 v2.2。

[早期架构](docs/v1/architecture.md)、[主规格 v20](docs/桌面Agent最小设计/主规格文件.md)、[旧版 API 拆分](docs/v2/minimal-api-breakdown.md) 和[角色时序图](docs/角色时序图/)用于追溯设计背景。
