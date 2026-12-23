# Centaurus

<img align="right" src="docs/ui/centaurus.png" width="72" height="72" alt="">

Centaurus 是一款面向个人的桌面 Agent Harness。你可以用本机工具整理资料、检查代码，也可以让 ChatGPT 根据每一步的结果继续规划。**任务按项目（Space）组织，无需创建画布，最终成果由你验收。**

**Windows x64 · [V0.2.0-alpha.6 内部基线](docs/v0.2/beta.md)**　[快速开始](#快速开始) · [数据与权限](#数据与权限) · [开发与验证](#开发与验证) · [文档导航](#文档导航)

本次重新编号，原 v2.9 对应 **[V0.1 Beta](docs/v0.1/README.md)**，原 v3.0 的规划归入 [V0.2](docs/v0.2/README.md)。旧预览的版本号与验收记录保留，协议和资料库格式不随产品改名。

## 选择一种工作方式

| 想做什么 | 从哪里开始 | 需要什么 |
| --- | --- | --- |
| [在本机完成任务](#在本机整理清单) | 在首页描述整理清单、生成资料覆盖报告、检查源码或对比版本的目标，按需添加文件 | 无需账号、模型或画布 |
| [在会话中跟进工作](docs/v0.2/alpha.2.md) | 从输入框添加文件，在会话中查看执行清单。选中已发送的文字即可引用或加入个人标记 | 引用需本人确认。标记仅保存在本机，侧问当前只保留独立草稿 |
| [查看与暂停任务](docs/v0.2/alpha.3b.md) | 打开「Agent 控制台」查看进度。支持暂停的任务可在详情中暂停或继续，已发出的请求仍可结算。含画布选择的项目用「刷新」重新核对 | V0.2 开发版，限当前有权项目。V0.1 Beta 在 `main` 维护 |
| [从文件提炼知识](docs/v0.1/contracts/folders-and-knowledge.md) | 从「资料库 → 文件与成果」导入文件并点「提炼知识」，或在画布上连接文件夹，选中资料后点「摘录知识」 | 原文分段和表格摘录在本机完成。核对原文并确认后，相关任务可引用 |
| [让 ChatGPT 逐步规划](#用-chatgpt-规划资料报告) | 个人项目不选画布，从会话打开「ChatGPT 规划」，采纳并保存计划后，选择本机单步或多步自主执行 | Windows 个人 Beta 版、ChatGPT 套餐授权和已选模型 |
| [使用 API Key](#使用-api-key) | 在「设置 → 模型与授权」配置 OpenAI、Claude、Gemini 或 DeepSeek，核对发送内容和工具回传 | 当前项目与会话许可、对应厂商的 API Key 和额度 |
| [记住偏好或复用方法](#让会话记住偏好或提炼技能) | 左下角「个人空间」管理记忆和偏好，会话内用「会话偏好」或 `/learn` | 仅从已验收的记录提炼技能 |
| [使用内置任务能力](docs/v0.1/contracts/task-space.md) | 在「项目设置」启用资料检查、逐份摘要或排版海报。选定输入后可从首页或画布发起，交付后统一验收 | 各项目分别授权。内置能力无需登录 |
| [管理项目扩展](docs/v0.2/alpha.4.md) | 「扩展中心」分为插件、Skill、迷你应用和小工具。点「管理目录」选择发现范围，核对版本后按项目启用 | 外部版本仅可登记和在本机阅读。迷你应用沿用原工作区开关 |

**首次复验请使用[独立资料目录](docs/v0.2/alpha.4.md)。** 从 Alpha.3b 升级沿用 CTSK 8。更早的任务库首次绑定会升级至 CTSK 8，旧程序无法直接打开。切换已有资料前请先停止所有写入并验证完整备份可恢复。首次连接时会核对旧模型账本和内容来源，保留历史与待结算动作。旧版自定义模型密钥需要在 Windows 安全输入窗口重新录入。[查看迁移和恢复边界](docs/v2/phase-1/storage.md)

## 快速开始

### 从文件提炼知识

在「资料库」选择项目，点「导入文件」添加 TXT、Markdown、Word、Excel、CSV 或文字版 PDF。导入仅保存原件。在「文件与成果」预览最新文本并点「提炼知识」，应用在本机摘录段落或表格行，切换到「知识笔记」供你核对出处、修改和确认。

批量处理可从「知识笔记」选择最多 16 份入库资料。默认只在本项目生效，明确选择「个人通用」并确认后才可跨项目引用。[资料库设计](docs/ui/v0.1/resource-library.md)

也可在「新对话」添加文件并输入「帮我把这份文件整理成知识，存入项目知识库」。经常使用同一目录时，在画布点「更多 → 连接本机文件夹」，双击卡片选择资料。监听只提醒变化，读取文件仍需逐份确认。[查看版本更新、知识引用和文件限制](docs/v0.1/contracts/folders-and-knowledge.md)

### 搜索工作区

点击顶部「搜索工作区」或按 **Ctrl + K**，输入名称或相对路径，按 **Enter** 打开。试试 `*.md`、`type:成果` 或 `path:src ext:ts;tsx !test`。搜索只使用当前工作区可见的记录与已授权的文件列表，不扫描全盘，不检索文件正文。[搜索语法与授权范围](docs/archive/v2/v2.9/workspace-search-preview.md)

### 在本机整理清单

已有 Windows Beta 包时，保留完整目录并打开 `Centaurus.exe`。如果刚克隆仓库，请先[从源码启动](#从源码启动)。 以下按统一首页说明。旧预览包的分步入口见文末对应版本记录。

1. 在「新对话」中不关联画布，也不选云端模型。将以下四行一起粘贴到输入框。

   ```text
   检查安装包
   核对版本
   检查安装包
   准备发布清单
   ```
2. 点击发送，在本机预览中核对项目、操作和验收条件，确认是整理清单后点「确认执行」。
3. 检查生成的 Markdown 清单。清单应保留 3 项，按首次出现的顺序排列。
4. 在任务详情查看结果，展开「核对依据」检查输入与执行证据，再选「满意，收下结果」或「不满意」。之后可在「任务记录」重看结果或导出副本。

### 查询任务与复用成果

在「任务记录」按项目或关联画布筛选。一个任务可以同时出现在多张画布的筛选结果里，在全部任务中只算一次。从详情返回会保留筛选条件。任务执行完成后，请核对证据，一次决定覆盖本次交付的整组成果。

从「资料库 → 文件与成果」（统一管理当前项目的任务成果、笔记与导入资料，支持筛选「全部 / 成果 / 文档 / 图片 / 收藏 / 全部版本」及一键加入项目画布）复用已验收版本。上游撤回后，失效版本仍按当前读取权限保留历史，不能用于新任务。重新打开相关草稿时，请确认移除失效引用、核对其余输入，再选择有效版本。

### 在主窗口使用 ChatGPT

在「设置 → 模型与授权 → OpenAI → Token Plan 授权」连接账号并关联可用模型后，点「ChatGPT 文本任务」。文本任务、规划和历史记录都在 Centaurus 主窗口内打开。未连接账号或未选模型时，可点「查看本机文本记录」。打开任务页不会发送请求，也不会带入工作区草稿和附件。

普通文本在输入页显示项目、会话、授权状态和附带指令。首次点击「授权并发送」开启当前项目和会话的云端模型权限，并发送这一次请求。已授权时点击「发送」或按 Ctrl + Enter 直接发送，不再弹出核对窗。可在项目规则中撤销授权。历史记录、文件和画布不会自动附带。

点「返回工作台」可回到设置，保存的回答或计划可在对应页面继续处理。规划、协作、工具执行和成果验收保留各自的确认步骤。

需要多模型协作时，在新开的文本任务中选择「协作任务」。GPT-6.3-Astra 规划和逐项验收，GPT-6.2-Sol 执行和返工。两种模型都需在当前账号目录中可用。每次请求单独预览并确认。新任务允许返工 0 至 2 次，含首轮最多 3 轮、共 7 次请求。可在附加要求中手填 TypeScript 示例和函数用例，应用会把它们纳入发送预览并在本机核验候选。打开历史记录不会续跑。

### 使用 API Key

打开 Windows 个人 Beta 版，在「设置 → 模型与授权」选择 OpenAI、Claude、Gemini 或 DeepSeek，点「配置 API Key」。每家可关联 1–32 个模型 ID。OpenAI 的 API Key 与 ChatGPT 套餐分别授权、分别计费，切换模型不触发推理。只在单独的 Windows 原生窗口输入密钥。每家可保存一组，更新模型时可留空沿用原密钥。Rust 守护进程使用 Windows DPAPI 保护密钥，保存配置不会测试密钥或发起推理。

在「模型任务」输入目标，例如「请用计算工具求出 128 × 36，再减去 800」。展开「本次工具」，设置计算、统计、分组和工具发现的权限。默认逐步确认，可改为本次允许或关闭全部工具。点「核对并发送」，按当前项目和会话授权。每家 API 账户分别计费，单次任务最多 6 轮请求。结果不明时先核对厂商账单，应用不会自动重发。

如需查看资料，勾选文件片段、目录或本机知识，再从系统窗口选择。文件仅支持本机 UTF-8 文本，单份上限 4 KiB。目录只列第一层，最多 32 项。文件片段与目录名每次回传都需确认，获准内容可能在同一任务后续请求中复用。知识匹配结果仅在本机展示。[查看范围和限制](docs/v0.1/contracts/personal-models.md)

### 让会话记住偏好或提炼技能

点左下角 **个人空间**，可以添加、编辑和移除个人记忆，设置本机任务默认的回答详略和呈现形式。各项目共用这两项默认值，会话里单独设置的选项优先。个人记忆只保存在本机，不会自动出现在其他项目或云端请求里。

例如，添加「我的读者是产品经理，技术术语请附上解释」。打开一个已有会话，回到「个人空间」，点 **带入会话**，核对并保存为本机偏好。这会替换该会话原来的自定义要求。以后修改或移除这条个人记忆，已保存的会话副本和本机历史版本会保留。

在输入框下打开 **会话偏好 → 管理本会话**，查看摘要和偏好、撤销不合适的推断，或切换混合学习与深度辩证。你可以直接写下自然语言要求，也可以对已验收任务记录纠正。两项独立验收出现相同要求后，系统可将其作为本机参考。撤销后不会自行恢复。

要分析反复出现的问题，点「用 ChatGPT 复盘」，另写一个已脱敏的案例，例如「两次月报对退款的处理不一致，下次怎么核对」。确认发送前可阅读完整请求。每次使用一次套餐请求，不会自动附上任务原文、历史纠正或技能。采纳回答后，点「带回建议」。

- 选择「填入本机偏好」可修改建议，确认保存后才会生效。
- 选择「查看技能核对项」，选一项已验收的任务，勾选需要的检查步骤，再核对并发布。模型回复原文不会写进技能。
- 取消或仅采纳复盘回答不会改变记忆和技能。格式不完整时保留原文，不自动重试。

验收任务后，点「存为常用模板」，或在对应会话输入 `/learn` 选择一条已接受的记录。核对方法草案，再确认发布。新版本保留旧归档，加载后只作本机参考。要让云端模型参考你的方法，可以另写一段脱敏的偏好或技能提示，保存草稿后点「核对并授权」。每条最多 240 字，仅限当前会话。普通文本请求会在发送前展示系统提示，改稿或撤权后旧许可失效。摘要、推断和技能原文留在本机，技能脚本关闭。[查看学习与撤销规则](docs/v2/phase-1/learning.md)

### 用 ChatGPT 规划资料报告

在个人项目新建任务，不关联画布、不添加附件，从模型下拉选择 ChatGPT，输入「规划资料报告」并发送。在会话中点「ChatGPT 规划」，在主窗口的任务页输入实际目标。本地草稿不会自动带入。

> 请把我选的文件整理成资料覆盖报告，统计输入规模。如果有重复正文，就合并并保留每份资料的来源。

1. 点「核对并发送」。收到计划后，点「采纳回答 → 保存到个人项目」。
2. 选择「多步自主执行」，再选两份文件名不同、正文相同的测试文本，点「授权并开始」。
3. 查看模型是否根据重复份数选择合并，检查最终报告能否追溯到两份原件。[查看早期操作示例和停止规则](docs/archive/v2/v2.9/chatgpt-loop-preview.md)

Windows 个人 Beta 版退出时，可为已授权的多步计划选择「继续任务并退出」或「停止任务并退出」。前者由 Rust 守护进程在原时限内继续运行。重新打开同一版本，到「任务记录」查看进度、暂停、停止或验收。普通文本、协作任务和 API Key 调用不会随之获得后台权限。

## 数据与权限

- **本机任务**使用选定的文件快照。首页文档附件按提取后的文本计算，每份最多 128 KiB。更大的文档可以直接在「资料库」导入。任务预览会列出匹配的有效知识，验收时可核对引用版本。静态检查不运行代码，生成补丁不改动原件。明确要求验证且配置用例后，在隔离环境中核验选定的 JS 或 TS 函数。
- **ChatGPT 规划**需要确认发送目标。保存后的计划默认在本机单步执行。另行授权多步执行后，每轮会发送原目标、任务类型、固定说明、可选动作和步骤统计。应用不会自动附带文件名、路径、文件或成果正文。
- **多步授权**最多追加 6 次套餐请求，限时 10 分钟。执行中可以停止，已发出的请求可能消耗额度。开始后中断的计划不能重跑。实际消耗以当前账号的用量记录为准。
- **尚未开放**的功能包括 Docker 工程执行、原目录写回和第三方可执行插件安装。[查看本机验证与剩余验收](docs/v2/phase-2/local-verification.md)

## 开发与验证

桌面端使用 Electron、React 和 TypeScript。一个常驻 Rust `agent-daemon` 承接任务、内容和模型请求，内核负责步骤推进，`project-tasks/tasks.sqlite3` 统一记录任务与模型账本。内容库保存资料、画布与旧任务结算。[桌面入口](apps/desktop/web/app.tsx) · [Rust 工作区](Cargo.toml)

### 从源码启动

在 Windows x64 上安装 Rust、MSVC C++ 构建工具、Node.js 和 npm。用 PowerShell 打开仓库根目录，依次执行以下命令。

```powershell
cargo build --release --locked -p agent-daemon
Set-Location apps/desktop
npm ci
npm run build
npm start
```

`npm start` 和 `npm test` 会校验桌面构建与实际启动的守护进程。若版本、协议、CTSK 版本或文件摘要不一致，请在仓库根目录依次执行 `cargo build --release --locked -p agent-daemon` 和 `npm --prefix apps/desktop run build`。

`npm start` 可体验本机任务。联网模型需要打包后的个人版。退出开发窗口后，在 `apps/desktop` 目录执行 `npm run package:personal`，然后打开仓库下的 `target/desktop-v0.2.0-alpha.6/Centaurus.exe`。打包目录须尚不存在。此包未签名。

Windows 个人版沿用原有的 `%LOCALAPPDATA%\Centaurus 2.9 Preview` 数据目录，保留已有项目、对话和授权。开发版及显式隔离的测试目录保持独立。

内置查重、摘要、原文摘录和代码核验可独立使用。旧版的本机模型写作、自动代码修订和模型复核已停用，原有资料及任务不会自动转交给联网模型。

<details>
<summary>运行 Rust 工作区测试、桌面回归和离线契约检查</summary>

先完成上方构建，再从仓库根目录运行。

```powershell
cargo test --workspace
npm --prefix apps/desktop test
npm --prefix apps/desktop run test:legacy
```

[内核验收演示](docs/v2/phase-1/review-runtime.md)使用确定性模型替身和内存 SQLite，不联网。第一条命令演示发现旧接口兼容性缺陷并返工通过，第二条演示耗尽返工次数后拒绝交付。

```powershell
cargo run --locked -p agent-daemon -- review-demo
cargo run --locked -p agent-daemon -- review-demo --repeat-bug --max-rework 2
```

Phase 1 离线检查需要 Python 3 和支持 JSON、FTS5 的 SQLite。

```powershell
python -B docs/v2/phase-1/check_identity.py
python -B docs/v2/phase-1/check_tasks.py
python -B docs/v2/phase-1/check_storage.py
python -B docs/v2/phase-1/check_gateway.py
python -B docs/v2/phase-1/check_provider_auth.py
```

</details>

## 文档导航

跨版本开发及验收请先查[三版设计基线](docs/regression/design-freeze.md)、[跨版本实施总纲](docs/regression/integration.md)、[产品能力继承与回归矩阵](docs/regression/README.md)和[版本演进规范](docs/regression/evolution.md)。执行 `python docs/regression/check.py` 自动核对八张表的 506 项场景，按 [V0.2.1 核心](docs/regression/v0.2.1.md)、[V0.2.2 驾驶舱与 Bot](docs/regression/v0.2.2.md)、[V0.2.3 多端与联合验收](docs/regression/v0.2.3.md)依次开发，三语贯穿各版。矩阵检查只核对设计与证据索引，运行验收另行取证。

[V0.1 Beta 现行总稿](docs/v0.1/architecture-v0.1.md)与[架构决策](docs/v0.1/architecture-decisions.md)规定任务和模型边界。工程执行仍遵循 [v2.8 封存决议](docs/v2/phase-2/BASELINE.md)。核对已实现能力请看[当前架构](docs/v0.1/architecture-current.md)与[实施矩阵](docs/v0.1/implementation-matrix.md#当前运行时)。[交互规格](docs/ui/v0.1/workspace-spec.md)和[历史版本](docs/archive/README.md)单独维护。

| 主题 | 阅读入口 |
| --- | --- |
| 项目、会话、任务、画布与成果 | [核心对象与任务契约](docs/v0.1/contracts/task-space.md) · [统一任务验收场景](docs/v0.1/contracts/acceptance.md#项目与任务) · [个人模型](docs/v0.1/contracts/personal-models.md) |
| 执行与验收 | [角色分工](docs/v2/phase-1/task.md) · [执行与恢复](docs/v2/phase-1/execution.md) · [任务模式](docs/v2/phase-1/task-modes.md) · [经验治理](docs/v2/phase-1/learning.md) |
| 账号与模型 | [工作区身份](docs/v2/phase-1/identity.md) · [模型授权与计费](docs/v2/phase-1/provider-auth.md) · [路由规则](docs/v2/phase-1/gateway.md) |
| 接口与存储 | [Phase 1 契约](docs/v2/phase-1/README.md) · [Port 与 DTO](docs/v2/phase-1/ports.md) · [Rust 签名](docs/v2/phase-1/contracts.rs) · [事务契约](docs/v2/phase-1/storage.md) · [SQLite DDL](docs/v2/phase-1/schema.sql) |
| 工程隔离 | [v2.8 蓝图](docs/archive/v2/architecture-v2.8.md) · [执行契约](docs/v2/phase-2/project-execution.md) · [安全评审](docs/v2/phase-2/security-review.md) · [验收 E01–E33](docs/v2/phase-2/acceptance.md) · [封存决议](docs/v2/phase-2/BASELINE.md) |
| V0.2 开发版 | [范围与实施计划](docs/v0.2/README.md) · [控制台和扩展架构](docs/v0.2/architecture-v0.2.md) · [单项目只读控制台](docs/v0.2/alpha.1.md) · [会话和任务详情](docs/v0.2/alpha.2.md) · [Alpha.3 技术评审](docs/v0.2/alpha.3.md) · [增量与后台重连](docs/v0.2/alpha.3a.md) · [暂停与继续执行](docs/v0.2/alpha.3b.md) · [扩展目录与项目授权](docs/v0.2/alpha.4.md) · [技能分发与画布引用](docs/v0.2/alpha.5.md) · [任务内协作与经验纠错](docs/v0.2/alpha.6.md) |
| V0.2.1 独立 Runtime、内部 SDK 与三语 | [范围与架构](docs/v0.2.1/architecture-v0.2.1.md) · [Runtime 契约](docs/v0.2.1/runtime-contract.md) · [语言契约](docs/v0.2.1/language-contract.md) · [三语原型](docs/ui/v0.2.1/README.md) · [验收清单](docs/v0.2.1/acceptance.md) |
| V0.2.2 驾驶舱与 Bot | [实施计划](docs/v0.2.2/README.md) · [AD34–AD37](docs/v0.2.2/architecture-v0.2.2.md) · [驾驶舱契约](docs/v0.2.2/task-center-contract.md) · [交互原型](docs/ui/v0.2.2/README.md) · [验收场景](docs/v0.2.2/acceptance.md) |
| V0.2.3 Web、VS Code、MCP 与外部 SDK | [版本范围](docs/v0.2.3/README.md) · [多端架构](docs/v0.2.3/architecture-v0.2.3.md) · [客户端契约](docs/v0.2.3/client-contract.md) · [多端原型](docs/ui/v0.2.3/README.md) · [联合验收](docs/v0.2.3/acceptance.md) |
| 界面设计 | [分页设计说明](docs/ui/v0.1/README.md) · [离线交互目录](docs/ui/v0.1/index.html) · [个人空间](docs/ui/v0.1/pages/personal-space.md) · [图标与初稿](docs/ui/README.md) |

<details>
<summary>报告已交付，为什么还没通过验收？</summary>

在[任务验收契约](docs/v2/phase-1/task.md)的示例中，40 份报表有 2 份加密。系统交付了报告，仍须显示 **覆盖 38/40**。执行状态为 `completed`，验收结论为 `partial`。用户可以补齐输入或确认调整范围，原始覆盖记录会保留。

</details>

<details>
<summary>个人与企业如何接入模型</summary>

个人区无需企业账号即可使用本机任务。当前预览支持 ChatGPT 套餐，以及 Claude、Gemini 和 DeepSeek 各自的 API Key。按[身份与授权设计](docs/v2/phase-1/identity.md)，个人区与企业区共用本机核心，分别保存数据和凭据。

</details>

<details>
<summary>桌面预览记录与历史截图</summary>

| 版本 | 主要变化 |
| --- | --- |
| [v2.9.0-preview.20](docs/v0.1/contracts/unification-review.md) | 修复旧版 Windows 项目库因 SQL 换行符差异无法打开的问题 |
| [v2.9.0-preview.19](docs/v0.1/contracts/unification-review.md) | 按项目和画布筛选、失效引用提醒、整组验收、任务与成果分页 |
| [v2.9.0-preview.18](docs/v0.1/contracts/unification-review.md) | 四家模型接入、ChatGPT 协作任务、移除本机模型包和导入入口 |
| [v2.9.0-preview.17](docs/v0.1/contracts/unification-review.md) | 分次选取源码、兼容性验证、任务级后台执行与暂停、独立续签授权 |
| [v2.9.0-preview.16](docs/v0.1/contracts/folders-and-knowledge.md) | 画布文件夹卡片、本机文档解析、AI 批量提炼、知识审核和项目任务引用 |
| v2.9.0-preview.15 | 项目规划遵守模型限制，按会话隔离画布草稿，撤权后隐藏派生标题。设置页显示版本、协议、项目库版本和后端指纹 |
| [v2.9.0-preview.14](#在主窗口使用-chatgpt) | 将设置页的 ChatGPT 文本任务和本机记录统一到主窗口，保留独立发送确认 |
| [v2.9.0-preview.13](docs/archive/v2/v2.9/workspace-search-preview.md) | 在顶部按名称或路径查找任务、资料、输入快照、成果和已授权文件 |
| [v2.9.0-preview.12](docs/archive/v2/v2.9/chatgpt-loop-preview.md) | ChatGPT 根据每轮工具反馈决定下一步，提交成果供用户验收 |
| [v2.9.0-preview.11](docs/archive/v2/v2.9/tool-discovery-preview.md) | 画布工具发现、清单统计和覆盖缺口返工 |
| [v2.9.0-preview.10](docs/archive/v2/v2.9/chatgpt-project-preview.md) | ChatGPT 规划与个人项目单步执行 |
| [v2.9.0-preview.9](docs/archive/v2/v2.9/tool-loop-preview.md) | 本机模型根据工具结果继续规划 |
| [v2.9.0-preview.8](docs/archive/v2/v2.9/project-tasks-preview.md) | 从首页直接发起本机任务并验收 |
| [v2.9.0-preview.7](docs/archive/v2/v2.9/p0-c/preview.md) | 工具结果接续本机写作、复核和返工 |
| [v2.8.0-preview.1](docs/archive/v2/phase-2/g0-preview.md) | [桌面首页](docs/ui/runtime/home.png) · [任务验收](docs/ui/runtime/writing.png) · [G0 离线验证](docs/v2/phase-2/g0-verification.md) |
| v2.7 | [工具发现与进度](docs/archive/v2/phase-1/plugin-preview.md) · [资料检查与海报排版](docs/archive/v2/phase-1/plugin-preview-271.md) · [技能库与文件夹连接](docs/archive/v2/phase-1/plugin-preview-272.md) |
| [v2.5 双模式](docs/v2/phase-1/desktop-modes.md) | [项目工作区](docs/v2/phase-1/desktop-modes.md#项目工作区) · [本机 AI 改代码](docs/v2/phase-1/desktop-modes.md#本机-ai-改代码) · [多文件补丁](docs/v2/phase-1/desktop-modes.md#多行和多文件) · [函数隔离验证](docs/v2/phase-1/desktop-modes.md#函数隔离验证) |

</details>

<details>
<summary>历版架构、设计示例与验收依据</summary>

| 版本 | 设计与契约 | 示例与验收 |
| --- | --- | --- |
| [v2.7 轻量运行时与插件](docs/archive/v2/architecture-v2.7.md) | [九项决策](docs/archive/v2/architecture-v2.7.md#13-插件架构的九项决策) · [插件契约](docs/v2/phase-1/plugins.md) | [P01–P20](docs/archive/v2/architecture-v2.7.md#811-插件建设顺序与验收) |
| [v2.6 任务知识](docs/archive/v2/architecture-v2.6.md) | [知识原子](docs/v2/phase-1/knowledge-atoms.md) · [任务知识契约](docs/v2/phase-1/task-knowledge.md) | [K01–K20](docs/archive/v2/architecture-v2.6.md#810-知识驱动的任务验收) |
| [v2.5 Work 与 Coding](docs/archive/v2/architecture-v2.5.md) | [双模式工作台](docs/archive/v2/architecture-v2.5.md#37-work-与-coding-工作台) · [跨模式协作](docs/archive/v2/architecture-v2.5.md#65-跨模式任务协作) | [月报如何成为可复用工具](docs/archive/v2/architecture-v2.5.md#88-从一次月报到可复用工具) · [D01–D15](docs/archive/v2/architecture-v2.5.md#89-双模式建设顺序与验收) |
| [v2.4 个人智能工作空间](docs/archive/v2/architecture-v2.4.md) | [AI 管家](docs/archive/v2/architecture-v2.4.md#34-ai-管家与任务中心) · [资料空间](docs/archive/v2/architecture-v2.4.md#35-资料空间) · [无限画布](docs/archive/v2/architecture-v2.4.md#36-无限画布) · [多媒体生成](docs/archive/v2/architecture-v2.4.md#411-多媒体生成) · [Mini App](docs/archive/v2/architecture-v2.4.md#55-mini-app-插件) · [端云协同](docs/archive/v2/architecture-v2.4.md#64-端云协同) | [发布会主视觉](docs/archive/v2/architecture-v2.4.md#87-贯通示例与发布边界) · [W01–W15](docs/archive/v2/architecture-v2.4.md#86-工作空间建设顺序与验收) |
| [v2.3 多模型协同](docs/archive/v2/architecture-v2.3.md#47-多模型协同与迭代验收) | [旧接口兼容性示例](docs/archive/v2/architecture-v2.3.md#410-旧接口允许参数留空的验收示例) | [R01–R10](docs/archive/v2/architecture-v2.3.md#83-phase-1-验收场景) · [离线集成测试](crates/agent-daemon/tests/review.rs) |

更早的设计可查阅 [v2.2 架构基线](docs/archive/v2/architecture-v2.2.md)、[v2.1 冻结蓝图](docs/archive/v2/architecture-v2.md)和[初版 Phase 1 契约](https://github.com/Dingwenlong/Agent-Harness/tree/9becf2431e39abe4a84c945f131b9d5c97c4650e/docs/v2/phase-1)。

[早期架构](docs/v1/architecture.md) · [主规格 v20](docs/桌面Agent最小设计/主规格文件.md) · [旧版 API 拆分](docs/v2/minimal-api-breakdown.md) · [角色时序图](docs/角色时序图/)

</details>
