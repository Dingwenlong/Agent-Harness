# 独立复核与返工

[架构蓝图](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.3.md#47-多模型协同与迭代验收) · [共享类型](../../../crates/agent-proto/src/review.rs) · [离线集成测试](../../../crates/agent-daemon/tests/review.rs)

## 运行与复现

从仓库根目录执行。首轮使用高能力模型替身规划，低成本模型替身交付候选和测试用例，Rust 内置验证器独立执行固定接口规则。高能力审查方只读本轮快照。整个案例使用内存数据库，不调用外部服务或执行仓库脚本。

```shell
cargo test --locked --workspace --all-targets
cargo run --locked -p agent-daemon -- review-demo
cargo run --locked -p agent-daemon -- review-demo --max-rework 0
cargo run --locked -p agent-daemon -- review-demo --repeat-bug --max-rework 2
```

| 场景 | 预期结果 |
|---|---|
| 默认 | 第一轮三个测试全绿，AC-02 和 AC-04 缺少旧接口留空证据。修正后四个测试通过，五项全部复验，`Accepted`，共七次推理尝试。 |
| 禁止返工 | 首轮也要审查。原有检查未通过，`Rejected`，共四次尝试。 |
| 重复缺陷 | 第二轮仍失败，触发一次关键决策。第三轮失败后停止，`Rejected`，共十一次尝试。 |

`fixture-high` 与 `fixture-economy` 是离线模拟器标识。演示命令固定使用本机受控规则，Token 用量是测试值，不反映真实价格或模型表现。已构建的 Windows 版本可直接在 PowerShell 运行 `.\target\release\agent-daemon.exe review-demo`。

## 接口和信任边界

| 组成 | 已实现的职责 |
|---|---|
| [agent-proto](../../../crates/agent-proto/src/lib.rs) | 序列化身份、用途、路由、策略和审查快照。`ReviewSpec` 是迭代任务的冻结输入。`Rule` 当前支持必测用例、报告通过和主观确认。 |
| [agent-kernel](../../../crates/agent-kernel/src/runtime.rs) | `start` 校验任务与策略，`step` 执行一步，`run` 推进到停止或受阻。`begin` 和 `complete` 分离持久认领与结果提交。每轮按授权重新选择推理模型。 |
| [agent-storage](../../../crates/agent-storage/src/lib.rs) | 用短事务更新任务、根预算、版本、审计和本地事件。`Store::memory` 用于演示，`Store::open` 用于独立的文件库。持久化只面向调用方已验证归属的本地数据根。 |
| [agent-daemon](../../../crates/agent-daemon/src/lib.rs) | 命令行入口和可复现的 `Host` 实现。当前进程运行案例后退出，不注册服务，不监听端口。 |

1. **提供方接入**。`Host` 是可信宿主接口。`authority` 从当前已验证配置加载身份、来源和逐用途授权，`now_ms` 给出受信时间，`infer` 接收本次选模结果与分阶段输入，`verify_tests` 独立产生测试事实。接入真实模型时应通过受信适配器将各阶段投影到 [ModelPort](../../../crates/agent-kernel/tests/phase1_contracts.rs)，应用[出站规则](gateway.md)，核对发送前和终态授权，禁止将整个 `Ticket`、路由凭据或内部快照直接发送给模型。
2. **只读审查**。执行和审查输入分别构造。审查只有冻结目标、条件、候选、测试事实、检查结果和仍适用的整改清单。`Output::Review` 只能提供逐项意见，不能提交授权、用量、测试事实或用户决定。`assess` 检查顺序、证据归属、必需项及阻断问题，Kernel 绑定请求和证据摘要。`required_cases@1` 比对受信清单与真实执行记录，`tests_passed@1` 检查报告统计。
3. **计费与续办**。按根任务累加次数、Token 和各计费来源的费用（以货币单位的百万分之一计）。每种来源须统一计价币种。适配器必须能强制执行 `ModelTarget.limit`，无法保证时拒绝配置。未返回用量时保留上界。`resume` 只处理明确受阻且无未决动作的任务，增加根预算需可信确认。`amend` 只替换冻结条件并推进验收修订，保留旧轮次、证据和消耗。`human_decision` 绑定当前修订、报告和条件。以上均为进程内受信接口，客户端调用前仍需[原生确认与防重放](execution.md)。
4. **恢复**。版本 1 的[空库 DDL](../../../crates/agent-storage/migrations/001-base.sql)经[事务迁移](../../../crates/agent-storage/migrations/002-review.sql)升至版本 2。旧任务两列均为空。`review_json` 保存策略、阶段、当前候选、已审查轮次、修正和未决票据。`budget_json` 仅位于根行。`BEGIN IMMEDIATE` 串行处理同根预算竞争，以任务修订和当前票据拒绝迟到写入。重开文件库后，已提交的修正阶段可继续。有未结算票据时返回 `NeedsReview`，不得自动重发。只有与原票据一致的可信响应可结算该次推理，外部副作用未知时保持阻断。

## 验证范围

R01–R10 对应的离线测试覆盖用途分工、兼容性回归、复验、防越权、人工裁决、限次返工、条件升级、预算竞争、数据库重开、重复提交和撤销。另测预算续办、失效授权、验收修订和未知副作用。`python -B docs/v0.2/contracts/check_storage.py` 额外核对旧任务迁移与事务回滚。

当前运行时专注单个任务的多模型编排。子任务可共享根预算，跨线委派和完整父子验收仍由桌面调度层对接。当前快照与候选一起保存在本地，适用于小型受控任务。大文件需接入不可变交付索引。真实模型授权、流式协议、实际账单、常驻服务、完整工具账本与人工核对界面、平台审计以及任意代码仓库的隔离测试均未由此案例验证。
