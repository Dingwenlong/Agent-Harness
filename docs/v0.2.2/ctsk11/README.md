# CTSK 11 与 DIR3 候选模式及隔离恢复记录

**存储专项，待独立复核。** [实施前技术评审](../b3-tech-review.md)已通过，评审基线为 `475657c`。此处只验证候选数据库与隔离宿主，不放行 16 项 B3 业务验收。正式打开器仍拒绝 11，默认新库为 CTSK 8，未开放学习或默认启用成员。未读取正式资料、凭据或调用模型。[B2 成对 Release 和渠道验收](../b2-channel-verification.md)单列。

## 复现

在 Windows 仓库根目录使用已备齐依赖的调试工具链、Python 3.12 和带 `node:sqlite` 的 Node 24。下列第一条必须实际运行 1 个测试并打印两项候选指纹。只看 Cargo 退出码可能漏掉筛选后零测试。不要向 Python 驱动传入用户目录。

```powershell
cargo test --locked --offline -p agent-daemon --bin agent-daemon --features runtime-isolation -- runtime::protocol::flow_tests::ctsk9_tests::ctsk11:: --ignored --nocapture --test-threads=1
cargo test --locked --offline -p agent-storage --lib -- consumed_approval_recovers_from_durable_intent_only
cargo test --locked --offline -p agent-daemon --bin agent-daemon --features runtime-isolation -- runtime::root::cutover::tests:: --test-threads=2
node --no-warnings docs/v0.2.2/ctsk11/legacy.mjs
```

[宿主](../../../core/agent-daemon/src/runtime/protocol/ctsk11_tests.rs)仅编入启用 `runtime-isolation` 的调试测试。它在 Windows 临时目录创建私有根、应用配置、合成旧模型账和备份位置，持有物理锁与文件句柄。先由既有入口生成 8，执行 8 → 9、查回原丢包回执、再执行 9 → 10。旧成员、委托和复核样本在 **10 上** 创建并经既有打开器验证，候选 DDL 始终只接受 10。演练结束后临时根由宿主回收。

## 两个独立版本门槛

| 库 | 输入 SHA-256 | 候选 SHA-256 | 实测核对 |
| --- | --- | --- | --- |
| CTSK，`0x4354534b` | [10](../ctsk10/schema.sha256) `c5ab3bb200241590b8fa78c05d4f768cc211bba140cd7192782fac63bf80722d` | [11](schema.sha256) `7e646c7425ba0363523699c39b54c786d6d7644c449b9f5996708aafbd72e6fa` | Rust SQLite 3.46.0、Python SQLite 3.49.1 |
| 目录，`0/0` → `0x44495233/3` | [DIR2 源定义](../../../apps/desktop/electron/extensions/directoryStore.ts) `2255051d01c3e9c9e6784eb667ff77d7d7eecb8a748d01f9ba738de875a2a004` | [DIR3](dir3.sha256) `291fe547282b42bacf5a8cbb0779d4f09d15b0b6e7de5937e09a60aa194722da` | Rust、Python、Node 逐项独立计算目标值 |

取 `main.sqlite_schema` 全部行，按 `type,name` 排序，序列化每行的 `[type,name,tbl_name,sql]`，定义中的 CRLF 统一为 LF，保留空值。对紧凑 JSON 的 UTF-8 字节计算 SHA-256。文件头与表内容另验。历史模式文件和指纹未改。发现定义差异即中止，脚本不会重写指纹。

### CTSK 11

[迁移器](migration.py)在同一写事务内按下列顺序安装。Rust 也在原 10 上独立建模、核对定义和写保护后回滚，Python 再执行可中断的迁移。

| 顺序 | DDL 与原定义 | 校验 |
| --- | --- | --- |
| 1 | [撤下旧对象](upgrade.sql) | 对照 [10 身份](../ctsk10/identity.sql)、[10 分派](../ctsk10/assignment.sql)、[9 历史](../../v0.2.1/ctsk9/candidate.sql)，仅允许以下九个旧对象定义变化 |
| 2 | [目录预留及回读](directory.sql) | `directory_order` 先收紧，`directory_ack` 仅匹配最后预留。发现未确认预留，禁止按空闲库恢复 |
| 3 | [方法与分派](assignment.sql) | 重建 `bot_trial_admit / bot_trial_current / bot_enable / bot_readback / assignment_admit / bot_dispatch_eligible`。保留 [dispatch_open](../ctsk10/upgrade.sql) 对成员根的分流，和 `bot_claimable` 一样依赖新的资格谓词。单元启动再核，原执行键仍可结算 |
| 4 | [历史更正](history.sql) | 重建 `history_eligible / history_segment / history_frozen`。原 `history_scope / history_bind` 在推理插入和结算绑定前沿新视图复验。保留渠道、证据与回答检查。新增证明义务、派发和结果检查，结算用 `history_certified`，不依赖已推进的草稿代次 |
| 5 | [学习与复核](learning.sql) | 封存旧水位和旧根，决定按域、登记、动作和操作键唯一。贡献按根与对象版本计入，派生边要求先有来源、同事务补齐消费者。已撤回、旧版本或证据失效的上游阻断下游 |
| 6 | [逐表触发器生成](migration.py) | 保留 8/9/10 写保护，新建 `writer11_<table>_<op>`。原 66 张普通表 × 3 = 198，加 22 张新表 × 3 = 66，共 264。核对清单、外键、内容与指纹后最后写入版本号 |

迁移前 78 张表（含 12 张 FTS 虚表及影子表），迁移后 100 张。复用 [10 的逐表核对](../ctsk10/drill.py)，按行数及保留 SQLite 值类型、重复行和适用 `rowid` 的有序内容摘要逐表比对。故意漏一张影子表必须失败。新表中只有试跑、绑定、分派、历史尝试四份封存及两份复核基线有初值。旧引用只能按原主键和摘要命中，零补授、零追溯计分。

### DIR3

[目录表及写保护](dir3.sql)单独升级。8 张原表保留，增加物理实例、操作回执和隔离记录，11 张表共 33 个 `dir3_writer()` 写保护。旧目录记录不生成 CTSK 授权。目录升级在单独的受锁临时目录进行，检查同一物理目录的别名锁、第二写连接、重解析或多链接边界与独立备份。中断建表回到 DIR2，成功则从磁盘重开 DIR3。连续持锁、文件身份与快照未变时原位恢复 DIR2，核对全部 8 张表。失锁、库内容前进和备份不符均不得覆盖。

[协调夹具](directory.py)把跨库动作拆成三次各自可核验的提交。先在 CTSK 冻结旧键、父插件与所有子项，再由目录事务完成换版、级联和回执，最后由无写函数的独立读连接复核实例、内容和结果，按原预留 CAS 开放新键。任一步中断只查原操作，不能按“目录已有新项”推断任务库已同意。收紧先到则迟到确认失效。既有 Electron、产品守护和页面均未接入新协议。

## 旧写入方与故障注入

- [旧目录客户端](legacy.mjs)直接读取产品的建表文本和 13 条写语句。核对 `v0.2.0-internal.p21`、`148bb2c`、`59995fd` 的 `directoryStore.ts` 均为 Git 对象 `b8b7511d9988bf6deae8675f2f3a2a8b45382c5e`。在 Node 24.16.0 执行旧启动脚本和旧写法，另测跨 DDL 保留的预编译语句、33 个逐表写操作。47 项均明确缺少 `dir3_writer`，原发现开关不变。磁盘 DIR3 另用独立连接拒写。未运行三个版本的 Electron 二进制。
- [任务库驱动](rehearse.py)从有前三代函数的合成旧写连接对 88 张普通表分别编译 INSERT、UPDATE、DELETE。264 项均要求报缺少 `ctsk11_writer`，不接受其他错误充数。真实 Rust 10 连接在升级前准备并成功执行一次空匹配 DELETE，提交后复用缓存语句失败。旧 Ledger 和 cloud 重新打开均失败，独立只读连接核对指纹且无写函数。恢复后两者重新接受 10。
- Rust 使用 `SQLITE_INNOCUOUS`，磁盘数据库始终保持 `trusted_schema=OFF`。Python 标准库不能给 UDF 标记该属性，只有受控的合成内存副本开启信任来验证涉及 UDF 的业务 DML。SQLite 写保护防旧二进制误写，不假设能防御任意本机管理员篡改。
- 锁和备份由外层宿主连续持有。子进程按指定阶段非正常退出，父进程核对独立退出码，再用新连接核对全量内容。3 处中断读者，10 处中断迁移写者。每个提交前中断都从原 10 重新演练，无手工删除 WAL 或替换文件。

| 中断位置 | 点数 | 独立重开实测 |
| --- | ---: | --- |
| 备份重开并封存后 | 1 | 10，备份可读，维护标记仍在 |
| 事务开始、五份 SQL 各完成、生成栅栏、核验完成、写版本号后未提交 | 9 | 全部为 10，78 张表及源定义一致 |
| COMMIT 后、独立重开时 | 2 | 全部为 11，100 张表与独立参照库一致 |
| 按原文件恢复后，释放标记前 | 1 | 10，旧打开器能核对原暂停根和登记，标记经宿主核销 |

额外反例包括缺源触发器、并发写锁、页数上限导致 `SQLITE_FULL`、备份被占用或篡改、恢复授权失效、目标未知、读事务未退出、目标已有更新。原位恢复前须再次核对文件身份、备份、应用配置侧账、标记和当前全量预期镜像。恢复用 SQLite backup 回写原文件，检查点完成后独立重开核对来源绑定、外键和完整性。失去连续锁或出现新业务写时不得降库。子进程退出覆盖 SQLite 崩溃边界，未模拟整机掉电或生产宿主重启后自动恢复。候选标记仅由测试宿主识别。

## 七项复验对照

[签核清单](../b3-tech-review.md#修订项的专项复验清单)按数据库和隔离层取证。下列模块各自从相同的 11 镜像起步，拒绝计数有下限，正向控制和故障点不计入。总计 **312 项拒绝断言**，含 Node 的 47 项，另列旧 CTSK 写连接的 264 项。

| 复验 | 证据及断言 |
| --- | --- |
| P1-1 目录与换版 | [目录 97 项](directory_tests.py)和[换版重开 22 项](directory_restart_tests.py)。原插件和两项子方法已用于同一分派。分别保存预留前、预留后、目录提交后及确认后的双库快照，落盘校验再重开。预留后旧认领和启动均拒绝，最终只保留新父项，不重开旧子项。撤根两种顺序、晚到回读、单边还原、同名重建、丢回包只查账。画布隔离不推进授权 |
| P1-2 分派与外发 | [分派 64 项](assignment_tests.py)、[历史 47 项](history_tests.py)。全序和本机子序列分开，目录独占时本机列表可空。漏头、换序、伪造摘要、停父项、绕过认领直启均拒绝。每次历史尝试必须有唯一证明，推理插入前逐片核对。分别在只写尝试、写完证明但缺推理时执行 COMMIT，均被延迟外键拒绝，回滚后全库数据相同。旧格式、伪造代次、接收方变化均拒绝。零片、无未来授权及旧单有成功对照 |
| P1-3 驻留与更正 | [历史断言](history_tests.py)。两端核角色、原文和用途。本机请求更正不新增云端历史。本机占位回答、跨域、跨账号及本机来源不能进入云端。B 引用 A 后更正 A，B 可选，旧结论的其他下游失效。撤销 A 的源权仍阻断 B。更正再撤回不恢复旧证明 |
| P1-4 孤立槽与恢复 | [盘点](../../../core/agent-daemon/src/runtime/root/cutover/audit.rs)与[宿主](../../../core/agent-daemon/src/runtime/protocol/ctsk11_tests.rs)验证原生未决槽、8 → 9 例外、两资料根共用配置、无登记和备份后新增槽。按受锁资料及属主重算 W，异根槽不阻塞，本根孤立或异常槽阻塞。[学习 53 项](learning_tests.py)含丢回包后按原登记只读查账，六字段逐项错配无结果。[发布 2 项](publish_tests.py)覆盖日志已派发与已完成但技能仍在发布的两个时刻，均禁止切换。另跑原 Rust 发布恢复测试，不在迁移中恢复或二次审批 |
| P2-1 本机技能 | [双成员换版](assignment_tests.py)。v2 回滚不影响原 v1。提交后两个旧绑定均停用，旧执行键仍可结算。新连接不依赖通知，只有重走 v2 范围、试跑、启用和回读的成员可接新单 |
| P2-2 深度复核 | [复核水位](learning_tests.py)。分别预置 0、3、48 根。迁前奇数尾根不结转，49 只待配对，50 在回滚、重开后只消费一次。重复根、撤回和重新裁决不重复计分。另有[依赖图 27 项](graph_tests.py)，覆盖同域、折返、8/9 输入、16/17 深度、256/257 节点及上游失权传播 |
| P2-3 迁移计数 | [迁移器](migration.py)比对普通表和全部栅栏集合，[演练驱动](rehearse.py)分别核旧表全集和六份封存初值，故意缺失 FTS 影子表须拒绝 |

## 验证记录及边界

Windows 本机隔离演练 1/1 通过。继承的 Rust 发布恢复 1/1、原 8 → 9 与 9 → 10 切换测试 5/5 通过。历史测试补强 COMMIT 断言后，使用相同指纹和合成源重新跑过七组 Python 模块。文档检查通过 585 项、8 份明细，检查器自测通过 20 项，离线页面检查通过 33 组。`verify-build.mjs` 和 `tsc --noEmit` 退出码均为 0。

1. 双库竞争用确定性的提交交错、实际文件锁和重开的镜像验证。尚无生产 DIR3 网关、真实窗口并发交互、桌面 DPAPI 学习槽或新版恢复命令。正式迁移前仍须按[逐入口要求](../b3-tech-review.md#11-目标库必须调整的对象)验证所有读写端、在途撤权、升级门控与成对回退。
2. 证据和授权均为合成数据。数据库约束核对绑定关系、版本和回执，受信进程仍须核实本人决定、文件内容、实际读取和执行结果。未验证真实账号、真实扣费、外部插件运行或跨端交互。
3. 本次不变更产品能力声明、验收编号或开关。业务签核仍须完成 B3 主验、继承项、性能与真实环境专项。
