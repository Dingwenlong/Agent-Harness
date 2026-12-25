# Centaurus V0.2.3 · 终端、移动端与自托管 Cloud Runtime

[架构与决策 AD39–AD48](architecture-v0.2.3.md) · [Runtime 契约](../v0.2.1/runtime-contract.md) · [客户端与集成契约](client-contract.md) · [终端与手机契约](terminal-mobile.md) · [自托管](self-hosted.md) · [云端 Bot 与 Routine](cloud-bots.md) · [验收清单](acceptance.md) · [多端原型说明](../ui/v0.2.3/README.md) · [打开原型](../ui/v0.2.3/index.html)

**版本状态**　[原设计与增补](../regression/design-freeze.md#冻结后增补)明确本版六阶段交付顺序。AD39–48 中的本版能力待实施和实机验收。三语离线原型只演示合成工作，不启动服务、不配对真实设备、不产生费用。

**从一次工作到长期委托。** 在[终端](../ui/v0.2.3/index.html#cli)连续问答或运行脚本，用[手机遥控](../ui/v0.2.3/index.html#mobile)在线电脑的原任务。想在电脑关机时继续做事，先连接[自己的服务器或 NAS](../ui/v0.2.3/index.html#host)，在云空间[另建并验收任务](../ui/v0.2.3/index.html#cloud)。验证过方法后再配置[云端 Bot](../ui/v0.2.3/index.html#cloud-bot) 和[例行任务](../ui/v0.2.3/index.html#cloud-routine)。切换入口不转移本机资料、账号、预算或权限。

用户可以在 VS Code 选中一段代码发起检查，授权后台继续后关闭编辑器，在本机浏览器查看进度，再在桌面驾驶舱核对同一份结果。只装 Rust Runtime 的用户也能在浏览器完成已开放的本机任务。其他 Harness 可以按授权查询知识、使用工具或委派一项有明确交付标准的工作。

**会话历史增补。** R3 在本人浏览器重建获准的参考清单，R4 允许受信编辑器定位原对话，R5 核验外部 Agent 和 SDK 无私人历史读取能力。详见[跨端对话历史](client-contract.md#跨端对话历史)及 [CTX-09–10](acceptance.md#会话历史)。

**离线走查。** 分别验证[关闭前台与逐任务许可](../ui/v0.2.3/pages/background.md)、[首包丢失与重新配对](../ui/v0.2.3/pages/recovery.md)、[只读、委派与撤权](../ui/v0.2.3/pages/delegation.md)和[会话内交互预览](../ui/v0.2.3/index.html#preview)。所有案例使用合成状态，不启动服务、不产生实际费用。

**首条浏览器验收路径。** [V0.2.1 R1-01](../v0.2.1/acceptance.md#r1-rust-runtime-独立化) 用隔离客户端验证[本机清单示例](../../README.md#在本机整理清单)，R3 再用浏览器复验同一流程。在没有 Electron、Node.js 和模型账号的电脑上，用户打开 Lite，配对浏览器，提交四行含一项重复的清单。结果应按首次出现的顺序保留三项。用户核对证据并在 Rust 提供的本机确认界面收下结果，重启后仍能找到同一任务和验收记录。

## 产品交付

| 交付 | 用户获得的能力 | 设计依据 |
|---|---|---|
| Centaurus CLI | 当前目录绑定、交互多轮、脚本管道、查看证据、跟随与停止 | [AD43](architecture-v0.2.3.md#ad43-命令行工作) |
| Centaurus 移动端 | 同一入口区分遥控本机与独立云任务，分别登记、单独启用 | [AD44](architecture-v0.2.3.md#ad44-手机遥控) · [AD45](architecture-v0.2.3.md#ad45-云端独立任务) |
| 自托管 Cloud Runtime | 用户管理独立云实例、云空间与执行资源。电脑关机时主机仍须在线 | [AD46](architecture-v0.2.3.md#ad46-自托管-cloud-runtime) |
| 云端 Bot 与 Routine | 云项目内建立职责、试跑、授权，按时间或事件产生待办，符合单独许可时自动完成工作 | [AD47](architecture-v0.2.3.md#ad47-云端-bot) · [AD48](architecture-v0.2.3.md#ad48-云端-routine) |
| Centaurus Web | 本机浏览器使用共用的 React 工作空间，查看驾驶舱、发起任务、跟进和验收 | [AD39](architecture-v0.2.3.md#ad39-本机浏览器版) |
| Centaurus for VS Code | 选区提问、代码检查、查看进度和差异、定位证据、核对原任务 | [AD40](architecture-v0.2.3.md#ad40-vs-code-插件) |
| Centaurus MCP Server | 让获准的外部 Harness 使用单项能力或委派长任务，按引用查询结果 | [AD41](architecture-v0.2.3.md#ad41-mcp-server) |
| 对外发布 TypeScript SDK | 第三方应用复用内部客户端的调用、错误与事件语义，仅使用受限子集 | [AD42](architecture-v0.2.3.md#ad42-typescript-sdk) |

## 会话内交互预览

沿用 [V0.2.2 B5 的 BOT-38](../v0.2.2/designer-learning.md#会话内交互预览)。用户可以在已配对的 Web 对话里调报告布局，把修改意见带回原对话草稿。在 VS Code 中可核对提交时的证据。MCP 与第三方 SDK 只能取得各自独立委派获准交付的内容。各端按 R3–R5 分批复验，沿用原有编号。

[切换四个客户端](../ui/v0.2.3/index.html#preview) · [页面设计](../ui/v0.2.3/pages/preview.md) · [权限与回退](client-contract.md#会话内交互预览) · [联合检查](acceptance.md#会话内交互预览联查)

## 实施顺序

先完成 [V0.2.1 Runtime 与内部 SDK](../v0.2.1/README.md#实施顺序)和 [V0.2.2 B1–B6](../v0.2.2/README.md#实施顺序)。本版按下表开发，每阶段保留上一阶段可用路径。沿用原 41 项，增加自托管 6 项、云端 Bot 与例行各 6 项，共 [59 项](../regression/v0.2.3.md)。编号用于回查，[交付顺序](../regression/integration.md#统一顺序)以阶段为准。

| 阶段 | 首次交付 | 放行条件与退路 |
|---|---|---|
| 1 · CLI 命令行工作 | 先在当前目录连续问答，再用脚本提交并查单 | CLI-01–06。退出跟随不停止任务，停用后可回桌面 |
| 2 · 手机客户端与本机遥控 | 配对设备、限权查看、在线控制与撤销 | MOB-01–06。断线不排队，关闭远控保留本机工作 |
| 3 · 自托管 Cloud Runtime | 在自有主机初始化独立实例，核对身份和空间，验证资源隔离、停机与恢复 | HOST-01–06。先验证服务，任务、Bot 和触发默认关。失去唯一写入证明时停止认领 |
| 4 · 云端独立任务与成果验收 | 电脑关机，手机从云端版本新建，退出后继续，重连凭原引用验收 | CLOUD-01–06。停新派发，保留账本、回执和原结果。无需 Bot |
| 5 · 云端 Bot 与 Routine | 先创建、试跑和激活云成员，再登记例行。默认提醒，另批有限自动执行 | CBOT-01–06、CRUN-01–06。关闭例行后仍可手动委托，关闭成员后可回到单次任务 |
| 6 · Web、VS Code、MCP 与外部 SDK | R3 本机单项目浏览器 → R4 本地编辑器选区与证据 → R5 标准流 MCP 及第三方 SDK | R3–R5 共 13 项、INT 8 项、CTX-09–10 共 2 项。逐端放行、分别停用。外部登记无云管理权限 |

第六阶段沿用原 R3 → R4 → R5 次序。Web 保留无 Electron 部署，MCP 无需开启 Web。三语、审批冻结和证据原文贯穿六阶段。候选发布前完成[跨版本联合验收](acceptance.md#跨版本联合验收)，INT-08 只计一次。各条路径独立开关，本机 CLI、远控、Web 和桌面不强制登录云端。

**本版边界。** 云端优先自托管。官方托管云、商业计费平台和完整企业私有云留待后续版本。当前仍须记录实际模型和计算资源用量、限制预算并结算在途请求。自托管不代表模型免费。

## 版本衔接

- [V0.2 开发线](../v0.2/README.md)提供任务身份、增量投影、原动作回执与扩展目录基础。支持登记、阅读和分发的资源仍需单独取得执行资格。
- [V0.2.1 独立 Runtime 与内部 SDK](../v0.2.1/architecture-v0.2.1.md)提供执行、确认、恢复与内部类型契约。新客户端不得建立第二份任务库。
- [V0.2.2 驾驶舱、Bot 与例行任务](../v0.2.2/README.md)决定任务展示和职责边界。不同客户端进入同一任务详情。没有真实 Bot、触发或分派记录时不推断。
- [V0.2.1 软件语言设计](../v0.2.1/language-contract.md#多端同步与确认)决定自有界面与可信审批的文案。协议、证据、模型输入和回执使用原值。
- 本机接入沿用 Windows x64、同一系统用户边界。手机通过单独配对的出站通道，云任务使用单独授权的执行服务。本机 Web、MCP、原生 IPC 和终端均不向局域网或公网开放。不新增远程工作区代理、企业依赖、自动开机服务或任意工程写回。
