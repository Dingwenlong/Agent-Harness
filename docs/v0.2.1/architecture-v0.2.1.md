# Centaurus V0.2.1 · 独立 Runtime、内部 SDK 与三语基线

[实施顺序](README.md#实施顺序) · [Runtime 契约](runtime-contract.md) · [内部 SDK](runtime-contract.md#typescript-sdk) · [语言契约](language-contract.md) · [验收清单](acceptance.md)

V0.2.1 先完成本机任务服务与桌面迁移。R1 验证脱离 Electron 的执行、证据、确认和恢复。R2 接入内部 TypeScript SDK 与多个独立本机连接。语言偏好和可信确认文案随两批验证。AD 编号沿用原设计，AD38 与 AD42 的内部契约归本版，外部发布由 V0.2.3 R5 验收。设计冻结不代表运行功能已开放。

## 一次本机任务

1. 在没有 Electron、Node.js 和模型账号的机器上，隔离客户端提交 [R1-01 清单](acceptance.md#r1-rust-runtime-独立化)。服务锁定资料实例，按首次出现顺序保留三项并记录可核对的本机证据。
2. 在配备桌面端的对照环境连接同一资料实例。按项目核权读取原任务和原回执。另一连接只观察时，关闭发起端立即复查后台资格，不能借观察连接继续领取新步骤。
3. 两端切换语言，保留任务、授权和证据。打开过的确认窗口仍展示原文及冻结的说明，不能借切换重发或续期。
4. 重连后先读有权快照和原操作。首次回执丢失先查账，禁止盲目提交第二份任务。旧版不能安全写入时保留历史查阅及未决结算。

## 本机组件

~~~mermaid
flowchart TB
  Desktop["桌面 React"] --> Client["内部 HarnessClient"]
  Client --> Bridge["受限 preload 与主进程"]
  Bridge --> IPC["受保护的本机 IPC"]
  Local["独立本机客户端"] --> IPC
  subgraph Runtime["agent-daemon · 每份资料一个实例"]
    IPC --> Gate["客户端登记、作用域、授权与挑战"]
    Gate --> Service["项目、会话、任务与恢复"]
    Service --> Kernel["编排、预算、执行与核销"]
    Service --> Store["原项目任务库与内容库"]
    Kernel --> Store
    Store --> Events["快照、订阅与操作回执"]
    Events --> Gate
  end
  Confirm["桌面或 Lite 本机确认器"] <-->|冻结展示与可信决定| Gate
  Gate --> Preferences["Application · 同一系统用户及配置的语言与修订"]
~~~

内部 SDK 仅服务于已接入的客户端。Rust 任务服务本身无需 JavaScript 运行时。不同资料实例各有自己的任务库、连接和授权。语言由同一应用配置的持久记录裁决，不能经共享配置取得其他实例的数据。

## AD38 Rust Runtime 独立运行

**决策。** 保持现有 Rust 工作区与 `agent-daemon` 主程序。将必须在无窗口时成立的业务决定收回 Rust。桌面应用可以按需启动或连接同一实例，独立用户可以只启动 Runtime。首次目标是无 Electron、无 Node.js 环境下完成一次有真实本机证据的任务。

| 当前可核对的实现 | V0.2.1 目标归属 | 保留的约束 |
|---|---|---|
| [桌面启动与独占锁](../../core/agent-daemon/src/desktop.rs)、[Windows 交接](../../core/agent-daemon/src/desktop/handoff.rs) | Rust 统一选择资料实例、取得独占锁、验证客户端、管理并发连接与后台租期 | 保留现有受限后台交接。旧私有协议不直接暴露给新客户端 |
| [主进程连接](../../apps/desktop/electron/runtime/daemon.ts)、[项目指令](../../apps/desktop/electron/ipc/projectTasks.ts)、派发确认 [dispatch.ts](../../apps/desktop/electron/tasks/dispatch.ts) | Rust 统一校验目标、版本、费用、授权、动作认领与回执。宿主仅传递选择和可信交互事实 | 客户端不能自行断言授权成功。桌面专有能力未迁移时显式不可用 |
| [个人计划](../../apps/desktop/electron/tasks/projectLoop.ts)、[编排核心](../../core/agent-kernel/src/orchestration.rs) | 已批准的执行与恢复脱离页面定时器。模型凭据仍由原受信保管机制托管 | 登录态、套餐许可、API Key 和实际计费路径分别核对。迁移不解锁新模型或外发 |
| 目录宿主 [directoryHost.ts](../../apps/desktop/electron/extensions/directoryHost.ts)、[文件读取](../../apps/desktop/electron/native/documents.ts) | 宿主选定文件，Rust 复核范围与快照。依赖特定解析器的能力通过按需工作进程单独协商 | 不要求第一批移植全部解析器。不支持就列明缺口，禁止透传本机路径或执行脚本 |
| 任务观察 `store/console/live.rs`、任务事件 `desktop/events.rs` | 复用权威读模型，每个连接持有独立的订阅、游标、流量限制与失权清理 | 沿用原任务、原授权和原证据。跨库事实分别核对，不假设原子提交 |
| [React 工作区](../../apps/desktop/web/shell/projectDesk.tsx)、[桌面桥接](../../apps/desktop/electron/preload.ts) | React 通过注入的客户端访问业务。Electron 保留窗口、托盘、原生文件选择和桌面确认 | 核心不依赖 DOM、WebView 或某一渲染器。前端无权写数据库、调用任意 IPC 或访问密钥 |

复用现有五个 crate 的职责。协议类型归 `agent-proto`，连接与宿主适配归 `agent-daemon`，业务编排归 `agent-kernel`，权威状态与恢复归 `agent-storage`，受控实现归 `agent-local-tools`。适配器不得持有第二套任务队列或领域状态机。

**执行资格跟随任务。** 关闭前台时，即使另一项目、同项目只读页或 MCP 仍在线，原运行也必须重核资格。每次新认领检查有效前台执行归属、该任务明确的后台许可或例行工作的独立许可。未获准时停止新认领，既有外部效果继续结算。服务是否继续运行由另一项决定。见[生命周期](runtime-contract.md#实例与生命周期)。

**发行形态。** Desktop 保留完整原生体验。R1 提供无需 Electron 或 Node.js 即可使用的最小本机启动与确认路径，供桌面回接及 Lite 本机确认器验收。独立启动不默认注册系统服务或开机自启。[V0.2.3 的 Lite 浏览器形态](../v0.2.3/architecture-v0.2.3.md#ad39-本机浏览器版)在后续版本补入静态资源。R1、R2 不开放 Web、VS Code、MCP 和第三方 SDK。

### 对话历史的归属

桌面在「会话偏好」中表达查询范围，Rust 根据原会话和模型回执决定可读、可发送的内容。R1 先在隔离库验证旧记录可找回、旧许可不扩大。R2 按[对话历史契约](runtime-contract.md#对话历史)组装和核验一次请求。用户能从空白新对话接续同项目的工作，无需启用成员体系。切换客户端的连接与切换对话分开处理，恢复连接不会自动扩大历史范围。

## AD42 TypeScript SDK

**决策。** 一份面向业务的客户端契约覆盖桌面、Web、VS Code 和第三方应用。优先实现 TypeScript 版本，适配器分别处理原生 IPC、浏览器同源请求和 Electron 受限桥接。MCP 共享协议语义和一致性用例，不要求引入 Node.js 运行时。

SDK 负责能力查询、类型校验、错误分类、进度订阅和断线重连。Runtime 负责决定是否允许及是否已经执行。第三方使用同一 SDK 不会获得自有桌面端的审批资格。对外发布前先验证独立消费者、版本兼容及撤权。

**本版边界。** R2 只交付 [内部 HarnessClient](runtime-contract.md#typescript-sdk)、受限桌面适配器和独立测试消费者。客户端只能提出意图，不能持有原生确认通道。后续入口复用该定义。[AD42 对外发布](../v0.2.3/architecture-v0.2.3.md#ad42-typescript-sdk)仍需单独验证第三方隔离、降级、兼容及撤权。

## 三语基线

首次启动预设简体中文，另支持 English 和繁體中文（台灣）。用户可在设置就地切换。R1 建立稳定状态码、必显字段、已校验的说明版本及本机偏好。R2 用独立连接与不同资料实例验证同一修订的并发写入、跨项目及无项目查账、回执丢失与通知恢复。详见[语言契约](language-contract.md#多端同步与确认)。

可信窗口按打开时有效语言、原文、资源版本与风险字段形成呈现摘要。整组回退只在兼容文案完整时允许。缺少必显字段、资源不兼容或无法完整说明时保留取消，禁止核销。操作状态、模型输入、任务证据、审批期限和费用不随语言改变。

## 顺序与继承

继承 [V0.2](../v0.2/architecture-v0.2.md) 的任务身份、授权、目录、端内确认、历史证据、协作及恢复能力。沿用已有库的迁移与回退要求。R2 只定义[长期工作接口](runtime-contract.md#成员与长期工作接口)及拒绝行为。未实现的动作不得通告或执行。

本版完成后，[V0.2.2](../v0.2.2/README.md) 按 B1–B6 接入驾驶舱、Bot 与例行任务。语言原型中的驾驶舱与启航仅供联调预览。之后由 [V0.2.3](../v0.2.3/README.md) 实施 R3–R5 和联合验收。三个版本各自交付对应界面的三语并保留原功能回归。
