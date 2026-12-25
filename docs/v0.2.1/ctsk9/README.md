# CTSK 9 候选 DDL 与隔离迁移记录

**待独立签核。** 运行基线为 R2 的 `c8d7b32` 和 `ab173ac`，产品仍只打开 CTSK 8。本文对应[专项评审第五节](../r2-history-storage-review.md#五ctsk-9-迁移与回滚演练)。候选不进入生产构建，不授予任何实际历史使用权。CTX-01–06 保留原验收状态。

## 本次请复核的三项决定

1. **旧回执不补授权。** 仅提议本人主窗口、同一资料实例和项目内的 ChatGPT 套餐普通文本使用新用途。已存在的问答不建立来源。只读取历史、没有未来许可时，回答仍为 `local_only`。新范围 `conversation_reuse_v1` 只属于模型回执，禁止解释为通用同步许可。使用某条回答与接受成果、积累经验分开。
2. **受理、派发、结算必须可逐项核对。** [候选 DDL](candidate.sql) 的五张表以主体和项目限定操作、策略、请求、轮次及有序来源。项目和目标会话共同限制读入，项目和来源会话共同限制未来用途。策略每次修订都推进代次。撤销再开启不能复活旧来源。完整依赖按最终目标复核，最多 16 层、256 个不同任务，递归查询另设 4,096 个任务与深度组合的上限，超限整组拒绝。
3. **原文件恢复仅限尚未放行业务的窗口。** 需同时确认未放行、原文件身份一致、当前模式及逐表摘要与刚迁移的结果完全相符、备份仍可验证。任一条件未知或已有新回执均保留 9，停写并向前修复。应用偏好、配对、待查记录和密钥不跟随任务库回滚。

## 复跑

使用 Windows、Python 3.12 和 Rust 工作区。以下 PowerShell 命令从仓库根执行。启用 p21 检查需要本地保留内部基线包，脚本会先校验其中守护进程的 SHA-256。无此包时省略第一行，日志会明确标记跳过。

```powershell
$env:CTSK9_VERIFY_P21 = "1"
cargo test --locked -p agent-daemon --bin agent-daemon --features runtime-isolation runtime::protocol::flow_tests::ctsk9_tests::rehearsal -- --ignored --exact --nocapture
```

[测试宿主](../../../core/agent-daemon/src/runtime/protocol/ctsk9_tests.rs)创建三个私有临时根并持有唯一工作区锁和原文件防删句柄。测试使用隔离的 Win32 桌面、本机模型账合成数据和独立应用配置。无交互输入、外部模型、用户资料参数或生产迁移命令。测试结束释放句柄并清理样本。

- [模型样本](../../../core/agent-daemon/src/personal/ctsk9.rs)通过 CTPA 原登记和只读导入生成同文异轮、采纳与拒收各一、已中断但用量待查的一笔，再在统一账本中结算一笔两轮工具任务。调用的是本机账本接口，未向服务商发请求。
- [迁移事务](candidate.py)先核对已知依赖和外键，重建 `personal_inference` 与 `api_rounds`。保留原 rowid，按父、子顺序复制并双向比对，再按子、父顺序移除旧表，复原依赖。保留 writer8，业务表增加 writer9 的增删改校验。
- [演练程序](drill.py)使用 SQLite 一致性备份和独立只读连接，按表比较行数、有序内容摘要及模式。打开 WAL、FULL、外键和递归触发器，磁盘连接保持 `trusted_schema=OFF`。从已验证的 8 备份独立生成内存参考模式，校验通过才在同一 IMMEDIATE 事务末尾置版本 9。
- [约束测试](constraint_tests.py)只在迁移后的合成内存副本执行。Python 的标量函数接口不能标记 `SQLITE_INNOCUOUS`，仅该副本启用受信模式。未来 Rust 实现需逐一审查并注册无副作用的写入方、摘要和 UTF-16 切片函数，保留磁盘连接原有防护。

## 本机结果

| 场景 | 取证 |
| --- | --- |
| 升级前 | 实际争用根锁与 SQLite 写事务均被拒。只读备份目标触发 SQLITE_READONLY，限制页数触发 SQLITE_FULL。失败后原库摘要未变。成功备份先做一次原位恢复和旧端开库查账，再开始迁移 |
| 中断后重新开库 | 建表后、父表复制途中及完成后、子表复制途中及完成后、模式就绪、更新版本后提交前，7 次均为完整 8。提交成功后未回包即退出，重开为完整 9。所有阶段检查模式、完整性、外键、文件身份与有序内容 |
| 迁移后 | 含 FTS 内部表共 57 → 62 张。原 57 张逐表一致，5 张新表全空。审批、暂停回执、归档、验收反馈证据、模型用量和未知原单保留。原 4 行推理与 2 行 API 轮次逐行保留原序 |
| 拒绝旧写入方 | p21 原版守护进程的 `local-tasks` 开库返回 `ERR_SCOPE_INVALID`。沿用 R1 的 Runtime 严格打开返回 `schema_incompatible`，模型连接拒绝。保留的 CTSK 8 WAL 连接重用已编译写语句因无 `ctsk9_writer` 失败 |
| 新关系约束 | 55 项拒绝断言及 21 组独立事务，后者 13 次提交、8 次拒绝，其中 3 次由延迟外键在 COMMIT 时拒绝。覆盖同会话、同项目跨会话、跨项目拒绝、A → B → C 上游撤权再开、摘要和顺序、重复操作、未返回预留、结算后丢响应按原单查询 |
| 回滚与回接 | 未放行且精确匹配时恢复成功。业务已开放、状态不明、模式不符及已写入新回执的副本均拒绝回退。p21 重开恢复后的 8 成功，Runtime 原登记查回一次待查操作，第二次为空。DPAPI 重开原合成账本，不重导入、不重授权。已结算总计 16 Token 的工具任务与另一笔未知用量保持区分 |

本轮 Python SQLite 为 3.49.1。候选模式摘要为 `9567cba2baa9c20cc6ad0e58f85165f694c73e30228696cece52dfc975c8f91c`。取 `sqlite_schema` 的 type、name、tbl_name、sql 按 type 和 name 排序后，对 Python 行列表的 UTF-8 repr 求 SHA-256。摘要只对照本轮候选，正式发布还需固化 Rust 参考模式。

## 留到签核后

- 桌面 p21 此处仅调用原版守护进程，R1 复用与 `7e1a93b` 相同的严格打开代码，未启动另一份 R1 整包。未模拟整机掉电、真实磁盘耗尽或存储介质故障。
- 正式迁移需同时复核 [Store](../../../core/agent-storage/src/local_tasks/store.rs)、[Runtime](../../../core/agent-daemon/src/runtime/root.rs)、[模型连接](../../../core/agent-storage/src/local_tasks/store/cloud.rs)、[工作线程](../../../core/agent-storage/src/local_tasks/store/workers.rs)、[事件读取](../../../core/agent-storage/src/local_tasks/store/events/reader.rs)及[模型账版本与结算](../../../core/agent-daemon/src/personal/ledger.rs)。旧版安装顺序和 writer8 不得改变，新版写连接须同时满足两代校验。
- DDL 只能验证存储关系。实际账号证明、同意手势、受限派发、撤销与网络首包交错、跨库故障、字节预算、请求正文和零重复调用，须在独立签核后按 [CTX 验证矩阵](../r2-history-storage-review.md#六复验矩阵)另行取证。
