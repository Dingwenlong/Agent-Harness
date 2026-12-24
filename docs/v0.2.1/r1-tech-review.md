# V0.2.1 R1 实施前技术评审

**待独立复核，尚未签核。** 以下命令、字段、文件布局、时限和测试均为实施建议。本轮只核对现状并评审方案，未启动功能编码、迁库或 Beta 发布。

[AD38 与 AD42](architecture-v0.2.1.md) · [Runtime 契约](runtime-contract.md) · [语言契约](language-contract.md) · [验收原表](acceptance.md) · [历史来源](../v0.2/conversation-context.md) · [实施验证矩阵](#六实施验证矩阵)

**对照基线。** `v0.2.0-internal.p21` 指向 `6363160`，包含[内部收口记录](../v0.2/beta.md#当前构建与回归)。Windows x64 成包来自 `815de6b`，版本 `0.2.0-alpha.6`，私有协议 `task_space_v1`，CTSK 8。回接须核对 p21 包摘要，不能只看版本号。三家 API 的实机缺口仍按原记录处理。

| 待签核决定 | 本轮建议 | 无法满足时 |
| --- | --- | --- |
| 1. 实例 | 沿用物理目录锁，按目录句柄身份发现实例，独立协商本机协议 | 拒绝连接，不另启写入方 |
| 2. 认领 | 一个运行一份前台归属，后台另授。断线和认领共享控制代次 | 停止新认领，按原键结算 |
| 3. 确认 | Runtime 内 Rust Win32 线程承担 Lite 确认，按动作冻结披露清单 | 信息不完整只可取消 |
| 4. 语言 | 同一系统用户和配置共用一个 Application 写入方、一份偏好及回执 | 写失败仅本次生效，未知先查账 |
| 5. 切换 | CTSK 8 原结构，独立本机清单、三语、只读找回分项切换 | 保留 p21 回接，持久续用另审 |
| 6. 取证 | 先证明无 Electron 可运行和可回接，再逐项开放 | 缺少下文任一对应证据，不宣告该能力通过 |

## 一、独立入口与唯一写入方

### 进程和目录

[main.rs](../../core/agent-daemon/src/main.rs) 当前有 `desktop`、Windows `desktop-resident`、`local-tasks`、`workspace` 等入口，`--build-info` 固定声明旧协议与库版本。保留这份构建校验，R1 在同一二进制增加下列严格互斥的启动形式。默认前台运行，不注册服务、计划任务或开机项，不要求 Node.js、Electron、模型账号或 Studio。

| 拟议调用 | 执行规则 |
| --- | --- |
| `agent-daemon runtime serve --open --profile-stdin` | 只打开完整、绑定正确的 CTSK 8。若已有同实例，验证其身份并返回 `already_running` 和定位代次，由调用客户端独立附着 |
| `agent-daemon runtime serve --init --profile-stdin` | 只允许本人显式选择的已存在空目录，取得锁后再判空。已有完整实例返回 `already_initialized`，半初始化返回 `recovery_required`，均不覆盖 |
| `agent-daemon runtime connect --profile-stdin` | 本机启动器只做发现与协议探测。无实例报 `not_running`，不建目录、不建锁、不绑定数据库。业务端按自己的进程身份直接连接 |

启动者从控制台或受限继承输入读取一行 UTF-8 绝对路径，上限 32 KiB。拒绝空值、NUL、相对路径、额外字段、未知开关和同时出现 `--init/--open`。不从当前目录、环境变量或默认用户资料推断。输出只用固定状态码，路径、证明和令牌不进进程参数、日志或发现文件。服务就绪前不接业务帧。

**定位、上锁、绑定各自检查。**

1. Windows 首批限定本地 NTFS。打开最终目录句柄，允许入口经本地 Junction、大小写、别名或 8.3 名到达同一目标。用 [GetFinalPathNameByHandleW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew) 获得解析后的本机路径。按 [FILE_ID_INFO](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_id_info) 取 `RootKey=(VolumeSerialNumber:u64,FileId:128bit)`。对真实路径逐层打开并保留不共享删除的保护句柄，重新打开入口比较身份。拒绝网络卷、设备、离线占位、无可靠文件 ID、解析中换目标及不受信的所有权或 ACL。之后仅从受保护的真实根寻址。
2. 沿用 [desktop::exclusive](../../core/agent-daemon/src/desktop.rs) 的 `<root>/centaurus.lock`。只允许普通单链接文件，禁止重解析、可继承句柄和截断。以写访问、[共享模式 0](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew) 持有到所有写连接及工作线程退出。已有库先验根与文件布局，仅锁文件可按 p21 规则创建。锁文件留在磁盘，禁止删锁抢占。**取得锁才有写资格**，管道、PID、可执行路径、语言配置和数据库内 `task_writers` 都不能替代它。
3. 取得锁后再次比较根句柄，按[原选择器](../../core/agent-daemon/src/local_tasks/selection.rs)的原则拒绝 `project-tasks` 以下的重解析点，拒绝 `owner`、`binding`、库及存在的 WAL、SHM、journal 多链接、越界或孤立伴随文件。固定主库文件身份，核对打开前后同一文件。另一个根若通过嵌套 Junction 或硬链接指向同一主库，直接拒绝。运行中身份漂移立即停收，保留原句柄处理未决事项。
4. [Electron 初始化](../../apps/desktop/electron/ipc/projectTasks.ts) 目前读取 32 位小写十六进制 `owner`，以 `SHA256_UTF8(owner + ":" + decimal(dev) + "-" + decimal(ino))` 的小写 hex 校验 `binding`。Rust 必须逐字兼容 p21 `lstat({bigint:true})` 的设备号和文件号，**不能用 RootKey 代替**。以 p21 生成的文件做双向样本，无法还原同一值时返回 `binding_mismatch`，不改写绑定。数据库 `personal_home` 也须匹配。资料实例标识由根身份、主库文件身份和已验证绑定派生，重新开进程另生成随机 `instance_epoch`，不继承会话。

**最小只读对照。** 使用 Node 24.16.0 / libuv 1.52.1 对 `README.md`、`Cargo.lock` 和 p21 的 `build-info.json` 读取 bigint 属性，再对相同文件句柄核对两个 Win32 结构。3/3 的 `dev` 等于 [BY_HANDLE_FILE_INFORMATION](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/ns-fileapi-by_handle_file_information) 的 `dwVolumeSerialNumber`，均不等于 `FILE_ID_INFO.VolumeSerialNumber`。3/3 的 `ino` 等于 `(u64(nFileIndexHigh) << 32) | nFileIndexLow`，高位均非零。建议按前者复刻旧绑定，不经浮点数。这只验证当前卷和本机 Node，尚未验证 p21 内置 Electron 的隔离任务库、Junction 或启动竞争。

### 初始化与打开必须分流

- **显式初始化。** 在根锁内确认根只含经核验的锁文件。沿用 [prepare_tasks](../../core/agent-daemon/src/personal/vault/secure.rs) 的私有目录创建规则，在同卷受保护暂存目录准备 `project-tasks`，随机生成 16 字节 owner，用独占新建写入。仅此处允许创建 CTSK 8 和默认项目。提交、关闭 SQLite 连接，保留完整 WAL 状态，按最终文件身份生成绑定，回读并校验。以不替换目标的同卷目录改名发布，再从正式位置重开验证。中断后有残留、缺文件或绑定变化一律进入恢复提示，不自动接管或重建。禁止修改既有 ACL。
- **正常打开。** [Store::open_with](../../core/agent-storage/src/local_tasks/store.rs) 的 `create=false` 仍可执行旧版本分支。拟拆出 `ExistingV8`，不带 `CREATE`，在任何升级或恢复写入前核对 `application_id=0x4354534b`、`user_version=8`、WAL、完整模式定义、外键、完整性、主体与来源。非 8 返回 `schema_incompatible`。保留 `ctsk8_writer()`、递归触发器、`synchronous=FULL` 和现有提交检查。核对未结动作后才宣布就绪。锁冲突、损坏、无权和版本不符分别处理，禁止换库重试。
- **覆盖全部写入口。** R1 构建的 `desktop`、`desktop-resident`、独立服务共用启动守卫。旧 `local-tasks <db>` 与 `workspace <db>` 当前可直接打开文件，必须对受管资料同样取根锁及核验绑定，无法识别所属实例则拒绝写入。任意文件夹测试入口限隔离构建。原版 p21 无法回补此约束，切换前必须停掉旧直连工具和写入方。独占保证限于遵守同一锁的入口，不能把 SQLite 写事务或任意旧二进制当作进程互斥证明。

### 发现、验端与协商

[handoff.rs](../../core/agent-daemon/src/desktop/handoff.rs) 的 `broker(root)` 同时散列目录路径、`exe.canonicalize()`、SID 和 Windows 会话，`check_daemon` 又比较映像路径。移动安装目录后可能拿不到锁也找不到原进程。保留旧协议的票据校验，给新协议单设发现入口。

1. 拟用 `\\.\pipe\centaurus-runtime-<tag>`，`tag=SHA256("runtime-discovery-v1",TokenUser SID,TokenSessionId,RootKey)`。使用下文定长或带长度的编码。不含 exe、显示路径、PID、协议协商结果或应用版本。锁覆盖整个物理根，发现限定当前用户和系统会话。另一登录会话既不能取得同一锁也不得附着。每次实际取得锁生成 128 位随机代次，发现不落明文描述文件。
2. 管道继承 `D:P(A;;GA;;;{sid})`、不可继承句柄、`FILE_FLAG_FIRST_PIPE_INSTANCE`、`PIPE_REJECT_REMOTE_CLIENTS` 与客户端 `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION`。发现管道只接介绍，首个监听句柄持续持有，业务连接各用随机一次性端点。被抢注、验端失败不改名另起服务。[命名管道标志](https://learn.microsoft.com/en-us/windows/win32/api/namedpipeapi/nf-namedpipeapi-createnamedpipew)和[访问控制](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights)只提供入口隔离。
3. 服务端查 `GetNamedPipeClientProcessId / GetNamedPipeClientSessionId`，客户端对称查 `GetNamedPipeServerProcessId / GetNamedPipeServerSessionId`。持有进程句柄，检查存活、创建时间、令牌 SID、登录会话和映像，数据管道再核同一对端及一次性随机证明。新入口以受信发行清单的角色和映像摘要白名单验证来源，可接受不同位置的同一已核验构建。测试构建固定隔离测试端摘要，正式构建不识别测试凭证。未知安装、PID 复用、同名程序、仅凭同 SID 一律拒绝。原 [personal::channel](../../core/agent-daemon/src/personal/channel.rs) 的整包路径和密钥门禁不放宽。
4. 只有锁共享冲突才进入发现重试，起始 80 ms，退避上限 500 ms，总计 10 秒。等待期间只探测入口。原进程退出时仅 `serve --open` 可重新竞争根锁并从头复核。超时返回 `instance_busy`。权限错误、旧版占锁、不同会话、启动中无证明均不得删锁、杀进程、创建第二个库或向旧管道试写。
5. 首次配对由 Lite 展示真实调用方、用途、拟授范围和到期时间。配对只在原申请连接内完成，客户端须证明持有申请公钥对应的私钥。拟将工作区登记公钥、资料实例与主体、作用域、撤销代次及有效期保存在应用配置下的 `runtime/<workspace_id>/registrations-v1.sqlite3`，只由该实例的持锁进程维护。此处不保存任务、执行资格或回执。应用登记另由第四节的 `app_clients` 管理。私钥由 Windows 用户密钥存储保管。每次连接用新随机数、双方进程身份、实例代次和协商版本验证持有证明。撤销或资料身份变化清除旧登记的会话权限。不得复制旧交接的 `connect/proof`、模型凭据或跨域票据。

**拟议帧。** 独立通道使用 UTF-8 单行 JSON，首帧限 4 KiB，5 秒内完成版本握手，配对后单帧限 1 MiB。超长、非法编码、重复键或越阶段字段立即拒绝。每连接至多 32 个未决请求、8 个订阅、4 MiB 输出积压，满额关闭慢流并要求重取快照，清理与结算使用独立队列。旧 [daemon.ts](../../apps/desktop/electron/runtime/daemon.ts) 的有界拆帧、单个 `personal` 租约及 `events` 分流继续只服务私有通道。

```json
{"type":"hello","protocol":"centaurus.runtime","min":1,"max":1}
{"type":"hello.ok","protocol":"centaurus.runtime","version":1,"instance_epoch":"<nonce>","pairing":["native"]}
```

| 握手或请求 | 固定回复及后续 |
| --- | --- |
| 无版本交集或向新端点发送 `task_space_v1` | `{"type":"error","code":"protocol_incompatible","min":1,"max":1}` 后关闭。无法解析的旧二进制帧直接关闭 |
| 未配对先查项目、能力、语言或任务 | `{"type":"error","code":"pairing_required"}`。不回显参数、身份、目录、标题、计数、数据库版本或功能清单 |
| 已登记但缺少新动作或说明版本 | `{"type":"error","code":"capability_unavailable"}`。保留已协商的读操作。旧确认器只能取消 |

配对前除协商和随机证明不返回业务元数据。成功后 `session.describe` 才给会话号、授权代次、到期时间和可用动作交集。请求须绑定该连接，不能提交可信 owner。协议、构建、CTSK 和确认说明版本分别核对，禁止降级重放。R1 的配对和观察端仅限自有桌面、原生确认路径与隔离验证端。R2 再验通用多连接、游标、流控和内部 SDK。

## 二、逐任务执行资格与断线清理

[Tasks::approval](../../core/agent-daemon/src/desktop.rs) 是进程共享的 `Option<Value>`。[loop_host.rs](../../core/agent-daemon/src/personal/loop_host.rs) 在确认后登记 `space/session/id`，离开时清空。该槽位能支撑单次后台交接，缺少连接、运行与许可代次。[resident](../../core/agent-daemon/src/desktop.rs) 是否继续等待重连与某个动作是否可认领必须分别裁决。

### 由 Rust 持有的运行态

| 记录 | 必备字段与生命周期 |
| --- | --- |
| `Connection` | `instance_epoch, connection_id, connection_epoch, registration_id, subject, workspace_id, project_id?, auth_epoch, expires_at, closed`。连接号由服务端随机分配，切项目撤掉原项目资格，断线将连接代次作废 |
| `RunKey` | `workspace_id, owner_id, space_id, root_task_id, task_id, run_id`。清单映射到 `task_runs.attempt + execution_id`，计划映射原计划及实际派发键。返工新运行不得借用旧资格 |
| `Control[RunKey]` | `control_epoch, foreground?, background?, policy_revision, gate_revision`。控制代次只在本进程有效，与持久的 `tasks.revision` 和 `dispatch_gates.gate_revision` 分开。按连接维护反向索引 |
| `Foreground` | 完整 RunKey、发起连接及其代次、登记、主体、授权代次、准许动作、单调截止时间。只有本人明确发起或经确认接管才建立。建议 30 秒租期，仅原执行端每 10 秒携带运行专用续租证明续期，受会话与授权上限约束。过期不接受迟到续期 |
| `Background` | 完整 RunKey、本人批准凭据引用、登记及授权代次、允许步骤与输入范围、剩余预算上限、绝对期限及单调截止时间。仅经明确的后台决定建立，不从登录态、普通发起或窗口消失推断。R1 保留原多步计划上限，最多追加 6 次、10 分钟。独立清单默认无后台许可，协议测试用受控本机样本验证有效、缺失、到期三态 |

新实例所有运行态从空开始。后台在原进程内有效，未证明可恢复的资格在重启后失效。只读端、确认端、MCP 替身、通用心跳和订阅均不能续租。保留 `task_space_v1` 的原交接回包形状，仅为原受信端投影属于它的单个已批准计划。R1 不开放额外并行模型通路。

### 事务顺序和结算

运行时共享一个短时控制锁保护连接代次和 RunKey 索引。业务线程先取得所需的服务访问权，再开 [BEGIN IMMEDIATE](https://www.sqlite.org/lang_transaction.html) 写事务，最后取控制锁。控制锁内不再申请其他锁、打开连接、扫描文件、等确认或写管道。断线与到期路径只取控制锁，从不反向等待 `Tasks.inner`、数据库或 `Output`。

1. **认领。** 排队时携带预期 `instance_epoch/control_epoch`。写事务中重核任务写入方、修订、来源、路由、派发开关、审批有效期及预算。取控制锁后再次核对代次、单调时间、当前授权及精确的前台归属或后台许可。未获准回滚，不消费、不扣款、不调用。若需等待放行，先释放事务和锁，再被唤醒后重查。
2. **提交。** 在同一短事务内按该阶段消费审批、预留预算、条件认领并记录执行键。持控制锁至事务提交或回滚，提交成功才把该键交给执行器。前台重绑与后台授权的安装也受同一控制锁保护，只有相应事务提交后可见。超时或提交不明按原键查账。
3. **断线。** 收到 EOF、进程退出、租期到点、撤权或切项目，先在同一锁下使对应连接或归属失效，递增受影响运行的控制代次并撤去前台。保留仍独立有效的后台许可，撤权覆盖后台范围时一并失效。标记未消费挑战作废。解锁后唤醒等待者，撤销订阅、游标、临时引用、输出及私有缓存，停止旧 WAL 读者，最后才允许交接。不能等旧队列排完才撤权。
4. **竞争结果。** 断线先取得锁，已排队的旧代次请求即使刚取得写事务也须回滚。认领先提交，只允许该在途动作以原 `execution_id` 和步骤号或模型尝试键结算。结算走原状态条件更新，重复到达只读原结果，冲突或未知保留待核对。结算不再要求前台在线，也不自动开启下一步。控制代次改变后，仍有后台资格的运行须重新检查，不复用旧排队凭据。
5. **恢复。** 断开不写取消、不抬升任务修订。重连只恢复有权快照。未认领的排队任务须本人接管，已派发而丢失结果的先查账，不能靠接管重做。停机先封新认领、结算或保留未决、收回连接和临时权限，再关写连接、释放目录锁。

| 必须接入裁决的既有位置 | 写入与阻断点 |
| --- | --- |
| [lifecycle::control_async / begin](../../core/agent-storage/src/local_tasks/store/lifecycle.rs) | `advance` 消费 `approvals`、将 `tool_journal` 置为 `dispatched`、更新尝试次数，提交后才启动 worker |
| [workers::claim / gate](../../core/agent-storage/src/local_tasks/store/workers.rs) 与 [context::run](../../core/agent-storage/src/local_tasks/store/context/run.rs) | 每个 `task_units` 的 `queued → running` 都重核。完成已有单元走原结算路径。失去下一步资格不能被现有 `execute → finish` 当作执行失败，需单列等待接管分支，退出前有未决只投影待核对 |
| [plans/steps.rs](../../core/agent-storage/src/local_tasks/store/plans/steps.rs)、[个人账本](../../core/agent-daemon/src/personal/ledger.rs)、[API 轮次](../../core/agent-storage/src/local_tasks/store/calls.rs) | `start_loop/mark_loop/loop_step` 中会发起动作的分支、`dispatch_checked` 和后续工具调用的每次认领先核权，保留原费用与次数边界。不得只检查 `loop_host.live()`。未接入的角色不得在独立协议运行 |

`task_space_v1` 的受信执行端也分配内部连接号。原门禁与本节裁决同时成立才可派发。R1 不把观察端接入旧全局 `Control`，不开放例行许可。对新协议无法等价接管的旧执行，继续由原受信桌面负责，独立端仅可按权查看。

## 三、Lite 本机确认与三语说明

### 信任与字段

**选择 Rust 进程内专用 Win32 UI 线程。** 由锁持有者在本人交互式会话创建有所有者的原生窗口和消息循环。确认线程与 Runtime 只经私有内存通道和每窗一次性发送端通信，窗口过程持有 `confirmer_session` 和窗口随机数。业务管道没有 `approve`、任意窗口句柄或布尔决定入口。桌面 R1 动作亦可使用此原生窗口。原 [reviewPreload.ts](../../apps/desktop/electron/window/reviewPreload.ts) 的滚底与 `isTrusted` 仅适用原票据。旧布尔回包不能核销 R1 挑战。无交互桌面、锁屏、会话切换或确认器退出时不批准，保留取消或重新核对入口。

**字段编码。** 以下 `H` 使用 SHA-256。按指定字段顺序和独立用途前缀编码。字节串和原样 UTF-8 文本用 u32 大端长度加内容，整数 u64 大端，布尔用 0/1 单字节，枚举用固定 ASCII 名。可空值有独立存在位，数组先写元素数再逐项编码。拒绝重复键、非法 UTF-8 和非预期类型。摘要以 64 位小写 hex 表示。原文保留空白、换行、大小写和字符顺序，不对翻译文本或任意 JSON 序列化结果做身份判断。

| 绑定 | 按顺序冻结的字段 |
| --- | --- |
| `request` | `instance_epoch, connection_id, connection_epoch, registration_id, subject_ref, workspace_ref, project_ref?, action, operation_digest, auth_epoch, policy_revision, control_epoch?, target_type, target_digest, input_digest, candidate_digest?` |
| `target_digest` | `ClientPairing` 绑定申请号、对端证明、实例、范围、期限及是否恢复旧登记，未登记时使用独立申请连接及证明替代原登记和主体，禁用空登记。`TaskIntent` 绑定新意图号、意图版本、目标项目、输入快照、验收条件和拟授前后台范围，建单前无任务号。`TaskRun` 绑定任务、原运行、预期修订和控制代次。其余类型不通告 |
| `manifest` | `action, explanation_version, required_field_ids[], parameter_schema_digest, originals_digest, requested_locale, effective_locale, fallback, resource_version, bundle_digest`。控制端从随包已核验资源独立计算，按钮、标题和说明同组 |
| `challenge` | `challenge_id, nonce, confirmer_session, window_nonce, request, manifest, risk_digest, issued_at, expires_at`。随机数至少 128 位，最长 120 秒，取相关会话、审批和授权中最早截止点，另以单调时钟限时 |

每个风险项为 `(field_id, type, value_digest)`，摘要绑定未翻译的原始值。`risk_digest=H("risk-v1",items)`，按说明清单固定顺序。必显项至少包括调用方、受益方、项目与作用范围、动作、原始输入或授权差异、目的地、外发内容、计费路径、费用与次数上限、写入和不可逆后果、后台范围及截止时间。配对须额外显示读取范围、可请求动作和登记有效期。清单须显示完整目标、验收条件及「仅本机、无外发、不计费、模型调用 0 次、写入本项目、不自动验收」。无费用和费用未知使用不同枚举，禁止省略必显行。

### 协商、展示和核销

1. 确认器在专用通道上报每个动作支持的说明版本集合、字段 ID 和类型、参数模式摘要、各语言资源版本与包摘要。Runtime 指定本次唯一说明版本并与随包允许清单比对。版本不支持、未知必显项、参数缺失或类型错、资源摘要不符均禁止确认。禁止转用旧说明版本。
2. 只有版本、字段和参数兼容且单纯缺译时，才将标题、说明、风险项、单位和按钮**全部**换为同一说明版本的 `zh-CN`。回退包也必须匹配已核验摘要。缺简中或原文无法完整呈现，显示独立内置的取消和升级提示。普通导航文案允许单键回退，缺整个键用随包简中基线，仍缺时显示可读提示，不能借此批准。
3. 确认器回读原文和清单，按实际布局产生 `shown[]=(field_id,type,value_digest,rendered_text_digest)`，逐个核对。使用纯文本、自动换行、不可编辑区。默认焦点在取消，禁止默认回车批准。仅当所有行布局完整、无横向裁切且 `lastVisibleLine >= lastContentLine` 才可启用。滚动、DPI、字体、尺寸变化时重算，点击时复查。切换软件语言不重建已开窗口，不改变说明、位置、费用或期限。
4. 在前台、可见、当前输入桌面且焦点属于此窗口时，检查同一批准控件上的按下与释放，或该控件获焦后的非重复空格键按下与释放。用 [GetCurrentInputMessageSource](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getcurrentinputmessagesource) 检查来源及设备，拒绝不可识别、标记注入、单独 `WM_COMMAND`、程序触发或后台事件。首次有效输入立即禁用按钮。[IMO_HARDWARE](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ne-winuser-input_message_origin_id) 也可能来自具有 UIAccess 权限的进程。此方案信任 Windows 本机交互会话，不能单靠该位证明物理真人。若复核要求隔离受信辅助进程注入，须先补更强的本人验证。
5. 私有回包字段为 `challenge_id, confirmer_session, window_nonce, decision, manifest, shown[], originals_digest, layout_complete, at_bottom, gesture_kind, gesture_seq, presentation_digest`。`decision` 仅允许本次同意或取消。`presentation_digest=H("presentation-v1",H("challenge-v1",challenge),decision,manifest,shown[],originals_digest,layout_complete,at_bottom,gesture_kind,gesture_seq)`。Runtime 以冻结资源和原文重建期望文本及摘要，要求字段一一对应、顺序相同、完整且无重复，检查确认通道归属、序号一次性及两端连接有效。取消始终可用且不需要滚底。
6. 核对通过后在目标写事务中再验原修订、费用、来源、资格与期限，挑战由 `pending` 条件占用，随目标提交一次。重复决定查原回执。事务失败销毁挑战，结果不明先查账。断线、过期、上下文变化或摘要错误使挑战作废，重开须新挑战。待确认期间不持写事务，不建根、不扣预算。

## 四、Application 三语配置与跨资料实例一致性

### 一个应用配置一个保存方

拟定正式路径 `%LOCALAPPDATA%\Centaurus\Application\personal\preferences-v1.sqlite3`。由 Rust 按系统已知目录解析并校验本机 SID 与随包固定的 `config_id=personal`。不使用 Electron `userData`、资料目录、项目名、模型账号或 Windows 会话号分库。系统用户目录及配置子目录须有受限 ACL，拒绝重解析点。测试构建用 `--test-app-root <隔离空目录>` 替代配置父目录，本人测试登记和配置 ID 均独立。正式二进制拒绝该参数，客户端不得传路径。两个测试资料根显式共享同一测试应用根才验证同步。

每个 Runtime 内可托管独立的 `ApplicationWriter`。先竞争配置目录的 `preferences.lock`，沿用不共享的文件锁，唯一持有者才打开配置写连接。其他 Runtime 通过按 SID 与配置发现的应用专用受保护管道提交请求，分别复核对端、原应用登记和本次证明，不转授项目凭据。应用入口可在资料项目尚未打开时工作。写入方退出时先停收，关闭数据库及监听再释放配置锁。其他实例可选出新持有者，先查未决结果并回读。失联或不可附着时只显示临时选择。不得写回各自资料根。配置锁与项目锁均采用非阻塞竞争，不在任一业务事务内等待对方。

**拟定独立 SQLite 格式。** `user_version=1`，WAL、`synchronous=FULL`，忙等待上限 2 秒。以下关系仅用于应用配置。项目库不附加配置库，不增加表、列、触发器或应用语言事件。`user_key` 由系统 SID 解析，所有修订为非负 64 位整数，语言列约束为 `zh-CN | en | zh-TW`。

| 表及唯一约束 | 其他字段与含义 |
| --- | --- |
| `locale_settings` 主键 `(user_key,config_id)` | `ui_locale, revision, legacy_state`。后者为 `imported / absent / invalid`，首行与一次性导入标志同事务提交 |
| `app_clients` 主键 `(user_key,config_id,registration_id)` | `public_key, capabilities, auth_epoch, valid_until, revoked`。仅受信自有应用登记，凭证与工作区登记分离。撤销保留原 ID，重配不重用 |
| `locale_receipts` 主键 `(user_key,config_id,registration_id,action,op_key)`，`op_ref` 唯一 | `request_digest, expected_revision, requested_locale, status, result_revision, result_locale, committed_at`。登记外键引用 `app_clients`。`status=committed/conflict` 均可查。保存原结果，当前值另读。无项目、资料实例、连接号或模型身份列 |

**一次导入。** p21 的 [appearancePanel.tsx](../../apps/desktop/web/features/settings/appearancePanel.tsx) 读取 `centaurus.appearance.v1` 及旧主题、字号键，尚无正式 `uiLocale` 持久来源。已知 p21 首次升级按无值处理，不抓取各资料目录或原型 `localStorage`。若存在另经核实的旧版应用偏好，须先固定唯一受信来源和格式，写入方在首行不存在时只读导入合法枚举。已有行永远优先。确定无值或非法时以 `zh-CN` 和相应标记建首行，初始修订 1，提交后从另一连接回读。读取失败、库损坏、未知版本或旧源暂不可访问时只提示临时简中，保留原件，不写默认值或已导入标记。重置外观不删除该行。

### 写入、查账和失效通知

1. `settings.locale.get` 返回 `{uiLocale, revision}`。`set` 仅接受 `{uiLocale, expected_revision, op_key}`。先核验自有端的应用登记、当前授权及枚举。动作统一为 `settings.locale.set`，稳定操作键在首次发出前生成，摘要为 `H("locale-set-v1",action,uiLocale,expected_revision)`。切项目、换资料、换连接不改变此键与原登记。
2. 应用写入方在 `BEGIN IMMEDIATE` 内重验登记，**先按五列主键查重**。同键同摘要返回原回执，哪怕当前修订已更高。同键异参拒绝 `idempotency_conflict`，不覆盖原行。新键按用户、配置及 `revision=expected_revision` 做条件更新。命中一行，写所选值、修订加一并记录成功回执。命中零行且状态存在，读取当时的值和修订并记录冲突回执。缺状态或任一步失败显式回滚，禁止单独提交偏好。
3. `operation.get` 重新验权后按 `Application + op_ref` 或 `Application + action + op_key + request_digest` 查询。两种方式都限定系统用户、应用配置及原登记。只返回 `op_ref,status,result_revision,result_locale`。错摘要、其他登记、错配置或无可证记录统一不给存在性线索。超时或结果未知保持待核对，禁止换键或断线重放。拿到回执后再读当前值。
4. 仅成功变更提交后向获准连接推送 `{"type":"settings.locale.changed","revision":2}`。不携带语言正文、项目、主体或调用方。通知失败不回滚也不补写。订阅后取快照，期间缓存最高通知修订。新修订或缺口回读，重复、迟到忽略。启动、重连、唤醒、窗口重新聚焦及打开新确认前均重新取值，覆盖最后一条通知丢失。
5. 当前端立即预览，串行保存，未发出的中间选择合并。以本端选择序号屏蔽迟到结果，上一写入成功后用新修订提交最后选择。冲突展示临时选择和已保存值，由本人决定是否再次提交。已知禁写提示仅本次并允许重试。切换时更新 `lang`、格式化器、导航、无障碍名、托盘与嵌入页，保留焦点、滚动、筛选和草稿。三个选项固定为简体中文、English、繁體中文（台灣）。首屏缓存不得反写，禁止联网翻译。

**最小事务核对。** 用系统临时目录中 SQLite 3.49.1 的简化状态表与五列回执主键，两个连接共享 WAL。首个事务未提交时另一连接仍读旧值且抢写返回 `SQLITE_BUSY`。同一预期修订的两次条件更新分别命中 1、0 行，得到成功、冲突各一条。故意制造回执键冲突并回滚，偏好仍为 `en / 2`。临时样本已清理。这里只核对 SQLite 事务语义，尚未验证真实登记、进程选举、通知或桌面切语。

## 五、能力切换、CTSK 8 与 p21 回接

### 每个动作只选一个入口

按 `构建支持 ∩ 实例协商 ∩ 当前登记 ∩ 项目/任务资格` 决定动作。请求生成稳定操作键前确定协议和处理函数，未决操作固定走原处理方查账。超时、断线、未授权、能力变化均不得自动换协议重交。切换开关只影响后续新意图。

| 动作 | R1 的唯一处理方 | 关闭或缺少能力时 |
| --- | --- | --- |
| 独立本机清单 | 新协议 `checklist.local.v1`，限定 `input.stage / task.prepare / task.submit / task.get / operation.get / artifact.get`，只含本人输入、本机清单及本次证据。执行由 Rust 推进 | 独立端显示不可用。原桌面新建清单继续原本机流程，不转发已受理请求 |
| 三语 | 新协议 `settings.locale.get/set/changed` 与应用查账。仅对应 Application 登记 | p21 仍用其原界面，不能覆盖语言记录。R1 断线仅保留本次显示 |
| 本机历史 | 新协议 `conversation.find` 及只读定位，受限于当前项目。抽取原选段校验 | 不支持时保留原有会话查看、显式引用和私人标记。声明需要历史的请求必须提示，不能悄悄少发 |
| 项目与工作台 | 原 `task_space_v1` 私有任务通道保留会话写入、原任务预览和控制、验收、知识学习、扩展、投影、控制台及 `agent_dispatch_gate_v1`。新协议只给独立端必要的有权项目选择、清单和证据读取 | 不通告未迁移写动作。继续原有的修订、预算、确认和审计 |
| 套餐、API、Studio | 原 `personal`、`studio` 私有通道及其对应的旧任务调用。沿用 p21 的逐次核权、协作返工边界、后台交接及原凭据管理 | 独立端无凭据、模型发送、后台调用或任意目录入口。禁止将私有帧包装成新协议通用转发 |

**同一进程承接两套入口。** 桌面先启动时，由升级后的 `desktop[-resident]` 在持有同一根锁的进程内托管 Runtime，原 stdio 与受保护的新协议共享一个已绑定的 `Tasks/Store`。在 [startDaemon](../../apps/desktop/electron/runtime/daemon.ts) 分出新适配器，与旧 `reattached` 信号分开，握手前不缓存跨协议写请求。已绑定后原 `profile.prepare/task_space_v1` 仅做等值核验，不能再次初始化。桌面首次创建也须有一次明确初始化决定。

独立服务先启动时，升级桌面通过已验端的新协议附着并查看有权的任务和回执。仅旧宿主支持的功能提示需切回桌面托管模式，协调停收、排空、释放锁后再启。旧 p21 不认识新入口，只能按下文停写回接。禁止从第二个进程写同一资料目录，禁止把旧 `handoff` 票据交给普通客户端。R1 不迁移全套私有功能，不启动第二个任务队列。

### 本机清单的持久边界

1. 用户显式选择获准项目，输入[四行样例](../../README.md#在本机整理清单)。只接受 `mode=work, action=checklist, model=auto, sources=[]`，拒绝画布、文件、扩展、模型和额外脚本。Runtime 生成会话引用和新意图，核对路由确为纯本机且模型预算为零。输入暂存和确认窗口均有时限，未确认不留空会话。
2. [Store::preview/submit](../../core/agent-storage/src/local_tasks/store/record.rs) 要求已有会话及待处理轮次。[write_session](../../core/agent-storage/src/local_tasks/store/sessions.rs) 目前自开事务。拟提取可接收同一事务的内部逻辑，预览在回滚的暂存事务中构造本次轮次、读取路由与校验摘要，退出事务后才展示。禁止使用无 `generation` 的旧兼容分支、嵌套写事务或提前推事件。确认前属于可丢弃的预览，未持久受理。若需跨重启保存待批申请，须另审存储，R1 不承诺此能力。
3. 收到 `TaskIntent` 的可信决定后，在同一 CTSK 8 事务内重建消息和会话代次、核验 `sessions::pending`、预览摘要和审批，按 `record::prepare → lifecycle::queue` 写入唯一根、运行、审批、原工具账和提交回执。任一步失败全部回滚。持控制锁完成提交和前台资格登记，再返回受理结果。Rust 以原有 `advance` 另行认领并执行。两次提交间若断线，已建单保持排队，禁止自动启动。单元冻结与证据沿用原结构，完成后由本人验收。
4. **稳定操作键。** [task_operations](../../core/agent-storage/src/local_tasks/store/lifecycle.sql) 的主键是 `(owner_id,operation_key)`，外键要求任务已存在。[queue](../../core/agent-storage/src/local_tasks/store/lifecycle.rs) 已将提交键设为任务 ID。拟让独立端任务 ID 为 `H("r1-submit-v1",workspace_id,owner_id,space_id,registration_id,"task.submit",op_key)` 的前 128 位小写 hex。稳定操作键由客户端在首次提交前生成。完整请求摘要覆盖上述作用域、意图 ID 与版本、输入和验收条件、源版本、项目及策略修订、路由、费用与后台上限，不含传输号或临时挑战号。
5. 仅新入口的 `submit` 行以 `fingerprint` 保存完整请求摘要，`tasks.submit_hash` 和 `task_runs.request_hash` 保留原语义。原桌面 `submit` 行和 `advance` 等控制回执不改。同一事务先查键，校验原登记、项目、动作和完整摘要。已受理同参只返回获准的原提交回执，不再启动。异参或键碰撞拒绝。兼容性测试若发现旧端依赖这两个摘要相等，停止切换，不另建任务旁账。查账以原登记和作用域按动作、键、摘要重算定位，或使用含同一绑定的受保护操作引用。无确定记录保持待核对。提交回执与后续执行及用户验收记录分开计数。

### CTX-01、02、06 的只读范围

R1 提前试验 [conversation.find](runtime-contract.md#对话历史) 的本机读取子集，不通告 `conversation.preview` 或历史派发。输入为 `project_ref, mode=previous|search|only_this, source_session_ref?, query?, cursor?, limit`，无目标会话也能检索。建议检索词最多 256 字节，每页最多 20 条，单次至多扫描 256 条有权候选，返回正文合计不超过 64 KiB。按会话最近活动、会话 ID、位置和版本做稳定键集分页。短期引用最长 120 秒。只在受信本人端显示原文，返回 `source_ref,role,version,range,local_only` 和允许的文本，无发送票据。

1. 在一个只读快照内先核验资料、登记、主体、项目、可见会话及未归档条件。按 [linked_turns](../../core/agent-storage/src/local_tasks/store/lifecycle.sql) 每个位置先取最新版本，再判断可读性。复核来源、撤回、失效、原文类型与依赖后才匹配、排序、分页。拒绝跨项目标题、计数和存在性泄露。排除草稿、私人标记、勾选状态、本机提示、工具输出、附件和画布，不以最后一次打开时间推断消息时间。
2. `previous` 先锁定当前会话实际上一轮的位置，按该位置的最新可用版本核对成对提问与回复。上一轮缺失、已撤回或无法证明完整时提示不可用，不能先过滤再向前替补。`only_this` 清空暂选。空白页手选仅在当前连接保存引用，可定位、移除。搜索不调用 `session.save`，不创建新会话或更改草稿。
3. [conversation.rs](../../core/agent-storage/src/local_tasks/store/conversation.rs) 的 `excerpts` 需要目标会话。提取内部 `excerpt` 的来源复核，空白页以已核权的项目范围代替目标会话前置检查，不伪造占位会话。沿用 `(owner,space,session,position,version,role,start,end,body)` 的选段摘要，UTF-16 半开区间最多 4,096 单元，禁止拆开代理对。原文相同的不同轮分别保留。引用另绑登记、连接、实例、授权代次和查询条件。定位时重读原文并核验，失权、换版、归档或断线清空旧结果，过期重取。
4. [CTSK 8 模型表](../../core/agent-storage/src/local_tasks/store/model.sql) 的 `personal_inference.scope_json` 约束为 `local_only`。[session_turns](../../core/agent-storage/src/local_tasks/store/sessions.sql) 中的 `goal/response` 可由旧界面提交，不能证明模型回执。无可信关联的旧消息最多定位到本人有权的本机原文，标为来源未核实，不自动认作完整问答。伪造、失败、停止、缺关联或同文不同轮不可补造绑定。旧回复、手选片段及衍生摘要均不得进入模型输入、长期学习或授权。R1 只读结果不进入现有发送路径。

**R2 前专项评审。** R1 不更改 `project-tasks/tasks.sqlite3` 的 CTSK 8 表、约束、视图、索引、触发器或版本，不借 `grant_json`、私人标记、旁库保存跨会话续用关系。R2 先证明能在权威事务内同时绑定请求回执、输入输出、来源会话与轮次版本、接收方、授权代次、上游依赖、撤权与去重。做不到再提 CTSK 9，须另审 DDL、旧记录默认仅本次、旧端拒写、中断重开、受控副本恢复与未决查账。通过前不开发持久续用。CTX-03–05 与 CTX-01/02 的真正发送留到 R2。

### 停用新入口和回接 p21

1. 用空目录、p21 完整库、含已提交 WAL 和未决回执的隔离库各建一组。停旧写入方，在非生效位置验证可恢复副本。保留 [SQLite WAL](https://www.sqlite.org/wal.html) 及相关库的一致状态，禁止只复制主文件。[在线备份](https://www.sqlite.org/backup.html)可用于生成包含已提交数据的独立库，但文件身份会改变。演练在原位置保留原文件做回接，异地副本只能经已核准的恢复绑定流程，不手改 `owner/binding`。没有可验证恢复路径就停止该组切换。
2. 记录 p21 的 schema 定义摘要、主体和文件绑定、项目与规则修订、任务和运行键、来源及成果版本、审批、用量、未决执行键与回执。打开 R1 后执行一条本机清单，演练提交前中断、提交后丢回包、已派发未结算、语言切换和只读找回。每次从原账本核对新增行与未决项。
3. 禁止新意图和执行接管，冻结新认领。原连接只许查账和结算。未消费挑战失效，清订阅、关闭工作线程及 WAL 读者，保存未决状态。无可靠结算边界、仍有后台动作或 p21 无法表达的未决效果时保持新写入方受限运行，禁止换端抢写。确认进程不再持有写连接后释放锁，关闭新协议启动选项。
4. 用已核验的原 p21 在同一隔离资料根重开。复核 `task_space_v1`、CTSK 8 和上述快照，差异只允许本次合法提交、执行和原键结算。重读三项清单、证据及原回执，再重启检查无重复派发、扣费或自动验收。p21 不接触应用语言库。模拟未知结构须在隔离副本拒写。结果不符立即停写，保留新账本和原回执前向修复，绝不用旧备份覆盖新增效果。

## 六、实施验证矩阵

以下均为**签核后拟新增或扩展**的测试，未作为本轮通过证据。编号沿用[原验收清单](acceptance.md)，不增加矩阵项。Rust 单测名称均为建议过滤名。无 Electron 组拟在 `core/agent-daemon/tests/runtime_r1.rs` 组织，使用单独编译的 Rust 测试客户端和隔离资料，桌面组脚本位于 `apps/desktop/test/`。

| 原编号 | Rust 单测 | 无 Electron 隔离集成 | 桌面脚本及判据 |
| --- | --- | --- | --- |
| R1-01 | `checklist_submit_once` 核对回滚预览、重复键、候选证据和原执行键 | `lite_checklist` 在未安装 Node/Electron、无账号的 Windows 上启动、配对、确认四行输入，断开并重启。结果依次为检查安装包、核对版本、准备发布清单。一根、一条提交回执、完整证据、零外发 | 拟增 `runtimeReconnect.mjs` 回读同一任务及证据摘要，再跑 [projectTasks](../../apps/desktop/test/projectTasks.mjs)。不得重建或自动验收 |
| R1-02 | `root_identity_and_binding` 校验卷号、高位文件号、重解析、硬链接、SID、代次及协商编码 | `launch_race` 用同步屏障同时启动两份受信路径副本，组合长名、别名、Junction、已启用的 8.3、另一资料、换目标、抢注、旧协议和错误会话。只出现一个持锁写入方，合法端同代次，拒绝帧无私有字段 | 扩展 [daemon](../../apps/desktop/test/daemon.mjs) 与 `runtimeReconnect.mjs`。双向验证绑定，无备用空库、重复启动或强杀。8.3 不可用须换已启用的测试卷取证 |
| R1-03 | `claim_vs_disconnect` 在取锁前、提交前、提交后、结算前设屏障，用虚拟单调钟跑两种先后次序 | `lease_matrix` 交叉后台有效、缺失、到期与同项目观察、另一项目观察、MCP 替身、无人在线。注入断管、半开超时、切项目、撤权、重启。无权新增认领为零，已有键最多一次结算 | 扩展 [dispatch](../../apps/desktop/test/dispatch.mjs)、[projectPlanFlow](../../apps/desktop/test/projectPlanFlow.mjs)。确认旁观与重连不续权，无重复请求和开机项变化 |
| R1-04 | `strict_open_v8` 校验空库、错误版本、模式差异、绑定缺失、孤立 WAL、初始化断点 | `cutover_recovery` 在入队、派发、结算时制造中断，逐项比对账本，未知效果禁止重跑 | `runtimeReconnect.mjs` 按上一节回接原包，复跑 [projectTransition](../../apps/desktop/test/projectTransition.mjs) 和 [个人版隔离](../../apps/desktop/test/personal.mjs) |
| LANG-07 | `locale_import_once` 模拟有效旧值、无值、非法值、读失败及原型键 | `application_pair` 同一配置两个资料、另一个隔离配置，无项目保存、切项目、重启、丢末条通知 | 拟增 `runtimeLocale.mjs` 验证回焦回读、外观重置、无项目事件 |
| LANG-08 | `semantic_key_parity` 切语前后对照参数、状态码与格式化输入 | `locale_during_run` 三语轮换，比较任务、证据、输入、时区、用量及派发计数 | `runtimeLocale.mjs` 与 [workSurface](../../apps/desktop/test/workSurface.mjs) 检查托盘、嵌入页、焦点、筛选、滚动和无障碍名称 |
| LANG-09 | `frozen_presentation` 测试换原文、换窗、过期、重复决定与未滚底 | `lite_confirmation` 三语长文，另一端切语、缩放后重新判底。冻结资源和期限，拒绝伪造摘要，可信批准一次 | 拟增 `runtimeConfirm.mjs`，复跑 [text](../../apps/desktop/test/text.mjs)。取消零执行，下一窗用新语言 |
| LANG-10 | `fallback_by_group` 区分单键、整键、整组，注入旧版本、参数错、未知风险项 | `lite_manifest` 三份资源逐一去译文、去简中、替换费用字段。只允许同版本完整回退 | `runtimeConfirm.mjs` 验证不露内部键名、不能跳过风险行，始终可取消 |
| LANG-11 | `locale_cas_receipt` 检查查重顺序、冲突回执、非法值、回滚与旧响应 | `application_race` 两进程同修订提交，丢首包后更换资料凭原登记查账，再试错摘要、异参、换登记、禁写与写入方重启 | `runtimeLocale.mjs` 验证只递增一次，冲突不重放，临时值可区分 |
| LANG-12 | `manifest_parity` 对照三语资源键、必显字段、参数和语义版本 | `lite_compat` 旧确认器 + 新说明必须禁批。核对真实呈现摘要与授权原文 | `runtimeConfirm.mjs` 比较新旧窗口，任务及历史回执不变 |
| CTX-01 | `previous_exact_turn` 覆盖上轮失效、同文异轮、编辑及撤回 | `history_previous` 核对上一轮位置、角色和完整性，仅本次结果为空 | 扩展 [conversation](../../apps/desktop/test/conversation.mjs)，只定位、不发送、不跳到更早轮次 |
| CTX-02 | `local_excerpt_scope` 覆盖 UTF-16 边界、归档、项目隔离、失权与过期 | `history_blank` 空白目标跨会话定位、移除，仅本机旧答复不生成发送引用 | `conversation.mjs` 验证私标未参与、未创建空会话、跨项目无标题与数量 |
| CTX-06 | `legacy_history_provenance` 注入伪造、缺关联、同文不同回执 | `history_v8` 用 CTSK 8 副本比对检索前后模式、来源和许可，无提权、无历史写入 | `runtimeReconnect.mjs` 与 [planCatalog](../../apps/desktop/test/planCatalog.mjs) 验证 p21 仍按本次输入处理，未自动带历史 |

**取证顺序。** 先在隔离构建运行 Rust 单测和 [desktop.rs](../../core/agent-daemon/tests/desktop.rs)、[handoff/tests.rs](../../core/agent-daemon/src/desktop/handoff/tests.rs) 原回归。再把纯 Rust 产物带到干净 Windows 环境，禁用外发并记录进程依赖、锁持有者、认领数和证据摘要。测试端只能模拟拒绝、并发和失败，不增加生产确认后门。Lite 成功路径另需在解锁会话手工完成原生确认。最后在桌面环境核验 p21 包身份、回接和三语。仅保留脱敏状态与摘要。应用跨实例正式联验和 SDK 归 R2，真实 MCP、Web、编辑器与外部接入留到相应批次。

**停止条件。** 出现第二写入方、失权后新认领、旧说明核销、切语改变业务账、p21 无法兼容或历史误外发，立即停止该能力切换并按原账核对。六项方案经独立复核签核后，才进入 R1 实施。
