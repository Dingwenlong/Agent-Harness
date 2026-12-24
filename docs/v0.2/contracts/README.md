# V0.2.0 共用契约

[当前架构](../architecture-v0.2.md) · [架构决策](../architecture-decisions.md) · [本版验收](../acceptance.md) · [能力与回归矩阵](../../regression/README.md)

本目录保留桌面运行、升级兼容和后续版本需要的约束。按主题查契约，按[实施记录](../README.md)和[桌面回归](../../regression/v0.2.md)核对已开放范围。原来的版本标识、表版本和验收编号用于追溯。离线测试、候选能力及历史验证各有自己的适用范围。

| 主题 | 本版边界 | 依据 |
| --- | --- | --- |
| 项目与会话 | 画布可选。每项任务独立执行、记录、验收。在线网页和真实 Fork 仍关闭 | [任务身份](task-space.md) · [任务模式](task-modes.md) · [会话面板](workspace-contracts.md) |
| 模型与身份 | 本机身份和模型账号分离。出站复核项目、会话、驻留、计费与授权。普通文本页内发送，不替代规划或工具批准 | [身份](identity.md) · [个人模型](personal-models.md) · [服务商授权](provider-auth.md) · [路由](gateway.md) · [交互](../../ui/v0.2/desktop-shell.md) |
| 执行与验收 | 保留权限拒绝优先、一次性审批、动作防重放和人工验收。派发与续订受控 | [角色与验收](task.md) · [执行与恢复](execution.md) · [独立复核](review-runtime.md) · [控制台](../agent-console-contract.md) |
| 数据与升级 | 当前任务库 CTSK 8。保留旧库查阅和未决动作结算。Rust 从存储模块加载同一份基础 SQL | [事务](storage.md) · [基础 SQL](../../../crates/agent-storage/migrations/001-base.sql) · [升级至 CTSK 8](../alpha.3b.md) · [兼容测试](legacy-tests.md) |
| 资料与学习 | 原件、摘录和已确认知识分开授权。强制规则放不下时阻断，个人偏好与技能可撤销 | [文件与知识](folders-and-knowledge.md) · [知识原子](knowledge-atoms.md) · [任务知识](task-knowledge.md) · [经验治理](learning.md) |
| 工具与隔离 | 项目授权、目录发现和工具执行分离。真实工程执行与原目录写回仍关闭 | [插件](plugins.md) · [扩展目录](../extension-directory-contract.md) · [小工具](../mini-tools-contract.md) · [工程执行边界](engineering.md) |
| 接口与回归 | 运行接口以对应 crate 的实现为准。签名示例和测试夹具仅用于检查 | [Port 与 DTO](ports.md) · [Rust 契约测试](../../../crates/agent-kernel/tests/phase1_contracts.rs) · [验收来源](../../regression/sources/base.md) |

## 离线检查

在仓库根目录执行 [README 的构建与验证步骤](../../../README.md#开发与验证)。基础存储、身份、任务、路由和服务商检查使用本目录的 `check_*.py` 与合成数据。授权兼容检查在 `compatibility/` 下，使用 Python 3.12、`jsonschema`、`referencing` 和 `cryptography`。

```powershell
cargo test --locked -p agent-kernel --test phase1_contracts
python -B docs/v0.2/contracts/compatibility/check_core.py
python -B docs/v0.2/contracts/compatibility/check_wire.py
python -B docs/v0.2/contracts/compatibility/check_oauth.py
```

测试不连接真实模型或读取用户账号。旧桌面兼容测试由 [legacySuite.mjs](../../../apps/desktop/test/legacySuite.mjs) 从固定的 Git 提交中提取旧源码和当时的 SQL，需要完整的 Git 历史。
