# V0.2.1 R1 实施前技术评审

**R1.0 契约与兼容基线已签核（`bf1226a`）。** R1.1–R1.5 的修订已进入 R2，见[实施方案与 14 项对照](r1-implementation.md)及[本版收口复核](closeout.md)。资源数值是首轮验证预算，调整须记录同等隔离和压力证据。文中的只读样本不能代替 Windows 实机、迁移或桌面验收。

[AD38 与 AD42](architecture-v0.2.1.md) · [Runtime 契约](runtime-contract.md) · [语言契约](language-contract.md) · [验收原表](acceptance.md) · [历史来源](../v0.2/conversation-context.md) · [实施验证矩阵](#六实施验证矩阵)

**对照基线。** `v0.2.0-internal.p21` 指向 `6363160`，包含[内部收口记录](../v0.2/beta.md#当前构建与回归)。Windows x64 成包来自 `815de6b`，版本 `0.2.0-alpha.6`，私有协议 `task_space_v1`，CTSK 8。回接须核对 p21 包摘要，不能只看版本号。三家 API 的实机缺口仍按原记录处理。

| 设计决定 | 实施边界 | 无法满足时 |
| --- | --- | --- |
| 1. 实例 | 沿用物理目录锁，按目录句柄身份发现实例，独立协商本机协议 | 拒绝连接，不另启写入方 |
| 2. 认领 | 一个运行一份前台归属，后台另授。两种入口共享控制代次，重连须本人接管 | 停止新认领，按原键结算 |
| 3. 确认 | Runtime 内 Rust Win32 线程承担 Lite 确认，按动作冻结披露清单 | 信息不完整只可取消 |
| 4. 语言 | 同一系统用户和配置共用一个 Application 写入方、一份偏好及回执 | 写失败仅本次生效，未知先查账 |
| 5. 切换 | CTSK 8 原结构，独立本机清单、三语、只读找回分项切换。新回执由原协议和登记核验 | 保留 p21 回接，持久续用另审 |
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

1. Windows 首批限定本地 NTFS。打开最终目录句柄，允许入口经本地 Junction、大小写、别名或 8.3 名到达同一目标。用 [GetFinalPathNameByHandleW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew) 获得解析后的本机路径。按 [FILE_ID_INFO](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_id_info) 取 `RootKey=(VolumeSerialNumber:u64,FileId:128bit)`。公共祖先目录只短暂打开做属性与路径分量校验，允许 `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`，逐个即关。只对 `<root>` 及实际使用的受管子目录长期持有不共享删除的目录句柄。重新打开入口比较身份，后续以已验证根句柄为锚，开库和发布前后复核父目录链和目标身份。拒绝网络卷、设备、离线占位、无可靠文件 ID 或解析中换目标。
2. 沿用 [desktop::exclusive](../../core/agent-daemon/src/desktop.rs) 的 `<root>/centaurus.lock`。只允许普通单链接文件，禁止重解析、可继承句柄和截断。以写访问、[共享模式 0](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew) 持有到所有写连接及工作线程退出。已有库先验根与文件布局，仅锁文件可按 p21 规则创建。锁文件留在磁盘，禁止删锁抢占。**取得锁才有写资格**，管道、PID、可执行路径、语言配置和数据库内 `task_writers` 都不能替代它。
3. 取得锁后再次比较根句柄，按[原选择器](../../core/agent-daemon/src/local_tasks/selection.rs)的原则拒绝 `project-tasks` 以下的重解析点，拒绝 `owner`、`binding`、库及存在的 WAL、SHM、journal 多链接、越界或孤立伴随文件。固定主库文件身份，核对打开前后同一文件。另一个根若通过嵌套 Junction 或硬链接指向同一主库，直接拒绝。运行中身份漂移立即停收，保留原句柄处理未决事项。
4. [Electron 初始化](../../apps/desktop/electron/ipc/projectTasks.ts) 目前读取 32 位小写十六进制 `owner`，以 `SHA256_UTF8(owner + ":" + decimal(dev) + "-" + decimal(ino))` 的小写 hex 校验 `binding`。Rust 必须逐字兼容 p21 `lstat({bigint:true})` 的设备号和文件号，**不能用 RootKey 代替**。以 p21 生成的文件做双向样本，无法还原同一值时返回 `binding_mismatch`，不改写绑定。数据库 `personal_home` 也须匹配。资料实例标识由根身份、主库文件身份和已验证绑定派生，重新开进程另生成随机 `instance_epoch`，不继承会话。

**按目录区分 ACL。** 既有 `<root>` 须为本人所有，允许本人以及继承的 `SYSTEM`、`BUILTIN\Administrators`，按 [project_file](../../core/agent-daemon/src/personal/vault/secure.rs) 的受信主体范围复核既有项目文件。拒绝空指针 DACL、`Everyone`、`Users` 的允许项以及其他非受信主体的写入、替换、删除、改权限或改所有者权限。无法判定时拒绝，不就地改 ACL。新建暂存目录和 `project-tasks` 时直接应用受保护的本人专用 `O:{sid}D:P(A;OICI;FA;;;{sid})`，子文件继承该权限。公共祖先不套用项目私有 ACL。

**最小只读对照。** 使用 Node 24.16.0 / libuv 1.52.1 对 `README.md`、`Cargo.lock` 和 p21 的 `build-info.json` 读取 bigint 属性，再对相同文件句柄核对两个 Win32 结构。3/3 的 `dev` 等于 [BY_HANDLE_FILE_INFORMATION](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/ns-fileapi-by_handle_file_information) 的 `dwVolumeSerialNumber`，均不等于 `FILE_ID_INFO.VolumeSerialNumber`。3/3 的 `ino` 等于 `(u64(nFileIndexHigh) << 32) | nFileIndexLow`，高位均非零。建议按前者复刻旧绑定，不经浮点数。这只验证当前卷和本机 Node，尚未验证 p21 内置 Electron 的隔离任务库、Junction 或启动竞争。

### 初始化与打开必须分流

**显式初始化 `--init`。** 整个发布过程持有根锁及根目录防删句柄。

1. 锁内重新确认 `<root>` 仅有已验证的锁文件。在根内独占新建 `<root>/.init-staging/project-tasks`，按 [prepare_tasks](../../core/agent-daemon/src/personal/vault/secure.rs) 的创建规则核对私有 ACL、无重解析且同卷。暂存或目标已存在不复用。独占写入随机 16 字节转成的 32 位小写 hex `owner`，只在此处建 CTSK 8 和默认项目。
2. 提交后释放语句、备份句柄和读者，在最后一个写连接完成 WAL 检查点并核对未忙、无未回写帧，再关闭全部 SQLite 连接。对仍存在的主库、`-wal`、`-shm` 逐一做独占打开探测并关闭，确认无占用，禁止删伴随文件解锁。记录主库 `BY_HANDLE_FILE_INFORMATION`，按上式生成、落盘并回读 `binding`。
3. 复核根与暂存目录身份，关闭会阻碍改名的暂存子树句柄。将暂存的 `project-tasks` 同卷改名到 `<root>/project-tasks`，禁止覆盖或跨卷复制。立即在正式路径重新持有防删句柄，核对目录和主库身份、ACL 及链接数。从正式主库句柄重新读取 `BY_HANDLE_FILE_INFORMATION`，逐项比对卷号及文件号高低位，用正式 `owner` 重算 `binding`。按 `ExistingV8` 重开并复验，移除本次空的 `.init-staging` 后才发布就绪。
4. 检查点失败、句柄占用、发布冲突、校验不符或下次启动时发现初始化残留，均返回 `recovery_required`。保留现场，不替换目标、不补写绑定、不重建空库。

**桌面首次启动分流。** [当前初始化](../../apps/desktop/electron/ipc/projectTasks.ts)由主进程写入 owner 和 binding。新版移交给 Rust 后，桌面不得同时创建这些文件。启动守卫先拿锁并在锁内分类，分类前禁发业务帧。所有入口共用同一套暂存、校验和发布流程。

| 识别条件 | 允许的操作 |
|---|---|
| 本人选定空根，仅有合法根锁 | 显式 `--init`。探测、普通打开及重试都无权创建 |
| 受信成包桌面首启，`userData` 已含宿主配置或缓存 | 仅在宿主能证明本次首启、已有项全部符合该包固定的非业务白名单、无历史资料标记且目标及暂存均不存在时，由原生窗口说明位置和影响，默认取消。本人同意后，锁内重新分类，使用专用内部初始化分支。保留宿主文件，禁止向通用协议开放。不能证明首启时允许显式选择全新空根，原目录原样保留 |
| 已有完整 p21 或 R1 资料 | 只按 ExistingV8 复核原根与主体。已有实例按第五节附着，不再初始化 |
| 旧资料痕迹、孤立伴随文件、残留暂存、身份不明、丢失绑定或未知内容 | `recovery_required` 或明确的身份、版本错误。禁止自动修复、认领旧库或回退空库。取消和失败不写业务数据 |

桌面首启证明由受信主进程在创建全新专用用户目录时保留本次创建事实和实际目录身份，Rust 经原继承通道复核。白名单按成包验证的相对项、类型和目录身份匹配，不接受客户端自报的路径列表。预存目录仅凭缺少任务文件不能证明首启。已选新根须在下次启动显式解析为同一资料根，不能因路径丢失自动切换。

**打开及写入方约束。**

- **正常打开。** [Store::open_with](../../core/agent-storage/src/local_tasks/store.rs) 的 `create=false` 仍可执行旧版本分支。拟拆出 `ExistingV8`，不带 `CREATE`，在任何升级或恢复写入前核对 `application_id=0x4354534b`、`user_version=8`、WAL、完整模式定义、外键、完整性、主体与来源。非 8 返回 `schema_incompatible`。保留 `ctsk8_writer()`、递归触发器、`synchronous=FULL` 和现有提交检查。核对未结动作后才宣布就绪。锁冲突、损坏、无权和版本不符分别处理，禁止换库重试。
- **覆盖全部写入口。** R1 构建的 `desktop`、`desktop-resident`、独立服务共用启动守卫。旧 `local-tasks <db>` 与 `workspace <db>` 当前可直接打开文件，必须对受管资料同样取根锁及核验绑定，无法识别所属实例则拒绝写入。任意文件夹测试入口限隔离构建。原版 p21 无法回补此约束，切换前必须停掉旧直连工具和写入方。独占保证限于遵守同一锁的入口，不能把 SQLite 写事务或任意旧二进制当作进程互斥证明。

### 发现、验端与协商

[handoff.rs](../../core/agent-daemon/src/desktop/handoff.rs) 的 `broker(root)` 同时散列目录路径、`exe.canonicalize()`、SID 和 Windows 会话，`check_daemon` 又比较映像路径。移动安装目录后可能拿不到锁也找不到原进程。保留旧协议的票据校验，给新协议单设发现入口。

1. 拟用 `\\.\pipe\centaurus-runtime-<tag>`，`tag=SHA256("runtime-discovery-v1",TokenUser SID,TokenSessionId,RootKey)`。使用下文定长或带长度的编码。不含 exe、显示路径、PID、协议协商结果或应用版本。锁覆盖整个物理根，发现限定当前用户和系统会话。另一登录会话既不能取得同一锁也不得附着。每次实际取得锁生成 128 位随机代次，发现不落明文描述文件。
2. 管道继承 `D:P(A;;GA;;;{sid})`、不可继承句柄、`FILE_FLAG_FIRST_PIPE_INSTANCE`、`PIPE_REJECT_REMOTE_CLIENTS` 与客户端 `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION`。发现管道只接介绍，首个监听句柄持续持有，业务连接各用随机一次性端点。被抢注、验端失败不改名另起服务。[命名管道标志](https://learn.microsoft.com/en-us/windows/win32/api/namedpipeapi/nf-namedpipeapi-createnamedpipew)和[访问控制](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights)只提供入口隔离。
3. 服务端查 `GetNamedPipeClientProcessId / GetNamedPipeClientSessionId`，客户端对称查 `GetNamedPipeServerProcessId / GetNamedPipeServerSessionId`。持有进程句柄，检查存活、创建时间、令牌 SID、登录会话和映像，数据管道再核同一对端及一次性随机证明。新入口以受信发行清单的角色和映像摘要白名单验证来源，可接受不同位置的同一已核验构建。测试构建固定隔离测试端摘要，正式构建不识别测试凭证。未知安装、PID 复用、同名程序、仅凭同 SID 一律拒绝。原 [personal::channel](../../core/agent-daemon/src/personal/channel.rs) 的整包路径和密钥门禁不放宽。
4. 只有锁共享冲突才进入发现重试，起始 80 ms，退避上限 500 ms，总计 10 秒。等待期间只探测入口。原进程退出时，只有打开既有库的 `serve --open` 或第五节的桌面启动守卫可重新竞争根锁并从头复核。超时返回 `instance_busy`。权限错误、旧版占锁、不同会话、启动中无证明均不得删锁、杀进程、创建第二个库或向旧管道试写。
5. 首次配对由 Lite 展示真实调用方、用途、拟授范围和到期时间。配对只在原申请连接内完成，客户端须证明持有申请公钥对应的私钥。将工作区登记公钥、资料实例与主体、作用域、撤销代次及有效期保存在第四节配置根下的 `runtime/<workspace_id>/registrations-v1.sqlite3`，只由该实例的持锁进程维护。此处不保存任务、执行资格或回执。测试登记库及其伴随文件随 `--test-app-root` 隔离。工作区私钥由 Windows 用户密钥存储保管，与 `app_clients` 的应用私钥及登记号分开。每次连接用新随机数、双方进程身份、实例代次和协商版本验证持有证明。撤销或资料身份变化清除旧登记的会话权限。不得复制旧交接的 `connect/proof`、模型凭据或跨域票据。

### 工作区登记与退出标记

`registrations-v1.sqlite3` 采用 `user_version=1`、WAL、`synchronous=FULL` 和外键检查。由持资料根锁的 Runtime 独占写入，核实本人、物理根与原资料绑定后才能开库。配置根下各库独立提交，禁止附加到 CTSK。

| 表及约束 | 其他字段与含义 |
|---|---|
| `workspace_state` 单行，主键 `(user_key,workspace_id,owner_id)` | `instance_epoch, clean_shutdown`。只认本库身份，标记为 0 或 1，代次每次持锁启动更新 |
| `registrations` 主键 `(user_key,workspace_id,owner_id,registration_id)`，前三列外键引用上表 | `client_id, public_key, scopes, capabilities, auth_epoch, valid_until, state`。范围为规范化的获准项目集合及工作区权限。授权代次从 1 单调递增，有效期用 UTC 毫秒。状态仅 `active / frozen / revoked` |

同一主体和工作区的 `(client_id,public_key)` 唯一。`WHERE state IN ('active','frozen')` 的部分唯一索引约束每个 `client_id` 至多一份未撤销登记。新配对必须明确，换钥在同一事务先撤旧再发新号。保留终态及旧号，禁止用空库或新号替代原登记查单。

**复核 P1-02 对应原 P1-06。** 两库共用以下启动与撤销顺序。 下表也约束第四节的应用登记。`clean_shutdown` 属于各库写入方，两个代次和标记互不代用。只在已证首次置备时初始化。既有库缺失、损坏、身份不符或无法判明上次退出时拒绝该域业务，不自动重建。

| 事件 | 持锁写入方必须完成的操作 | 客户端可做什么 |
|---|---|---|
| 正常重启，旧标记 1 | `BEGIN IMMEDIATE` 读旧标记，保留登记状态，换代并置 0，提交后独立回读才开放业务。仅已证首次置备可在无旧标记时以 0 开服 | 有效 `active` 以新证明重连，复核权限后直接查原单。仅客户端退出且写入方仍在也走此路径 |
| 异常重启，旧标记 0 | 同一启动事务将本库全部 `active → frozen` 并递增各自 `auth_epoch`，保留原有冻结和撤销，换代、置 0、提交回读。再次正常重启也不解冻 | 只可走受信恢复或撤销。冻结期间禁止查单、订阅、读写及认领 |
| 本人明确恢复 | 按下述证明条件，以原登记号、冻结后的预期授权代次、当前写入方代次和 `state=frozen` 条件更新为 `active`，授权代次再加一，提交回读后要求新连接证明 | 获权后用原号和原摘要查单，不重放写入、不续租、不接管 |
| 撤销 | 按[持久撤销顺序](runtime-contract.md#登记撤销与故障恢复)先封锁，再将 `active/frozen → revoked` 并递增代次，提交回读才报成功。撤销先行则旧恢复挑战失效 | 撤销是终态。丢回包由受信管理端核对，原业务端无权查询 |
| 正常停机 | 先停收、排空或隔离未决、收回连接和证明。确认撤销均已持久化，按当前代次条件置 1 并回读，之后禁止再受理，关库再释锁 | 任一写入或回读不明均保持隔离，不报告正常完成，禁止强置 1 |

**恢复证明。** 冻结时仅通过配对前的专用申请触发 `ClientPairing(restore=true)`。验自有端、当前同一登录会话、原用户和目标域、原登记号与原密钥持有证明。挑战另绑定新随机数、冻结后的当前授权代次、写入方代次、原范围及未过期的原期限。Lite 明示上次异常退出、可能未保存的撤销和恢复范围，由本人选择恢复或撤销。无法核清、取消或超时保持冻结。禁止扩权、延期、沿用旧证明或恢复已撤销登记。失钥、换主体或过期只能显式 `restore=false` 新配对，旧单仍封存。`operation.get` 与 `dispatch.receipt` 均不能代替恢复证明。

**帧与连接。** 独立通道使用 UTF-8 单行 JSON，首帧限 4 KiB，5 秒内完成版本握手，配对后单帧限 1 MiB。超长、非法编码、重复键或越阶段字段立即拒绝。每连接至多 32 个未决请求、8 个订阅、4 MiB 输出积压，满额关闭慢流并要求重取快照，清理与结算使用独立队列。旧 [daemon.ts](../../apps/desktop/electron/runtime/daemon.ts) 的有界拆帧、单个 `personal` 租约及 `events` 分流继续只服务私有通道。

```json
{"type":"hello","protocol":"centaurus.runtime","min":1,"max":1}
{"type":"hello.ok","protocol":"centaurus.runtime","version":1,"instance_epoch":"<nonce>","pairing":["native"]}
```

| 握手或请求 | 固定回复及后续 |
| --- | --- |
| 无版本交集或向新端点发送 `task_space_v1` | `{"type":"error","code":"protocol_incompatible","min":1,"max":1}` 后关闭。无法解析的旧二进制帧直接关闭 |
| 未配对先查项目、能力、语言或任务 | `{"type":"error","code":"pairing_required"}`。不回显参数、身份、目录、标题、计数、数据库版本或功能清单 |
| 已登记但缺少新动作或说明版本 | `{"type":"error","code":"capability_unavailable"}`。保留已协商的读操作。旧确认器只能取消 |

配对前除协商和随机证明不返回业务元数据。成功后 `session.describe` 才给会话号、授权代次、到期时间和可用动作交集。经核验的自有桌面另可读取 `host_mode=standalone|desktop`。请求须绑定该连接，不能提交可信 owner。协议、构建、CTSK 和确认说明版本分别核对，禁止降级重放。R1 的配对和观察端仅限自有桌面、原生确认路径与隔离验证端。R2 再验通用多连接、游标、流控和内部 SDK。

### 实例资源上限

R1 初始值用于有界负载验证。按实例合并统计独立入口和同进程私有入口占用的共享资源，私有入口自身更低的原限制继续有效。限制由 Rust 执行，分配前预留，完成或取消后归还，不能靠换连接重置。

| 对象 | 初始上限与回收 |
|---|---|
| 客户端与查询 | 同时 16 条业务连接，其中未完成配对最多 4 条。普通只读工作线程最多 4 个，候查请求共 64 个。禁止每个请求各开新线程。闲置读连接 30 秒关闭 |
| 交互和临时输入 | 每进程一个活动确认窗，最多 8 项排队，同一连接至多 2 项等待。未消费的输入、意图与临时引用最长 120 秒，断线立即作废 |
| 内存 | 实例为新协议与共享队列设置 32 MiB 合计可变缓冲预算，覆盖接收、解析、暂存、等待和未发送响应。每连接输出另限 4 MiB。总预算中预留 4 MiB 和独立处理机会给撤权、断线、查账、取消与在途结算。另测进程工作集峰值和空闲回落，缓冲上限不充当整进程内存实测值 |
| 饱和与闲置 | 普通请求超限先返回 `busy`，不签发挑战、不受理写入。慢端积压超限断开，释放其资源。无任务、无订阅、无待决的空闲业务连接 5 分钟后关闭。等待审批不占数据库事务。结算和撤销不得因普通队列满而丢弃 |

记录同时连接数、读线程数、各队列峰值、分配与释放字节、拒绝数和控制请求延时。压力下必须仍可撤权、关闭、核对和结算。R1 用隔离消费者验证上下界，R2 再做多客户端流控和事件回放。

## 二、逐任务执行资格与断线清理

[Tasks::approval](../../core/agent-daemon/src/desktop.rs) 是进程共享的 `Option<Value>`。[loop_host.rs](../../core/agent-daemon/src/personal/loop_host.rs) 在确认后登记 `space/session/id`，离开时清空。该槽位能支撑单次后台交接，缺少连接、运行与许可代次。[resident](../../core/agent-daemon/src/desktop.rs) 是否继续等待重连与某个动作是否可认领必须分别裁决。

### 由 Rust 持有的运行态

| 记录 | 必备字段与生命周期 |
| --- | --- |
| `Connection` | `instance_epoch, connection_id, connection_epoch, registration_id, subject, workspace_id, project_id?, auth_epoch, expires_at, closed`。连接号由服务端随机分配，切项目撤掉原项目资格，断线将连接代次作废 |
| `RunKey` | `workspace_id, owner_id, space_id, root_task_id, task_id, run_id`。清单映射到 `task_runs.attempt + execution_id`，计划映射原计划及实际派发键。返工新运行不得借用旧资格 |
| `Control[RunKey]` | `control_epoch, foreground?, background?, policy_revision, gate_revision`。控制代次只在本进程有效，与持久的 `tasks.revision` 和 `dispatch_gates.gate_revision` 分开。按连接维护反向索引 |
| `Foreground` | 完整 RunKey、发起连接及其代次、登记、主体、授权代次、准许动作、单调截止时间。只有本人明确发起或经确认接管才建立。租期最长 30 秒，仅原执行端每 10 秒携带运行专用续租证明续期，受会话与授权上限约束。过期不接受迟到续期 |
| `Background` | 完整 RunKey、本人批准凭据引用、登记及授权代次、允许步骤与输入范围、剩余预算上限、绝对期限及单调截止时间。仅经明确的后台决定建立，不从登录态、普通发起或窗口消失推断。R1 保留原多步计划上限，最多追加 6 次、10 分钟。独立清单默认无后台许可，协议测试用受控本机样本验证有效、缺失、到期三态 |

新实例所有运行态从空开始。后台在原进程内有效，未证明可恢复的资格在重启后失效。只读端、确认端、MCP 替身、通用心跳和订阅均不能续租。保留 `task_space_v1` 的原交接回包形状，仅为原受信端投影属于它的单个已批准计划。R1 不开放额外并行模型通路。

**宿主接线。** [主进程 release 与 reset](../../apps/desktop/electron/ipc/projectTasks.ts)先停止原执行端续期，经受信私有适配器向 Rust 释放对应运行，再完成会话和项目切换。渲染进程退出、窗口销毁、注销及 IPC 断开分别触发相同清理，不能只清空 Electron 缓存。运行证明仅在原执行端持有。独立端与桌面共同遵守 [ExecutionAuthority](runtime-contract.md#执行资格与接管)。断开单个只读订阅不释放别的执行端。

**C2 迁移。** [现有主进程票据](../../apps/desktop/electron/tasks/dispatch.ts)只作现状对照。新桌面仍单独协商 `agent_dispatch_gate_v1`，并核验 Rust 挑战能力。暂停、继续分别冻结动作、任务与运行、任务及开关修订、控制代次、受信端和最长 120 秒期限。原生界面采集本人手势，Rust 核销后同事务更新开关并写原 `dispatch_receipts`。未协商时不得接受旧布尔决定替代。继续只解除对应派发开关。

新桌面主进程在确认前保存[最小恢复记录](runtime-contract.md#客户端重启与查账)。Rust 以当前登记、项目、动作和原键派生新请求的 32 位操作 ID，预先返回与现有控制指令一致的指纹。原专用 `dispatch.receipt` 增加经协商的只读查单方式，按相同派生键和指纹核对原行、所属项目与运行。旧完整指令查单保持兼容。重启查账不依赖旧门票，不再产生新的暂停或继续决定。

### 同进程双入口的并发边界

- **写入只占短临界区。** 新协议和 `task_space_v1` 共用唯一 `Tasks/Store` 写入方，分别有界排队。预览取快照、结束暂存事务，释放 `Tasks.inner` 和控制锁后才入 Lite 队列。等待窗口、用户操作、管道读写、输出背压及跨进程查语言时均不得持有 `Tasks.inner`、控制锁或数据库事务。确认回包只唤醒待处理请求，重新入写队列并复核。旧 `tasks` 线程不能代为等待。
- **查询独立。** `conversation.find`、`task.get`、项目 `operation.get` 及第五节的提交前查重沿用 [事件读者](../../core/agent-storage/src/local_tasks/store/events/reader.rs) 的 WAL 打开方式。按已核验的库身份建立独立只读连接，`SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NOFOLLOW`、`PRAGMA query_only=ON`、`trusted_schema=OFF`，忙等待上限 100 ms。每个读线程独占连接，限制并发和单页工作量，不排入旧 `tasks` 或 Studio 队列，不取 `Tasks.inner`。`Application` 的 `operation.get` 由应用写入方在自己的配置库上用同样的独立只读方式查询，禁止混库。
- **输出不占快照。** 每次只读事务内核对范围、可见性和版本，复制本页或回执即结束。入输出队列前再核连接与授权代次，撤权丢弃待发结果。各连接由独立输出线程写管道，慢端断开不拖住写队列或控制台。读超时回忙，禁止改走写连接或将查账失败解释为无记录。控制台热态首屏按[原契约](../v0.2/agent-console-contract.md)验证 P95 ≤ 300 ms。

### 事务顺序和结算

运行时共享一个短时控制锁保护连接代次和 RunKey 索引。写线程先取得所需的服务访问权（共享服务按 `Tasks.inner` 串行，已有独立工作连接沿用原入口），再开 [BEGIN IMMEDIATE](https://www.sqlite.org/lang_transaction.html) 写事务，最后取控制锁。控制锁内不再申请其他锁、打开连接、扫描文件、等确认或写管道。断线与到期路径只取控制锁，从不反向等待 `Tasks.inner`、数据库或 `Output`。

1. **认领。** 排队时携带预期 `instance_epoch/control_epoch`。写事务中重核任务写入方、修订、来源、路由、派发开关、审批有效期及预算。取控制锁后再次核对代次、单调时间、当前授权及精确的前台归属或后台许可。未获准回滚，不消费、不扣款、不调用。若需等待放行，先释放事务和锁，再被唤醒后重查。
2. **提交。** 在同一短事务内按该阶段消费审批、预留预算、条件认领并记录执行键。持控制锁至事务提交或回滚，提交成功才把该键交给执行器。前台重绑与后台授权的安装也受同一控制锁保护，只有相应事务提交后可见。超时或提交不明按原键查账。
3. **断线。** 收到 EOF、进程退出、租期到点、撤权或切项目，先在同一锁下使对应连接或归属失效，递增受影响运行的控制代次并撤去前台。保留仍独立有效的后台许可，撤权覆盖后台范围时一并失效。标记未消费挑战作废。解锁后唤醒等待者，撤销订阅、游标、临时引用、输出及私有缓存，停止旧 WAL 读者，最后才允许交接。不能等旧队列排完才撤权。
4. **竞争结果。** 断线先取得锁，已排队的旧代次请求即使刚取得写事务也须回滚。认领先提交，只允许该在途动作以原 `execution_id` 和步骤号或模型尝试键结算。结算走原状态条件更新，重复到达只读原结果，冲突或未知保留待核对。结算不再要求前台在线，也不自动开启下一步。控制代次改变后，仍有后台资格的运行须重新检查，不复用旧排队凭据。
5. **恢复。** 断开不写取消、不抬升任务修订。重连只恢复有权快照。未认领的排队任务须本人接管，已派发而丢失结果的先查账，不能靠接管重做。停机先封新认领、结算或保留未决、收回连接和临时权限，再关写连接、释放目录锁。

**接管的事务边界。** `task.takeover` 按[只读准备](runtime-contract.md#执行资格与接管)取摘要并确保恢复记录可用。首次写入前先按原登记查重，再核原 RunKey、运行与任务修订、控制代次、开关修订及派发开关、执行器存活及未结子项。用 `TaskRun` 确认原任务和剩余步骤。取写事务及控制锁后重查，禁止抢占存活的执行端。以动作名 `task.takeover` 和独立原键按第五节作用域派生操作键，用原 `task_operations` 的 `kind=takeover`、请求摘要和受理时任务修订记录唯一决定。摘要绑定稳定运行身份和原请求预期值，不能用重连后的代次重新计算。提交成功后在释放锁前递增控制代次并安装资格。重启或再次断线令资格失效，重复请求只回原决定。新的接管须本人重新发起，不能据旧决定续租。

**分开外层和单元。** `advance` 尚未提交时保留排队。外层已置 `dispatched` 而已证明原 worker 未启动或已退出的清单，只有同时证明原执行键、固定本机纯工具路由、全部单元仍为 `queued/used=0`、无子调用或其他未决效果、无活跃或排队 worker，才可投影为待接管。接管后沿用原执行键，从第一次单元认领继续，不重复 `begin`、消费审批或扣减尝试。用同一执行键的独占 worker 预留防止迟到竞争。任一证明缺失沿用 [unsettled_roots](../../core/agent-storage/src/local_tasks/store/lifecycle.sql) 的待核对状态。普通任务、模型、PTC 和外部工具不得借此例外恢复。不能等价交给 p21 的中间态先由 R1 核对完毕。

### 暂停后失去执行端

**复核 P1-01 采用方案 A。** [`dispatch_view` 和 `dispatch::eligible`](../../core/agent-storage/src/local_tasks/store/dispatch.rs) 目前分别挡住了 `needs_review` 投影和无活跃 worker 的运行。`dispatch.inspect`、展示及提交共用下列判定。只有目标是 `release`、`dispatch_gates.kind=local AND held=1`、新值为 0 时，才允许按底层 `running` 核验并豁免 worker 存活要求。不得全局改写 `unsettled_roots`、放宽 `hold` 或绕过其他暂停。

1. 原根与当前 RunKey 完全一致，具备第五节的 R1 提交回执且能核实仍是原受理清单对应的运行。改写目标、替换执行键或另行返工不得沿用例外。`tasks.state=running`、`outcome=pending`、`task_runs.attempt=tasks.acceptance_revision`、`execution_id=dispatch_gates.run_id`，原审批 `consumed`，唯一未结效果为该外层 `tool_journal.state=dispatched`。
2. 冻结路由为 `work/checklist`、`executor=tool`、`model=off`、`network=false`、`privacy=local_only`、`billing=device`、`maxModelCalls=0`。`task_units` 非空且与路由逐项等量、同序、同依赖，每项 `state=queued AND used=0 AND max_calls=0`，输入输出摘要和证据均空。无子调用、费用未决、有效执行归属、活跃、排队或已预留的 worker。只有外层派发记录不足以证明安全。
3. 先按原登记查控制回执。首次决定按原 C2 挑战确认，写事务内重读原账，按本节顺序取控制锁并复核以上条件。原写入方及代次、项目开关、权限、策略、来源、`context::pinned`、`outcomes::validate`、任务及开关修订、`guard`、控制代次、编辑暂停、撤回与预算门禁全部保留。任何证明缺失或竞争失败都不适用例外。效果不明保持 `needs_review`。
4. 成功只将 `held: 1 → 0`、开关修订加一并写原控制回执及审计。重复决定只查原单。禁止唤起执行、安装资格、重新 `advance/begin` 或扣费。重读后无其他阻断才投影 `awaiting_takeover`。本人另行 `task.takeover`，以新开关修订及独立挑战重新竞争原执行键，胜者从首次单元认领继续。`run.release` 只释放前台资格。

| 必须接入裁决的既有位置 | 写入与阻断点 |
| --- | --- |
| [lifecycle::control_async / begin](../../core/agent-storage/src/local_tasks/store/lifecycle.rs) | `advance` 消费 `approvals`、将 `tool_journal` 置为 `dispatched`、更新尝试次数，提交后才启动 worker |
| [workers::claim / gate](../../core/agent-storage/src/local_tasks/store/workers.rs) 与 [context::run](../../core/agent-storage/src/local_tasks/store/context/run.rs) | 每个 `task_units` 的 `queued → running` 都重核。完成已有单元走原结算路径。失去下一步资格不能被现有 `execute → finish` 当作执行失败，需单列等待接管分支，退出前有未决只投影待核对 |
| [plans/steps.rs](../../core/agent-storage/src/local_tasks/store/plans/steps.rs)、[个人账本](../../core/agent-daemon/src/personal/ledger.rs)、[API 轮次](../../core/agent-storage/src/local_tasks/store/calls.rs) | `start_loop/mark_loop/loop_step` 中会发起动作的分支、`dispatch_checked` 和后续工具调用的每次认领先核权，保留原费用与次数边界。不得只检查 `loop_host.live()`。未接入的角色不得在独立协议运行 |

`task_space_v1` 的受信执行端也分配内部连接号。原门禁与本节裁决同时成立才可派发。R1 不把观察端接入旧全局 `Control`，不开放例行许可。对新协议无法等价接管的旧执行，继续由原受信桌面负责，独立端仅可按权查看。

## 三、Lite 本机确认与三语说明

### 信任与字段

**选择 Rust 进程内专用 Win32 UI 线程。** 由对应的资料或应用配置锁持有者在本人交互式会话创建有所有者的原生窗口和消息循环。确认线程与 Runtime 只经私有内存通道和每窗一次性发送端通信，窗口过程持有 `confirmer_session` 和窗口随机数。业务管道没有 `approve`、任意窗口句柄或布尔决定入口。桌面 R1 动作亦可使用此原生窗口。原 [reviewPreload.ts](../../apps/desktop/electron/window/reviewPreload.ts) 的滚底与 `isTrusted` 仅适用原票据。旧布尔回包不能核销 R1 挑战。无交互桌面、锁屏、会话切换或确认器退出时不批准，保留取消或重新核对入口。

**单窗串行。** 每进程只有一个 UI 线程和一个活动确认窗。工作区配对、应用登记和建单共用有界 FIFO，仅排入请求引用，不预签挑战，队满回忙。出队复核原申请连接、权限和截止时间后才冻结说明、签发挑战并开窗。排队不续期。取消、断线或到期移除排队项，活动窗先作废挑战、关闭一次性通道并销毁窗口，再处理下一项。禁止嵌套消息循环同时批准第二项。

**异常与测试隔离。** 在 Win32 窗口过程 `extern "system"` 内侧和 UI 线程消息循环外层分别用 [std::panic::catch_unwind](https://doc.rust-lang.org/std/panic/fn.catch_unwind.html) 包住 Rust 处理逻辑。捕获异常时不向 FFI 展开，禁用批准、使本次确认会话及未消费挑战失效，取消待处理请求并通知 Runtime。新确认器就绪前拒绝批准。进程直接终止时按重启查账处理。仅在 Rust 单元测试模块以 `#[cfg(test)]` 注入私有内存确认桩，测试仍走同一摘要与核销逻辑。正常构建和进程集成测试均不包含桩，不留命令行、环境变量、IPC、特殊登记或编译功能开关代批。

**字段编码。** 以下 `H` 使用 SHA-256。按指定字段顺序和独立用途前缀编码。字节串和原样 UTF-8 文本用 u32 大端长度加内容，整数 u64 大端，布尔用 0/1 单字节，枚举用固定 ASCII 名。可空值有独立存在位，数组先写元素数再逐项编码。拒绝重复键、非法 UTF-8 和非预期类型。摘要以 64 位小写 hex 表示。原文保留空白、换行、大小写和字符顺序，不对翻译文本或任意 JSON 序列化结果做身份判断。

| 绑定 | 按顺序冻结的字段 |
| --- | --- |
| `request` | `instance_epoch, connection_id, connection_epoch, registration_id, subject_ref, workspace_ref, project_ref?, action, operation_digest, auth_epoch, policy_revision, control_epoch?, target_type, target_digest, input_digest, candidate_digest?` |
| `target_digest` | `ClientPairing` 绑定申请号、对端证明、登记作用域、目标资料实例或应用配置与写入方代次、范围、期限及是否恢复旧登记，恢复时强制绑定原登记号、公钥、冻结后的预期授权代次和原期限，未登记时使用独立申请连接及证明替代原登记和主体，禁用空登记。`TaskIntent` 绑定新意图号、意图版本、目标项目、SessionBinding、原操作键、输入快照、必要依赖摘要、验收条件和拟授前后台范围，建单前无任务号。`TaskRun` 绑定具体动作、任务、原运行、剩余步骤、预期修订、开关修订及控制代次。其余类型不通告 |
| `manifest` | `action, explanation_version, required_field_ids[], parameter_schema_digest, originals_digest, requested_locale, effective_locale, fallback, resource_version, bundle_digest`。控制端从随包已核验资源独立计算，按钮、标题和说明同组 |
| `challenge` | `challenge_id, nonce, confirmer_session, window_nonce, request, manifest, risk_digest, issued_at, expires_at`。随机数至少 128 位，最长 120 秒，取相关会话、审批和授权中最早截止点，另以单调时钟限时 |

每个风险项为 `(field_id, type, value_digest)`，摘要绑定未翻译的原始值。`risk_digest=H("risk-v1",items)`，按说明清单固定顺序。必显项至少包括调用方、受益方、项目与作用范围、动作、原始输入或授权差异、目的地、外发内容、计费路径、费用与次数上限、写入和不可逆后果、后台范围及截止时间。配对须额外显示读取范围、可请求动作和登记有效期。清单须显示来源会话或将新建会话、必要条件及已绑定上下文、完整目标、验收条件及「仅本机、无外发、不计费、模型调用 0 次、写入本项目、不自动验收」。接管另列原运行、已完成和待做步骤、剩余预算以及不会重做的部分。无费用和费用未知使用不同枚举，禁止省略必显行。

### 协商、展示和核销

1. 确认器在专用通道上报每个动作支持的说明版本集合、字段 ID 和类型、参数模式摘要、各语言资源版本与包摘要。Runtime 指定本次唯一说明版本并与随包允许清单比对。版本不支持、未知必显项、参数缺失或类型错、资源摘要不符均禁止确认。禁止转用旧说明版本。
2. 只有版本、字段和参数兼容且单纯缺译时，才将标题、说明、风险项、单位和按钮**全部**换为同一说明版本的 `zh-CN`。回退包也必须匹配已核验摘要。缺简中或原文无法完整呈现，显示独立内置的取消和升级提示。普通导航文案允许单键回退，缺整个键用随包简中基线，仍缺时显示可读提示，不能借此批准。
3. 确认器回读原文和清单，按实际布局产生 `shown[]=(field_id,type,value_digest,rendered_text_digest)`，逐个核对。使用纯文本、自动换行、不可编辑区。默认焦点在取消，禁止默认回车批准。仅当所有行布局完整、无横向裁切且 `lastVisibleLine >= lastContentLine` 才可启用。滚动、DPI、字体、尺寸变化时重算，点击时复查。切换软件语言不重建已开窗口，不改变说明、位置、费用或期限。
4. 在前台、可见、当前输入桌面且焦点属于此窗口时，检查同一批准控件上的按下与释放，或该控件获焦后的非重复空格键按下与释放。用 [GetCurrentInputMessageSource](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getcurrentinputmessagesource) 检查来源及设备，拒绝不可识别、标记注入、单独 `WM_COMMAND`、程序触发或后台事件。首次有效输入立即禁用按钮。[IMO_HARDWARE](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ne-winuser-input_message_origin_id) 也可能来自具有 UIAccess 权限的进程。此方案信任 Windows 本机交互会话，不能单靠该位证明物理真人。若复核要求隔离受信辅助进程注入，须先补更强的本人验证。
5. 私有回包字段为 `challenge_id, confirmer_session, window_nonce, decision, manifest, shown[], originals_digest, layout_complete, at_bottom, gesture_kind, gesture_seq, presentation_digest`。`decision` 仅允许本次同意或取消。`presentation_digest=H("presentation-v1",H("challenge-v1",challenge),decision,manifest,shown[],originals_digest,layout_complete,at_bottom,gesture_kind,gesture_seq)`。Runtime 以冻结资源和原文重建期望文本及摘要，要求字段一一对应、顺序相同、完整且无重复，检查确认通道归属、序号一次性及两端连接有效。取消始终可用且不需要滚底。
6. 核对通过后，`task.submit` 先按第五节在提交事务内复查原回执。接管和 C2 在各自事务内复核原运行及动作回执。仅首次写入才在目标事务中再验原修订、费用、来源、资格与期限，挑战由 `pending` 条件占用，随目标提交一次。重复决定查原回执。事务失败销毁挑战，结果不明先查账。断线、过期、上下文变化或摘要错误使挑战作废，重开须新挑战。待确认期间不持 `Tasks.inner` 或写事务，不建根、不扣预算。

## 四、Application 三语配置与跨资料实例一致性

### 一个应用配置一个保存方

采用 `<app>=%LOCALAPPDATA%\Centaurus\Application\personal`，偏好库为 `<app>/preferences-v1.sqlite3`。Rust 按系统已知目录、本机 SID 和固定 `config_id=personal` 解析，校验受限 ACL，拒绝重解析点。配置独立于 Electron `userData`、资料实例、项目、模型账号和登录会话号。应用入口可在尚未打开项目时工作。

**测试隔离。** 仅隔离构建允许启动器追加 `--test-app-root <隔离目录>`，用该目录替换整个 `<app>`，首次使用空目录，后续重启复用。测试配置标识绑定测试域和该目录物理身份，拒绝别名指向正式配置。偏好库、`preferences.lock`、端点公告、应用私钥、`app_clients`、`runtime/<workspace_id>/registrations-v1.sqlite3` 及所有伴随文件都归该根，工作区密钥也使用测试命名空间。两个测试资料根只有显式共享同一测试应用根才共用应用登记和语言。缺失或不可用时不回退正式目录，正式构建拒绝此参数。业务帧不得传路径。

### ApplicationWriter 选举与崩溃接管

1. 各 Runtime 非阻塞竞争 `<app>/preferences.lock`，以共享模式 0 持有。仅取得锁的 `ApplicationWriter` 可打开配置写连接、恢复 WAL、发布或撤下端点。配置锁和资料锁相互独立，业务事务内不等待另一把锁。竞争失败者只读公告并连接，权限错误不当成已有服务。
2. 每次当选均生成新 `writer_epoch` 及独立 128 位随机后缀（32 位小写 hex）。以第一节的同 SID ACL、拒绝远程和 [FILE_FLAG_FIRST_PIPE_INSTANCE](https://learn.microsoft.com/en-us/windows/win32/api/namedpipeapi/nf-namedpipeapi-createnamedpipew) 创建 `\\.\pipe\centaurus-app-<suffix>` 的首个监听实例。就绪后在锁内将仅含 `{version,writer_epoch,suffix,pid,process_created_at}` 的私有文件写入同目录，刷新、关闭并原子替换 `<app>/preferences.endpoint`。读者允许共享删除，读完即关。公告与排他锁分文件，管道名不充当授权凭据。
3. **连管前预检。** 先校验 `preferences.endpoint` 的私有 ACL、格式和代次，持有公告 PID 的进程句柄，核对存活、创建时间、用户及受信映像。用 [ProcessIdToSessionId](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-processidtosessionid) 分别查询公告 PID 与本进程。调用失败、不同登录会话或 PID 复用时，在 `WaitNamedPipe / CreateFile` 与握手前停止，不试连、不发帧。通过后才按固定前缀和合法后缀连管。双向验端并比对实际管道服务 PID、会话与所持进程，复查创建时间。握手绑定配置、`writer_epoch` 和新随机数，复读公告一致才验应用登记。公告换代或断线即废弃旧证明和订阅。公告缺失或过期仅按第 1 步重新竞争，未获锁则限时退避。
4. 正常退出先停收、关连接和监听、撤下本代公告，最后释放锁。崩溃后旧客户端可能仍握有 NPFS 句柄，原名再建首实例可能报 `ERROR_ACCESS_DENIED`。继任者只在取得锁后使用**全新随机名**重新发布，不等待旧句柄关闭、不复用旧名、不去掉首实例标志。若新端点创建或发布失败，关闭本次资源并释放锁，只保留临时选择。按第一节判定正常直查或异常恢复原登记后查未决操作、重新订阅并回读修订，不能盲重发或在资料根另写偏好。

**不同登录会话。** 应用写入方与跟随端须在同一 Windows 登录会话。不同会话遇到已有写入方时按[语言隔离契约](language-contract.md#windows-登录会话)仅使用本次显示，不跨会话附着、申请批准、读写偏好库或另设写入方。

### 应用登记的首次置备与复用

1. 从已核验的自有端发行角色取得稳定 `client_id`，不以 exe 路径、构建哈希、PID 或资料目录作身份。首次使用时由受信客户端在 `<app>/clients/<client_id>.dpapi` 置备独立密钥对，私钥只以用户级 [DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) 密文落盘，沿用 [secure::dpapi](../../core/agent-daemon/src/personal/vault/secure.rs) 的禁止 UI 方式，禁用机器级保护。用途绑定应用登记、配置、用户和客户端角色。用私有 ACL、临时密文及同目录不覆盖改名发布。并发首启只用发布成功的一份，另一端丢弃候选并回读。私钥不交给写入方、渲染层或资料库。
2. 写入方先验自有端来源，再验证对本次随机数、双方进程身份、配置、`client_id`、公钥和 `writer_epoch` 的持钥证明。首次申请按第三节 `ClientPairing` 展示应用范围及期限，以应用配置代替项目，未登记前只允许配对。本人同意后，写入方在配置事务内复查公钥与角色的唯一绑定，首次分配随机 `registration_id`，只授予本端语言读写、订阅和原单查询所需能力。并发同一申请只产生一行，回包丢失可重新证明持钥找回原号。第三方、MCP、外部 SDK 或仅同 SID 者不进入 `app_clients`。
3. 每次重连验证新证明、有效期和授权代次。同一用户、配置及自有客户端凭原密钥跨项目、跨资料、无项目、写入方正常重启后复用有效的原 `registration_id`。异常接管先冻结，须完成应用域恢复，工作区登记不能替代它。密钥缺失、解密失败、公钥不符、过期或撤销均不自动恢复旧身份。显式重新配对须使用新密钥及新登记号，保留旧登记和回执的原绑定，新登记不可查旧单。

### 应用配置库与导入

**独立 SQLite 格式。** `user_version=1`，WAL、`synchronous=FULL`，忙等待上限 2 秒。以下关系仅用于应用配置。项目库不附加配置库，不增加表、列、触发器或应用语言事件。`user_key` 由系统 SID 解析，所有修订为非负 64 位整数，语言列约束为 `zh-CN | en | zh-TW`。

| 表及唯一约束 | 其他字段与含义 |
| --- | --- |
| `locale_settings` 主键 `(user_key,config_id)` | `ui_locale, revision, legacy_state`。后者为 `imported / absent / invalid`，首行与一次性导入标志同事务提交 |
| `app_writer_state` 单行，主键 `(user_key,config_id)` | `writer_epoch, clean_shutdown`。布尔标记只记录本配置写入方的退出状态，独立于资料根 |
| `app_clients` 主键 `(user_key,config_id,registration_id)`，前两列外键引用上表，`(user_key,config_id,client_id,public_key)` 唯一 | `capabilities, auth_epoch, valid_until, state`。状态仅 `active / frozen / revoked`。`WHERE state IN ('active','frozen')` 的部分唯一索引限制每个配置各 `client_id` 最多一个未撤销登记。不存私钥或项目登记 |
| `locale_receipts` 主键 `(user_key,config_id,registration_id,action,op_key)`，`op_ref` 唯一 | `request_digest, expected_revision, requested_locale, status, result_revision, result_locale, committed_at`。登记外键引用 `app_clients`。`status=committed/conflict` 均可查。保存原结果，当前值另读。无项目、资料实例、连接号或模型身份列 |

**配置库独立恢复。** `preferences-v1.sqlite3` 启用外键检查。取得 `preferences.lock` 的写入方在公告前执行[同一启动事务与状态机](#工作区登记与退出标记)。上次标记 0 时冻结全部活动 `app_clients`，同样递增授权代次。冻结期间，恢复确认窗使用随包可核验的语言资源，禁止为显示该窗先查受限偏好。本人按应用范围完成 `ClientPairing(restore=true)` 后才可用原号查 `locale_receipts`，随后重新订阅并读权威修订。撤销先封锁待发通知、偏好请求和查账，再按原代次持久撤销并回读。换钥先撤旧，原回执留存。配置锁释放前满足同一正常停机条件才置 1。任一域故障不借另一域解冻或写入。`locale_settings.revision` 不随登记状态或接管变化。

**一次导入。** p21 的 [appearancePanel.tsx](../../apps/desktop/web/features/settings/appearancePanel.tsx) 读取 `centaurus.appearance.v1` 及旧主题、字号键，尚无正式 `uiLocale` 持久来源。已知 p21 首次升级按无值处理，不抓取各资料目录或原型 `localStorage`。若存在另经核实的旧版应用偏好，须先固定唯一受信来源和格式，写入方在首行不存在时只读导入合法枚举。已有行永远优先。确定无值或非法时以 `zh-CN` 和相应标记建首行，初始修订 1，提交后从另一连接回读。读取失败、库损坏、未知版本或旧源暂不可访问时只提示临时简中，保留原件，不写默认值或已导入标记。重置外观不删除该行。

### 写入、查账和失效通知

1. `settings.locale.get` 返回 `{uiLocale, revision}`。`set` 仅接受 `{uiLocale, expected_revision, op_key}`。先核验自有端的应用登记、当前授权及枚举。动作统一为 `settings.locale.set`，稳定操作键在首次发出前生成，摘要为 `H("locale-set-v1",action,uiLocale,expected_revision)`。切项目、换资料、换连接不改变此键与原登记。
2. 应用写入方在 `BEGIN IMMEDIATE` 内重验登记，**先按五列主键查重**。同键同摘要返回原回执，哪怕当前修订已更高。同键异参拒绝 `idempotency_conflict`，不覆盖原行。新键按用户、配置及 `revision=expected_revision` 做条件更新。命中一行，写所选值、修订加一并记录成功回执。命中零行且状态存在，读取当时的值和修订并记录冲突回执。缺状态或任一步失败显式回滚，禁止单独提交偏好。
3. `operation.get` 重新验权后按 `Application + op_ref` 或 `Application + action + op_key + request_digest` 查询。两种方式都限定系统用户、应用配置及原登记。只返回 `op_ref,status,result_revision,result_locale`。错摘要、其他登记、错配置或无可证记录统一不给存在性线索。超时或结果未知保持待核对，禁止换键或断线重放。拿到回执后再读当前值。
4. 仅成功变更提交后向获准连接推送 `{"type":"settings.locale.changed","revision":2}`。不携带语言正文、项目、主体或调用方。通知失败不回滚也不补写。订阅后取快照，期间缓存最高通知修订。新修订或缺口回读，重复、迟到忽略。启动、重连、唤醒、窗口重新聚焦及打开新确认前均按已获应用权限重新取值，覆盖最后一条通知丢失。
5. 当前端立即预览，串行保存，未发出的中间选择合并。以本端选择序号屏蔽迟到结果，上一写入成功后用新修订提交最后选择。冲突展示临时选择和已保存值，由本人决定是否再次提交。已知禁写提示仅本次并允许重试。切换时更新 `lang`、格式化器、导航、无障碍名、托盘与嵌入页，保留焦点、滚动、筛选和草稿。三个选项固定为简体中文、English、繁體中文（台灣）。首屏缓存不得反写，禁止联网翻译。

**最小事务核对。** 用系统临时目录中 SQLite 3.49.1 的简化状态表与五列回执主键，两个连接共享 WAL。首个事务未提交时另一连接仍读旧值且抢写返回 `SQLITE_BUSY`。同一预期修订的两次条件更新分别命中 1、0 行，得到成功、冲突各一条。故意制造回执键冲突并回滚，偏好仍为 `en / 2`。临时样本已清理。这里只核对 SQLite 事务语义，尚未验证真实登记、进程选举、通知或桌面切语。

## 五、能力切换、CTSK 8 与 p21 回接

### 每个动作只选一个入口

按 `构建支持 ∩ 实例协商 ∩ 当前登记 ∩ 项目/任务资格` 决定动作。请求生成稳定操作键前确定协议和处理函数，未决操作固定走原处理方查账。超时、断线、未授权、能力变化均不得自动换协议重交。切换开关只影响后续新意图。

| 动作 | R1 的唯一处理方 | 关闭或缺少能力时 |
| --- | --- | --- |
| 独立本机清单 | 新协议 `checklist.local.v1`，限定 `input.stage / task.prepare / task.submit / task.get / task.takeover / operation.get / artifact.get`，执行端另有 `run.renew / run.release`，只含本人输入、本机清单及本次证据。执行由 Rust 推进。仅另行协商 `agent_dispatch_gate_v1` 的自有端可对第二节的例外清单调用 `dispatch.inspect / dispatch.release / dispatch.receipt`，缺少能力时提示回新版桌面处理 | 独立端显示不可用。原桌面新建清单继续原本机流程，不转发已受理请求 |
| 三语 | 新协议 `settings.locale.get/set/changed` 与应用查账。仅对应 Application 登记 | p21 仍用其原界面，不能覆盖语言记录。R1 断线仅保留本次显示 |
| 本机历史 | 新协议 `conversation.find` 及只读定位，受限于当前项目。抽取原选段校验 | 不支持时保留原有会话查看、显式引用和私人标记。声明需要历史的请求必须提示，不能悄悄少发 |
| 项目与工作台 | 原 `task_space_v1` 私有任务通道保留会话写入、原任务预览和控制、整组验收、知识学习、扩展、投影、控制台及 `agent_dispatch_gate_v1`。除上述受限 C2 路径，新协议只给独立端获权项目选择、原任务定位、清单操作和证据读取。执行资格与 C2 挑战统一由 Rust 裁决 | 不通告未迁移写动作。继续原有的修订、预算、确认和审计 |
| 套餐、API、Studio | 原 `personal`、`studio` 私有通道及其对应的旧任务调用。沿用 p21 的逐次核权、协作返工边界、后台交接及原凭据管理 | 独立端无凭据、模型发送、后台调用或任意目录入口。禁止将私有帧包装成新协议通用转发 |

### `startDaemon()` 启动和锁冲突分流

当前 [resident](../../core/agent-daemon/src/desktop.rs) 将取锁错误统一送到 [handoff::bootstrap](../../core/agent-daemon/src/desktop/handoff.rs)，[startDaemon](../../apps/desktop/electron/runtime/daemon.ts) 在首帧前还会缓存 `initial`。R1 为启动增加互斥结果 `owned / reattached / runtime_attached / unavailable`。握手前不受理业务写请求，不把 `initial` 搬到另一入口。启动守卫按下列时序裁决。

1. **先试根锁。** Windows 成包仍由主进程启动受信 `desktop-resident` 子进程，在读首帧前核验继承管道的桌面对端。Rust 守卫保留系统错误分类。取锁成功则按第一节分流，首次使用先完成受信初始化，已有资料从头验库，同进程托管 Runtime 与原私有通道，共用一个已绑定的 `Tasks/Store`。收到 `{resident:true}` 后才进入 `owned`，按第二节隔离读写。`profile.prepare / task_space_v1` 仅等值核验，不再由 Electron 创建或补写 owner、binding 和库。
2. **只在 `ERROR_SHARING_VIOLATION` 时探测。** 子进程不打开项目库。每轮按 `RootKey` 只读探测新发现管道，存在时核对对端及协议，保存已验证的 PID、进程创建时间和 `instance_epoch`。再非阻塞检查本包同路径的 `broker(root)` 是否正接受后台交接。两者同时出现时必须证明为同一进程。协议不兼容、身份不符、拒绝访问或格式错误立即停止，不能以旧交接降级。端点尚未就绪才按第一节退避，不能先阻塞等待旧 `bootstrap` 超时。
3. **已有 `desktop-resident` 等待交接。** 只有旧专用 broker 已就绪、原桌面已断开清理且同一受信桌面版本与对端匹配，才走 `check_daemon → pinned.reconnect → connect/proof`。票据只经继承的 stdout 交给原桌面主进程，数据管道验 PID 和首帧证明后才置 `reattached=true`。沿用 [ensureLedger](../../apps/desktop/electron/main.ts) 完成原绑定复核再放行私有调用。原进程持锁，辅助子进程退出。已有交接一旦开始，任何失败均不改投新入口。
4. **仅发现新协议。** 辅助进程经继承通道返回独立分支标记和已验代次后退出。主进程收到标记即结束旧启动计时，解除辅助进程退出与新连接关闭的联动，以自己的进程身份直连并复核对端及代次，配对后读 `session.describe.host_mode`。独立服务走 `runtime_attached`，`reattached=false`，只按新协议开放协商出的能力。可经获权的 `project.open` 取得该项目本机清单和可写会话的短期定位引用，按任务读取证据，不能复用另一登记的操作键。需要验收时提供「回到桌面验收」并按第 5 步安全换宿主。若实际是已有前台的桌面宿主，不能接管其私有通道。需要后台交接时须等原宿主明确就绪后按第 3 步重新探测。此分支在适配器处禁用所有旧通道，不发 `profile.prepare`、`task_space_v1` 或旧票据。
5. **两端均未就绪。** 在同一 10 秒探测预算内重试，原进程已退出才重新竞争根锁并回到第 1 步。超时返回 `instance_busy`，关闭临时句柄，禁止删锁、强杀、初始化或重放。旧 p21 不具备 R1 发现能力，跨版本只能停写回接。独立服务缺少的旧宿主功能，须排空、停收并释放根锁后再切回桌面托管。

### 本机清单的持久边界

**准备与摘要。** 用户显式选择获准项目，输入[四行样例](../../README.md#在本机整理清单)。仅接受 `mode=work, action=checklist, model=auto, sources=[]`，不带画布、文件、扩展或脚本。按[会话与意图](runtime-contract.md#清单意图与会话)核对必要上下文、纯本机路由、零模型预算，分配稳定的意图 ID 和版本。预分配新会话身份，或锁定已有会话及尾轮。未选择附件不能省略项目必需规则和会话绑定检查。沿用 [Store::preview/submit](../../core/agent-storage/src/local_tasks/store/record.rs) 的会话约束，将 [write_session](../../core/agent-storage/src/local_tasks/store/sessions.rs) 拆出可传事务的内部步骤。在必回滚的暂存事务中构造轮次和预览，退出事务释放锁。确认前不保存会话、任务或事件，不嵌套事务、不走无 `generation` 的兼容分支。

**复核 P2-02 · 预览没有事件。** [Service::handle](../../core/agent-daemon/src/local_tasks.rs) 对成功请求统一通知。`task.prepare` 必须走独立的无通知路径，暂存事务中以及回滚返回后严禁 `events::notify()`，也不得经外层成功分支、析构或异步队列间接唤醒。成功、失败、取消、异常各测一次，回滚后会话、任务、事件行、水位和通知计数均无增量。真实写入只在确定提交后发布，重复查单不发布。

### 依赖投影

**复核 P1-03 对应原 P1-04。** R1 沿用 CTSK 8，禁止新增依赖标志、补写旧项目或把 `sources=[]` 当作证明。先验证登记与项目可见性。以下检查使用受信 `owner_id, space_id, session_id`，同一任务库快照读取。独立端的**零外部依赖**判定为 `P ∧ G ∧ T ∧ I ∧ S`，并且本人输入以外的文件、画布、知识引用、绑定与扩展请求全部为空。

| 条件 | 通过谓词 |
|---|---|
| P · 项目规则 | [context::profile](../../core/agent-storage/src/local_tasks/store/context.rs) 内 `local_spaces` 必须命中。取同主体项目 `task_profiles` 最大 `revision` 行，只有确定无行才用修订 1、`model=off` 的默认值。有行须修订 ≥ 2 且完整解析并校验原策略。路由满足第二节的纯本机限制，`no_model` 始终受尊重，`required` 必须为空或能由原 [context::run](../../core/agent-storage/src/local_tasks/store/context/run.rs) 对本机结果逐字校验并随路由冻结。无法表达的强制要求拒绝，不能删掉规则或降为建议 |
| G · 提交与写入方 | [transition::enabled](../../core/agent-storage/src/local_tasks/store/transition.rs) 授权通过，同项目唯一 `submission_gates.enabled=1` 且 `generation>0`，复核时须等于准备值。既有任务另验 `task_writers.writer=core`、写入方代次及派发开关。新任务受理前不虚构写入方记录 |
| T · 会话投影 | 已有会话用真实代次，新会话用暂存轮次的有效代次，`context::turn` 必须走 `generation=Some`。独立核实 [memory::local](../../core/agent-storage/src/local_tasks/store/memory.rs) 和 [learn::loaded](../../core/agent-storage/src/local_tasks/store/learn.rs) 的原选择、授权、版本与来源。记忆绑定失败不可折算为空。按同主体、项目和会话查 `learned_selection`，有行必须命中相同 `slug,version,package_hash` 的可用技能，禁止将过滤后的空值当作未选。仅能证实本机偏好为空且无选中技能时才接受 `None`。`Some` 要求 `route.turn.preferences` 与已验证本机列表逐项一致，`route.turn.skill` 与已验证技能的 `slug,version,digest,name` 完全一致或均空。仅接受能以既有路由落实的约束。需要执行技能、依赖外部来源、失效选择被过滤或读取失败被折叠为空均不通过 |
| I · 导入账 | `NOT EXISTS (SELECT 1 FROM source_imports WHERE owner_id=? AND space_id=? AND source='studio')`。同范围的 `project` 导入仍按其实际选用和依赖核对，不能混计或跳过。其他项目导入记录不代替本项目结论 |
| S · 资料根 | 以已锁定的 [资料根](../../core/agent-storage/src/local_tasks/store/transition/library.rs) 为准。须能证实 [Studio](../../core/agent-storage/src/studio/content.rs) 的 `<root>/content.binding`、`<root>/content/` 及其中的 `content.sqlite3`、旧 `<root>/studio.sqlite3` 均不存在。根下游离 `content.sqlite3`、任一对应的 `-wal / -shm / -journal`、残缺布局、重解析或无权检查均不能按空库处理。只有受信父目录下明确不存在才算缺席，不创建、修复或迁移 Studio |

**失败与复核。** 失权、项目停用和修订竞争仍先按原门禁拒绝。无法证明必需集合完整时返回 `required_context_unavailable`，保留草稿并提示到完整桌面核对。即使 I 通过，根上存在 Studio 也不能推出本项目无强制知识。独立端首版不据推荐前三条、无返回值或打不开数据库推定为空。完整桌面仍须用现有权威来源核实，不能自动切宿主重交。

按来源类型、范围、稳定身份和版本排序，将策略修订与内容、门禁代次、本机投影及必要来源、适用性、空集证明纳入 `context_digest`。`task.prepare`、首次提交事务、例外解除、接管及单元认领都要重验。文件检查在控制锁外，依赖根锁及宿主写入串行保证检查至提交期间不能换源，不能保证就阻断。已命中回执只按当前权限查账。`execution_routes.rules/route` 及原绑定不能留存和复核必要依据的组合保持关闭。

| 稳定标识 | 计算和保存规则 |
| --- | --- |
| `operation_key` | 客户端在 `task.prepare` 前生成单一 `op_key`，据此预分配任务键作为旧预览的内部标识，不建立任务。服务端从当前获权的 `Project` 范围和工作区登记解析 `scope=(workspace_id,owner_id,space_id,registration_id,"task.submit",op_key)`。按第三节编码取 `H("r1-submit-v1",scope)` 前 128 位小写 hex，兼作清单 `task_id`。不得用应用登记、客户端自报主体或临时项目引用派生 |
| `full_request_digest` | `task.prepare` 返回稳定的 `intent_summary=(intent_id,intent_version,session_binding,input_digest,acceptance_digest,source_versions,context_digest,expected_project_revision,expected_policy_revision,route_digest,cost_limit,model_limit,background_scope,background_limit)`。`session_binding` 按契约冻结稳定业务身份。`route_digest` 只覆盖稳定执行选项与限制，不使用含暂存 Draft 的执行指纹。`task.prepare` 一并返回 `request_digest=full_request_digest` 供首发前保存。`task.submit` 随原键和意图引用原样带回摘要字段，服务端根据稳定字段计算 `H("r1-task-request-v1",scope,intent_summary)`。源为空也显式编码。按首次请求的预期修订与纯业务参数计算，不混入易变会话 `generation`、暂存轮次、连接或实例代次、会话票据、传输号、临时挑战号或展示语言。禁止间接散列含这些值的旧预览或挑战。当前权限与代次另验 |
| 持久回执 | [task_operations](../../core/agent-storage/src/local_tasks/store/lifecycle.sql) 的主键为 `(owner_id,operation_key)`，外键要求任务已存在。仅新协议的 `task.submit` 在现有 `kind` 列写 `r1.submit.v1`，`fingerprint` 保存 `full_request_digest`。第二节例外须核对同主体、项目、任务、`operation_key=task_id` 及该不可变提交类型。p21 的 `kind=submit` 永不适用，不以两个摘要不等推断来源。接管另用 `kind=takeover` 及独立的 `H("r1-takeover-v1",scope,RunKey,expected_task_revision,expected_gate_revision,expected_control_epoch)`，操作键用 `H("r1-takeover-key-v1",scope)` 前 128 位。`scope` 内动作改为 `task.takeover`，不派生新任务。[lifecycle::queue](../../core/agent-storage/src/local_tasks/store/lifecycle.rs) 目前共用 `hash`，须为写 `op` 单传协议动作类型及回执摘要。`tasks.submit_hash`、`task_runs.request_hash`、工具账和审批仍用原绑定，旧桌面和其他原有操作的回执不变。若 p21 依赖 `fingerprint` 与 `submit_hash` 相等，停止切换，不加旁账 |

**一次意图只认一个键。** 生成意图时将原登记、作用域、原操作键与 `intent_id` 一对一绑定。未决索引按意图和键双向核对，同一原连接对未过期意图的相同准备返回原冻结内容，异参冲突。相同意图改键在签发挑战前拒绝。事务内再次核对这份绑定和待消费状态，提交后该意图不能再创建根。重启后内存意图全部失效，仍可用原键和摘要查持久回执，无有效意图不能在未命中时写入。不同会话的独立目标即使同文也不合并。

**`task.submit` 两阶段查重。** 两处共用同一查重判定，按主键读 `space_id,task_id,kind,fingerprint,revision`，不以 `fingerprint` 过滤查询。先验当前登记、项目权限和回执归属。失权或归属不可证不披露存在性。同一范围内任务键、动作或摘要不符报 `idempotency_conflict`。若本次请求中的意图与已绑定操作键不一致，首次写入一律拒绝。已提交且匹配只返回原提交回执（原任务、受理状态及当时修订，引用按当前权限重发），不续权、不触发 `advance` 或自动验收。

1. **前置只读查重。** 完成身份、字段和作用域验证，按请求重算键与摘要，立即用第二节的 WAL 只读连接查 `task_operations`。这一步在校验内存意图、重建轮次以及签发 Lite 挑战**之前**。同键同摘要且仍获权直接返回，哪怕意图已消费、会话代次已变化或 Runtime 已重启。读失败或状态不明只查账，不按未命中继续。
2. **仅明确未命中才确认。** 核对意图与键的唯一绑定，按 `(owner_id,operation_key)` 登记进程内唯一待处理请求，同参并发返回待确认状态，异参拒绝。取得处理权后再读一次原账，覆盖首读与登记之间另一请求刚提交并退出的窗口。仍无回执才校验原连接内未过期意图，逐项比较服务端冻结的会话绑定、输入、必要依赖、验收条件、预期修订和路由与 `intent_summary`，禁止仅凭客户端摘要建单。缺失或已过期不自动补建。按第三节签发一次 `TaskIntent` 挑战，`request.operation_digest=full_request_digest`，锁外等待。
3. **提交事务内并发复查。** 收到可信决定后取得写入权并 `BEGIN IMMEDIATE`，重新核权，先按同一主键和判定复查 `task_operations`。若已有提交，结束事务、作废多余挑战，返回原回执或冲突。只有仍未命中才先验新会话 ID 未占用，或原会话可写且准备时的代次、尾轮及版本仍相同。重核项目规则和全部必要依赖，随后在原绑定上重建本次消息和会话代次，核对 `sessions::pending`、预览、审批、费用和控制代次。用事务中复核的业务字段重算完整摘要，一致才核销挑战。不能等到 `queue` 的重复键错误才处理竞争。
4. **原子受理。** 按 `record::prepare → lifecycle::queue` 同事务写唯一根、运行、审批、原工具账与提交回执。按第二节持控制锁提交，成功才安装前台资格。失败全部回滚，所有出口释放待处理登记。提交结果未知先按原键查账。Rust 另行 `advance` 认领，两次提交间若断线，已建单保持排队，按第二节接管。完成后仍由本人验收。

**复核 P2-01 · 客户端落盘。** 按[恢复记录契约](runtime-contract.md#客户端重启与查账)在首发前以 `(client_id, scope_id, op_key)` 为唯一键隔离保存 `PendingOperation` 并回读。提交、接管、C2 和语言请求均适用。按第一节区分正常重连与异常写入方恢复，原登记重新生效后才用 `operation.get` 凭原登记和 `Project` 作用域、动作、原键、完整摘要或同等绑定的受保护操作引用查账。不得换键或自动重交。查无确定结果保持待核对。内存意图和等待中的决定不跨重启恢复，提交回执与执行、验收分开计数。

### CTX-01、02、06 的只读范围

R1 提前试验 [conversation.find](runtime-contract.md#对话历史) 的本机读取子集，不通告 `conversation.preview` 或历史派发。输入为 `project_ref, mode=previous|search|only_this, source_session_ref?, query?, cursor?, limit`，无目标会话也能检索。建议检索词最多 256 字节，每页最多 20 条，单次至多扫描 256 条有权候选，返回正文合计不超过 64 KiB。按会话最近活动、会话 ID、位置和版本做稳定键集分页。短期引用最长 120 秒。只在受信本人端显示原文，返回 `source_ref,role,version,range,local_only,provenance,availability,reason_code` 和允许的文本，无发送票据。[状态与缺失语义](runtime-contract.md#r1-本机读取与存储评审)按原文与问答分别核对，不能用本机可见替代可信关联。

1. 在一个只读快照内先核验资料、登记、主体、项目、可见会话及未归档条件。按 [linked_turns](../../core/agent-storage/src/local_tasks/store/lifecycle.sql) 每个位置先取最新版本，再判断可读性。复核来源、撤回、失效、原文类型与依赖后才匹配、排序、分页。拒绝跨项目标题、计数和存在性泄露。排除草稿、私人标记、勾选状态、本机提示、工具输出、附件和画布，不以最后一次打开时间推断消息时间。
2. `previous` 必须有已核权的当前 `source_session_ref`，空白页无此引用时不猜测会话。先锁定该会话实际上一轮的位置，按该位置的最新可用版本核对成对提问与回复。上一轮缺失、已撤回或无法证明完整时提示不可用，不能先过滤再向前替补。`only_this` 清空暂选。空白页手选仅在当前连接保存引用，可定位、移除。搜索不调用 `session.save`，不创建新会话或更改草稿。
3. [conversation.rs](../../core/agent-storage/src/local_tasks/store/conversation.rs) 的 `excerpts` 需要目标会话。提取内部 `excerpt` 的来源复核，空白页以已核权的项目范围代替目标会话前置检查，不伪造占位会话。沿用 `(owner,space,session,position,version,role,start,end,body)` 的选段摘要，UTF-16 半开区间最多 4,096 单元，禁止拆开代理对。原文相同的不同轮分别保留。引用另绑登记、连接、实例、授权代次和查询条件。定位时重读原文并核验，失权、换版、归档或断线清空旧结果，过期重取。
4. [CTSK 8 模型表](../../core/agent-storage/src/local_tasks/store/model.sql) 的 `personal_inference.scope_json` 约束为 `local_only`。[session_turns](../../core/agent-storage/src/local_tasks/store/sessions.sql) 中的 `goal/response` 可由旧界面提交，不能证明模型回执。无可信关联的旧消息最多定位到本人有权的本机原文，标为来源未核实，不自动认作完整问答。伪造、失败、停止、缺关联或同文不同轮不可补造绑定。旧回复、手选片段及衍生摘要均不得进入模型输入、长期学习或授权。R1 只读结果不进入现有发送路径。

**R2 前专项评审。** R1 不更改 `project-tasks/tasks.sqlite3` 的 CTSK 8 表、约束、视图、索引、触发器或版本，不借 `grant_json`、私人标记、旁库保存跨会话续用关系。R2 先证明能在权威事务内同时绑定请求回执、输入输出、来源会话与轮次版本、接收方、授权代次、上游依赖、撤权与去重。做不到再提 CTSK 9，须另审 DDL、旧记录默认仅本次、旧端拒写、中断重开、受控副本恢复与未决查账。通过前不开发持久续用。CTX-03–05 与 CTX-01/02 的真正发送留到 R2。

### 停用新入口和回接 p21

1. 用空目录、p21 完整库、含已提交 WAL 和未决回执的隔离库各建一组。停旧写入方，在非生效位置验证可恢复副本。保留 [SQLite WAL](https://www.sqlite.org/wal.html) 及相关库的一致状态，禁止只复制主文件。[在线备份](https://www.sqlite.org/backup.html)可用于生成包含已提交数据的独立库，但文件身份会改变。演练在原位置保留原文件做回接，异地副本只能经已核准的恢复绑定流程，不手改 `owner/binding`。没有可验证恢复路径就停止该组切换。
2. 记录 p21 的 schema 定义摘要、主体和文件绑定、项目与规则修订、任务和运行键、来源及成果版本、审批、用量、未决执行键与回执。打开 R1 后执行一条本机清单，演练提交前中断、提交后丢回包、已派发未结算、语言切换和只读找回。每次从原账本核对新增行与未决项。
3. 禁止新意图和执行接管，冻结新认领。原连接只许查账和结算。未消费挑战失效，清订阅、关闭工作线程及 WAL 读者，保存未决状态。无可靠结算边界、仍有后台动作或 p21 无法表达的未决效果时保持新写入方受限运行，禁止换端抢写。确认进程不再持有写连接后释放锁，关闭新协议启动选项。
4. 用已核验的原 p21 在同一隔离资料根重开。复核 `task_space_v1`、CTSK 8 和上述快照，差异只允许样本中明确批准的变化。按下表独立回读，再重启检查无重复派发、扣费或自动验收。p21 不接触应用语言库。模拟未知结构须在隔离副本拒写。结果不符立即停写，保留新账本和原回执前向修复，绝不用旧备份覆盖新增效果。

| 对象 | 核对方和通过条件 |
|---|---|
| 原任务 | p21 按项目、来源会话和 TaskKey 定位同一根和原轮次。禁止复制任务、按标题合并或重建会话 |
| 原成果 | p21 读回按序三项、原成果版本、摘要及本人决定。只读打开不改变用量或验收 |
| 原执行证据 | 对照 p21 原运行键、批准、执行日志、预算、未决项与来源。原控制回执仍按原接口验证 |
| 新协议回执 | 先确认 p21 回接前后原不可变行不变。停止 p21 后，再用 R1 原登记与原摘要查提交、接管回执。不能把 [p21 的 Control 查单](../../core/agent-storage/src/local_tasks/store/lifecycle.rs)当作新提交查单。无原登记只按当前权限核对任务事实 |

另用新版完整桌面走[收下与拒收](acceptance.md#接回原任务)。独立附着只查证据，获得本人同意并确认无其他端使用、无未决切换风险后才排空独立服务，回到桌面托管。不能切换时说明原因并保留待验收入口。

## 六、实施验证矩阵

以下均为**实施时新增或扩展**的测试，未作为本轮通过证据。编号沿用[原验收清单](acceptance.md)，不增加矩阵项。Rust 单测名称均为建议过滤名。无 Electron 组拟在 `core/agent-daemon/tests/runtime_r1.rs` 组织，使用单独编译的 Rust 测试客户端和隔离资料，桌面组脚本位于 `apps/desktop/test/`。

| 原编号 | Rust 单测 | 无 Electron 隔离集成 | 桌面脚本及判据 |
| --- | --- | --- | --- |
| R1-01 | `checklist_submit_once` 核对回滚预览、两阶段查重、候选证据和原执行键 | `lite_checklist` 在未安装 Node/Electron、无账号的 Windows 上启动、配对、确认四行输入，正常停机重启直接查单，另测写入方崩溃后先 `ClientPairing(restore=true)` 恢复原登记再查单。结果依次为检查安装包、核对版本、准备发布清单。一根、一条提交回执、完整证据、零外发 | 拟增 `runtimeReconnect.mjs` 回读同一任务及证据摘要，再跑 [projectTasks](../../apps/desktop/test/projectTasks.mjs)。桌面在独立样本各做一次收下与拒收，不得重建或自动验收 |
| R1-02 | `root_identity_and_binding` 校验卷号、高位文件号、重解析、硬链接、SID、代次及协商编码 | `launch_race` 用同步屏障同时启动两份受信路径副本，组合长名、别名、Junction、已启用的 8.3、另一资料、换目标、抢注、旧协议和错误会话。只出现一个持锁写入方，合法端同代次，拒绝帧无私有字段 | 扩展 [daemon](../../apps/desktop/test/daemon.mjs) 与 `runtimeReconnect.mjs`。双向验证绑定，无备用空库、重复启动或强杀。8.3 不可用须换已启用的测试卷取证 |
| R1-03 | `claim_vs_disconnect` 在取锁前、提交前、提交后、结算前设屏障，用虚拟单调钟跑两种先后次序 | `lease_matrix` 交叉后台有效、缺失、到期与同项目观察、另一项目观察、MCP 替身、无人在线。注入断管、半开超时、切项目、撤权、重启。无权新增认领为零，已有键最多一次结算 | 扩展 [dispatch](../../apps/desktop/test/dispatch.mjs)、[projectPlanFlow](../../apps/desktop/test/projectPlanFlow.mjs)。确认旁观与重连不续权，无重复请求和开机项变化 |
| R1-04 | `strict_open_v8` 校验空库、错误版本、模式差异、绑定缺失、孤立 WAL、初始化断点 | `cutover_recovery` 在入队、派发、结算时制造中断，分别测正常重启直查与异常重启冻结、`ClientPairing(restore=true)` 恢复原登记后查单，逐项比对账本，未知效果禁止重跑 | `runtimeReconnect.mjs` 按上一节回接原包再返回 R1 查单，复跑 [projectTransition](../../apps/desktop/test/projectTransition.mjs) 和 [个人版隔离](../../apps/desktop/test/personal.mjs) |
| LANG-07 | `locale_import_once` 模拟有效旧值、无值、非法值、读失败及原型键 | R1 先验无项目保存、切项目、重启、换登录会话不跨端确认。R2 用 `application_pair` 验证两个资料共用一份配置、并发置备、隔离根和丢末条通知 | 拟增 `runtimeLocale.mjs` 验证回焦回读、外观重置、无项目事件 |
| LANG-08 | `semantic_key_parity` 切语前后对照参数、状态码与格式化输入 | `locale_during_run` 三语轮换，比较任务、证据、输入、时区、用量及派发计数 | `runtimeLocale.mjs` 与 [workSurface](../../apps/desktop/test/workSurface.mjs) 检查托盘、嵌入页、焦点、筛选、滚动和无障碍名称 |
| LANG-09 | `frozen_presentation` 测试换原文、换窗、过期、重复决定、未滚底和窗口回调 panic | `lite_confirmation` 两次请求单窗排队，三语长文，本端切语，R2 再由另一端切语、缩放后重新判底。冻结资源和期限，拒绝伪造摘要，可信批准一次 | 拟增 `runtimeConfirm.mjs`，复跑 [text](../../apps/desktop/test/text.mjs)。取消零执行，下一窗用新语言 |
| LANG-10 | `fallback_by_group` 区分单键、整键、整组，注入旧版本、参数错、未知风险项 | `lite_manifest` 三份资源逐一去译文、去简中、替换费用字段。只允许同版本完整回退 | `runtimeConfirm.mjs` 验证不露内部键名、不能跳过风险行，始终可取消 |
| LANG-11 | `locale_cas_receipt` 检查查重顺序、冲突回执、非法值、回滚与旧响应 | R1 本端分别测正常重启直查与崩溃后恢复再查。R2 `application_race` 两进程同修订提交，丢首包后更换资料凭原登记查账，再试错摘要、异参、换登记、禁写。`application_writer_failover` 保留旧管道句柄，写入方崩溃后接管，恢复原应用登记再查原单 | `runtimeLocale.mjs` 验证只递增一次，冲突不重放，临时值可区分 |
| LANG-12 | `manifest_parity` 对照三语资源键、必显字段、参数和语义版本 | `lite_compat` 旧确认器 + 新说明必须禁批。核对真实呈现摘要与授权原文 | `runtimeConfirm.mjs` 比较新旧窗口，任务及历史回执不变 |
| CTX-01 | `previous_exact_turn` 覆盖上轮失效、同文异轮、编辑及撤回 | `history_previous` 核对上一轮位置、角色和完整性，仅本次结果为空 | 扩展 [conversation](../../apps/desktop/test/conversation.mjs)，只定位、不发送、不跳到更早轮次 |
| CTX-02 | `local_excerpt_scope` 覆盖 UTF-16 边界、归档、项目隔离、失权与过期 | `history_blank` 空白目标跨会话定位、移除，仅本机旧答复不生成发送引用 | `conversation.mjs` 验证私标未参与、未创建空会话、跨项目无标题与数量 |
| CTX-06 | `legacy_history_provenance` 注入伪造、缺关联、同文不同回执 | `history_v8` 用 CTSK 8 副本比对检索前后模式、来源和许可，无提权、无历史写入 | `runtimeReconnect.mjs` 与 [planCatalog](../../apps/desktop/test/planCatalog.mjs) 验证 p21 仍按本次输入处理，未自动带历史 |

### 复核新增的故障与竞争用例

| 编号与样本 | 注入时点 | 必须观察到的结果 |
| --- | --- | --- |
| R1-01 · `checklist_submit_once` | 首次提交后丢回包、清内存意图并改变会话 `generation`，正常重启后凭原登记新证明直查原单，再显式送同键同参。分别改输入摘要、预期修订和撤权 | 摘要不随挑战和代次变化，获权重试只返原提交修订。异参冲突，失权不可见。新增弹窗、建单、派发均为零 |
| R1-01 · `submit_race` | 两请求同时首查未命中。另在确认结束和 `BEGIN IMMEDIATE` 之间以测试屏障提交匹配或冲突回执 | 同一意图另换操作键须在消耗前后均拒绝，同键正常并发只出一个挑战。事务内复查分别返回原单或冲突，不核销第二份决定，不写第二个轮次、根、运行或审批 |
| R1-02、04 · `init_publish` | 已有根继承本人、SYSTEM 和管理员，另试 Everyone、Users 及非受信写权。持根锁时并发打开公共祖先请求删除访问。暂存库检查点繁忙、占用 WAL 或 SHM、发布前置入同名目标，改名后替换主库 | 公共祖先无防删占用，根及受管目录受保护。合法根可用，新目录仅本人。异常不覆盖、不就绪。成功时正式路径卷号、文件号和绑定都与暂存核验值一致 |
| R1-02、04 · `runtimeReconnect.mjs` | 覆盖桌面先开、独立服务先开、驻留进程已可交接、两端同现、验端失败和启动中退出 | 分别核对 `owned`、`runtime_attached`、`reattached`、`unavailable`。双端须同一进程才交接，拒绝不降级，重新取锁仍仅一个写入方，无旧帧误投 |
| R1-03、04 · `dual_entry_reads` | 1 个主窗口、1,000 条可见历史、2 个活动根，保持 Lite 窗等待并阻塞一条新管道的消费。另端并发执行三种只读查询和旧端写入，连续采集 100 次热态 50 条首屏 | 旧端可独立提交和处理断线，慢端无锁占用。只读连接拒写，结果失权清空。记录首屏 P95 ≤ 300 ms 及超时数，不剔除失败样本 |
| R2 联验 LANG-07、11 · `application_pair` | 两个资料根共用一个 `--test-app-root`，并发首次置备后换根、换项目、重启。再换测试应用根、破坏密文、撤销或模拟第三方 | 同一自有端一份密钥、一个有效应用登记。工作区登记库按资料分开，正式目录零读写。隔离根和新登记无权查原单，第三方入表数为零 |
| LANG-09、12 · `lite_queue` | 单测桩在滚底前、回调异常、取消、排队过期与断线时交错两项请求。用非单测产物复查注入入口 | 同时最多一个窗口。异常不跨 FFI、不批准，旧决定不可复用，过期请求不弹窗。进程集成和正式版无确认桩，真实成功路径另做人工验收 |
| R2 联验 LANG-11 · `application_writer_failover` | 写入方在配置事务提交后、回包及通知前崩溃。跟随端故意不关旧 NPFS 句柄，两个候选同时争锁，再试过期公告和原操作查账 | 仅持锁者以新后缀和新代次发布，旧句柄未释放也能接管。过期公告不可用。未恢复前禁止查询，完成应用 `ClientPairing(restore=true)` 后经新管道查得一次成功，重订阅回读补齐丢通知，修订只增一、回执仅一行。提交前崩溃的对照组无半写、未知不重发 |
| R1-01 · 会话和上下文 | A、B 同文，互换意图和会话，预览后修改尾轮、改绑技能、撤回强制来源。再移除 Studio 试空项目与依赖项目 | 只在原会话建一根。不可核实的必需集合阻断，取消不留新会话。已提交后会话换代仍能按权查单 |
| R1-02、04 · 桌面首启 | 仅有已核验宿主文件、空根、完整库、孤立绑定及暂存残留分别启动，测试取消和竞争 | 仅合格首启可按确认初始化。旧库不重绑，损坏不新建，保留宿主设置 |
| R1-03 · 归属与接管 | 管道在线切项目、释放会话、关闭观察页、丢渲染进程。在提交后、外层已派发但单元未认领、单元效果不明三处中断 | 前两处经原账证明后仅一个接管者继续。第三处只核对。暂停、过期、并发接管、迟到续期不越权。新版桌面私有通道与独立端分别计数，原 p21 不参与新协议联机 |
| R1-03、04 · 持久撤销 | 在封锁后持久化前、提交后回包前和清理期间模拟异常退出，再用原登记和另一个合法登记连接 | 不确定时先隔离。已撤销者零新增读取和认领，旧挑战、租期和输出失效。其他登记独立复核 |
| R1-01、04、LANG-11 · 客户端丢失 | 首发前记录不可写、首包丢失后客户端与服务同时退出。再试原登记失效 | 记录不可写不发送。写入方正常重启直查，异常退出先恢复原登记再查，未明不重发。新登记仅能核对当前获准事实 |
| R1-02、03 · 实例限额 | 多连接同时占满查询、缓冲和确认队列，阻塞慢端，随后断开并推进空闲钟 | 拒绝新增普通工作，撤销及结算可完成。连接、线程、缓冲和临时引用按上限回收。R2-04 补验多端流 |
| R1-04 · 继承 | 按[继承集](acceptance.md#继承与联合验收)复用 Alpha.6 测试样本，两次打开同一已验收成果，再撤回上游 | 原预算与返工次数、有效学习贡献、来源依赖及 C2 决定逐项可核对，无额外计费或自动学习 |
| R1-01、04 · 两库退出标记 | 对两个域分别模拟仅客户端崩溃、正常重启、撤销提交前后崩溃、连续异常启动及冻结后正常退出 | 正常有效登记重验后直查。异常先拒查，本人 `ClientPairing(restore=true)` 后原号查一次。换钥、失权、过期或已撤销均不得恢复。两库互不解冻，无自动派发 |
| R1-03、04 · 暂停断点 | 外层派发后暂停、worker 退出，释放与接管各做并发及回包丢失。反例覆盖原 p21、空单元、已用单元、旧开关修订、预留 worker、子调用与费用不明 | 展示和提交一致。仅合格清单解除一次，认领增量为零。显式接管才可首次认领，审批与尝试不重复。反例均不能走例外 |
| R1-01 · 准备与依赖 | 对五项谓词逐个置假，含仅有绑定、旧库、孤立 WAL、失效技能、无代次、项目开关变化。对照空项目与可本机验证的规则。记录暂存前后事件与通知计数 | 可证集合才允许准备。未知依赖在确认前阻断，预览成功及所有回滚出口均零通知、零持久增量 |
| R1-01、04、LANG-11 · 恢复记录隔离 | 同键跨客户端、作用域、登记及测试根并发写，原槽再写冲突摘要，模拟原子发布失败 | 互不可读、不可覆盖、不可误清。失败不发送，按原三元组查明才清理 |
| LANG-07、11 · 连管前预检 | 公告换成跨登录会话、已复用 PID 或查询失败。在连接前后替换公告 | 预检失败时管道打开次数为零。连接后发现换代不发送业务帧，临时选择不写回 |

**取证顺序。** 先在隔离构建运行 Rust 单测和 [desktop.rs](../../core/agent-daemon/tests/desktop.rs)、[handoff/tests.rs](../../core/agent-daemon/src/desktop/handoff/tests.rs) 原回归。再把纯 Rust 产物带到干净 Windows 环境，禁用外发并记录进程依赖、锁持有者、认领数和证据摘要。隔离客户端可以发起请求及模拟拒绝、并发和失败，不能生成批准决定。Lite 成功路径另需在解锁会话手工完成原生确认。最后在桌面环境核验 p21 包身份、回接和三语。仅保留脱敏状态与摘要。应用跨实例正式联验和 SDK 归 R2，真实 MCP、Web、编辑器与外部接入留到相应批次。

**停止条件。** 出现第二写入方、失权后新认领、重复任务、旧说明核销、切语改变业务账、p21 无法兼容或历史误外发，立即停止该能力切换并按原账核对。按[分阶段退出条件](r1-implementation.md#阶段与退出条件)记录每项待验结果。
