# 开发基线与设计分支的实现依据

[回归总表](README.md) · [核验范围](verification.md) · [版本演进规范](evolution.md)

原矩阵对照 Alpha.5 开发基线 `a9d5e0b`，本次冻结补核 Alpha.6 的单任务协作和经验纠错。本设计分支从 V0.2.1 设计 `9af1c52` 延续，保留 V0.1 Beta 源码。矩阵中的「桌面」「部分」描述开发基线。未公开的代码、专项测试和实施记录不在本分支运行，也不属于本次交付。

## 未公开的依据

下列 40 个仓库相对路径仅供定位。设计分支检查其引用是否登记，完整源文件和运行结果须到对应开发版本复核。

| 索引 | 开发基线路径 | 类型 |
| --- | --- | --- |
| <a id="ref-01"></a>ref-01 | `apps/desktop/electron/agentConsole.ts` | 实现 |
| <a id="ref-02"></a>ref-02 | `apps/desktop/electron/consoleWatch.ts` | 实现 |
| <a id="ref-03"></a>ref-03 | `apps/desktop/electron/daemonFrames.ts` | 实现 |
| <a id="ref-04"></a>ref-04 | `apps/desktop/electron/directoryCanvas.ts` | 实现 |
| <a id="ref-05"></a>ref-05 | `apps/desktop/electron/directoryHost.ts` | 实现 |
| <a id="ref-06"></a>ref-06 | `apps/desktop/electron/directoryPackages.ts` | 实现 |
| <a id="ref-07"></a>ref-07 | `apps/desktop/electron/directoryStore.ts` | 实现 |
| <a id="ref-08"></a>ref-08 | `apps/desktop/electron/dispatch.ts` | 实现 |
| <a id="ref-09"></a>ref-09 | `apps/desktop/electron/distributionHost.ts` | 实现 |
| <a id="ref-10"></a>ref-10 | `apps/desktop/electron/distributionPackages.ts` | 实现 |
| <a id="ref-11"></a>ref-11 | `apps/desktop/electron/privateMarks.ts` | 实现 |
| <a id="ref-12"></a>ref-12 | `apps/desktop/test/agentConsole.mjs` | 专项测试 |
| <a id="ref-13"></a>ref-13 | `apps/desktop/test/consoleEvents.mjs` | 专项测试 |
| <a id="ref-14"></a>ref-14 | `apps/desktop/test/consoleWindow.mjs` | 专项测试 |
| <a id="ref-15"></a>ref-15 | `apps/desktop/test/conversation.mjs` | 专项测试 |
| <a id="ref-16"></a>ref-16 | `apps/desktop/test/directory.mjs` | 专项测试 |
| <a id="ref-17"></a>ref-17 | `apps/desktop/test/dispatch.mjs` | 专项测试 |
| <a id="ref-18"></a>ref-18 | `apps/desktop/test/distribution.mjs` | 专项测试 |
| <a id="ref-19"></a>ref-19 | `apps/desktop/web/agentConsole.tsx` | 实现 |
| <a id="ref-20"></a>ref-20 | `apps/desktop/web/conversationSelection.tsx` | 实现 |
| <a id="ref-21"></a>ref-21 | `apps/desktop/web/directoryCanvas.tsx` | 实现 |
| <a id="ref-22"></a>ref-22 | `apps/desktop/web/execution.tsx` | 实现 |
| <a id="ref-23"></a>ref-23 | `crates/agent-daemon/src/local_tasks/directory.rs` | 实现 |
| <a id="ref-24"></a>ref-24 | `crates/agent-storage/src/local_tasks/store/console.rs` | 实现 |
| <a id="ref-25"></a>ref-25 | `crates/agent-storage/src/local_tasks/store/console/live.rs` | 实现 |
| <a id="ref-26"></a>ref-26 | `crates/agent-storage/src/local_tasks/store/conversation.rs` | 实现 |
| <a id="ref-27"></a>ref-27 | `crates/agent-storage/src/local_tasks/store/dispatch.rs` | 实现 |
| <a id="ref-28"></a>ref-28 | `crates/agent-storage/src/local_tasks/store/tests/console_tests.rs` | 专项测试 |
| <a id="ref-29"></a>ref-29 | `crates/agent-storage/src/local_tasks/store/tests/conversation_tests.rs` | 专项测试 |
| <a id="ref-30"></a>ref-30 | `crates/agent-storage/src/local_tasks/store/tests/dispatch_tests.rs` | 专项测试 |
| <a id="ref-31"></a>ref-31 | `crates/agent-storage/src/local_tasks/store/tests/event_tests.rs` | 专项测试 |
| <a id="ref-32"></a>ref-32 | `docs/ui/v0.2/task-detail.md` | 实施记录或设计 |
| <a id="ref-33"></a>ref-33 | `docs/v0.2/alpha.1.md` | 实施记录或设计 |
| <a id="ref-34"></a>ref-34 | `docs/v0.2/alpha.2.md` | 实施记录或设计 |
| <a id="ref-35"></a>ref-35 | `docs/v0.2/alpha.3.md` | 实施记录或设计 |
| <a id="ref-36"></a>ref-36 | `docs/v0.2/alpha.3a.md` | 实施记录或设计 |
| <a id="ref-37"></a>ref-37 | `docs/v0.2/alpha.3b.md` | 实施记录或设计 |
| <a id="ref-38"></a>ref-38 | `docs/v0.2/alpha.4.md` | 实施记录或设计 |
| <a id="ref-39"></a>ref-39 | `docs/v0.2/alpha.5.md` | 实施记录或设计 |
| <a id="ref-40"></a>ref-40 | `docs/v0.2/alpha.6.md` | 实施记录或设计 |

## 同名文件的版本差异

下列路径在两个基线中同名，但内容有差异。链接可查设计分支保留的文件，不能据此断言已接入 Alpha 新行为。根目录说明、验收表和导航按本次设计交付更新。

| 本分支文件 | 对照范围 |
| --- | --- |
| [apps/desktop/electron/main.ts](../../apps/desktop/electron/main.ts) | V0.1 Beta |
| [apps/desktop/electron/portableScan.ts](../../apps/desktop/electron/portableScan.ts) | V0.1 Beta |
| [apps/desktop/electron/preload.ts](../../apps/desktop/electron/preload.ts) | V0.1 Beta |
| [apps/desktop/electron/projectTasks.ts](../../apps/desktop/electron/projectTasks.ts) | V0.1 Beta |
| [apps/desktop/package.json](../../apps/desktop/package.json) | V0.1 Beta |
| [apps/desktop/test/centaurus.mjs](../../apps/desktop/test/centaurus.mjs) | V0.1 Beta |
| [apps/desktop/test/learning.mjs](../../apps/desktop/test/learning.mjs) | V0.1 Beta |
| [apps/desktop/test/plugins.mjs](../../apps/desktop/test/plugins.mjs) | V0.1 Beta |
| [apps/desktop/test/portable.mjs](../../apps/desktop/test/portable.mjs) | V0.1 Beta |
| [apps/desktop/test/projectPlanFlow.mjs](../../apps/desktop/test/projectPlanFlow.mjs) | V0.1 Beta |
| [apps/desktop/test/projectRouting.mjs](../../apps/desktop/test/projectRouting.mjs) | V0.1 Beta |
| [apps/desktop/test/projections.mjs](../../apps/desktop/test/projections.mjs) | V0.1 Beta |
| [apps/desktop/test/verify-build.mjs](../../apps/desktop/test/verify-build.mjs) | V0.1 Beta |
| [apps/desktop/verify-build.mjs](../../apps/desktop/verify-build.mjs) | V0.1 Beta |
| [apps/desktop/web/app.tsx](../../apps/desktop/web/app.tsx) | V0.1 Beta |
| [apps/desktop/web/centaurus.tsx](../../apps/desktop/web/centaurus.tsx) | V0.1 Beta |
| [apps/desktop/web/conversation.tsx](../../apps/desktop/web/conversation.tsx) | V0.1 Beta |
| [apps/desktop/web/plugins.tsx](../../apps/desktop/web/plugins.tsx) | V0.1 Beta |
| [apps/desktop/web/portable.tsx](../../apps/desktop/web/portable.tsx) | V0.1 Beta |
| [apps/desktop/web/projectDesk.tsx](../../apps/desktop/web/projectDesk.tsx) | V0.1 Beta |
| [apps/desktop/web/projectPlanView.tsx](../../apps/desktop/web/projectPlanView.tsx) | V0.1 Beta |
| [apps/desktop/web/projectRules.tsx](../../apps/desktop/web/projectRules.tsx) | V0.1 Beta |
| [apps/desktop/web/projectSessions.tsx](../../apps/desktop/web/projectSessions.tsx) | V0.1 Beta |
| [apps/desktop/web/shell.tsx](../../apps/desktop/web/shell.tsx) | V0.1 Beta |
| [apps/desktop/web/taskLifecycle.tsx](../../apps/desktop/web/taskLifecycle.tsx) | V0.1 Beta |
| [crates/agent-daemon/src/personal/ledger.rs](../../crates/agent-daemon/src/personal/ledger.rs) | V0.1 Beta |
| [crates/agent-kernel/src/orchestration.rs](../../crates/agent-kernel/src/orchestration.rs) | V0.1 Beta |
| [crates/agent-storage/src/local_tasks/store/cloud.rs](../../crates/agent-storage/src/local_tasks/store/cloud.rs) | V0.1 Beta |
| [crates/agent-storage/src/local_tasks/store/context.rs](../../crates/agent-storage/src/local_tasks/store/context.rs) | V0.1 Beta |
| [crates/agent-storage/src/local_tasks/store/context/run.rs](../../crates/agent-storage/src/local_tasks/store/context/run.rs) | V0.1 Beta |
| [crates/agent-storage/src/local_tasks/store/learn/tests.rs](../../crates/agent-storage/src/local_tasks/store/learn/tests.rs) | V0.1 Beta |
| [crates/agent-storage/src/local_tasks/store/lifecycle.rs](../../crates/agent-storage/src/local_tasks/store/lifecycle.rs) | V0.1 Beta |
| [crates/agent-storage/src/local_tasks/store/outcomes/tests.rs](../../crates/agent-storage/src/local_tasks/store/outcomes/tests.rs) | V0.1 Beta |
| [crates/agent-storage/src/local_tasks/store/plans.rs](../../crates/agent-storage/src/local_tasks/store/plans.rs) | V0.1 Beta |
| [crates/agent-storage/src/local_tasks/store/projections/tests.rs](../../crates/agent-storage/src/local_tasks/store/projections/tests.rs) | V0.1 Beta |
| [crates/agent-storage/src/local_tasks/store/record.rs](../../crates/agent-storage/src/local_tasks/store/record.rs) | V0.1 Beta |
| [crates/agent-storage/src/local_tasks/store/tests.rs](../../crates/agent-storage/src/local_tasks/store/tests.rs) | V0.1 Beta |
| [crates/agent-storage/src/local_tasks/store/transition.rs](../../crates/agent-storage/src/local_tasks/store/transition.rs) | V0.1 Beta |
| [crates/agent-storage/src/local_tasks/store/transition/tests.rs](../../crates/agent-storage/src/local_tasks/store/transition/tests.rs) | V0.1 Beta |
| [crates/agent-storage/src/studio.rs](../../crates/agent-storage/src/studio.rs) | V0.1 Beta |
| [docs/v0.2/README.md](../../docs/v0.2/README.md) | 设计及验收 |
| [docs/v0.2/acceptance.md](../../docs/v0.2/acceptance.md) | 设计及验收 |
| [docs/v0.2/agent-console-contract.md](../../docs/v0.2/agent-console-contract.md) | 设计及验收 |
| [docs/v0.2/architecture-v0.2.md](../../docs/v0.2/architecture-v0.2.md) | 设计及验收 |
| [docs/v0.2/extension-directory-contract.md](../../docs/v0.2/extension-directory-contract.md) | 设计及验收 |
| [docs/v0.2/mini-tools-contract.md](../../docs/v0.2/mini-tools-contract.md) | 设计及验收 |
