# Centaurus v2.8.0-preview.1

2026-12-17 · Windows 桌面开发预览　[当前架构](../../../v0.1/architecture-current.md) · [决策 AD27](../../../v0.1/architecture-decisions.md) · [实施矩阵](../../../v0.1/implementation-matrix.md) · [封存设计](../../../v2/phase-2/BASELINE.md)

## 试用桌面版

从解压或构建完成的目录启动 `Centaurus.exe`，保留同目录下的 `resources`。轻量版可创建待办、整理资料和检查源码，可在 Mini App 导入经过校验的模型包。离线版内置本机写作和编程模型。两个版本沿用 v2.7.2 的本机工作空间和单实例限制，切换版本前先退出已打开的预览。未提交的目标与选区只保留在当前窗口内。

![Centaurus 离线版首页](../../../ui/runtime/home.png)

| 从首页出发 | 操作 | 应看到的结果 |
|---|---|---|
| Work | 选择「资料简报」，用加号勾选「创意方向」，输入目标并确认 | 任务详情展示实际成果和输入版本。可以验收或不采用。离线版另可选择「本机写作」并设定必含词与字数上限 |
| Coding | 选择「源码检查」并勾选文本快照，或到「项目工作区」经系统窗口选目录 | 静态检查、选区补丁和经确认的 JS/TS 函数验证各自显示范围。索引授权只读。接受成果不会更改原文件 |
| 查找任务 | 按 Ctrl+K 搜索，或在画布名下打开最近任务 | 运行转成交付后仍能查看同一任务的进度、结果和验收依据。更多记录见任务中心 |
| 新建任务 | 按 Alt+N 回首页，切换 Work 与 Coding，输入 / 打开任务类型 | 按画布和模式分别保留草稿。Enter 进入下一步，Shift+Enter 换行。选画布不会给项目目录授权 |
| 既有能力 | 从「无限画布」「资料空间」「知识库」和「Mini App」进入 | 保留版本、引用、知识审阅、个人技能、插件和文件夹连接入口。侧栏与顶栏为文字菜单 |

[深色小窗口](../../../ui/runtime/dark.png) · [本机写作与验收](../../../ui/runtime/writing.png) · [静态源码检查](../../../ui/runtime/coding.png) · [桌面实现](../../../../apps/desktop/web/centaurus.tsx) · [交互测试](../../../../apps/desktop/test/centaurus.mjs)

这些截图来自独立测试资料中的 Electron 窗口。桌面应用使用真实的本地资料与任务，未导入[交互稿](../../../ui/README.md)的假审批、预设任务或模拟执行结果。

## 实施范围与复核

AD27 只恢复 G0 离线契约开发。沿用 [v2.8 工程执行契约](../../../v2/phase-2/project-execution.md) 和 [E01–E33](../../../v2/phase-2/acceptance.md) 的安全条件。未改变封存文件、生产库结构或权限。G1 合成工程实验仍暂缓。真实 Docker 执行、原目录写回、第三方可执行工具安装与发布均未开放。

| 对应范围 | 已实现与观测 | 尚缺证据 |
|---|---|---|
| E01、E02 的拒绝路径 | [旧协议测试](../../../../crates/agent-proto/tests/project_boundary.rs)验证 `project_start` 按原形解码，在外层、任务、选区中增加授权字段即拒绝。桌面 IPC 拒绝工程提交、写回和代签 | 尚无工程能力协商、可信主体和全链路引擎调用计数。未公布工程权限 |
| E15 的事务规则 | [SQLite 测试](../../../../crates/agent-storage/tests/project_approval.rs)载入现有表、迁移和[仅测试用约束](../../../../crates/agent-storage/tests/fixtures/project_approval.sql)。并发抢批只认领一次，换键不能重复执行。批准过期、策略变化、重启、取消与写入失败回滚均有断言 | 身份、时间与计划由夹具提供。待接可信原生挑战、生产事务、监督器和未知动作核销 |
| E19 的绑定与 E18 计数准备 | [规范化摘要](../../../../crates/agent-proto/src/project.rs)区分清单、动作、意图与派发，按安全整数子集和 UTF-16 字段顺序编码。[回执校验](../../../../crates/agent-proto/src/project_evidence.rs)区分基线与候选、必测与可选、实际启动与结果。缺一项时不满足全部必测，重复、乱序、跨轮复用、零轮次和未启动却带结果的记录被拒绝。见[测试向量](../../../../crates/agent-proto/tests/project_evidence.rs) | 可信事实由独立夹具提供。待实现真实签发认证、完整构建与清理证据、最终任务判定。G2 的 E18 仍待实测 |
| 时间预算预检 | [Kernel 纯计算](../../../../crates/agent-kernel/src/project_budget.rs)计入双侧构建、所有用例和清理。默认 4 例预留 930 秒，16 例需要 2,010 秒，超过 1,200 秒即阻断。合成配置的两轮 980 秒只用于单测 | 未连接根账本扣费或平台强制限制，不能授予运行权 |

上表保留预览发布时的进展。后续版本协商、任务与插件绑定、审批、故障恢复及越权测试见 [G0 离线验证](../../../v2/phase-2/g0-verification.md)。G0 的离线结果不计作 G1 或更高阶段的放行证据。

## 复验记录

Windows 11 x64 26100，Rust 1.88.0 MSVC，Node.js 24.16.0，Electron 45.3.4。使用独立资料目录、演示画布、临时数据库和合成源码，系统窗口的选择与批准结果由测试控制。测试后关闭进程并回收夹具。未使用个人库或真实用户工程。下表记录开发自测，独立安全复核与正式发布仍待进行。

| 检查 | 结果 |
|---|---|
| Rust 全工作区 | 122 项通过，含新增的 2 项旧协议、10 项摘要及回执、6 项 SQLite、3 项时间预算测试 |
| 桌面构建与默认测试 | TypeScript 类型检查和 esbuild 打包通过。11 组脚本覆盖新首页、原画布、任务、插件、知识、索引和隔离验证等能力 |
| 新首页 | 1440×900 和 960×660 视口，文字菜单、明暗主题、输入长度、返回编辑、真实待办和简报、原生验收拒绝后重启保持待处理。离线模型写作从首页进入同一任务详情，模型审查后仍需人工验收 |
| 两种 Windows 包 | 轻量版模型导入、停用、重启及损坏组件拒绝。离线版本机写作、代码修改、多文件补丁、导出和只读索引。修正[验证器](../../../../crates/agent-daemon/src/chief/sandbox.rs)固定宿主名称后重验，正常样本的两条隔离函数用例通过，失败断言在返工前后均阻止交付 |

在已准备 Rust、MSVC、Node 和 Electron 依赖的 Windows 环境中，从仓库根目录复验。本次通过 Node 直接运行 TypeScript、构建脚本和 `package.json` 列出的测试，绕开本机 npm 子进程的命令查找问题。打包目标须为尚不存在的目录，`MODEL_PACK` 指向符合[模型清单](https://github.com/Dingwenlong/Agent-Harness/blob/43a5f0c9c93796b073be0a404e30007db70a2d02/apps/desktop/models-win.json)的离线包。

```powershell
cargo test --workspace --all-targets --locked
cargo build --release --locked -p agent-daemon
Set-Location apps/desktop
npm ci
node node_modules/typescript/bin/tsc --noEmit
node build.mjs
$tests = "symbols","indexWorker","compileProject","verify","workspace","modes","plugins","progress","indexIdle","portable","centaurus"
foreach ($name in $tests) {
  node "test/$name.mjs"
  if ($LASTEXITCODE) { throw "测试失败 $name" }
}
node package-win.mjs ../../target/desktop-v28 ../../target/release/agent-daemon.exe --lite
node package-win.mjs ../../target/desktop-v28-offline ../../target/release/agent-daemon.exe $env:MODEL_PACK
$offline = "../../target/desktop-v28-offline/Centaurus.exe"
$lite = "../../target/desktop-v28/Centaurus.exe"
node test/centaurus.mjs $lite
node test/centaurus.mjs $offline
node test/modelPack.mjs $lite $env:MODEL_PACK
node test/chief.mjs $offline
node test/coding.mjs $offline
node test/project.mjs $offline
node test/index.mjs $offline --verify
node test/index.mjs $offline --regression
```
