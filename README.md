# Centaurus

**[Windows ChatGPT 多步自主执行 v2.9.0-preview.12](docs/v2/v2.9/chatgpt-loop-preview.md)** · 个人项目里点「ChatGPT 规划」，采纳并保存计划后选择「多步自主执行」。ChatGPT 逐轮根据本机工具的统计结果决定下一步，最终成果由你验收。无需画布或本机模型。

**[Windows 本机工具发现 v2.9.0-preview.11](docs/v2/v2.9/tool-discovery-preview.md)** · 在「画布工作台 → 任务中心」打开已验收的资料检查或报告，点「让模型规划下一步」，试试「统计清单」和「排查覆盖缺口」。可按授权排除无法覆盖的资料并重新预览一次，原件不变。

**[Windows ChatGPT 项目规划 v2.9.0-preview.10](docs/v2/v2.9/chatgpt-project-preview.md)** · 在个人项目点「ChatGPT 规划」，输入目标并核对发送内容。采纳并保存计划后，在本机确认执行，最后到任务中心验收。全程无需画布。

**[Windows 多步工具预览 v2.9.0-preview.9](docs/v2/v2.9/tool-loop-preview.md)** · 在「画布工作台 → 任务中心」打开已验收的资料检查或报告，点「让模型规划下一步」。本机模型根据每步结果选择获准的工具，保存报告前单独确认。

**[Windows 本机任务预览 v2.9.0-preview.8](docs/v2/v2.9/project-tasks-preview.md)** · 首页点「填入示例」→「预览并执行」→「确认执行」，核对生成的清单后点「验收通过」。也可选文件生成资料覆盖报告、静态检查源码或对比两版生成补丁。全程无需画布或模型账号。

**[v2.9 候选架构](docs/v2/architecture-v2.9.md)** · 从首页直接发起任务，按项目（Space）管理工作，按需创建画布。参见[任务与项目契约](docs/v2/v2.9/task-space.md)和[无画布验收场景](docs/v2/v2.9/acceptance.md#项目与任务)。

**[Windows 个人试用 v2.9.0-preview.7](docs/v2/v2.9/p0-c/preview.md)** · Work 可用 ChatGPT 规划资料报告或检查任务。验收工具结果后，点「根据结果继续」，授权本机模型写稿、复核和自动返工。已有合格结果可直接试用，不消耗套餐额度。首次确认向 ChatGPT 发送会升级个人库。

**[桌面预览 v2.8.0-preview.1](docs/v2/phase-2/g0-preview.md)** · [实际首页](docs/ui/runtime/home.png) · [任务验收](docs/ui/runtime/writing.png)　Centaurus 已接入本机工作空间。Work 与 Coding 在同一首页切换。工程执行的 [G0 六项离线契约](docs/v2/phase-2/g0-verification.md)已通过开发自测。

**[v2.8 本机验证与剩余验收](docs/v2/phase-2/local-verification.md)** · 已验证隔离准入、两轮回归、审批与恢复的离线逻辑。G1 等待专用实验环境，G2 真实工程执行和 G3 原目录写回继续关闭。

**[界面交互稿](docs/ui/centaurus.html)** · [设计说明](docs/ui/README.md) · [首页预览](docs/ui/screens/home.png) · [应用图标](docs/ui/centaurus.svg)　Centaurus 是个人桌面 Agent Harness 的产品名。HTML 仅供离线体验示例任务，真实决定在桌面应用中完成。

**[当前架构 · v2.8](docs/v2/architecture-current.md)** · [架构决策记录](docs/v2/architecture-decisions.md) · [实施与验收矩阵](docs/v2/implementation-matrix.md)　补齐历史需求前，先核对有效决策、现有实现与放行条件。

桌面 Agent 的架构蓝图、Phase 1 契约与本机原型。按目标架构，个人区首次启动无需企业账号，可连接 ChatGPT 套餐、使用 OpenAI 或 Google Gemini API Key、接入兼容服务、选择本机模型或稍后配置。企业区使用独立的 SSO 和 Gateway。两者共用 Electron + React + TypeScript 客户端与 Rust `agent-daemon`，数据和凭据分别保存。

**[架构 v2.8 · 工程执行与隔离验证](docs/v2/architecture-v2.8.md)** · [执行契约](docs/v2/phase-2/project-execution.md) · [安全评审](docs/v2/phase-2/security-review.md) · [验收 E01–E33](docs/v2/phase-2/acceptance.md)　[本版设计已封存](docs/v2/phase-2/BASELINE.md)。Docker 工程执行和原目录写回尚未开放。

**[架构 v2.7 · 轻量运行时与插件](docs/v2/architecture-v2.7.md)** · **[v2.6 任务知识](docs/v2/architecture-v2.6.md)** · **[定版基线 v2.5 · Work 与 Coding](docs/v2/architecture-v2.5.md)** · **[工作区身份与模型授权](docs/v2/phase-1/identity.md)** · **[Phase 1 契约与验证入口](docs/v2/phase-1/README.md)**

v2.7 设计让 Work 与 Coding 按需使用插件，由同一个 Rust 核心管理授权、预算、恢复与验收。可从[九项决策](docs/v2/architecture-v2.7.md#13-插件架构的九项决策)、[插件契约草案](docs/v2/phase-1/plugins.md)和[验收 P01–P20](docs/v2/architecture-v2.7.md#811-插件建设顺序与验收)了解边界。DSH 仅考虑可移植内容，不引入 Cordis。[v2.7.1 桌面预览](docs/v2/phase-1/plugin-preview-271.md)支持资料检查、受限 Wasm 海报排版、离线模型包导入和空闲索引回收。[v2.7.0](docs/v2/phase-1/plugin-preview.md)记录首版的工具发现和进度增量。[v2.7.2](docs/v2/phase-1/plugin-preview-272.md)新增个人技能库和可选的本机文件夹连接。技能导入一次，各画布独立选择启用版本。第三方可执行插件安装尚未开放。

**一套本地核心，两种工作模式，共享持续进化能力。** v2.6 沿用 v2.5 的定位，设计 Work 与 Coding 如何主动查找知识、识别强制规则、按原标准返工并追溯交付证据。见[任务知识契约草案](docs/v2/phase-1/task-knowledge.md)与[验收场景 K01–K20](docs/v2/architecture-v2.6.md#810-知识驱动的任务验收)。这些增量尚未进入桌面预览。

**[试用 v2.5 桌面预览](docs/v2/phase-1/desktop-modes.md)**　右侧「AI 管家」可切换 Work 与 Coding。Work 可核对文档覆盖率。Coding 可在[项目工作区](docs/v2/phase-1/desktop-modes.md#项目工作区)按目标检索已授权目录、定位符号、查看依赖并选择源码。可对比两份源码，也可用[本机 AI 改代码](docs/v2/phase-1/desktop-modes.md#本机-ai-改代码)自动定位单行，或[选择多份文件和修改区间](docs/v2/phase-1/desktop-modes.md#多行和多文件)生成一份项目补丁。只读参考文件不进入补丁。可选[函数隔离验证](docs/v2/phase-1/desktop-modes.md#函数隔离验证)，对照运行所选 JS/TS 快照的原版和修改版。未通过可限次返工，审查通过后由用户验收。不会写回项目。桌面预览使用独立的本机资料目录。

v2.5 让 [Work 和 Coding](docs/v2/architecture-v2.5.md#37-work-与-coding-工作台) 共用本地核心。工作线提供默认值，每项任务固定自己的工作方式、输入和验收条件。Work 核对资料与业务结果，Coding 核对代码差异与测试证据。两者按已验收的具体版本[协作](docs/v2/architecture-v2.5.md#65-跨模式任务协作)，各自核验权限。

可从[一份月报如何成为可复用工具](docs/v2/architecture-v2.5.md#88-从一次月报到可复用工具)了解流程。首版目标支持读取项目快照、生成补丁和用例，任意项目构建与测试留到隔离执行阶段。详见[任务模式契约](docs/v2/phase-1/task-modes.md)与[验收 D01–D15](docs/v2/architecture-v2.5.md#89-双模式建设顺序与验收)。

[v2.4 个人智能工作空间](docs/v2/architecture-v2.4.md)以 [AI 管家](docs/v2/architecture-v2.4.md#34-ai-管家与任务中心)统一管理任务与提醒。[资料空间](docs/v2/architecture-v2.4.md#35-资料空间)保存可跨会话引用的版本，[无限画布](docs/v2/architecture-v2.4.md#36-无限画布)支持框选素材、派发任务和对照成果。[多媒体生成](docs/v2/architecture-v2.4.md#411-多媒体生成)按能力接入服务，[Mini App](docs/v2/architecture-v2.4.md#55-mini-app-插件)通过插件提供。企业区通过[执行权交接](docs/v2/architecture-v2.4.md#64-端云协同)接入已有服务端 Harness。

这些是产品设计目标。可从[发布会主视觉示例](docs/v2/architecture-v2.4.md#87-贯通示例与发布边界)查看完整流程，或按[建设顺序与 W01–W15](docs/v2/architecture-v2.4.md#86-工作空间建设顺序与验收)核对实施范围。当前仓库包含下方的 v2.3 离线内核、[桌面原型](apps/desktop/web/app.tsx)和[知识原子](docs/v2/phase-1/knowledge-atoms.md)。v2.5 已支持同画布内逐项交付、人工验收与前置成果引用。自动拆分混合任务、隔离执行与跨端协作仍在设计中。

v2.3 加入[多模型协同与迭代验收](docs/v2/architecture-v2.3.md#47-多模型协同与迭代验收)。高能力模型负责规划、关键决策和逐项审查，低成本模型负责执行、测试和修正。Kernel 保留原验收标准，按轮核验证据，管理返工次数和任务总预算。

## 运行 v2.3 本地内核

在仓库根目录使用 Rust 2021 工具链、Cargo 和可编译内置 SQLite 的 C 工具链。Windows 离线验证使用 Rust 1.88。首次构建需取得锁定的依赖。

```shell
cargo run --locked -p agent-daemon -- review-demo
cargo run --locked -p agent-daemon -- review-demo --repeat-bug --max-rework 2
cargo test --locked --workspace --all-targets
```

第一条运行旧接口兼容性案例。首轮已运行的 3 个测试全部通过，但缺少旧接口留空用例。第二轮修正后运行 4 个测试，逐项复验通过。第二条让缺陷持续存在，首次提交加两次返工后得到 `Rejected`。命令使用真实 Rust 编排与内存 SQLite，两个模型均为确定性替身，不联网、不收费、不执行项目脚本。详见[运行时契约与接入边界](docs/v2/phase-1/review-runtime.md)。

## 一项任务如何验收

用户要求汇总 40 份报表，其中 2 份加密。即使已经生成报告，系统仍应显示「已交付，覆盖 38/40」。执行状态为 `completed`，验收结论为 `partial`。用户可以补齐输入或确认调整范围。缺少解密权限不会降低技能评分。

| 关注点 | 设计与样本 |
|---|---|
| 测试全绿却破坏旧接口兼容性时，如何发现、返工和复验 | [v2.3 接口校验示例](docs/v2/architecture-v2.3.md#410-旧接口允许参数留空的验收示例) |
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

当前交付包含四个 Rust crate、离线命令、建表和迁移脚本及契约测试。桌面原型使用本机专用通信通道。目标常驻服务、完整工具权限链、真实提供商和企业平台联调仍需单独验证。

## 版本与历史资料

[v2.2 蓝图](docs/v2/architecture-v2.2.md)保留为基线。v2.3 的[验收场景 R01–R10](docs/v2/architecture-v2.3.md#83-phase-1-验收场景)已有[离线集成测试](crates/agent-daemon/tests/review.rs)，真实多模型端到端验收仍需独立证据。

[v2.1 冻结蓝图](docs/v2/architecture-v2.md) 保持原文。配套的[初版 Phase 1 契约](https://github.com/Dingwenlong/Agent-Harness/tree/9becf2431e39abe4a84c945f131b9d5c97c4650e/docs/v2/phase-1)可按提交查阅。

[早期架构](docs/v1/architecture.md)、[主规格 v20](docs/桌面Agent最小设计/主规格文件.md)、[旧版 API 拆分](docs/v2/minimal-api-breakdown.md) 和[角色时序图](docs/角色时序图/)用于追溯设计背景。
