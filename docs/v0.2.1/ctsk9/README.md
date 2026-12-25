# CTSK 9 候选 DDL 与隔离迁移记录

**原存储方案于 `9550866` 签核，本轮调整后的模式待复核。** 签核范围限于[存储与兼容性](../r2-history-storage-review.md#五ctsk-9-迁移与回滚演练)。在尚未向正式资料开放 CTSK 9 时修正独立授权与隐私降级约束，以下为新摘要和隔离复跑记录。旧候选 9 样本与新定义不兼容，严格开库会拒绝，演练从隔离的 8 重新开始。[实施与复核入口](../history-implementation.md)提供显式离线升级，启动时不自动迁库。旧对话没有新增外发许可。CTX-01–06 保留原验收状态。

## 冻结的三项决定

1. **旧回执不补授权。** 仅允许本人主窗口、同一资料实例和项目内的 ChatGPT 套餐普通文本使用新用途。已存在的问答不建立来源。只读取历史、没有未来许可时，回答仍为 `local_only`。新范围 `conversation_reuse_v1` 只属于模型回执，禁止解释为通用同步许可。使用某条回答与接受成果、积累经验分开。
2. **受理、派发、结算必须可逐项核对。** [候选 DDL](candidate.sql) 的五张表以主体和项目限定操作、策略、请求、轮次及有序来源。项目和目标会话共同限制读入，项目和来源会话共同限制未来用途。每次写入递增修订，只有对应权限收窄时才推进撤销代次。撤销再开启不能复活旧来源。完整依赖按最终目标复核，最多 16 层、256 个不同任务，递归查询另设 4,096 个任务与深度组合的上限，超限整组拒绝。
3. **原文件恢复仅限尚未放行业务的窗口。** 需同时确认未放行、原文件身份一致、当前模式及逐表摘要与刚迁移的结果完全相符、备份仍可验证。任一条件未知或已有新回执均保留 9，停写并向前修复。应用偏好、配对、待查记录和密钥不跟随任务库回滚。

## 复跑

使用 Windows、Python 3.12 和 Rust 工作区。以下 PowerShell 命令从仓库根执行。启用 p21 检查需要本地保留内部基线包，脚本会先校验其中守护进程的 SHA-256。无此包时省略第一行，日志会明确标记跳过。

```powershell
$env:CTSK9_VERIFY_P21 = "1"
cargo test --locked -p agent-storage --lib -- ctsk9:: --test-threads=2
cargo test --locked -p agent-daemon --bin agent-daemon --features runtime-isolation -- runtime::protocol::flow_tests::ctsk9_tests:: --include-ignored --nocapture --test-threads=3
```

[测试宿主](../../../core/agent-daemon/src/runtime/protocol/ctsk9_tests.rs)创建私有临时根并持有唯一工作区锁和原文件防删句柄。测试使用隔离的 Win32 桌面、本机模型账合成数据和独立应用配置。无交互输入、外部模型、用户资料参数或生产迁移命令。测试结束释放句柄并清理样本。

- [模型样本](../../../core/agent-daemon/src/personal/ctsk9.rs)通过 CTPA 原登记和只读导入生成同文异轮、采纳与拒收各一、已中断但用量待查的一笔，再在统一账本中结算一笔两轮工具任务。调用的是本机账本接口，未向服务商发请求。
- [迁移事务](candidate.py)先核对已知依赖和外键，重建 `personal_inference` 与 `api_rounds`。保留原 rowid，按父、子顺序复制并双向比对，再按子、父顺序移除旧表，复原依赖。保留 writer8，业务表增加 writer9 的增删改校验。
- [演练程序](drill.py)使用 SQLite 一致性备份和独立只读连接，按表比较行数、有序内容摘要及模式。打开 WAL、FULL、外键和递归触发器，磁盘连接保持 `trusted_schema=OFF`。从已验证的 8 备份独立生成内存参考模式，校验通过才在同一 IMMEDIATE 事务末尾置版本 9。
- [约束测试](constraint_tests.py)只在迁移后的合成内存副本执行。Python 的标量函数接口不能标记 `SQLITE_INNOCUOUS`，仅该副本启用受信模式。Rust 在 `trusted_schema=OFF` 下验证新旧写入方、摘要和 UTF-16 切片函数，拒绝越界或截断代理对。

## Rust 隔离验证

[隔离宿主](../../../core/agent-daemon/src/runtime/protocol/ctsk9_native.rs)只在调试测试并开启 `runtime-isolation` 时进入。存储侧的 `ctsk9-rehearsal` 由测试依赖启用，常规 daemon 依赖图不含该特性。没有生产协议、启动参数或自动开库迁移。

1. [离线切换](../../../core/agent-storage/src/local_tasks/store/ctsk9.rs)要求原库和备份位于两个独立测试根。持锁期间重复核对目录、文件、主体、绑定及原导入目标。拒绝运行中的任务、在途工具或模型认领。已中断且费用未知的原单保留待查状态。
2. [备份](../../../core/agent-storage/src/local_tasks/store/ctsk9/backup.rs)只接受新建空目标。在独占连接内再次核对空文件和页数，独立重开对照每张表的行数、类型、值、rowid 或复合主键顺序，含 FTS 影子表。实际原位恢复并复核一次，才允许开始升级。迁移期间独占已验证备份，直到提交并重开复核结束。
3. [模式核验](../../../core/agent-storage/src/local_tasks/store/ctsk9/schema.rs)按原顺序构造完整 8，再从参考定义生成 9，逐项对照类型、名称、所属表及 SQL。Python 升级的文件也由 Rust 独立复核。迁移读写事务最后更新版本，提交或恢复结果不明即停写。仅同一离线窗口中尚未放行、备份和新库仍与两次快照相符时能消耗一次性恢复凭据。进程退出后只有复核能力。
4. 本次修正了两个约束。新回执范围按 Rust `serde_json::Value` 的键序生成，证据必须是同一对象，拒绝把 JSON 字符串伪装成范围。认领、结算和追溯来源时同步复核当前项目规则与提交开关代次，旧许可在禁用再开启后仍失效。实际派发仍须经过 Runtime 的身份、授权和网络校验。

## 本机结果

| 场景 | 取证 |
| --- | --- |
| 升级前 | 实际争用根锁与 SQLite 写事务均被拒。只读备份目标触发 SQLITE_READONLY，限制页数触发 SQLITE_FULL。失败后原库摘要未变。成功备份先做一次原位恢复和旧端开库查账，再开始迁移 |
| 中断后重新开库 | 建表后、父表复制途中及完成后、子表复制途中及完成后、模式就绪、更新版本后提交前，7 次均为完整 8。提交成功后未回包即退出，重开为完整 9。所有阶段检查模式、完整性、外键、文件身份与有序内容 |
| 迁移后 | 含 FTS 内部表共 57 → 62 张。原 57 张逐表一致，5 张新表全空。审批、暂停回执、归档、验收反馈证据、模型用量和未知原单保留。原 4 行推理与 2 行 API 轮次逐行保留原序 |
| 拒绝旧写入方 | p21 原版守护进程的 `local-tasks` 开库返回 `ERR_SCOPE_INVALID`。沿用 R1 的 Runtime 严格打开返回 `schema_incompatible`，模型连接拒绝。保留的 CTSK 8 WAL 连接重用已编译写语句因无 `ctsk9_writer` 失败 |
| Rust 原生中断 | 6 个独立子进程在建表、父表复制、子表复制、复原模式、更新版本及提交后分别退出。前 5 次重开并比对完整 8，最后一次重开比对完整 9。保留父进程原文件句柄，每次重新取得根锁 |
| Rust 并发拒绝 | 备份被篡改时未进入升级，升级中第二写入方不能改备份，恢复时如有 WAL 读者则保留 9。原 8 预编译写语句也不能跨版本执行 |
| 跨实现复核 | Rust 独立打开 Python 留下的已结算合成副本。5 条新回执逐条通过 `cloud::allowed`、范围序列化、结果摘要和证据对象比对。此副本没有写回演练原库 |
| 新关系约束 | 87 项拒绝断言及 24 组独立事务，后者 16 次提交、8 次拒绝，其中 3 次由延迟外键在 COMMIT 时拒绝。覆盖读入和未来用途分开授权、错误代次、同会话、同项目跨会话、跨项目拒绝、A → B → C 上游撤权再开、摘要和顺序、重复操作、未返回预留、结算后丢响应按原单查询 |
| P1-01 · 最窄许可 | A 仅限当前会话。B 即使在同一会话引用 A，申请项目范围也在认领时被拒。B 改为会话范围后可结算。C 在同会话仍不能提至项目范围，跨会话即使选择不供后续参考也不能读取 B |
| P2-01 · 隐私降级 | 退出同步前必须撤销对应会话的来源和目标许可。任一会话许可或项目默认仍启用时，项目不能降级。其他项目不受影响。全部撤销后可降级，重开同步不会恢复旧来源 |
| 回滚与回接 | 未放行且精确匹配时恢复成功。业务已开放、状态不明、模式不符及已写入新回执的副本均拒绝回退。p21 重开恢复后的 8 成功，Runtime 原登记查回一次待查操作，第二次为空。DPAPI 重开原合成账本，不重导入、不重授权。已结算总计 16 Token 的工具任务与另一笔未知用量保持区分 |

本轮 Python SQLite 为 3.49.1。更新后的候选模式冻结摘要为 `d1e7f1635f7bceed4cea42656709a117f0e739b054b668de42cb0ed6027e671e`。取 `sqlite_schema` 的 type、name、tbl_name、sql 按 type 和 name 排序后，对 Python 行列表的 UTF-8 repr 求 SHA-256。Rust 独立构造参考模式并逐行核对。

## 运行时接入核对

下表保留 `9550866` 评审时的接入清单。实际接入与隔离复跑结果见[实施记录](../history-implementation.md#修订复验)。正式资料库和验收矩阵尚未切换。

| 入口 | 接入前行为 | CTX 实施与验证 |
| --- | --- | --- |
| [Store](../../../core/agent-storage/src/local_tasks/store.rs) 和 [Runtime](../../../core/agent-daemon/src/runtime/root.rs) | `existing_v8` 先只读核对版本，再在事务内复查。初始化与旧版回接继续用 8 | 显式离线升级。保留 8 的建表顺序，再装 9。核对唯一锁、原文件绑定及完整模式，拒绝静默升级和不兼容时建空库 |
| [模型连接](../../../core/agent-storage/src/local_tasks/store/cloud.rs) 和 [统一账本](../../../core/agent-daemon/src/personal/store/unified.rs) | 模型每次重开均按 8 的参考模式、主体和物理文件核验 | 对绑定的版本选择参考模式，保留 CTPA 的原导入身份。升级、回接和重连均不得重复导入或改变许可 |
| [工作线程](../../../core/agent-storage/src/local_tasks/store/workers.rs) 和 [事件读取](../../../core/agent-storage/src/local_tasks/store/events/reader.rs) | 工作线程另开写连接，事件和清单共用严格读连接 | 主库、模型和工作线程写连接只在确认是 9 后同时注册 `ctsk8_writer`、`ctsk9_writer` 和受限函数。8 的旧句柄不得获得新函数。读连接核验匹配版本，不注册写入方 |
| [模型账](../../../core/agent-daemon/src/personal/ledger.rs) 和 [回执](../../../core/agent-daemon/src/personal/ledger/record.rs) | 版本检查及 `calls::close` 分别列出 6、7、8。现有范围核验只接受 `local_only` | 同步验证 API 多轮用量结算和中断恢复。新范围按冻结尝试逐字段核对。撤权后按原键结算费用，丢弃不可交付的回答，不再次发送 |
| [桌面会话](../../../apps/desktop/web/shell/projectDesk.tsx) 与 [构建配对](../../../apps/desktop/verify-build.mjs) | 当前在 `chat.execute` 返回后调用 `sessions.record`，构建身份声明 8 | 9 已在同一事务落轮次时，按位置与版本回读，禁止双写。覆盖同文异轮、丢响应与重连。同步核对 [daemon](../../../core/agent-daemon/src/main.rs) 的版本声明，保留 [p21 回接](../../../apps/desktop/test/runtimeP21.mjs) 的 8 样本 |

## 验证边界

- 迁移演练使用 p21 原版守护进程拒开 9 并回接恢复后的 8。另用 [same_root](../../../core/agent-daemon/src/runtime/protocol/p21_tests.rs) 运行 p21 原版桌面与当前隔离桌面的 CTSK 8 同根回接，核对原登记和回执。未让 p21 桌面直接操作 9，未模拟整机掉电、真实磁盘耗尽或存储介质故障。
- DDL 只能验证存储关系。实际账号证明、同意手势、受限派发、撤销与网络首包交错、跨库故障、字节预算、请求正文和零重复调用，须在实施中按 [CTX 验证矩阵](../r2-history-storage-review.md#六复验矩阵)另行取证。
