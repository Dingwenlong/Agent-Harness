# Centaurus

<img align="right" src="docs/ui/centaurus.png" width="72" height="72" alt="">

Centaurus 是一款面向个人的桌面 Agent Harness。你可以用本机工具整理资料、检查代码，也可以让 ChatGPT 根据每一步的结果继续规划。**任务按项目（Space）组织，无需创建画布，最终成果由你验收。**

**Windows x64 · [V0.2.1-preview.1 内部复验](docs/v0.2.1/closeout.md)**　[快速开始](#快速开始) · [数据与权限](#数据与权限) · [开发与验证](#开发与验证) · [文档导航](#文档导航)

当前维护 [V0.2.0](docs/v0.2/README.md)。[V0.2.1](docs/v0.2.1/README.md)、[V0.2.2](docs/v0.2.2/README.md) 和 [V0.2.3](docs/v0.2.3/README.md) 依次实施。设计稿与原型的功能范围以各版验收为准。

**[产品路线图](docs/ROADMAP.md)**　从今天的需求整理和代码复核，到 [V0.2.4 首次用 Centaurus 开发自身](docs/v0.2.4/README.md)，再到 [V0.3.0 持续自举](docs/ROADMAP.md#持续自举)。完整工程执行和 Git 交付仍待独立验收。

**后续迭代从这里开始**　[产品纲要](docs/PRODUCT.md) · [领域模型](docs/DOMAIN.md) · [使用体验](docs/EXPERIENCE.md) · [系统架构](docs/ARCHITECTURE.md) · [能力与证据](docs/CAPABILITY-MATRIX.md)

## 选择一种工作方式

| 想做什么 | 从哪里开始 | 需要什么 |
| --- | --- | --- |
| [在本机完成任务](#在本机整理清单) | 在首页描述整理清单、生成资料覆盖报告、检查源码或对比版本的目标，按需添加文件 | 无需账号、模型或画布 |
| [在会话中跟进工作](docs/v0.2/alpha.2.md) | 从输入框添加文件，在会话中查看执行清单。选中已发送的文字即可引用或加入个人标记 | 引用需本人确认。标记仅保存在本机，侧问当前只保留独立草稿 |
| [查看与暂停任务](docs/v0.2/alpha.3b.md) | 打开「Agent 控制台」查看进度。支持暂停的任务可在详情中暂停或继续，已发出的请求仍可结算。含画布选择的项目用「刷新」重新核对 | 限当前有权项目。按任务状态决定可用操作 |
| [从文件提炼知识](docs/v0.2/contracts/folders-and-knowledge.md) | 从「资料库 → 文件与成果」导入文件并点「提炼知识」，或在画布上连接文件夹，选中资料后点「摘录知识」 | 原文分段和表格摘录在本机完成。核对原文并确认后，相关任务可引用 |
| [让 ChatGPT 逐步规划](#用-chatgpt-规划资料报告) | 在「新对话」选择套餐模型，输入目标，核对「自动 · 规划」。采纳并保存计划后，选择本机单步或多步自主执行 | Windows 个人预览版、ChatGPT 套餐授权和已选模型 |
| [使用 API Key](#使用-api-key) | 在「设置 → 模型与授权」配置 OpenAI、Claude、Gemini 或 DeepSeek，核对发送内容和工具回传 | 当前项目与会话许可、对应厂商的 API Key 和额度 |
| [记住偏好或复用方法](#让会话记住偏好或提炼技能) | 左下角「个人空间」管理记忆和偏好，会话内用「会话偏好」或 `/learn` | 仅从已验收的记录提炼技能 |
| [使用内置任务能力](docs/v0.2/contracts/task-space.md) | 在「项目设置」启用资料检查、逐份摘要或排版海报。选定输入后可从首页或画布发起，交付后统一验收 | 各项目分别授权。内置能力无需登录 |
| [管理项目扩展](docs/v0.2/alpha.4.md) | 「扩展中心」分为插件、技能、迷你应用和小工具。点「管理目录」选择发现范围，核对版本后按项目启用 | 外部版本仅可登记和在本机阅读。迷你应用沿用原工作区开关 |

**首次复验请使用[独立资料目录](docs/v0.2/alpha.4.md)。** 从 Alpha.3b 升级沿用 CTSK 8。更早的任务库首次绑定会升级至 CTSK 8，旧程序无法直接打开。切换已有资料前请先停止所有写入并验证完整备份可恢复。首次连接时会核对旧模型账本和内容来源，保留历史与待结算动作。旧版自定义模型密钥需要在 Windows 安全输入窗口重新录入。[查看迁移和恢复边界](docs/v0.2/contracts/storage.md)

## 快速开始

### 从文件提炼知识

在「资料库」选择项目，点「导入文件」添加 TXT、Markdown、Word、Excel、CSV 或文字版 PDF。导入仅保存原件。在「文件与成果」预览最新文本并点「提炼知识」，应用在本机摘录段落或表格行，切换到「知识笔记」供你核对出处、修改和确认。

批量处理可从「知识笔记」选择最多 16 份入库资料。默认只在本项目生效，明确选择「个人通用」并确认后才可跨项目引用。[资料库设计](docs/ui/v0.2/resource-library.md)

也可在「新对话」添加文件并输入「帮我把这份文件整理成知识，存入项目知识库」。经常使用同一目录时，在画布点「更多 → 连接本机文件夹」，双击卡片选择资料。监听只提醒变化，读取文件仍需逐份确认。[查看版本更新、知识引用和文件限制](docs/v0.2/contracts/folders-and-knowledge.md)

### 搜索工作区

点击顶部放大镜或按 **Ctrl + K**，输入名称或相对路径，按 **Enter** 打开。试试 `*.md`、`type:成果` 或 `path:src ext:ts;tsx !test`。搜索只使用当前工作区可见的记录与已授权的文件列表，不扫描全盘，不检索文件正文。[搜索语法与授权范围](docs/ui/v0.2/pages/search.md)

### 在本机整理清单

已有 Windows 预览包时，保留完整目录并打开 `Centaurus.exe`。如果刚克隆仓库，请先[从源码启动](#从源码启动)。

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

在「设置 → 模型与授权 → OpenAI → Token Plan 授权」连接账号并关联可用模型。回到「新对话」，在模型菜单选择带有 Token Plan 标签的模型，输入目标。工作台在本机判断任务类型，显示「自动 · 文本」「自动 · 规划」或「自动 · 协作」。只想要文字回答时，可在开头写「文本：」。

展开类型提示，核对项目、会话和发送内容。点击发送或按 **Enter** 直接发送，**Shift + Enter** 换行。首次发送会同时授权当前项目与会话。普通回答使用本次输入、系统指令和已授权外发的偏好，不自动带入历史。附件、画布和本机引用会阻止套餐发送，可在模型菜单选择「仅用本机处理」。

在同一会话查看进度、停止生成或采纳回答。采纳后可保存到资料库。旧记录从「设置 → 模型与授权 → 查看本机文本记录」打开。套餐额度由 ChatGPT 管理，遇到限额不会自动重发或改用 API Key。

需要双模型协作时，在目标中写明「双模型协作」或「独立复核」。当前账号需同时具备规划与复核模型 Astra 和执行模型 Sol。发送前可展开核对附加要求、源码与用例。发送后两个角色在同一个任务内依次工作，最多返工两次，可随时停止，最终由你验收。[查看发送和协作边界](docs/ui/v0.2/desktop-shell.md#新对话中的-chatgpt-套餐)

### 使用 API Key

Windows 个人预览版支持在「设置 → 模型与授权」选择 OpenAI、Claude、Gemini 或 DeepSeek，点「配置 API Key」。Claude、Gemini、DeepSeek 仍待[真实渠道验收](docs/v0.2/beta.md)。每家可关联 1–32 个模型 ID。OpenAI 的 API Key 与 ChatGPT 套餐分别授权、分别计费，切换模型不触发推理。只在单独的 Windows 原生窗口输入密钥。每家可保存一组，更新模型时可留空沿用原密钥。Rust 守护进程使用 Windows DPAPI 保护密钥，保存配置不会测试密钥或发起推理。

在「模型任务」输入目标，例如「请用计算工具求出 128 × 36，再减去 800」。展开「本次工具」，设置计算、统计、分组和工具发现的权限。默认逐步确认，可改为本次允许或关闭全部工具。点「核对并发送」，按当前项目和会话授权。每家 API 账户分别计费，单次任务最多 6 轮请求。结果不明时先核对厂商账单，应用不会自动重发。

如需查看资料，勾选文件片段、目录或本机知识，再从系统窗口选择。文件仅支持本机 UTF-8 文本，单份上限 4 KiB。目录只列第一层，最多 32 项。文件片段与目录名每次回传都需确认，获准内容可能在同一任务后续请求中复用。知识匹配结果仅在本机展示。[查看范围和限制](docs/v0.2/contracts/personal-models.md)

### 让会话记住偏好或提炼技能

点左下角 **个人空间**，可以添加、编辑和移除个人记忆，设置本机任务默认的回答详略和呈现形式。各项目共用这两项默认值，会话里单独设置的选项优先。个人记忆只保存在本机，不会自动出现在其他项目或云端请求里。

例如，添加「我的读者是产品经理，技术术语请附上解释」。打开一个已有会话，回到「个人空间」，点 **带入会话**，核对并保存为本机偏好。这会替换该会话原来的自定义要求。以后修改或移除这条个人记忆，已保存的会话副本和本机历史版本会保留。

在输入框下打开 **会话偏好 → 管理本会话**，查看摘要和偏好、撤销不合适的推断，或切换混合学习与深度辩证。你可以直接写下自然语言要求，也可以对已验收任务记录纠正。两项独立验收出现相同要求后，系统可提出建议，经你核对采纳后才作为本机参考。撤销后不会自行恢复。

要分析反复出现的问题，点「用 ChatGPT 复盘」，另写一个已脱敏的案例，例如「两次月报对退款的处理不一致，下次怎么核对」。确认发送前可阅读完整请求。每次使用一次套餐请求，不会自动附上任务原文、历史纠正或技能。采纳回答后，点「带回建议」。

- 选择「填入本机偏好」可修改建议，确认保存后才会生效。
- 选择「查看技能核对项」，选一项已验收的任务，勾选需要的检查步骤，再核对并发布。模型回复原文不会写进技能。
- 取消或仅采纳复盘回答不会改变记忆和技能。格式不完整时保留原文，不自动重试。

验收任务后，点「存为常用模板」，或在对应会话输入 `/learn` 选择一条已接受的记录。核对方法草案，再确认发布。新版本保留旧归档，加载后只作本机参考。要让云端模型参考你的方法，可以另写一段脱敏的偏好或技能提示，保存草稿后点「核对并授权」。每条最多 240 字，仅限当前会话。普通文本请求会在发送前展示系统提示，改稿或撤权后旧许可失效。摘要、推断和技能原文留在本机，技能脚本关闭。[查看学习与撤销规则](docs/v0.2/contracts/learning.md)

### 用 ChatGPT 规划资料报告

在个人项目打开「新对话」，不关联画布、不添加附件。选择 ChatGPT 套餐模型，输入以下目标。

> 请把我选的文件整理成资料覆盖报告，统计输入规模。如果有重复正文，就合并并保留每份资料的来源。

1. 核对「自动 · 规划」后点发送。收到计划后，依次点「采纳回答」和「保存计划」。
2. 选择「多步自主执行」，再选两份文件名不同、正文相同的测试文本，点「授权并开始」。
3. 查看模型是否根据重复份数选择合并，检查最终报告能否追溯到两份原件。[查看早期操作示例和停止规则](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/v2.9/chatgpt-loop-preview.md)

Windows 个人预览版退出时，可为已授权的多步计划选择「继续任务并退出」或「停止任务并退出」。前者由 Rust 守护进程在原时限内继续运行。重新打开同一版本，到「任务记录」查看进度、暂停、停止或验收。普通文本、协作任务和 API Key 调用不会随之获得后台权限。

## 数据与权限

- **本机任务**使用选定的文件快照。首页文档附件按提取后的文本计算，每份最多 128 KiB。更大的文档可以直接在「资料库」导入。任务预览会列出匹配的有效知识，验收时可核对引用版本。静态检查不运行代码，生成补丁不改动原件。明确要求验证且配置用例后，在隔离环境中核验选定的 JS 或 TS 函数。
- **ChatGPT 规划**需要确认发送目标。保存后的计划默认在本机单步执行。另行授权多步执行后，每轮会发送原目标、任务类型、固定说明、可选动作和步骤统计。应用不会自动附带文件名、路径、文件或成果正文。
- **多步授权**最多追加 6 次套餐请求，限时 10 分钟。执行中可以停止，已发出的请求可能消耗额度。开始后中断的计划不能重跑。实际消耗以当前账号的用量记录为准。
- **尚未开放**的功能包括 Docker 工程执行、原目录写回和第三方可执行插件安装。[查看本机验证与剩余验收](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v2/phase-2/local-verification.md)

## 开发与验证

桌面端使用 Electron、React 和 TypeScript。一个常驻 Rust `agent-daemon` 承接任务、内容和模型请求，内核负责步骤推进，`project-tasks/tasks.sqlite3` 统一记录任务与模型账本。内容库保存资料、画布与旧任务结算。[桌面入口](apps/desktop/web/app.tsx) · [Rust 工作区](Cargo.toml)

### 仓库结构

| 目录 | 维护内容 |
| --- | --- |
| [桌面界面](apps/desktop/web/) | `shell/` 管窗口布局与导航，`features/` 按业务存放页面、组件和样式。文本页和审批页在 `views/` 下各有独立入口 |
| [Electron 主进程](apps/desktop/electron/) | 窗口、受限通信、原生交互和审批。`workers/` 放后台处理代码，包括文档解析、代码索引与隔离验证 |
| [桌面共享模块](apps/desktop/shared/) | 主进程与界面共用的类型、消息结构和纯函数 |
| [桌面测试](apps/desktop/test/) | 离线回归、主窗口交互与升级兼容 |
| [Rust 核心](core/) | 沿用五个包，分别负责常驻服务、执行内核、协议、存储和本机工具。根目录 `Cargo.toml` 定义工作区，`Cargo.lock` 固定依赖版本 |
| [设计与回归](docs/) | 当前架构、后续版本契约、页面原型和回归矩阵 |

移动源码时同步更新[构建入口](apps/desktop/build.mjs)、测试和[回归矩阵](docs/regression/README.md)中的路径。桌面构建仍将窗口入口、预加载脚本和后台处理程序输出到 `dist/` 根目录。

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

`npm start` 可体验本机任务。联网模型需要打包后的个人版。退出开发窗口后，在 `apps/desktop` 目录执行 `npm run package:personal`，然后打开仓库下的 `target/desktop-v0.2.1-preview.1/Centaurus.exe`。打包目录须尚不存在。此包未签名。

以上是本地构建示例。当前 V0.2.0 内部基线包的文件名、源码提交和 SHA-256 以 [p21 收口记录](docs/v0.2/beta.md#当前构建与回归)为准。附注标签 `v0.2.0-internal.p21` 固定包含验收记录的提交 `6363160`。

Windows 个人版沿用原有的 `%LOCALAPPDATA%\Centaurus 2.9 Preview` 数据目录，保留已有项目、对话和授权。开发版及显式隔离的测试目录保持独立。

内置查重、摘要、原文摘录和代码核验可独立使用。旧版的本机模型写作、自动代码修订和模型复核已停用，原有资料及任务不会自动转交给联网模型。

<details>
<summary>运行 Rust 工作区测试、桌面回归和离线契约检查</summary>

先完成上方构建，再从仓库根目录运行。Windows 测试使用仅当前用户可写的私有临时目录。若 Rust 子进程无法创建目录联接，改用 [Junction 复验入口](docs/v0.2.1/closeout.md#真实目录联接)的 `-Workspace` 模式。它会执行发布配置的全量测试，结束后须重建默认特性的发布程序与桌面，再运行桌面检查。

```powershell
cargo test --workspace
cargo build --locked -p agent-daemon --features runtime-isolation
$env:CENTAURUS_TEST_DAEMON = (Resolve-Path .\target\debug\agent-daemon.exe).Path
npm --prefix apps/desktop test
Remove-Item Env:CENTAURUS_TEST_DAEMON
npm --prefix apps/desktop run test:legacy
```

[内核验收演示](docs/v0.2/contracts/review-runtime.md)使用确定性模型替身和内存 SQLite，不联网。第一条命令演示发现旧接口兼容性缺陷并返工通过，第二条演示耗尽返工次数后拒绝交付。

```powershell
cargo run --locked -p agent-daemon -- review-demo
cargo run --locked -p agent-daemon -- review-demo --repeat-bug --max-rework 2
```

离线契约检查需要 Python 3 和支持 JSON、FTS5 的 SQLite。

```powershell
python -B docs/v0.2/contracts/check_identity.py
python -B docs/v0.2/contracts/check_tasks.py
python -B docs/v0.2/contracts/check_storage.py
python -B docs/v0.2/contracts/check_gateway.py
python -B docs/v0.2/contracts/check_provider_auth.py
```

</details>

## 文档导航

新增需求先对照[产品取舍与维护分工](docs/PRODUCT.md#这五份文档怎样保持有效)，按[当前证据](docs/CAPABILITY-MATRIX.md)确认已有能力与缺口。版本目录保留具体契约、变更历史和验收条件。涉及原行为的变更，同步维护受影响的长期文档和回归明细。

跨版本开发及验收请先查[三版设计基线](docs/regression/design-freeze.md)、[跨版本实施总纲](docs/regression/integration.md)、[产品能力继承与回归矩阵](docs/regression/README.md)和[版本演进规范](docs/regression/evolution.md)。执行 `python docs/regression/check.py` 自动核对八张表的 585 项场景，含[会话历史与连续追问](docs/regression/integration.md#会话历史)、[共创与交接](docs/v0.2.2/designer-learning.md#共创与交接)、[CLI、手机遥控及云任务](docs/v0.2.3/terminal-mobile.md)、[自托管](docs/v0.2.3/self-hosted.md)、[云端 Bot 与 Routine](docs/v0.2.3/cloud-bots.md)、[工作表现](docs/v0.2.2/work-quality.md)和[跨端执行资格](docs/v0.2.3/execution-quality.md)。按 [V0.2.1 核心](docs/regression/v0.2.1.md)、[V0.2.2 驾驶舱与 Bot](docs/regression/v0.2.2.md)、[V0.2.3 多端与联合验收](docs/regression/v0.2.3.md)依次开发，三语贯穿各版。矩阵检查只核对设计与证据索引，运行验收另行取证。

V0.2.2 在 B3 与 B4 业务之间增加 [B3.5 真实工作闭环验证](docs/v0.2.2/b3.5-real-work.md)。[12 个产品场景](docs/regression/real-work.md)和连续试用独立于技术表。V0.2.3 按[产品路线图](docs/ROADMAP.md)先接通本机开发工具，完整 Web、手机和云端按各自依赖取证。

| 主题 | 阅读入口 |
| --- | --- |
| 当前版本 | [架构总稿](docs/v0.2/architecture-v0.2.md) · [沿用决策](docs/v0.2/architecture-decisions.md) · [本版验收](docs/v0.2/acceptance.md) · [收口记录](docs/v0.2/beta.md) |
| 任务与数据 | [共用契约](docs/v0.2/contracts/README.md) · [任务与项目](docs/v0.2/contracts/task-space.md) · [授权与计费](docs/v0.2/contracts/personal-models.md) · [事务与迁移](docs/v0.2/contracts/storage.md) |
| 执行与边界 | [控制台](docs/v0.2/agent-console-contract.md) · [扩展目录](docs/v0.2/extension-directory-contract.md) · [小工具](docs/v0.2/mini-tools-contract.md) · [工程执行边界](docs/v0.2/contracts/engineering.md) |
| 界面与原型 | [设计目录](docs/ui/README.md) · [桌面交互](docs/ui/v0.2/desktop-shell.md) · [分页设计](docs/ui/v0.2/README.md) · [交互回归](docs/regression/interactions.md) |

仓库保留现行版本、待实现版本和共用验收依据。旧版完整文档、预览与授权演示可在 [Git 历史](https://github.com/Dingwenlong/Agent-Harness/tree/3fc1256e2fe428446966507d15207172e5a8b06b) 查阅。运行旧库兼容测试需保留完整 Git 历史。
