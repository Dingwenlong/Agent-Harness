# CTSK 10 候选模式与隔离迁库、恢复演练

**CTSK 10 模式及隔离演练已签核，含 `20e9d7c` 的模型路由修订。** [技术评审](../b2-tech-review.md)及 `540372c`、`afecdfe` 的原始演练证据保留在下文。当前模式以本页的“项目路由与会话许可”及 [schema.sha256](schema.sha256) 为准。打开与恢复边界见 [内核验证](../b2-kernel.md)，业务验收见 [实施记录](../b2-implementation.md)。

## 复核入口

| 文件 | 复核重点 |
|---|---|
| [upgrade.sql](upgrade.sql) | 重建 `dispatch_gates` 和引用它的 `dispatch_receipts`，恢复原触发器、索引与写入保护，扩展 `dispatch_open`、`dispatch_blocked` |
| [identity.sql](identity.sql) | 11 张表保存身份、职责、试跑、绑定、读回、控制与操作记录，正式和试跑的模型账相互排斥 |
| [assignment.sql](assignment.sql) | 5 张表保存建根预留、分派、依赖、认领和尝试。模型资格、开关与项目事件以真实关联为准 |
| [candidate.py](candidate.py) 与 [schema.sha256](schema.sha256) | 文件装入顺序、逐表写入保护、模式白名单、旧对象保持和完整性校验。调用方最后才更新版本 |
| [隔离宿主](../../../core/agent-daemon/src/runtime/protocol/ctsk10_tests.rs) 与 [演练驱动](drill.py) | 真实根锁、文件身份、原登记、故障注入、封存、重新打开与原位恢复。仅调试测试二进制并开启 `runtime-isolation` 可调用宿主 |
| [Rust 存储测试](../../../core/agent-storage/src/local_tasks/store/history/ctsk10_tests.rs) | 独立安装同一候选，验证空库、旧连接、只读开库、历史撤权与回滚。签核后由[版本校验器](../../../core/agent-storage/src/local_tasks/store/ctsk10.rs)复用原 SQL |

### 模式指纹

| 库 | SHA-256 |
|---|---|
| [已签核 CTSK 9](../../v0.2.1/ctsk9/README.md) 原 Python `repr` 口径 | `d1e7f1635f7bceed4cea42656709a117f0e739b054b668de42cb0ed6027e671e` |
| 同一 CTSK 9，按本次跨语言口径 | `e13fc02ad04aea5245afd51eee28d562be66bcaaa0d2a4eac1cc6230656624c1` |
| `afecdfe` 的 CTSK 10 旧候选，限历史对照 | `52d9a1d644acb9efe63624aa337ac2f4adcff7d5fe024d07b28cec616d192608` |
| `20e9d7c` 已签核 CTSK 10，项目路由与会话许可分离 | `c5ab3bb200241590b8fa78c05d4f768cc211bba140cd7192782fac63bf80722d` |

读取 `main.sqlite_schema` 的 `(type,name,tbl_name,sql)`，含自动索引的 NULL，按 `type,name` 排序，仅统一 SQL 的 CRLF 为 LF。对行数组的紧凑 UTF-8 JSON 求 SHA-256，不转义非 ASCII。Rust 用 `agent_proto::digest`，Python 用 `ensure_ascii=False` 和无空格分隔符。两者独立对照固定摘要。变更候选须重新核查结构差异及演练结果，不在复跑时自动更新摘要。

### 项目路由与会话许可

1. [试跑准入](identity.sql)按项目冻结 `channel / meter / provider / billing / auth_method / account / config_revision / model` 八项，字段不得重复、缺失或扩展。模型试跑不得在路由中持久化 `permit`，包括显式 null。实际试跑外发仍须即时审核当次样例、账户与目的地。
2. [委托准入](assignment.sql)保留当前会话的许可。只从模型委托路由移除 `permit` 后逐字比对已核验的项目配置。再核对 `model_access` 当前行，并按[宿主算法](../../../core/agent-storage/src/local_tasks/store/cloud.rs)用属主、项目、会话、规则修订和项目代次重算许可摘要。套餐的原任务预算继续省略 `project_permit`，API 预算必须含对应值。本机清单仍完整比对路由。
3. 两个不同会话可分别使用同一份合格的项目绑定。许可不能跨会话重放，账户、模型、计费或配置修订也不能随分派替换。许可撤回后阻止新认领与后续轮次，已发出的原单仍按内容权核对。
4. 只修订 `bot_trial_admit` 与 `assignment_admit` 两个触发器，表、旧库、切换顺序不变。尚未部署到正式库。旧指纹的临时 10 库不能由本版直接打开，禁止手改库头或覆写数据。隔离演练从已核验的 9 重新开始，未增加同版本原位改写入口。

### 对 `540372c` 的复核修订

原候选指纹已作废。此次仅调整 10 的候选约束与用例，未修改 9 的模式和 9→10 的开关重建顺序。

| 复核项 | 修订后约束与回归对照 |
|---|---|
| P1-1 模型计费 | 两条路径均核验项目联网许可和冻结的路由。按[原账本](../../../core/agent-daemon/src/personal/ledger.rs)分开验证预算、凭据和计费来源。套餐用 `single / 1 / chatgpt_plan / chatgpt_oauth`，预算中必须省略 `project_permit`，显式 JSON null 也拒绝。项目 API 用 `rounds / 6 / api_project / api_key`，预算许可须匹配当前项目。用同一提供商和模型验证两路准入，交换凭据、计费路径或在写入尝试时偷换渠道均拒绝 |
| P1-2 条件恢复 | 见下方阶段表。首次启用失败清空指针。更新失败只能恢复本次变更记录的前版，禁止回退控制或授权代次。两次读回分别注入失败，另测中断、恢复读回失败、过期、换版、项目策略变更、暂停、撤权和归档 |
| P1-3 历史读取 | 按[原单回执](../../../core/agent-daemon/src/personal/ledger/record.rs)核对内容权、会话、消息和原始关联。`model_access` 轮换或删除触发项目重读，`bot_dispatch_eligible`、`dispatch_open`、`bot_live_claim` 均失效。历史与未结记录仍按内容权可见，撤内容权或归档会话则隐藏 |
| P1-4 已发布草稿 | `bot_draft_cas` 拒绝给已发布的草稿标识追加修订。项目甲用新标识发布 v2 后，项目乙仍能独立试跑 v1、启用并完成两次读回 |
| P2-1 根任务计量 | `assignment_no_child` 按原根的属主、项目和任务键拒绝给已预留的委托挂子任务，开关处于打开状态时也生效。普通任务的子任务插入作为正向对照 |

### 项目绑定恢复（BOT-06）

绑定恢复发生在同一库内，与下文的全库备份还原分开。每次变更的 `bot_activation` 只追加。阶段 0 保存当时已核实的 `previous_rev`。变更号 `change_rev` 记录最新一次受理，`binding_rev` 表示当前指针，两者在成功复原前版后可以不同。

| 阶段 | 当前变更可追加的记录 | 指针与执行资格 |
|---|---|---|
| 0 | 受理，写 `pending` | 保留已核实的前版指针或空，禁止认领 |
| 1、2 | 先核候选，再核生效指针 | 第一次通过指向新版，仍禁止认领。第二次通过才置 `verified`。任一次失败写 `failed` 并清空指针 |
| 3 | 阶段 1 或 2 失败且存在前版，由原变更独立核对前版 | 通过后指向前版，置 `applied_unverified`。首次启用没有前版，不能进入此阶段 |
| 4 | 另开只读快照，从实际指针再核前版 | 一致才置 `verified`。阶段 3 或 4 失败均清空指针并结束恢复，不能重放 |

写入时比较最新阶段、当前指针、变更号、原试跑绑定代次加一、成员代次、实际项目策略、试跑有效期和目标配置摘要。两次核验的 `read_id` 必须不同。已收紧的权限不能被旧恢复者覆盖。恢复后的新启用取实际指针作为前版，不会把失败的版本当作可用版本。真实执行端仍需在独立读回时重解析依赖和权限。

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
| 模型分派 | 预留后建同步根和消息、`personal_text`、`personal_inference`，再写分派、`bot_model` 开关和首代认领，最后进入运行态。`bot_model_status` 只接受完整关联、原单内容权和可见会话。保留 `project_status` 的本机范围，普通模型对话、导入主体和试跑均不加入 |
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
cargo test --offline --locked -p agent-storage --lib --features ctsk9-rehearsal -- ctsk9:: history:: --test-threads=5
cargo test --offline --locked -p agent-daemon --bin agent-daemon --features runtime-isolation -- runtime::root::cutover::tests:: runtime::tests::strict_open_v8 runtime::protocol::flow_tests::ctsk9_tests::native::maintenance_keeps --test-threads=3
cargo test --offline --locked -p agent-daemon --bin agent-daemon --features runtime-isolation -- runtime::tests::history_upgrade_atomic_send_and_lost_reply --test-threads=1
.\core\agent-daemon\tests\junction.ps1
cargo test --offline --locked -p agent-daemon --bin agent-daemon -- personal::store::tests::cutover:: --test-threads=3
cargo check --offline --locked -p agent-daemon --bin agent-daemon
cargo run --offline --locked -p agent-daemon --bin agent-daemon -- --build-info
node apps/desktop/test/verify-build.mjs
```

## 本机取证

`afecdfe` 专项记录为 44 项 Rust 定向测试、11 个中断点和 131 项拒绝断言。下表是该次已签核的历史结果。

**项目路由与会话许可修订复跑。** 使用 Rust 1.88.0、Python 3.12.10 和 SQLite 3.49.1，隔离宿主与 Python 分别核对本页新指纹。62 → 78 张表，原库数据等价，10 个提交前中断点重开为 9，提交后中断重开为 10。完成原位恢复，旧端可重开 9。身份 66 项、分派 87 项，共 153 项拒绝断言通过。新增对照覆盖套餐与 API 的同项目第二会话，目标会话自有许可可用，复制第一会话许可、空许可、偷换路由及删除授权均不能认领。没有迁移真实用户资料。

| 检查 | 实测结果 |
|---|---|
| 结构与数据 | 62 → 78 张表，含 FTS 及影子表。旧 62 张的行数、SQLite 值类型、内容和适用的 `rowid` 全部一致，新增 16 张全空。旧模式仅 `dispatch_gates`、`dispatch_open`、`dispatch_blocked` 定义变化。保留 3 个开关、1 笔暂停回执、4 笔审批、8 笔推理、2 笔 API 轮次、13 笔历史操作和 5 条来源。空任务库另在 Rust 验证 |
| 进程中断 | 建临时表、复制父表途中与完成、复制子表途中与完成、重建依赖后、身份表后、分派表后、完整核验后、置版本后提交前，10 次强制退出均重开完整 9。提交后未回报即退出，重开完整 10。由同一持锁父进程逐次复核 |
| 隔离与恢复 | 实际只读目标、限制页数、并发写锁、旧预编译语句、无登记时残留 Bot 槽及异常槽名均被拒绝。篡改原模式、仍有可执行批准、试跑预占、备份被改、目标有 WAL 读者、维护窗口失效及已写入新绑定的副本均不能获得放行或回退。最终恢复原 9，旧端重开、文件身份、登记与审批保持一致 |
| [身份测试](identity_tests.py) | 66 项拒绝断言，含延迟外键在 COMMIT 时拒绝孤立操作。共享内存库中，切到 v2 未核实指针后关闭写连接，以新写连接记录失败，独立只读连接分别核对 v1 配置和恢复后的指针。最终处于 `verified`，指针为 1，变更号及两个代次都为 2。另测正式与试跑的请求键互斥、跨项目单活与重复结算 |
| [分派测试](assignment_tests.py) | 65 项拒绝断言。套餐单次计量，API 父请求不重复计量，首轮、工具与第二轮分别入账。联网许可失效后拒绝下一轮，原单按内容权展示在途、已停止和已完成记录。另测技能顺序与撤回、重复尝试、双层暂停、C2、项目失效范围及普通根与委托根的子任务边界 |
| Rust 存储定向 | 29 项通过，含 64 条历史依赖撤权后的候选筛选与原文定位。9 和候选 10 在两个项目、多会话、多接收方下，分别测试更换 permit、归档、`no_model`、非空 `required`，注入撤权写失败、重开、验证旧预览失效。原工作线程已缓存的增删改均因缺 10 写函数被拒。只读端核对指纹与 9 的两个受限函数，不能写入 |
| Rust 宿主定向 | 修订后专项 1 项、旧切换与开库 4 项、历史升级与丢失回执 1 项、CTPA 导入与恢复 8 项通过。使用[仓库夹具](../../../core/agent-daemon/tests/junction.ps1)由父进程生成链接，原 Junction 重定向和唯一锁用例通过 |

## 签核结论与当时保留的实施门槛

- 复核候选指纹、跨表单活、开关重建、原单完整性及回退限制。`ctsk10.pending` 在本轮只阻断普通入口。完整安装与重启后受控复核仍待实施。不能用演练命令维护正式库。
- [历史能力判断](../../../core/agent-storage/src/local_tasks/store/history.rs)只在调试单测对指定合成主体和固定候选模式放行 10。正式写入方、工作线程、事件读取、模型账、握手和构建声明仍不得接受 10。后续按[逐入口清单](../b2-tech-review.md#精确版本分派与历史撤权p1-4)逐个放行，包含模型查活与错误分类、发出前对实际动作和来源的核验。
- SQL 无法证明可信点击、执行端两次真实重解析、调用持有者、技能证据递归、模型计费和网络首包的先后关系。仍需 B2 功能阶段验证。未模拟整机断电或物理磁盘损坏，容量故障以 SQLite 页上限注入。本轮没有把 B2 的 13 项业务验收改为通过。
