# CTSK 10 候选模式与隔离迁库、恢复演练

**专项待独立签核。** 依据 [B2 技术评审第二节](../b2-tech-review.md#二现有实现与持久化选择) 的修订版 `3aa58d8`。本次只验证新结构、旧账保全、写入隔离与恢复边界。常规桌面和 Runtime 仍只打开已支持的版本，默认建库为 8。没有发布 10 的安装、恢复或放行命令，没有升级正式资料库，也没有启用 Bot 协议、委托、试跑或真实模型调用。

## 复核入口

| 文件 | 复核重点 |
|---|---|
| [upgrade.sql](upgrade.sql) | 重建 `dispatch_gates` 和引用它的 `dispatch_receipts`，恢复原触发器、索引与写入保护，扩展 `dispatch_open`、`dispatch_blocked` |
| [identity.sql](identity.sql) | 11 张表保存身份、职责、试跑、绑定、读回、控制与操作记录，正式和试跑的模型账相互排斥 |
| [assignment.sql](assignment.sql) | 5 张表保存建根预留、分派、依赖、认领和尝试。模型资格、开关与项目事件以真实关联为准 |
| [candidate.py](candidate.py) 与 [schema.sha256](schema.sha256) | 文件装入顺序、逐表写入保护、模式白名单、旧对象保持和完整性校验。调用方最后才更新版本 |
| [隔离宿主](../../../core/agent-daemon/src/runtime/protocol/ctsk10_tests.rs) 与 [演练驱动](drill.py) | 真实根锁、文件身份、原登记、故障注入、封存、重新打开与原位恢复。仅调试测试二进制并开启 `runtime-isolation` 可调用宿主 |
| [Rust 存储测试](../../../core/agent-storage/src/local_tasks/store/history/ctsk10_tests.rs) | 独立安装同一候选，验证空库、旧连接、只读开库、历史撤权与回滚。普通构建不装载候选 SQL |

### 模式指纹

| 库 | SHA-256 |
|---|---|
| [已签核 CTSK 9](../../v0.2.1/ctsk9/README.md) 原 Python `repr` 口径 | `d1e7f1635f7bceed4cea42656709a117f0e739b054b668de42cb0ed6027e671e` |
| 同一 CTSK 9，按本次跨语言口径 | `e13fc02ad04aea5245afd51eee28d562be66bcaaa0d2a4eac1cc6230656624c1` |
| 候选 CTSK 10，按本次跨语言口径 | `dbcd68240e93962597690dccf9e5c3983e270a2f5ae636eb319776726fcae0fd` |

读取 `main.sqlite_schema` 的 `(type,name,tbl_name,sql)`，含自动索引的 NULL，按 `type,name` 排序，仅统一 SQL 的 CRLF 为 LF。对行数组的紧凑 UTF-8 JSON 求 SHA-256，不转义非 ASCII。Rust 用 `agent_proto::digest`，Python 用 `ensure_ascii=False` 和无空格分隔符。两者独立对照固定摘要。变更候选须重新核查结构差异及演练结果，不在复跑时自动更新摘要。

## 迁移与恢复边界

1. **进入维护。** Rust 只创建私有临时根。先用原 R1 提交、验收和暂停路径形成合成样本，再由原 CTPA 路径导入合成模型账。按已签核流程完成 8→9，重开 9，用原登记查回丢失响应并确认第二次为空。核对真实历史授权、跨会话来源和回执后才启动独立的 9→10。无直升。Junction 身份和唯一锁沿用 [Root](../../../core/agent-daemon/src/runtime/root.rs)。
2. **封存与核验。** 持根锁和原文件句柄，核对主体、导入目标、卷与文件身份、绑定、配对登记和应用侧指纹。[盘点](../../../core/agent-daemon/src/runtime/root/cutover/audit.rs)在登记库缺席的提前返回前检查 `pending-v1`、`pending-context-v1`、`pending-bot-v1`。当前没有正式 Bot 查账器，任何未决 Bot 槽都阻断，不能凭密文未变放行。运行中任务、未结效果、推理、已领 API 轮次及可执行审批均阻断。样本中一笔批准停在已暂停的原根，原开关和批准逐值保留。已中断的未知用量不补零、不重发。
3. **验证恢复路径。** 先排空 WAL。SQLite 备份只写新建独立目标，重新打开逐表比较。`ctsk10.pending` 单独绑定工作区、原登记盘点摘要和备份摘要。标记存在时阻断普通打开、初始化和旧的 9 放行路径。先在同一离线窗口将经验证的备份恢复到原文件并复核 9，再切换。应用偏好、密钥、登记和待查文件均不从任务库恢复。
4. **写入候选。** 在 `BEGIN IMMEDIATE` 内复核 9 与当前清单。复制父表再复制子表，保留 `rowid` 并双向 `EXCEPT` 核对。移除依赖、先删子表再删父表，按父子顺序重建与回填，恢复原约束。避免 `ALTER TABLE` 重新解析使用受限函数的旧历史视图。磁盘全程 `trusted_schema=OFF`、WAL、FULL、外键和递归触发器开启。仅合成内存副本启用受信模式运行 Python 行为断言。Rust 用受限的无副作用函数，保持受信模式关闭。
5. **提交与复核。** 保留原 8、9 写栅栏，为 66 张普通表安装 `ctsk10_writer` 的 INSERT、UPDATE、DELETE 共 198 个触发器。对照完整模式、全部旧行、外键、完整性与新增表为空后，最后写 `user_version=10`。独立读连接重开复核。维护窗口内不得启动业务写入方。
6. **恢复。** 只在原宿主仍持锁、文件与登记未变、尚未放行、库和备份都与原清单相符时允许原位恢复。独占目标，校验后使用 SQLite 备份接口，保留物理文件，再按 9 重开。只有原 9 严格核验通过且标记匹配才移出标记。任何前提不明都停止，进程重启没有回滚权限。已有业务写入的 10 须保留并向前修复，禁止改小版本号或用旧文件覆盖。

## 持久化与写入路径

| 动作 | 同一写事务内的关联与拒绝条件 |
|---|---|
| 成员与版本 | `bot_operation` 以属主、作用域、登记、动作和操作键查重，域与动作相互限制。延迟外键要求受理操作有实际结果。`bot_profile` 区分显示修订、发布头与控制代次。`bot_draft`、`bot_revision` 只追加，发布不改项目指针 |
| 隔离试跑 | `bot_trial`、`bot_trial_result` 固定项目、候选、依赖、预算、路由和正反证据。`bot_trial_call` 无正式根，与 `personal_inference` 按属主跨项目互查。相同请求键报 `bot_request_conflict`，其他在途请求报 `bot_owner_busy`。只能给原预占结算一次 |
| 启用与控制 | `bot_binding_revision` 绑定本项目已验证试跑。`bot_activation` 保存前版、阶段和独立读回标识。`bot_binding` 依次为 `pending → applied_unverified → verified`。失败停用，不自动扩大许可。`bot_control` 分别推进成员和项目控制代次。归档撤销旧绑定，恢复身份不恢复项目许可 |
| 本机分派 | `assignment_origin` 必须早于原根，延迟反向外键防止孤立预留。先插入原任务与本机开关，再建立待审批工具、路由、运行和 `b2.assignment.v1` 标识，最后写 `assignment`。原 `turn.skill` 保持单值。`assignment_dependency` 从冻结数组依序生成，技能子序列只匹配本项目已发布的 `skills` |
| 模型分派 | 预留后建同步根和消息、`personal_text`、`personal_inference`，再写分派、`bot_model` 开关和首代认领，最后进入运行态。`bot_model_status` 只接受完整关联、许可和可见会话。保留 `project_status` 的本机范围，普通模型对话、导入主体和试跑均不加入 |
| 认领、结算和通知 | `assignment_claim` 记录递增代次、持有人、租期和控制前提。`assignment_attempt` 唯一回指单请求、API 轮次或工具键，无第二份收费结果。暂停或撤权后原请求可结算，后续认领拒绝。`bot_reset` 在原事务推进关联项目的 `head`、`auth_epoch`，旧 C2 仍发 `attention` |

## 版本分派与回接

下表记录本次候选提交时的实际行为。涉及 10 的正向用例仅在隔离夹具内运行。切换后若仍是旧程序，必须在打开阶段拒绝，不能等待首次写入才发现不兼容。

| 入口 | CTSK 8 | CTSK 9 | 候选 10 与失败样例 |
|---|---|---|---|
| Store、Runtime、cloud | 默认建库，核对 8 | 限已支持 9 的入口，按 9 重开 | 实测原 Store、Runtime 和模型连接均拒绝，维护标识在场时更早返回恢复要求。回退后原连接逻辑读到暂停开关 |
| 工作线程 | 只注册 8 写函数 | 父连接有资格才重开并注册 8、9 | 实测旧父连接申请新线程失败，旧线程的缓存语句也失败。候选写连接需同时具有三代写函数 |
| 事件与清单读者 | 按 8 读取 | 验证 9 并注册两项历史只读函数 | 实测原事件读者拒绝。独立测试读者同时验证候选指纹、历史函数和只读性，写函数数量为零 |
| 个人模型账、外发上下文 | 保留原模型账，无历史外发 | 可按登记查历史原单与 API 轮次 | 源码核对 `version()` 仍限 CTSK 6–9，另识别 CTPA 4/5。`dispatch_inner`、`settle`、`inference_scope` 和上下文入口尚未放行 10，不从隔离样本推断生产可用 |
| 历史授权 | 无历史表，明确跳过 | 按 9 保留原始授权与撤权逻辑 | 实测候选库撤权与 9 一致。伪造版本、应用标识不符、缺表或丢失写保护时拒绝。正式构建遇 10 拒绝 |
| daemon、握手、桌面配对 | `schema=8` | `supported_schemas=[8,9]` | 实测普通构建 `--build-info` 与桌面配对脚本，漏列 9 或多报 10 均被拒。源码核对桌面仍用 `task_space_v1`，独立协议仍为 `centaurus.runtime` v1，无 Bot 能力 |

## 隔离复跑

在仓库根使用 Windows、Rust 和 Python 3.12。下列命令要求依赖已在本机缓存。测试宿主自建和清理样本，禁止向脚本传入资料目录。

```powershell
cargo test --offline --locked -p agent-daemon --bin agent-daemon --features runtime-isolation -- runtime::protocol::flow_tests::ctsk9_tests::ctsk10:: --ignored --nocapture --test-threads=1
cargo test --offline --locked -p agent-storage --lib --features ctsk9-rehearsal -- ctsk9:: history:: --skip candidate_window_counts_only_live_graphs_and_locates_by_identity --test-threads=5
cargo test --offline --locked -p agent-daemon --bin agent-daemon --features runtime-isolation -- runtime::root::cutover::tests:: runtime::tests::strict_open_v8 runtime::protocol::flow_tests::ctsk9_tests::native::maintenance_keeps --test-threads=3
.\core\agent-daemon\tests\junction.ps1
cargo test --offline --locked -p agent-daemon --bin agent-daemon -- personal::store::tests::cutover:: --test-threads=3
cargo check --offline --locked -p agent-daemon --bin agent-daemon
cargo run --offline --locked -p agent-daemon --bin agent-daemon -- --build-info
node apps/desktop/test/verify-build.mjs
```

## 本机取证

使用 Rust 1.88.0、Python 3.12.10 和 Python SQLite 3.49.1。定位关系、旧连接、历史权限与恢复均由实际 SQLite 读写验证。样本不含真实账号或用户资料。

| 检查 | 实测结果 |
|---|---|
| 结构与数据 | 62 → 78 张表，含 FTS 及影子表。旧 62 张的行数、SQLite 值类型、内容和适用的 `rowid` 全部一致，新增 16 张全空。旧模式仅 `dispatch_gates`、`dispatch_open`、`dispatch_blocked` 定义变化。保留 3 个开关、1 笔暂停回执、4 笔审批、8 笔推理、2 笔 API 轮次、13 笔历史操作和 5 条来源。空任务库另在 Rust 验证 |
| 进程中断 | 建临时表、复制父表途中与完成、复制子表途中与完成、重建依赖后、身份表后、分派表后、完整核验后、置版本后提交前，10 次强制退出均重开完整 9。提交后未回报即退出，重开完整 10。由同一持锁父进程逐次复核 |
| 隔离与恢复 | 实际只读目标、限制页数、并发写锁、旧预编译语句、无登记时残留 Bot 槽及异常槽名均被拒绝。篡改原模式、仍有可执行批准、试跑预占、备份被改、目标有 WAL 读者、维护窗口失效及已写入新绑定的副本均不能获得放行或回退。最终恢复原 9，旧端重开、文件身份、登记与审批保持一致 |
| [身份测试](identity_tests.py) | 46 项拒绝断言，含延迟外键在 COMMIT 时拒绝孤立操作。另以共享内存库、三个写事务及独立只读连接验证两次读回。正式与试跑两种先后次序下，同键冲突、跨项目单活、撤权和重复结算分别断言 |
| [分派测试](assignment_tests.py) | 38 项拒绝断言。覆盖两份有序技能、改序、撤回第二份、模型单请求和真实 API 轮次表、重复尝试、双层暂停、C2、项目失效范围及原账结算 |
| Rust 存储定向 | 28 项通过。9 和候选 10 在两个项目、多会话、多接收方下，分别测试更换 permit、归档、`no_model`、非空 `required`，注入撤权写失败、重开、验证旧预览失效。原工作线程已缓存的增删改均因缺 10 写函数被拒。只读端核对指纹与 9 的两个受限函数，不能写入。上列命令跳过的历史长用例另次运行通过 |
| Rust 宿主定向 | 新专项 1 项、旧切换与开库 4 项、CTPA 导入与恢复 8 项通过。当前环境直接 `mklink /J` 被拒，使用[仓库夹具](../../../core/agent-daemon/tests/junction.ps1)由父进程生成链接，原 Junction 重定向和唯一锁用例通过 |

## 待签核与下一道门槛

- 复核候选指纹、跨表单活、开关重建、原单完整性及回退限制。`ctsk10.pending` 在本轮只阻断普通入口。完整安装与重启后受控复核仍待实施。不能用演练命令维护正式库。
- [历史能力判断](../../../core/agent-storage/src/local_tasks/store/history.rs)只在调试单测对指定合成主体和固定候选模式放行 10。正式写入方、工作线程、事件读取、模型账、握手和构建声明仍不得接受 10。后续按[逐入口清单](../b2-tech-review.md#精确版本分派与历史撤权p1-4)逐个放行，包含模型查活与错误分类、发出前对实际动作和来源的核验。
- SQL 无法证明可信点击、执行端两次真实重解析、调用持有者、技能证据递归、模型计费和网络首包的先后关系。仍需 B2 功能阶段验证。未模拟整机断电或物理磁盘损坏，容量故障以 SQLite 页上限注入。本轮没有把 B2 的 13 项业务验收改为通过。
