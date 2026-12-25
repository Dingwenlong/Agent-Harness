# V0.2.1 · R1 分阶段实施方案

[版本入口](README.md) · [架构](architecture-v0.2.1.md) · [Runtime 契约](runtime-contract.md) · [技术评审](r1-tech-review.md) · [逐项验收](acceptance.md) · [回归矩阵](../regression/v0.2.1.md)

**R1.0 已通过独立复核签核（`bf1226a`）。R1.1–R1.5 本机取证及修订（`7e1a93b`）已进入 R2，最终增补见[收口复核](closeout.md)。外部环境缺项见 [R1.5 复核入口](#r15-复核入口)。** R1.0–R1.5 表示实施顺序，R1-01–04 表示已有验收场景。下表沿用原 14 项编号。本次独立复核另加「复核」前缀，不覆盖同号原项，不新增回归编号。用[产品纲要](../PRODUCT.md)判断是否值得做，用[领域模型](../DOMAIN.md)核对同一份工作，用[使用体验](../EXPERIENCE.md)检查用户能否继续，用[架构](../ARCHITECTURE.md)限制执行权，用[能力与证据](../CAPABILITY-MATRIX.md)决定能否宣告交付。

**贯穿样例。** 从[四行输入](../../README.md#在本机整理清单)开始，不配置账号、模型、目录或画布。独立端提交一次，在断线点恢复同一任务，得到按首次出现顺序保留的三项 Markdown 清单。用具备完整能力的桌面查看输入和证据，在两个独立样本中分别收下、拒收，再重启核对。每个样本始终一条已提交轮次、一个根、一次有效执行、一次本人决定，外发和模型调用均为零。中断样本单独核对未执行或未知状态，不能用正常样本代替。

## 阶段与退出条件

| 阶段 | 本阶段完成的最小工作 | 进入下一阶段前要证明 | 失败时 |
|---|---|---|---|
| R1.0 契约与兼容基线 | 对照 p21 成包源码 `815de6b`、标签 `v0.2.0-internal.p21` 及五份文档基线 `6f8031b`。记录实际开发提交和并行增量，固定新旧协议、能力、状态码、作用域、命令和样例 | 按[基线核对清单](#基线核对清单)核对全部 14 项。走查首次提交、不同键争用、重启查账、失权及回接。核实 CTSK 8 可表达目标状态和不可变回执，确认隔离副本可恢复。冻结技术选型时记录依据 | 未能表达的能力保持关闭。涉及结构变化另审，不能借用旧字段偷存新关系 |
| R1.1 独立启动与唯一写入 | 实现独立入口、桌面首启分流、根锁、验端、最小配对和只读状态。引入登记撤销及资源上限 | R1-02、04 的启动部分。独立空根和桌面首启各成功一次，重复、异常、中断及换身份不补库。并发只有一个写入方，错误对端看不到私有数据 | 禁止新入口写入，保留原现场。先停收并排空才释放锁 |
| R1.2 执行资格与控制 | 两个入口共用 Rust 裁决、运行租期及撤销顺序。接入最小原生确认、C2 暂停与继续、断线和显式接管。先用隔离运行样本逐个验认领点 | R1-03、INT-01 单端部分。保持管道在线切项目、释放会话、撤权和崩溃后，未授权新增认领为零。在途只结算一次，暂停与接管互不替代，覆盖外层已派发且开关仍关闭的断点 | 未接入裁决的动作对新入口不可用。保留原键核对，不切换协议重试 |
| R1.3 独立清单与证据 | 实现会话绑定、[依赖投影](r1-tech-review.md#依赖投影)、无通知预览、建单、最小恢复记录、原运行接管、证据和候选读取 | R1-01、03、04 的无 Electron 部分。在无 Node.js 的干净 Windows 上使用 Rust 客户端和真实 Lite 窗口，覆盖双会话、双键、确认取消、两端崩溃及分段断线。清单正确且仍待本人验收 | 保留草稿或原单。已派发效果不明时只查账，不重建 |
| R1.4 桌面接回与兼容 | 新桌面验证独立附着、排空换宿主、按原任务定位、两种本人决定。原 p21 单独做同根停写回接。核对空白会话的项目切换、旧套餐协作、返工、预算与学习 | R1-01–04 桌面部分及下方继承集。回接前后核对原键、版本、审批、预算、成果、学习及回执。再次切回 R1 按原登记查原单 | 有旧端无法表示的未决效果就保持新写入方受限运行。禁止用更早备份覆盖新事实 |
| R1.5 三语、历史与放行 | 完成同一登录会话下本机语言保存、冻结披露、跨登录会话隔离、只读历史定位、资源与故障验证 | LANG-07–12 本机部分、CTX-01、02、06 读取部分及 INT-01 单端证据齐备。核对未迁移能力仍可从原入口使用，记录 R2 待验清单 | 关闭失败能力，保留兼容读取和原账。关键风险披露不完整时只可取消 |

原生确认的必显内容和版本校验从 R1.1 配对开始生效。恢复记录和撤销保护在各自第一个可写动作前接入。R1.5 集中复验已启用的安全约束。R1.0 的实施前核对和后续实测各自留证，设计文档不替代两者。

## 评审项与验收位置

| 评审项 | 固定决定与契约位置 | 落地阶段 | 定向复验 |
|---|---|---|---|
| P0-01 双入口 | [运行资格](runtime-contract.md#执行资格与接管)由 Rust 统一判定，旧主进程也须显式释放并等待确认 | R1.2 | R1-03、INT-01 单端、C2-01–03、05、07 |
| P0-02 断线 | [恢复判定](runtime-contract.md#执行资格与接管)按实际副作用区分接管、重新核准、查账与只读 | R1.2–1.3 | R1-01、03、04 |
| P0-03 会话与意图 | [会话和意图](runtime-contract.md#清单意图与会话)绑定一个目标和一个操作键，消费一次 | R1.3 | R1-01、R2-02 |
| P1-01 首次启动 | [初始化分流](r1-tech-review.md#初始化与打开必须分流)区分空根、桌面首次使用、旧库、异常库 | R1.1 | R1-02、04 |
| P1-02 旧版回接 | [兼容回读](r1-tech-review.md#停用新入口和回接-p21)分开验证任务、成果、执行和协议回执 | R1.4 | R1-04 |
| P1-03 客户端崩溃 | [最小恢复记录](runtime-contract.md#客户端重启与查账)先落盘，再发送，重启不重放 | R1.1–1.3 | R1-01、04、LANG-11 |
| P1-04 必要上下文 | [清单意图](runtime-contract.md#清单意图与会话)按[五个谓词](r1-tech-review.md#依赖投影)证明本机条件和外部依赖，无法核实就阻断 | R1.3 | R1-01 |
| P1-05 最终决定 | [桌面验收](acceptance.md#接回原任务)保留指定版本的收下与拒收两条路径 | R1.4 | R1-01、04、C2-06 |
| P1-06 持久撤销 | [登记撤销](runtime-contract.md#登记撤销与故障恢复)两库分别先阻断，持久回读后才报成功 | R1.1–1.2 工作区，R1.5 应用 | R1-01、03、04、LANG-11、R2-01 |
| P1-07 阶段边界 | [能力归属](architecture-v0.2.1.md#交付边界)固定 R1 最小子集，R2 接通通用客户端 | R1.0、1.5 | R1-01–04、R2-01–05 |
| P2-01 历史来源 | [本机读取](runtime-contract.md#r1-本机读取与存储评审)返回可信度、可用性和原因 | R1.5 | CTX-01、02、06 |
| P2-02 登录会话 | [语言隔离](language-contract.md#windows-登录会话)禁止跨登录桌面确认或竞争写入 | R1.5 | LANG-07、09、11 |
| P2-03 实例负载 | [实例限额](r1-tech-review.md#实例资源上限)约束总量、保留控制能力和回收 | R1.1、1.5 | R1-02、03、R2-04 |
| P2-04 旧能力 | [继承验证](acceptance.md#继承与联合验收)只复验可达路径和关闭边界 | R1.4–1.5 | C3-01–03、05，C4-01、03，INT-01 单端 |

## 基线核对清单

以下为 R1.0 的源码走查、契约决定和隔离样本记录。勾选表示完成该项核对。R1.1–1.5 的实际运行、验收和签核仍需各自证据。

- [x] **版本和差异。** [p21](../v0.2/beta.md#当前构建与回归) 成包源码 `815de6b`，标签 `v0.2.0-internal.p21` 指向 `6363160`。五份长期文档基线 `6f8031b`，本轮起点 `a73a7c7`。对比成包源码，`core/` 和 `apps/` 下增量限于 `ac24c16` 的 7 个桌面 Web 文件，涉及侧栏、用量、会话及项目切换。Rust 核心和 Electron 主进程无差异。
- [x] **归档和协议。** Windows x64 ZIP、`personal-preview.json` 和 daemon 的 SHA-256 与 p21 记录一致，归档 125 个文件与解包目录逐项一致。`build-info.json` 为 `0.2.0-alpha.6 / task_space_v1 / CTSK 8`，daemon 摘要匹配。原 `local-tasks` 通道只用于隔离兼容取证。
- [x] **隔离副本。** 在临时空目录用原包 daemon 的 `local-tasks` 创建合成项目、会话与一份待执行清单。写入方保持打开且 WAL 存在时做 SQLite 在线备份。关闭原进程后以 `create=false` 重开副本。两边均为 `application_id=0x4354534b`、`user_version=8`，完整性检查通过，外键错误为零。各有一个根、一个 `queued/used=0` 单元、一条提交回执、审批和外层工具账，消耗为零，提交开关启用且代次 1。已清理样本。此处只验证任务库副本可读，文件身份改变，带原物理绑定的整套资料回接留给 R1.4。
- [x] **模式与不可变性。** 按 `type,name` 排序读取 `sqlite_schema` 中 `name NOT LIKE 'sqlite_%'` 的 `type,name,tbl_name,sql`，以紧凑 UTF-8 JSON 行数组取 SHA-256。原库与副本均为 385 项，摘要 `46cac02b0c71d22bc9718ba4121cb64ecb6ee01d96ac3ec473234fd4b7b1ed19`。在独立内存副本模拟原连接的 `ctsk8_writer()`，验证 `task_operations` 可插入 `r1.submit.v1` 与 `takeover` 两种记录，重复键、更新及删除均被原约束拒绝。无需修改 CTSK 8。新类型只标识新提交，旧 `submit` 回执不迁移。完整新协议读写与原包切回待实测。
- [x] **命令、作用域和失败语义。** 固定[启动和协商](r1-tech-review.md#进程和目录)的 `runtime serve --init / --open` 与 `runtime connect`，均要求 `--profile-stdin`。`centaurus.runtime` 版本 1 分别协商 `checklist.local.v1` 与 `agent_dispatch_gate_v1`。仅探测不得初始化，无实例、忙、版本不交、未配对和缺能力分别按 `not_running / instance_busy / protocol_incompatible / pairing_required / capability_unavailable` 处理。按 [Application、Workspace、Project](runtime-contract.md#单次确认与并发决定) 核权，绝不自动换协议。以上是拟实施接口，p21 没有这些新命令。
- [x] **原 14 项及故障走查。** 对照上表 3 项 P0、7 项 P1、4 项 P2 的契约、落地阶段及原验收编号。按[贯穿样例](../../README.md#在本机整理清单)走查首次提交、同键回执、同意图异键争用、失权、异常恢复、接管、拒收与停写回接。首次写入必须双查重，过期或失权不能靠旧挑战恢复。执行效果不明保留原账。确认器、单写入、连接上限及回退选择的依据见[技术评审](r1-tech-review.md)。
- [x] **文档一致性。** `check.py`、`test_check.py`、`check-pages.mjs` 分别核对 519 项、通过 15 个测试、核对 33 组页面及两个目录。保持 [V0.2.1 原 27 项](../regression/v0.2.1.md)编号和运行状态。
- [x] **快速复核签核。** `bf1226a` 已通过独立复核，准予进入 R1.1。清单提交与任务执行不在本阶段开放。

### R1.1 复核入口

- **启动与关闭。** Windows x64 的 `agent-daemon runtime serve --init --profile-stdin` 初始化已存在的私有空目录，`--open` 只打开既有 CTSK 8。标准输入首行写 UTF-8 绝对路径，收到 `ready` 后保持管道打开。发送 `shutdown` 一行或关闭输入可正常退出。`runtime connect --profile-stdin` 仅探测，不配对、不建库。
- **工作区配对。** `runtime client pair --profile-stdin` 申请原生确认。同一位置可换为 `status`、`restore` 或 `revoke`。只有当前二进制同摘要的本机端进入握手，登记有效期 24 小时。崩溃后原密钥、原登记、原期限经确认才恢复。撤销后重新配对发新号。R1.1 当时只开放登记状态和撤销，新增清单配对见下方 R1.3。
- **隔离复验。** `cargo test --locked -p agent-daemon --features runtime-isolation --test runtime` 在独立进程使用测试专用配置根。`cargo test --locked -p agent-daemon --bin agent-daemon runtime::` 覆盖权限、限额、原生滚动控件和配对。仅单测注入确认决定，进程集成测试不代批。连接上限 16、未配对上限 4，各留 1 个名额给撤销。新协议单次交互只接收一个请求，帧上限 4 KiB。
- **取证起点。** 保留已推送的 `65b6b3e`。以下记录为该提交之上的 R1.1 收口。Windows x64、Rust 1.88、NTFS、协议 v1。进程测试的 `TEMP` 和 `TMP` 仅对测试子进程指向本人独占的随机目录。系统临时目录继承了其他主体写权限，直接使用时返回 `access_denied`。未更改系统 ACL。串行运行 Rust 测试，避免本机并发启动子进程偶发拒绝访问。

| 命令或入口 | 实测结果 |
| --- | --- |
| `cargo test --locked -p agent-daemon --bin agent-daemon runtime:: -- --test-threads=1` | 21 项自动通过。Junction 换目标后持续拒绝，原根锁未释放。占用伴随文件、未知首启内容、撤销失败、登记库丢失均未补库。已占用发现端点拒绝启动。旧协议和未配对请求只返回固定错误。15 个普通连接占满时仍可撤销。4 名读线程及 64 个排队请求满后下一请求报忙，排空后可读。另核对 32 MiB 总预算、4 MiB 预留和 8 项确认队列 |
| `cargo test --locked -p agent-daemon --features runtime-isolation --test runtime -- --test-threads=1` | 5 项自动通过。两个初始化者中一个就绪、一个忙。两个打开者只出现一个写入方。8.3 短名、大小写和相同映像的其他位置同代次，另一资料独立。半初始化、异常模式和版本冲突不修复。开关前后 CTSK 8 均为上述 385 项和同一摘要 |
| `cargo test --locked -p agent-storage shutdown_drains_all_workers_even_after_a_stale_dispatch` 与 `cargo test --locked -p agent-daemon --test desktop -- --test-threads=1` | 1 项排空及 5 项桌面进程用例通过。首个线程返回过期也等待其他线程。千条压测另按性能场景运行 |
| 在 `apps/desktop` 用隔离构建执行 `node test/runtimeProfile.mjs ../../target/debug/agent-daemon.exe`、`node test/daemon.mjs`、`node node_modules/typescript/bin/tsc --noEmit` | 均通过。首启只接受本次独占新建的目录证明。非受信宿主不能初始化。Rust 和 Node bigint 双向验证绑定，桌面重新打开同一默认项目，模式摘要一致 |

**确认取证分开记录。** 上述两组 Rust 测试各有一个交互用例，另行以 `--ignored --exact` 执行。`runtime::desktop_init_tests::first_profile_confirm_in_native_window` 在临时宿主目录用真实窗口初始化后重开同一项目。`native_pairing_and_status_on_the_original_registration` 在独立进程经真实窗口配对，正常重启后同号查状态，撤销后拒绝。两次均通过。随后按自动化要求补测[隔离原生窗口](../../core/agent-daemon/src/runtime/lite/automated.rs)，首启、配对、冻结恢复和换号均可由单测自动驱动。仅 `#[cfg(test)]` 的私有桌面允许向该线程自己的控件发送输入。未滚底、单独释放、焦点改变、旧版说明及错窗回包均拒绝。正式构建及 `runtime-isolation` 的进程产物均不含该驱动。

本阶段核对的是桌面首启守卫、真实 Win32 窗口和独立进程。成包 Electron 及原 p21 同根回接留在 R1.4，锁屏、会话切换与三语披露留在 R1.5。当前主机有 Node，不能作为干净 Windows 的验收结论。

### R1.2 复核入口

**执行资格。** [控制表](../../core/agent-storage/src/local_tasks/authority.rs)以同一工作区的进程实例为边界，运行引用绑定工作区、主体、项目、根、任务和运行。普通清单再核对源会话、尝试与执行键。普通桌面、个人文档、已配对 Runtime 登记各有执行归属。桌面读帧时固定原连接，释放整端时立即使旧连接失效，已排队请求不能借新连接提交。单独关闭个人文档也在控制锁内撤去该文档的前台资格，覆盖首个回包尚未送达的窗口。

| 实测环节 | 复核重点 |
|---|---|
| [认领与断线](../../core/agent-storage/src/local_tasks/authority/tests.rs) | 写事务在先，控制锁只覆盖最终核验、提交和安装。断线先到，旧事务回滚。认领先到，原键只结算一次。单调时钟越过 30 秒拒绝迟到证明。两个接管请求竞争同一代次仅一个成功。后台许可另验 6 次与 600 秒上限 |
| [清单和 C2](../../core/agent-storage/src/local_tasks/store/tests/dispatch_tests.rs) | 在新任务提交时交付一次运行证明。重查原单不交付证明。暂停及继续按原运行、任务修订、开关修订和控制代次校验。已派发后没有工作线程、全部单元未动且保有可证清单回执时，只允许解除暂停。不能借此启动、续批、增加预算或改任务修订 |
| [个人调用](../../core/agent-daemon/src/personal/ledger.rs)和[交接](../../core/agent-daemon/src/desktop/handoff/tests.rs) | 文本、协作、计划及工具调用复核执行资格。已预留的计划步骤须匹配同一个运行和调用键。退出前台后，只有单独确认的后台计划可继续。注销或登记撤销覆盖该许可时停止认领，已在途回执仍可结算 |
| [桌面控制](../../apps/desktop/electron/tasks/dispatch.ts) | 受信桌面主进程持有 10 秒续租计时器。切项目先停续租、释放运行并等 Rust 回执。只有验端通过才协商 C2 挑战及原登记查账。主进程先用系统保护存储排他发布并回读最小恢复记录，再展示原生说明。丢回包只查原单 |

**验证边界。** 本阶段仅验证执行资格的接管竞争和已派发清单的受限继续。完整的本人接管流程、断点恢复和独立端实际建单留给 R1.3。合成多步测试使用隔离调试构建和临时验端包，应用配置目录独立，停用个人连接和模型发送。真实管道、真实本机账本与模拟模型结果分开记录。

**R1.2 复跑记录。** Rust 命令在仓库根运行。桌面脚本在 `apps/desktop` 运行，`$binary` 指向以 `cargo build --locked -p agent-daemon --features runtime-isolation` 构建的调试产物。各个临时资料和配置目录均位于当前用户的私有测试目录，临时目录覆盖只传给测试子进程。

| 命令或脚本 | 结果 |
|---|---|
| `cargo test --locked -p agent-storage --lib -- --test-threads=4` | 153 项通过。另复跑 `authority::tests guarded_worker dispatch_tests` 共 18 项通过。首次提交返回运行证明，重复查单只返回持久字段 |
| `cargo test --locked -p agent-daemon --bin agent-daemon --test desktop -- --test-threads=2` | daemon 154 项及桌面子进程 5 项通过，另有 3 项忽略及专项性能测试 1 项未计入。更新受信配置目录后再次单独跑桌面模块 5 项和进程 5 项通过 |
| `cargo test --locked -p agent-kernel --lib orchestration::tests` | 8 项通过。暂停期间等待原决定，发送状态不明不自动重试 |
| `cargo test --locked -p agent-daemon --features runtime-isolation --test runtime -- --test-threads=1` 和 `node test/runtimeProfile.mjs $binary` | 5 项自动通过，人工配对用例沿用 R1.1 的独立记录。再次核对 p21 文件身份、CTSK 8 和 385 项模式摘要 |
| `node node_modules/typescript/bin/tsc --noEmit`、`node build.mjs` 和 `node test/` 下的 `runtimeAuthority.mjs`、`daemon.mjs`、`consoleEvents.mjs`、`dispatch.mjs --boundary` | 编译、租期、迟到证明、切换等待、渲染端退出、取消、持久化失败零发送、原键恢复、过时说明拒绝均通过 |
| `node test/agentConsole.mjs --isolated $binary`、`node test/projectPlanFlow.mjs --isolated $binary --controlled` | 临时验端桌面通过 51 条任务翻页、实时更新、切项目失败恢复和多步进度推送期间确认暂停。保持已获权同页详情，失权仍清空 |
| `node test/dispatch.mjs --isolated $binary` 和 `node test/distribution.mjs --isolated $binary` | 前者在临时验端包验证系统 DPAPI、同槽冲突、重启继续仍拒绝启动、同连接新样本显式启动后完成。后者在隔离开发包验证技能分发。原生决定回包为测试模拟，未发送模型请求 |

### R1.3 复核入口

**在隔离资料中重现。** 使用与服务端相同构建的 Rust 客户端。按 R1.1 从空目录显式初始化，保留启动器管道。在另一进程中运行 `runtime client pair --profile-stdin`。本机确认列出本人获权的清单范围、可请求的动作和期限。旧的只读状态登记保留原权限，重开和恢复都不会增加能力。新增授权只保存在工作区登记库，项目任务库仍为 CTSK 8。

运行 `runtime checklist --profile-stdin`，标准输入首行是资料目录，第二行是下表一条 JSON。省略项目时选个人项目，其他项目显式传 `space`。调试隔离构建须为每个进程指定同一个私有 `--test-app-root`，不能与资料目录重叠。引用、确认票据和续租证明仅在当前连接有效。

| 第二行 | 核对内容 |
|---|---|
| `{"action":"open"}` | 查看本项目可用会话和清单，按 `page` 取下一页。失权对象不提供定位引用 |
| `{"action":"submit","text":"检查安装包\n核对版本\n检查安装包\n准备发布清单"}` | 默认预分配新会话，也可指定已获权的 `session_id`。确认前只有临时预览。拒绝缺失上下文、草稿覆盖和变更后的会话尾轮。取消时无新会话或任务 |
| `{"action":"get","task_id":"…"}`、`{"action":"artifact","task_id":"…","version":1,"hash":"…"}` | 先查原任务，再按指定版本及摘要读取清单。四行样例按首次出现顺序保留三项，结果等待本人验收 |
| `{"action":"recover"}` | 按本登记、原键和摘要查账。`pending` 保持等待。`unknown` 时提供本项目可见清单与会话首页、项目修订摘要和单笔 `slot`。用 `open` 翻页、`get` 核对原任务 |
| `{"action":"resolve_unknown","slot":"…"}` | 明确确认解除上一步选中的单笔本机记录。需指定同一项目，清理前重查回执和修订。只有仍未知且未变化才返回 `status=unknown, cleared=true`。此命令不提交任务 |
| `{"action":"release","task_id":"…"}`、`{"action":"takeover","task_id":"…"}` | 解除暂停仅限方案 A，经本人确认后仍未开始。另行确认接管原运行，不能代替重新审批 |

**验证边界。** 在已安装 Node 的 Windows 主机运行 Rust 子进程。清单端测试清空子进程 PATH，不启用 Electron、模型账号或网络。仅单测在独立的非活动 Win32 桌面上向自身窗口发送点击，覆盖确认、滚动和取消，不移动用户鼠标。该结果不计作未安装 Node 和 Electron 的干净 Windows 验收。按当前安排先做本机可验证项，干净环境留待补证。

**R1.3 复跑记录。** 仓库根执行，所有数据库均为本机合成样本。

| 命令 | 结果 |
|---|---|
| `cargo test --locked -p agent-storage --lib -- checklist standalone_projection_rejects dispatch_tests --test-threads=4` | 29 项通过。预览成功、错误、取消、异常均无持久增量及唤醒。核对会话尾轮、同文不同偏好版本、失效证据、Studio 残留、接管竞争、工作线程退出、受限解除与原执行键结算 |
| `cargo test --locked -p agent-daemon --bin agent-daemon runtime:: -- --test-threads=3` | 34 项通过，原交互桌面首启手测 1 项忽略。独立进程使用真实管道与 DPAPI。确认取消后零任务、零未决。同文双会话各自唯一，换键拒绝，重查不增加窗口或租期。丢回包分别正常重开和异常退出，后者先冻结再恢复，仍是一个排队单元且 `used=0`。原运行经确认接管后得到待验收成果 |
| `cargo test --locked -p agent-daemon --features runtime-isolation --test runtime -- --test-threads=1` | 5 项通过，原交互桌面配对手测 1 项忽略。核对并发启动、物理别名、CTSK 8 和原 385 项摘要 |

### R1.4 复核入口

**同根回接。** 用 [runtimeP21.mjs](../../apps/desktop/test/runtimeP21.mjs) 和 [same_root](../../core/agent-daemon/src/runtime/protocol/p21_tests.rs) 重现。只接受新建的合成资料，先校验[基线包](../v0.2/beta.md) ZIP、清单、桌面、daemon 及 11 个资源文件。保留同一物理任务库，临时副本只用于验证可恢复性。旧端不读工作区登记库。每次切换先等上一个宿主退出，失败保留现场。

| 阶段 | 实测结果 |
|---|---|
| 建立旧账 | p21 实际桌面初始化，原包 daemon 完成一份旧清单。保存原控制回执摘要和任务库在线副本。副本逐表核对，完整性检查通过，外键错误为零 |
| 新端决定 | 独立 Rust 端另建两份四行清单。第二份提交后丢回包，按原键恢复并接管。两份同正文、不同会话和任务，在新版桌面各一次收下或拒收。用真实窗口与本机库，按预期按钮和全部证据模拟两次 Electron 原生决定。缺失、对调、迟到或反向复用选择均拒绝。拒收版本不可复用、不可学习。三条根保持不变，再验一份可读副本 |
| 原包重开 | p21 连续两次按原项目和会话定位，每份一轮、一个完成单元。三项顺序、版本、摘要、验收决定、来源、执行证据和旧控制回执均相符。每轮比较所有业务表行摘要，审批、预算、用量、学习、执行日志和新回执零差异，无未决根 |
| 再回 R1 | 原登记重查两份提交和一次接管，原键、摘要、任务、会话和决定均一致，不返回前台权。最后再次全表比对，物理绑定和 CTSK 8 的 385 项摘要保持不变 |

**重现方法。** 用本人私有的临时目录作为 `TEMP` 和 `TMP`。先在 `apps/desktop` 运行 `node build.mjs`。仓库根执行 `cargo build --locked -p agent-daemon --features runtime-isolation`，将生成的调试程序复制到临时目录，绝对路径记作 `$env:R1_TEST_DAEMON`。原包及 ZIP 位置见脚本。用 `cargo test --locked -p agent-daemon --bin agent-daemon runtime::protocol::flow_tests::p21_tests::same_root -- --exact --ignored --nocapture --test-threads=1` 运行以上四段，已通过。

**独立附着和排空。** `owned` 与 `reattached` 使用现有桌面能力。`runtime_attached` 先核对独立服务代次、直连进程及本次配对，只打开本机清单和证据页。临时登记有效期 30 分钟，项目内页面引用有效期 120 秒。未就绪、失权或协议不合时返回 `unavailable`，不换协议补发。按「回到桌面验收」时复读选中版本并重算正文摘要。握手中的连接、仍连接的其他客户端、活跃执行、未决效果或后台权任一存在时拒绝交接。服务排空后新进程必须真实取得锁，完整桌面再核对原运行、版本和证据，切换本身不做验收。

用 `cargo test --locked -p agent-daemon --bin agent-daemon --features runtime-isolation --no-run` 得到单测程序。在 `apps/desktop` 执行 `node test/runtimeAttach.mjs --isolated $env:R1_TEST_DAEMON $driver`，其中 `$driver` 是此测试程序的完整路径。真实 Electron、直连命名管道和独立 Win32 桌面通过。临时包只适配测试进程参数和输出，Lite 代点仅存在于单测程序。保持启动器标准输入在线，旧宿主正常退出，完整桌面回到同一清单待验收页。

**继承验证。** 所有模型步骤均用本机替身。已获权的动作、真实模型渠道和清洁系统是不同的取证范围。

| 运行方式 | 实测 |
|---|---|
| `cargo test --locked -p agent-storage --lib --test project_approval --test project_ledger -- --test-threads=3` | 169、6、11 项通过。另复跑失联认领用例，外部效果未决时禁止交接 |
| `cargo test --locked -p agent-daemon --bin agent-daemon --test desktop --test review -- --test-threads=2` | 167、5、15 项通过。原生首启、同根回接、联网和 QuickJS 默认忽略，桌面发布版压测另列。另跑 `runtime::limits::` 2 项，验证交接与等待配对、观察、撤销连接互斥 |
| `cargo test --locked -p agent-daemon --bin agent-daemon chatgpt_team -- --include-ignored --test-threads=1` | 5 项通过，包含实际 QuickJS。与上述常规用例有重叠。核对候选换版、独立复核、执行及返工请求上限和旧账兼容 |
| `apps/desktop` 下执行 TypeScript 检查和构建，`node test/<名称>.mjs` | `daemon`、`runtimeReconnect`、`runtimeReview`、`runtimeAuthority`、`consoleEvents`、`projectPlan` 和 `dispatch --boundary` 均通过。另以调试程序路径执行 `runtimeProfile`，再次核对同根绑定 |
| `node test/<名称>.mjs --isolated $env:R1_TEST_DAEMON` | `projectTasks`、`conversation`、`dispatch`、`agentConsole`、`distribution`、`learning`、`personalSpace`、`outcomes`、`projectRouting`、`planCatalog`、`workSurface` 通过。覆盖审批与重启、偏好和技能草稿、旧协作、来源撤回与原有证据边界 |
| `node test/projectPlanFlow.mjs --isolated $env:R1_TEST_DAEMON` | 整批通过。成包退出选择取消时保留已暂停原任务，再隐藏和唤回，核对零重派。开发版继续检验关闭到托盘。覆盖进度、返工、停止、重启和复盘 |

### R1.5 复核入口

**复核范围。** `6267e9d`、`a3e08b7`、`17c0203`、`eb3fe86` 分别对应前四次收口。本节随 R1.5 提交。当前主机的单端结果供独立复核，保留原矩阵状态。使用本机 Windows x64、NTFS、Rust 1.88、协议 v1 和合成资料。所有真实桌面测试都隔离应用配置与资料，未发送真实模型请求。

**语言与确认（LANG-07–12）。** 应用目录为 `%LOCALAPPDATA%\Centaurus\Application\personal`，隔离版必须指定独立的 `--test-app-root`。新建的 [preferences-v1.sqlite3](../../core/agent-daemon/src/runtime/application/preferences.sql) 保存应用修订、写入方退出标记、应用登记及语言操作回执。p21 没有可导入的应用语言，初次使用简中，忽略原型键。单测分别注入合法值、无值、非法值和读取失败，重开不覆盖已保存选择。

- 在「设置 → 外观」允许本机应用保存语言，选择英文、台湾繁体，重启后再切回简中。[真实桌面](../../apps/desktop/test/runtimeLanguageFlow.mjs)得到同一有效登记、修订 1 → 4、3 条提交回执。设置控件未被卸载，混排草稿原样保留。两次退出标记正常，任务、任务操作和控制台事件增量均为零。未获权端只能临时切换，切换期间不触发配对。
- [应用写入方测试](../../core/agent-daemon/src/runtime/application/tests.rs)覆盖并发首置同一 DPAPI 密钥、原登记正常重查、异常退出冻结后恢复、撤销换号、错误摘要、修订冲突、落盘失败零发送、回执插入失败整笔回滚及丢包只查。保留旧管道句柄并使写入方异常退出，新进程取得锁后发布新后缀，原单可查。100 次重连仅保留当前订阅，通知只带修订。注入异登录会话和会话查询失败，预检拒绝且应用管道试连为零。
- Lite 使用说明 v1、资源 v2，出队时冻结语言和原件。三语各自回读窗口正文，缺译按组回退，同版必显内容不全、版本不兼容、错窗或篡改均不能核销。[桌面审批窗口](../../apps/desktop/test/runtimeReviewWindow.mjs)逐语验证长文、位置冻结、取消和未知费用风险，脚本直接调用 DOM 点击无效。锁屏用应用事件模拟。原桌面 C2 保留经原摘要绑定的完整简中 v1 确认。首启说明仍为简中。三语覆盖当前导航、外观、会话找回、控制台、文本任务、托盘和个人请求审批等路径，部分旧业务页仍有中文文案。

**成包首启补验（R1-01）。** 在全新的隔离目录启动当前 Electron 包时，原先的准入清单拒绝了 Chromium 自动创建的缓存。首启现逐项校验宿主文件名、类型、物理身份及访问控制。仅 `Cache`、`Network`、`Shared Dictionary` 接受本版 Chromium 的特定沙箱能力和对应权限，不读取其中内容。根目录、业务库及私有凭据的 ACL 检查不变。未知项、文件类型不符、多重硬链接、孤立伴随文件或确认期间换目录仍拒绝。`DevToolsActivePort` 仅在隔离单测夹具中获准。

`runtimeLanguageFlow.mjs` 仅给子进程指定临时本机数据目录，不预建用户目录或任务库。两次独立首启都由主进程取得首次创建证明，Rust 验端后通过私有 Win32 窗口自动确认，三语保存并重启成功。首启修正后复跑 `cargo test --locked -p agent-daemon --bin agent-daemon -- runtime:: personal::vault:: --test-threads=3`，56 项通过、2 项专项分列。另以 `runtimeProfile.mjs` 核对不受信进程拒绝、p21 物理绑定与 385 项模式。测试输入只发给单测线程自己的非活动桌面控件，无须操作用户桌面。

**本机历史（CTX-01、02、06 的只读部分）。** 旧工作区登记重开和恢复都不增加历史权限。新配对披露本机读取范围，记录在工作区登记库的 `history_grants`。由独立端在 R1.3 的第二行发送 `{"action":"find","text":"检查安装包"}`、`{"action":"previous","session_id":"…"}` 或 `{"action":"only_this"}`。桌面可在空白对话或只读附着页打开「找回历史」，检索、定位和清空。

1. [只读查询](../../core/agent-storage/src/local_tasks/store/checklist/history.rs)使用同一受权 WAL 快照和最多 120 秒的连接内引用。单次扫描最多 256 个候选，独立端每页最多 20 条，桌面每页 12 条，配对后历史响应上限 64 KiB。跨项目、归档、撤回、失权和过期均不返回旧原文。验证同文异轮、换版、UTF-16 边界和未经证实的引用。空白页检索前后无新建会话、草稿变化或发送引用。
2. CTSK 8 可以证明符合条件的本机清单输入，不能证明旧 `goal/response` 与完整模型问答回执的绑定。因此 `previous` 核对真实尾轮后返回 `previous_missing`，不向前替补。允许查阅的旧消息以「来源未核实」显示。手选片段只在查阅窗口中显示，不参与模型输入和长期学习。
3. 在一次接管测试中，工具完成与账本结算交界处的旧快照误报 `unproven_dispatch`。现只在该状态重新开一次只读快照，仍无证据时保持待核对。独立清单与接管复跑通过，无额外认领或派发。

**资源与故障（R1-02、03、INT-01 单端）。** 独立端与常驻桌面共享实例预算与读池，桌面为私有连接及串行交接保留一个普通名额。

| 场景 | 观测 |
|---|---|
| 人工构造资源饱和的单测 | 连接峰值 16，未完成配对峰值 4，普通读线程 4、等待队列 64，Lite 一个活动窗加 8 项等待。限额测试累计拒绝 7 次，缓冲预留峰值 33,554,432 字节，释放后为 0，其中控制预留 4 MiB。另在 15 个普通名额已占时查状态报忙，撤销成功，含客户端启动耗时 641 ms（单次），旧执行资格失效 |
| 独立进程工作集 | 隔离调试程序 `runtime serve --init`，4 批各并发 16 次 `runtime connect`，仅进程环境移除 PATH。4 次 `hello.ok`、60 次 `instance_busy`。用进程的 `WorkingSet64`、`PeakWorkingSet64` 采样，启动 28,549,120 字节，峰值 29,007,872，批次结束 28,934,144，空闲 31 秒后 28,921,856。探测争用与已配对连接占满分开测量 |
| 发布版千条历史 | `cargo test --release --locked -p agent-daemon --test desktop console_load::console_latency -- --exact --ignored --nocapture --test-threads=1` 通过。1,000 条历史加 2 条活动根，P95 首屏 52.8 ms、第二页 51.5 ms、指定详情 2.0 ms、并发验收 64.8 ms、排在 8 个 Studio 读取后 52.3 ms。外部写入到通知 223.2 ms，到新快照 272.8 ms。此项测桌面管道，未包含渲染 |

**R1.5 复跑记录。** 沿用 R1.4 的隔离程序及单测驱动构建方法。下表是重复覆盖的验证集，不合计为不同用例总数。

| 命令或入口 | 结果 |
|---|---|
| `cargo test --locked -p agent-storage --lib --test project_approval --test project_ledger -- --test-threads=3` | 174、6、11 项通过，含 5 项历史读取测试 |
| `cargo test --locked -p agent-daemon --bin agent-daemon --test desktop --test review -- --test-threads=2` | 184、5、15 项通过。默认跳过的原生人工确认、QuickJS、联网发现、p21 和发布版压测未计入该行。首启人工记录见 R1.1，QuickJS 见 R1.4，本轮未访问联网发现端点 |
| `cargo test --locked -p agent-daemon --bin agent-daemon --features runtime-isolation runtime:: -- --test-threads=3 --nocapture` 与 R1.1 独立进程命令 | Runtime 55 项、独立进程 5 项通过。单测驱动在私有 Win32 桌面自动滚动、确认和取消，另有独立进程夹具入口。交互首启、人工配对及 p21 按专项分开记录 |
| R1.4 的 `same_root` 原包专项 | 重跑通过。依次验证旧基线、新端指定版本决定、p21 两次原根重开、新端按原键查单。原物理绑定、业务表摘要、回执及 CTSK 8 的 385 项模式摘要不变 |
| `apps/desktop` 下 `node node_modules/typescript/bin/tsc --noEmit`、`node build.mjs`、`node test/<名称>.mjs` | 类型检查、构建、`runtimeLocale`（380 个普通键）、`runtimeConfirm`、`runtimeReviewWindow`、`daemon`、`runtimeReconnect`、`runtimeReview`、`runtimeAuthority`、`consoleEvents`、`projectPlan`、`dispatch --boundary` 通过 |
| `node test/<名称>.mjs --isolated $env:R1_TEST_DAEMON $driver` | `runtimeLanguageFlow` 与 `runtimeAttach` 均通过。附着时临时切英文，定位已核实的清单输入，切回简中后排空换宿主并回到同一待验收版本 |
| R1.4 的桌面隔离命令 | `conversation`、`projectPlanFlow`、`dispatch`、`text`、`learning`、`planCatalog`、`workSurface`、`agentConsole` 通过。执行中切换三语保留展开记录，原受控请求、反馈和审批次数不变 |

**文档核验。** 在仓库根执行 `python -B docs/regression/check.py`、`python -B docs/regression/test_check.py` 和 `node docs/ui/v0.2/check-pages.mjs`。519 项、8 份明细、15 项检查器测试、33 组页面与两个目录均通过。

**待补证与 R2 边界。** 当前机器已安装 Node。移除子进程 PATH 的独立 Rust 测试不能替代未安装 Node/Electron 的干净 Windows。真实锁屏、同用户跨登录桌面切换仍待具备条件的主机验证。保留这些分支的未验状态。R2 待验多客户端流控和事件回放、内部 SDK、跨资料实例的并发保存和订阅补读、跨端审批冻结，以及获准的历史预览、送出和撤权。跨会话持久化先另审存储、迁库与回滚，本轮只读。

### R1 签核前修订

| 复核项 | 复验方法与预期 |
|---|---|
| P1-01 · 应用语言 | 禁写或回执插入失败后查账，未决计数为 0。恢复可写、手动重试只新增一条回执。用延迟外键模拟提交失败，保留原槽。旧修订的解除确认失效 |
| P1-01 · 独立清单 | 等待 Lite 到期、缺失必要上下文或会话尾轮变化时，原提交返回带摘要的拒绝，随后能显式重新提交。在途保留键只返回等待。误配摘要、丢包或查账失败均不能清槽 |
| P1-01 · 桌面暂停与继续 | 两份挑战竞争同一修订，只允许一份生效。落败的原回答收到绑定挑战号和摘要的拒绝，刷新后可重新操作。未决时点「重新核对」，原生窗口展示标题、状态及任务和派发修订。取消或状态变化保留记录。点「仅解除待核对」不会执行控制动作。已结束且没有控制入口的任务保留未决记录，获权查到回执时再清理 |
| P1-02 · 应用恢复 | 本机与管道共用二次签名验证。新挑战绑定首轮证明、新随机数、应用作用域、冻结登记号、授权代次、原期限与权限范围。二次签名通过并复查原登记后，才以该挑战摘要请求 Lite 确认。拒收首轮签名、旧签名及被改动的登记 |
| P2-01–03 | 停机显式等待应用写入方退出、撤下公告并核验正常退出标志。任一步失败须报告错误。撤销后不切窗口即可重新配对。后台交接或停止尚未确认时，退出提示随界面三语切换 |

**本轮定向复跑。** Windows 隔离资料中，`agent-storage` 的 `checklist`、`dispatch_tests` 共 34 项通过。`agent-daemon` 启用 `runtime-isolation`，筛选 `runtime::application::`、`runtime::protocol::`、`runtime::client::`、`desktop::handoff::tests::` 与 `desktop::execution::`，46 项通过。依赖 p21 成包的同根回接用例按默认标记忽略，本轮未重跑。另扩大到整个 `runtime::` 时，目录联接用例创建首个 Junction 被 Windows 拒绝。改动前的测试程序也能复现，未修改该用例和系统权限。

桌面类型检查及构建通过。复跑 `runtimeLocale`、`runtimeConfirm`、`daemon`、`runtimeAuthority`、`runtimeReconnect`、`runtimeReview`、`consoleEvents`、`projectPlan` 和 `dispatch --boundary`。隔离桌面复跑 `runtimeLanguageFlow`、`runtimeAttach`、`dispatch`、`agentConsole` 和 `projectPlanFlow --controlled`，均通过。语言用例在临时宿主模拟 Electron 撤销弹窗的选择，新配对经隔离 Win32 确认器完成，核对两次登记号及公钥不同。

### 独立复核跟踪

| 独立复核 | 收口决定 | 后续实测 |
|---|---|---|
| 复核 P1-01 | [方案 A](r1-tech-review.md#暂停后失去执行端) 仅放宽已证明安全的解除暂停，另行接管 | R1.2–1.3 · R1-03、04 |
| 复核 P1-02 · 原 P1-06 | [两库分别标记退出](r1-tech-review.md#工作区登记与退出标记)，正常直查，崩溃后先恢复原登记再查 | R1.1、1.3、1.5 · R1-01、04、LANG-11 |
| 复核 P1-03 · 原 P1-04 | [依赖投影](r1-tech-review.md#依赖投影) 逐项证明，无法核实则阻断 | R1.3 · R1-01 |
| 复核 P2-01 | [连管前预检](language-contract.md#windows-登录会话)，[未决记录按三元组隔离](runtime-contract.md#客户端重启与查账) | 首个写动作前及 R1.5 · R1-04、LANG-07、11 |
| 复核 P2-02 | [暂存预览](r1-tech-review.md#本机清单的持久边界) 所有出口均不发布事件、不唤醒订阅 | R1.3 · R1-01 |
| 复核 P2-03 | [空白会话的项目切换](#空白会话的项目切换) 补齐云端提示和已保存草稿的判据 | R1.4 · R1-04 桌面增量 |

### 空白会话的项目切换

**复核 P2-03，R1.4 已修正。** `ac24c16` 的 [projectDesk.tsx](../../apps/desktop/web/shell/projectDesk.tsx) 在已绑定会话上检查预览未就绪、已选技能与 `memory.local`。[projectLearning.tsx](../../apps/desktop/web/features/learning/projectLearning.tsx) 另有 `memory.remote` 和 `memory.prompts`。在其余切换条件都满足时，单独给出云端提示、偏好草稿或技能草稿的三组合成投影，现有 `hasSessionContext` 均为假。`switchTo` 会在目标项目启动新会话并清除画布和自定义选择。此分支的风险是误离开原会话，未发现把原提示带入新项目的路径。

[现有投影](../../core/agent-storage/src/local_tasks/store/memory/prompt.rs) 的获准条目通常也在[本机集合](../../core/agent-storage/src/local_tasks/store/memory.rs)中，偏好提示依赖显式指令，技能提示依赖已载入技能。仅云端字段非空的独立形态已用合成输入核对，R1.4 的 `runtimeReview.mjs` 单独验证仅有 `remote`、两种持久草稿及空模板。`learning.mjs` 实际操作偏好、提示草稿和另建会话。仅云端字段非空仍按合成样本记录。

- 保留原有约束。绑定会话中 `memory.remote.length > 0`，或 `memory.prompts.preference / skill` 任一有已保存的 `id` 且 `state=draft` 时，当前输入框锁定项目。预览加载中、失败或已过期先复核。已授权提示由 `remote` 判定。
- 只有 `source/version/prefix` 的模板不算已保存草稿。编辑器尚未保存的 `promptDrafts` 走原编辑保护。真正空白且无其他绑定时仍可切换。另建目标项目对话不得继承原会话提示、附件或执行资格。

## 取证与停止条件

每阶段先跑对应断言。R1.4 集中做桌面与原包回接，R1.5 复用同一构建、同环境、同断言的有效证据，只补受影响路径。记录场景、构建与协议、资料类型、故障点、脱敏前后差异、实际计数、结果、阻断原因和恢复位置。原型、单测、人工确认、真实桌面及后续多端结果分开记。

出现第二写入方、跨会话建单、失权后认领、重复根或扣费、原回执丢失、旧说明获批、未知效果重放、拒收成果可复用或历史外发时，立即停止相应切换，按[停用和回接](r1-tech-review.md#停用新入口和回接-p21)处理。R2 承接多客户端、通用 SDK、事件回放、完整跨实例偏好同步和获准历史派发。任何未验证的写能力保持关闭。
