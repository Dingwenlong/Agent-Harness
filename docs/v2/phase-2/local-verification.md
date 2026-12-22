# Centaurus v2.8 工程执行专项 · 本机验证

2026-12-18 · [当前架构](../../v0.1/architecture-current.md) · [AD29](../../v0.1/architecture-decisions.md) · [实施矩阵](../../v0.1/implementation-matrix.md) · [封存清单](BASELINE.md)

**本机范围已完成。** G0 已复验。G1 等待专用实验环境，G2 真实工程执行和 G3 原目录写回保持关闭。本轮没有接入引擎、安装项目依赖、修改用户库或替换分发包。守护进程仍对 `project.capabilities` 返回空能力列表和 `ERR_SANDBOX_UNAVAILABLE`，没有新增工程执行或写回命令。

## 开发基点

以 `main` 的 `0ee29ae` 为基点，保留两个已合入的预览能力。桌面版本仍为 `2.9.0-preview.12`。

| 提交 | 已有能力 | 验证边界 |
|---|---|---|
| `b9bec25` | [无画布多步执行](../../archive/v2/v2.9/chatgpt-loop-preview.md)支持 ChatGPT 规划、受控本机工具、结果反馈及人工验收 | 桌面联测使用模拟个人通道。真实账号的多轮行为与用量待验 |
| `0ee29ae` | [画布工具发现](../../archive/v2/v2.9/tool-discovery-preview.md)支持本机模型发现工具、统计清单和覆盖缺口返工 | 既有预览记录使用本机模型和脚本化确认。提交顺序与预览编号不同 |

这两条路径只允许已登记的任务工具。v2.8 仍按[原验收矩阵](acceptance.md)逐级判定。以下均为开发侧的局部证据，**没有一项据此获得全场景放行**。

## 本机证据与剩余工作

| 场景 | 本机核对结果 | 尚需独立验证 |
|---|---|---|
| E01–E03 | [G0 记录](g0-verification.md)及[入口测试](../../../crates/agent-daemon/tests/project_boundary.rs)覆盖空能力、版本、主体、授权撤销和无回退 | 实例活动计数、真实调用主体、插件签发和换代 |
| E04–E06 | [采集检查](../../../crates/agent-kernel/src/project/capture.rs)独立核对 601 个合成源文件及两份清单。原始字节、可执行位、目录链、成员或文件身份不一致即拒绝。仅支持保守的 ASCII 路径子集 | Windows 受信文件代理、句柄与卷、枚举和访问竞争、根外读取观察 |
| E07–E09 | [准入检查](../../../crates/agent-kernel/src/project/admission.rs)与[派发测试](../../../crates/agent-kernel/tests/project_g0/isolation.rs)使用临时 Ed25519 密钥。核对一次性挑战、通道、实例、时限、镜像、空资源、实际策略及封存树，拒绝重放和不可观测配置 | 专用本机 Linux VM、受信监督器、密钥登记与轮换、实际配置、网络和日志外部观察。合成签名仅证明校验路径 |
| E10–E11 | [依赖检查](../../../crates/agent-kernel/src/project/dependencies.rs)限定 npm 11、单包、扁平精确版本、lock v3 和受审只读包。核对闭包、包字节、来源、作用域及复用前复验 | 归档安全解包、受审记录与实际包内容绑定、离线安装、只读缓存和冷启动隔离 |
| E12–E13 | [计量](../../../crates/agent-kernel/src/project/limits.rs)验证流与总量截断、帧、工件别名、CPU、内存、PID、磁盘、I/O、期限及未确认停止时继续占用。临时空间只支持 1 GiB 配置 | 受控超限、宿主退出后独立停机、清理期限与资源回收 |
| E14–E16 | [账本](../../../crates/agent-kernel/src/project/run.rs)先认领后检查资源。创建丢回包、目标不符、换授权或未知停止均不重发。核销需要原实例通道、意图和资源 ID | 真机断点、失联重连、独立资源清点、跨进程恢复与原生确认 |
| E17–E20 | [交付核对](../../../crates/agent-kernel/src/project/delivery.rs)重放窄格式补丁，核对源码树、编译单元、可执行物、逐例字节和[覆盖分母](../../../crates/agent-proto/tests/project_evidence.rs)。伪造日志、缺件和跨轮回执受阻 | 真实编译器输入、客体外采集与认证、私有断言隔离、实际执行数量 |
| E21–E22 | [双轮测试](../../../crates/agent-kernel/tests/project_g0.rs)中 A 的旧接口回归被拒，拒绝 B 预览后启动增量为 0，重提获批后全量复验。两轮模拟 4 次构建、16 次用例，另计 2 次依赖准备和 2 次本地差异。按在途、取消、明确失败、未知、部分和人工验收归并 | 先在隔离环境独立核对 22 个运行单元，再验获准的可丢弃工程副本。计数替身未运行仓库代码 |
| E23–E24 | 报告只向授权域内的进度视图投影固定计数。[完成修订](../../../crates/agent-storage/src/project.rs)核对原计划的结算游标，后续编辑或换域失效。[恢复测试](../../../crates/agent-storage/tests/project_ledger.rs)使用隔离库 | 真实混合来源在全部出口的标记追踪、升级与投影中断恢复 |
| E25–E28 | [写回模型](../../../crates/agent-kernel/src/project/writeback.rs)默认无可用后端。检查独占另存条件、审批重看和拒绝、120 秒时限、读写冲突及可恢复性。未认领的中断预留只能在确认未发出后核销 | 原生另存、安全目录、事务后端、持久仲裁、专用测试卷与恢复演练 |
| E29–E31 | 同一模型区分已写、未写、部分和未知，未知不重写。补偿须新批准并复核现场，旧许可不能跨用途使用 | 独立文件系统复核、真实条件提交和回读、故障恢复、补偿及重启后的授权隔离 |
| E32 | [学习归并](../../../crates/agent-kernel/src/project/learning.rs)只对已接受且证据相符的版本计入正向信号，重放去重，撤回冲销 | 持久化、重启重建和实际召回阻断 |
| E33 | [进度投影](../../../apps/desktop/web/projectProgress.ts)及[测试](../../../apps/desktop/test/progress.mjs)分开函数和工程结论，处理缺口、旧快照、未决年龄和换账号。写回始终禁用 | 未接入真实工程事件源。仍需主进程授权视图、断线重连、处置入口和启动性能观察 |

## 定向复验

在准备好锁定依赖的开发副本中，从仓库根目录运行。仅复验本轮涉及的工程模块与进度投影，不需要 Docker、模型账号或用户工程。

```powershell
cargo test --release --locked --offline -p agent-kernel --lib project:: -- --skip studio::
if ($LASTEXITCODE) { throw 'project modules' }
cargo test --release --locked --offline -p agent-kernel --test project_g0
if ($LASTEXITCODE) { throw 'project ledger integration' }
node apps/desktop/test/progress.mjs
if ($LASTEXITCODE) { throw 'project progress' }
```

Windows x64、Rust MSVC 1.100.1、Node.js 24.16.0。工程模块 24 项和账本集成 24 项通过，进度脚本通过。封存清单与四份设计原文均已核对 `design/v2.8`。保留[原放行顺序](../../archive/v2/architecture-v2.8.md#7-上线顺序)，普通 Docker Desktop 上下文不作为 G1 实验环境。
