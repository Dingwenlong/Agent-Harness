# Centaurus v2.8 工程执行 G0 离线验证

2026-12-17 · [当前架构](../../v0.1/architecture-current.md) · [实施矩阵](../../v0.1/implementation-matrix.md) · [验收原文](acceptance.md) · [工程执行契约](project-execution.md)

**结论**　完成 E01、E02、E03、E15、E19、E24 的 G0 契约实现及离线自测。六项还需在各自的 G1 或 G2 环境复验。G1 继续暂缓。现有桌面预览包和用户数据库保持原样，真实工程执行、原目录写回、工具安装和发布仍关闭。

## 复验范围

代码基点为 `d8c1d0d`（[桌面预览 v2.8.0-preview.1](../../archive/v2/phase-2/g0-preview.md)），本记录对应同目录下随本次 G0 变更交付的源码与测试。平台为 Windows 11 x64 26100、Rust 1.88.0 MSVC、Node.js 24.16.0、Electron 45.3.4 和 Python 3.12.10。协议为 `project_execution_v1`，任务模式、快照、执行配置及证据均用 v1。`linux/amd64` 是合成配置中的目标值，本轮没有启动客体。

- [内核夹具](../../../crates/agent-kernel/tests/project_g0.rs)注入模拟时钟、主体、只读快照事实、资源与采集端。每份隔离库只承载一个 `local_only` 根任务。只读权限与执行许可分开。测试不使用个人凭据或外部服务。
- [SQLite 夹具](../../../crates/agent-storage/tests/project_ledger.rs)用内存库和临时文件，跨连接验证争用，另从数据库读取事实。通过关闭重开、代次切换和事务故障模拟中断。未做物理断电试验。
- [守护进程测试](../../../crates/agent-daemon/tests/project_boundary.rs)启动真实的 `agent-daemon workspace` 子进程，清空继承环境后只保留系统目录设置，使用内存工作空间。桌面回归用独立资料目录。复核角色按原验收矩阵列出，下表是开发自测记录，尚无正式独立放行签字。

## 六项观察

| 场景与复核角色 | 触发和预期 | 本轮观测 | 后续验证 |
|---|---|---|---|
| E01 · 桌面 | 先验证计数器可观测，再撤销能力。常规桌面路径保持可用，能力缺失时不得自动启动或安装 | 正例中资源发现、连接、执行各 1 次，文件提交、安装、宿主命令计数器分别经显式正例校准 1 次。清零后撤权，六项均为 0。守护进程启动、Work、静态补丁和未满足条件的函数验证预览前后状态一致，能力始终为空，返回 `ERR_SANDBOX_UNAVAILABLE`。[函数验证回归](../../../apps/desktop/test/verify.mjs)另跑通过、回归和修复样本 | G1 独立观测桌面全链路的引擎和宿主活动。替身计数只覆盖内核端口 |
| E02 · 权限 | 有效主进程绑定可协商。旧协议可用，跨主体、仅有只读许可、缺少版本或带执行参数的请求应拒绝 | 合法夹具取得 v1。渲染器、Work 工具、审查模型、PTC 和外部 Agent 均被拒绝。管道的 16 个异常请求全部失败，状态不变。[历史协议](../../../crates/agent-proto/tests/project_boundary.rs)继续校验 `project_start` | G1 用真实身份、授权句柄和受信窗口复验 |
| E03 · 插件 | 批准后变更安装、主体、权限、材料或策略。旧批准失效，重新预览才可再申请 | 18 组变更逐一使未消费批准失效，旧计划启动 0 次。资源准备后撤权，已准备 1 次，执行 0 次，原意图核对后释放预留。重新预览生成不同计划摘要，再次批准前不能推进 | G1 验证真实卸载、同名重装与签名变化 |
| E15 · 账本 | 重复提交、两窗口抢批、挑战过期、取消与认领并发、T2 重启、时间不足均不得重复派发 | 两次同参提交返回同一执行，异参和换键复用被拒绝。两窗口批准与认领分别仅 1 次成功。逐项 `ask` 分别消费。整轮差 1 ms 时无待批事件，许可仅余 1 ms 时仍可取消，迟到资源启动 0 次。先取消则未派发，先认领则保留原意图直到核对。T2 后重启旧批准失效。取消竞争另复跑 6 次 | G1 复验真实窗口、监督器、停止与清理 |
| E19 · 证据 | 对照两种规范化实现，替换回执字段和签发上下文，对比基线与候选行为 | Rust 和 Node 对 [7 组向量](../../../crates/agent-proto/tests/project_receipt_vectors.json)结果一致。[逐字段测试](../../../crates/agent-proto/tests/project_receipt.rs)拒绝错配与重算后的伪造。完整正例产生 9 条不同回执，含本地许可 1 条和替身动作 8 条。两侧各启动 1 个必测和 1 个可选用例。仅改候选必测输出即判回归。额外工件、丢回执或清理不明时阻断，按原意图核对 | G2 复验真实通道、独立采集、资源消耗和构建产物 |
| E24 · 存储 | 迁移中断、缺身份、结算写入故障、投影丢失与重复事件。核对数据库和重建卡片，不得重复结算或删除未决事实 | [迁移测试](../../../crates/agent-storage/src/project/copy.rs)触发 `SQLITE_FULL` 后保持 v2，重试升级到 v3。缺绑定拒绝。T5 写入故障回滚，重开重放后查得 8 条审计、8 条本地事件、目标步骤 1 条终态回执、累计使用 10 ms、非本地事件 0 条。重复投递与确认后，卡片修订和任务修订相同。未决或未确认时禁止降级 | G2 复验真实迁移、应用投影及版本切换 |

## 边界与恢复

1. [权限与协商](../../../crates/agent-kernel/src/project/mod.rs)只读取受信侧事实。[冻结计划](../../../crates/agent-kernel/src/project/plan.rs)绑定任务、输入树、候选、插件、用例和动作。示例一轮需要 751 秒，含依赖准备 150 秒、两次构建各 210 秒、四次用例各 45 秒和本地差异复算 1 秒。每次引擎动作的预留包含清理时间。单例自己的超时仍独立生效。
2. [执行状态机](../../../crates/agent-kernel/src/project/run.rs)将审批挑战绑定当前连接、计划和请求，最长 120 秒，仅本轮许可本身无需引擎。T3 持久认领后才允许准备资源，T4 核对实际资源且再次检查权限和时间后才能执行。[回执校验](../../../crates/agent-proto/src/project_receipt.rs)和[双侧比较](../../../crates/agent-proto/src/project_evidence.rs)仅产出验证事实，不能代替最终验收。
3. [003 迁移](../../../crates/agent-storage/migrations/003-project.sql)仅在显式建立并验证过标记、身份和结构的隔离副本上运行。沿用核心 `tool_journal` 和 `approvals`，增加计划、步骤、事件三张表。[恢复逻辑](../../../crates/agent-storage/src/project/recovery.rs)只允许核对原执行和意图，结果未知时保留预算，禁止重新派发。降级准备只封锁新动作，保留 v3 事实。默认 Store 和桌面库均未启用 v3。
4. G0 的审批窗口、文件代理、引擎、采集凭证和任务卡片由受信侧夹具提供。桌面没有工程提交、代签、写回或安装入口。后续需先按 [AD27](../../v0.1/architecture-decisions.md) 与[安全评审](security-review.md)确认实验条件，再进入 G1。任何阶段均不得据此推断下一阶段已放行。

## 复验命令与结果

在已准备好锁定依赖、Rust MSVC 工具链和 Electron 缓存的独立工作副本中，从仓库根目录运行。桌面脚本按默认布局读取 `target/release` 内的守护进程。

```powershell
cargo test --workspace --all-targets --locked --offline
cargo build --release --locked --offline -p agent-daemon
cargo clippy --workspace --all-targets --locked --offline
node crates/agent-proto/tests/project_receipt_vectors.mjs
foreach ($name in 'identity','tasks','storage','gateway','provider_auth') {
    python -B "docs/v2/phase-1/check_$name.py"
    if ($LASTEXITCODE) { throw $name }
}
Set-Location apps/desktop
npm ci --offline --ignore-scripts --no-audit --no-fund
node node_modules/electron/install.js
node node_modules/typescript/bin/tsc --noEmit
node build.mjs
foreach ($name in 'symbols','indexWorker','compileProject','verify','workspace','modes','plugins','progress','indexIdle','portable','centaurus') {
    node "test/$name.mjs"
    if ($LASTEXITCODE) { throw $name }
}
```

- Rust 156 项通过，较预览增加 34 项，含守护进程 2 项、内核 15 项、协议 5 项、存储 12 项。发布构建和本次独立模块的格式检查通过。Clippy 在未改动的既有文件中仍有 6 处警告。
- Node 7 组摘要向量、Phase 1 的 5 份检查、TypeScript 类型检查、桌面构建和 11 组脚本均通过。新增测试库已清理。没有生成或替换分发包。
