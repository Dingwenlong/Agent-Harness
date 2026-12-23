# Centaurus V0.2.3 · Rust Runtime 与多客户端架构

[版本范围与实施顺序](README.md) · [Runtime 契约](runtime-contract.md) · [客户端与集成契约](client-contract.md) · [验收清单](acceptance.md)

**设计目标**　一台电脑上的同一份用户资料由一个 Rust Runtime 管理。用户从桌面、浏览器或编辑器进入同一个项目。外部 Harness 通过授权接口复用部分能力。关闭任一入口不改变任务身份、审批结论或计费归属。

**交付状态**　AD38–AD42 纳入 V0.2.3 设计。下述能力均按阶段验证。桌面开发线中已有的单连接交接、目录登记和离线原型，不能作为多客户端、浏览器或外部调用已通过的证明。

## 一次跨端工作

以「给订单接口增加参数校验，旧接口仍允许留空」为例。

1. 在 VS Code 选中接口定义，选择「交给 Centaurus 检查」。插件预览项目、选段、文档版本和核对条件。用户提交后，Runtime 创建一个根任务，返回该客户端可用的引用。
2. Runtime 冻结本次目标和条件，按已开放的能力准备检查。若只有文本分析能力，交付中将真实测试标为未运行。需要外发或使用付费模型时，在受信界面核对真实输入、模型与计费来源。
3. 用户在本机浏览器打开同一项目的驾驶舱。Runtime 重新核验当前浏览器的权限，签发独立引用。页面显示原任务的步骤与证据，不复制对话或再次派发。
4. 如果候选把旧接口改成必填，按原条件退回并要求补充留空用例。只有在已获准的执行器上运行并取得真实证据后，才能报告测试结果。用户在有权客户端审阅最终候选，确认只生效一次。
5. 如果请求来自其他 Harness，它只取得该委派允许披露的进度和交付。用户的其他对话、内部审批、原始文件和项目知识不会随结果一并返回。

## 组件关系

~~~mermaid
flowchart TB
  subgraph Local["本机客户端"]
    Desktop["Electron 主进程 + React"]
    Web["浏览器 + React"]
    Code["VS Code 本地扩展宿主"]
    Other["其他应用"]
    Host["其他 Harness"]
  end
  Desktop -->|受限 preload| Native["原生适配器"]
  Web -->|同源 HTTP + SSE| Site["可选 Web 入口"]
  Code --> SDK["TypeScript SDK"]
  Other --> SDK
  SDK -->|已配对的本机连接| Native
  Host -->|MCP stdio| MCP["MCP 适配进程"]
  MCP -->|受限本机连接| Native
  subgraph Runtime["agent-daemon · 每份资料一个实例"]
    Native --> Gate["客户端身份、协议、项目与动作核权"]
    Site --> Gate
    Gate --> Service["项目、会话、任务、Bot、例行调度、知识、学习与扩展服务"]
    Service --> Kernel["Kernel · 路由、分派、执行、预算、审批与验收"]
    Kernel --> Workers["受控模型、工具与按需工作进程"]
    Service --> Store["项目任务库与内容库"]
    Kernel --> Store
    Store --> Events["快照、事件与原回执"]
    Events --> Gate
  end
  Confirm["受信本机确认界面"] <-->|绑定本次动作| Gate
~~~

图中箭头表示主要请求和回执路径。原生适配器在 Windows 使用受保护的本机 IPC。桌面与浏览器共用 React 业务组件及 `HarnessClient` 语义。VS Code 使用编辑器原生交互。MCP 适配进程只转换协议。SDK 是调用库，不能单独签发权限。

## AD38 Rust Runtime 独立运行

**决策。** 保持现有 Rust 工作区与 `agent-daemon` 主程序。将必须在无窗口时成立的业务决定收回 Rust。桌面应用可以按需启动或连接同一实例，独立用户可以只启动 Runtime。首次目标是无 Electron、无 Node.js 环境下完成一次有真实本机证据的任务。

| 当前可核对的实现 | V0.2.3 目标归属 | 保留的约束 |
|---|---|---|
| [桌面启动与独占锁](../../crates/agent-daemon/src/desktop.rs)、[Windows 交接](../../crates/agent-daemon/src/desktop/handoff.rs) | Rust 统一选择资料实例、取得独占锁、验证客户端、管理并发连接与后台租期 | 保留现有受限后台交接。旧私有协议不直接暴露给新客户端 |
| [主进程连接](../../apps/desktop/electron/daemon.ts)、[项目指令](../../apps/desktop/electron/projectTasks.ts)、派发确认 `dispatch.ts` | Rust 统一校验目标、版本、费用、授权、动作认领与回执。宿主仅传递选择和可信交互事实 | 客户端不能自行断言授权成功。桌面专有能力未迁移时显式不可用 |
| [个人计划](../../apps/desktop/electron/projectLoop.ts)、[编排核心](../../crates/agent-kernel/src/orchestration.rs) | 已批准的执行与恢复脱离页面定时器。模型凭据仍由原受信保管机制托管 | 登录态、套餐许可、API Key 和实际计费路径分别核对。迁移不解锁新模型或外发 |
| 目录宿主 `directoryHost.ts`、[文件读取](../../apps/desktop/electron/documents.ts) | 宿主选定文件，Rust 复核范围与快照。依赖特定解析器的能力通过按需工作进程单独协商 | 不要求第一批移植全部解析器。不支持就列明缺口，禁止透传本机路径或执行脚本 |
| 任务观察 `store/console/live.rs`、任务事件 `desktop/events.rs` | 复用权威读模型，每个连接持有独立的订阅、游标、流量限制与失权清理 | 沿用原任务、原授权和原证据。跨库事实分别核对，不假设原子提交 |
| [React 工作区](../../apps/desktop/web/projectDesk.tsx)、[桌面桥接](../../apps/desktop/electron/preload.ts) | React 通过注入的客户端访问业务。Electron 保留窗口、托盘、原生文件选择和桌面确认 | 核心不依赖 DOM、WebView 或某一渲染器。前端无权写数据库、调用任意 IPC 或访问密钥 |

复用现有五个 crate 的职责。协议类型归 `agent-proto`，连接与宿主适配归 `agent-daemon`，业务编排归 `agent-kernel`，权威状态与恢复归 `agent-storage`，受控实现归 `agent-local-tools`。适配器不得持有第二套任务队列或领域状态机。

**发行形态。** Desktop 保留完整原生体验。Lite 目标是 Rust 程序携带自有 Web 静态资源，系统浏览器按需打开。两者按相同资料身份协商连接。CLI 启动、显式开启 Web 与 MCP 标准流适配可作为同一二进制的不同模式，具体参数留待接口评审。独立启动不默认注册系统服务、不注册开机自启。

## AD39 本机浏览器版

**决策。** 用户主动开启本机 Web 入口后，Runtime 在回环地址提供版本匹配的前端与受限业务 API。浏览器通过独立配对获得短期会话，通过 HTTP 发起动作，通过 SSE 读取已获准的进度。关闭 Web 与停止 Runtime 分开操作。

首批完成单项目驾驶舱、新对话、提交、进度、成果与验收。输入文件由用户显式选择并生成快照。资料、画布、知识、技能与小工具界面随后按能力打开。没有可信确认端时保留待确认状态。Web 可以在没有 Electron 的情况下使用 Rust 提供的本机确认入口。

## AD40 VS Code 插件

**决策。** 扩展作为独立的本地客户端，通过 SDK 接入 Runtime。侧栏显示项目与当前任务，编辑器提供「引用选区」「交给 Centaurus 检查」「查看差异」「定位证据」。工作区信任、Centaurus 项目绑定及本次提交是独立条件。

第一批覆盖本地桌面 VS Code。显式绑定工作区根与项目，允许只提交未保存的选段快照。文档变化后重新核对版本。差异预览不写回源码。远程扩展宿主、容器和浏览器版编辑器不得把远端的本机地址当成用户电脑。

## AD41 MCP Server

**决策。** 支持两种使用方式。外部 Harness 可借用获准知识、技能或单项工具，也可把带验收条件的任务交给 Centaurus 自行负责。先以本地 `stdio` 提供小型适配进程，按调用方重新核权。外部无需安装 VS Code 插件，也无需打开 Web 服务。

接入层提供受限业务工具。外部无法访问内部指令分发器、账号、通用终端或其他任务。委派返回可查询的引用，原任务独立结算。外部工具调用、模型调用和长任务委派分别授权。远程 MCP 与把 Centaurus 设为外部编辑器的完整 Agent 宿主均留待独立评审。

## AD42 TypeScript SDK

**决策。** 一份面向业务的客户端契约覆盖桌面、Web、VS Code 和第三方应用。优先实现 TypeScript 版本，适配器分别处理原生 IPC、浏览器同源请求和 Electron 受限桥接。MCP 共享协议语义和一致性用例，不要求引入 Node.js 运行时。

SDK 负责能力查询、类型校验、错误分类、进度订阅和断线重连。Runtime 负责决定是否允许及是否已经执行。第三方使用同一 SDK 不会获得自有桌面端的审批资格。对外发布前先验证独立消费者、版本兼容及撤权。

## 跨版本约束

- [AD30–31](../v0.1/architecture-decisions.md) 的项目与任务身份保持唯一。[AD32–33](../v0.2/architecture-v0.2.md) 的目录、项目授权和工具调用各自独立。工作区发现扩展不会向任何客户端自动授予使用权。
- [AD34–37](../v0.2.1/architecture-v0.2.1.md) 的 Bot、职责、例行任务和驾驶舱继续适用。客户端没有独立调度时钟。一次到期只能由 Runtime 按原触发键认领。没有实际实现的能力不在协商结果中宣称可用。
- **先建接口，再挂业务。** 按[统一顺序](../regression/integration.md#统一顺序)，R2 先定义[成员与长期工作接口](runtime-contract.md#成员与长期工作接口)。B1–B6 逐项启用并保留原桌面工作。R3、R4 只复用完成验收的能力。R5 的委派通过相同任务服务进入，不能直达内部执行者。
- **身份与权限。** 一个外部委派只对应一个独立根任务，内部交接沿用原根和预算。例行发生、请求操作与分派分别去重。跨端读取不产生学习证据，按[原验收与撤回](../v0.2.1/designer-learning.md#跨端学习证据)更新。
- **呈现与决定。** AD37 的完整驾驶舱由桌面承接，其他入口标明获准子集。断线清除私有投影。主进程和 Lite 受信界面仅采集确认，挑战、策略、核销和回执统一归 Runtime。
- [V0.2.2 软件语言设计](../v0.2.2/language-contract.md#多端同步与确认)使用稳定语义键，默认简体中文，支持英文和繁体中文（台湾）。审批打开后固定本次语言和原文。客户端切换语言不能更改验收修订、模型路由或计费。
- 复用 Alpha.3b 的 CTSK 8 与暂停语义。V0.2.3 不预先指定下一版数据库编号。涉及新增持久记录的批次，先提交兼容、迁移、恢复与回退证据。具体见 [Runtime 契约](runtime-contract.md)。
