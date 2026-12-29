# V0.2.2 B2 第一批内核验证记录

**范围仅含隔离库与本机清单。** [模式专项](ctsk10/README.md)的签核适用于 `540372c`、`afecdfe`。后续 `20e9d7c` 变更了项目试跑路由与会话许可的比较规则，已重跑隔离演练，修订后的[模式指纹](ctsk10/README.md#模式指纹)已签核。本页记录[实施前评审](b2-tech-review.md)第二、六、七节在存储层和驾驶舱协议的定向取证，模型链路另见 [B2 实施记录](b2-implementation.md)。

## 库入口与恢复边界

| 入口 | 行为与核验 |
| --- | --- |
| [桌面开库](../../core/agent-storage/src/local_tasks/store.rs)与[模型账本连接](../../core/agent-storage/src/local_tasks/store/cloud.rs) | 新建库仍为 CTSK 8。普通打开只接受核验过的 8、9、10，旧版限定入口拒绝 10。工作线程重新核对库版本，9 的存量写连接不能写 10。历史续用在 8 不启用，在 9 和 10 保留原授权及撤回规则。 |
| [CTSK 10 校验](../../core/agent-storage/src/local_tasks/store/ctsk10.rs) | 写连接登记三代写函数，另核对原物理文件。66 张业务表均有 10 代写保护。事件与驾驶舱走只读快照，不登记写函数。目标模式按当前候选[指纹](ctsk10/schema.sha256)比对，拒绝未知对象或不兼容库头。 |
| [离线切换](../../core/agent-storage/src/local_tasks/store/ctsk9.rs) | 仅从已核验的 9 进入 10。先验证独立的 `ctsk10-backups/<随机目录>/verified-v9.sqlite3`，在原文件原位回读，再执行[迁移 SQL](ctsk10/upgrade.sql)。核对原 50 张表的内容、类型和行标识，新增 16 张表必须为空。普通打开、启用 Bot 均不触发迁移。 |
| [宿主入口](../../core/agent-daemon/src/runtime/root/cutover.rs) | `runtime migrate` 下 `--to-10` 显式升级，`--rehearse-10` 在连续持锁的演练窗口内原位回退至 9。重启后 `--verify-10` 仅核对待恢复标记、备份及当前库，不授予回滚权。关闭 `--bots` 不降库。宿主锁与命令行另行验收。 |

## 本机定向取证

- [迁库与历史](../../core/agent-storage/src/local_tasks/store/history/ctsk10_tests.rs)覆盖原文件与历史授权保留、迁前和迁后核验、错误恢复摘要、原位回退、复制后至最终模式校验之间四处中断。对 9 和 10 分别验证重新授权、会话归档、项目禁用模型、必含文字变化及事务失败的影响。
- [身份与启用](../../core/agent-storage/src/local_tasks/store/bots/tests.rs)覆盖本机试跑、两次独立回读、旧决定拒收、首次启用中断、换版失败有条件恢复、前版到期和撤权不复活。
- [本机单根分派](../../core/agent-storage/src/local_tasks/store/bots/assignment/tests.rs)覆盖既有交付链、回执重放、输入过期、关闭入口、事务中止。[验收复核](../../core/agent-storage/src/local_tasks/store/bots/review.rs)沿原委托核对冻结配置、执行键、唯一完成步骤及证据。撤销绑定后删除负责人展示，仍有原单内容权时可验收已经完成的工作。清除步骤证据会阻断验收，恢复原证据后可验收，重放不增加第二份成果。
- [驾驶舱成员投影](../../core/agent-storage/src/local_tasks/store/center/members.sql)只在已协商的 CTSK 10 快照中批查有权可见的本机根，保持 B1 行数、计数和原单路由。撤权导致原快照失效。无委托的旧记录不推断负责人。[主进程协议用例](../../apps/desktop/test/centerProtocol.mjs)核对名称与页面引用、错误作用域、过期、迟到回包及未协商字段拒收。
- [右栏](../../apps/desktop/web/features/bots/projectBots.tsx)在驾驶舱中仅按主进程返回的当页行引用分组，同名不同成员分开显示。离开驾驶舱后只读当前项目，每位成员从全部可见委托根中选择一个代表任务，待处理优先于执行中，再看历史。单页超过 50 位成员或来源覆盖不全时显示待核对，无分派时显示未提供。沿用 C1b 项目订阅与 C1a 降级，失效或切换范围先清空，不按成员轮询。关闭开关时沿用 B1 工作分类。

仓库根目录下执行以下 Rust 定向检查。第一组在隔离副本中 **46 项通过，0 项失败，1 项忽略**。忽略项为单独在发布模式执行的 B1 两千条记录压测 `task_center_query_counts`，本轮未计性能数据。补充右栏后第二组 **3 项通过**，与第一组有重叠，分别记录。

```text
cargo test --offline --locked -p agent-storage --lib --features ctsk9-rehearsal -- ctsk10_tests:: ctsk9:: task_center_tests:: bots:: outcomes::tests:: --test-threads=4
cargo test --offline --locked -p agent-storage --lib -- task_center_tests_rail_selects task_center_bot_negotiation single_root_uses_original_delivery --test-threads=2
```

桌面目录 `apps/desktop` 下的主进程协议检查、隔离渲染和类型检查通过。[合成页面](../../apps/desktop/test/botBindings.mjs)核对项目切换、撤权重读、驾驶舱当页分组、迟到应答和断线。

```text
node test/centerProtocol.mjs
node test/botBindings.mjs
node node_modules/typescript/bin/tsc --noEmit --pretty false
```

另在 Release 工作区的存储测试程序中单独执行 `task_center_query_counts`。从 1 条增加到 2,000 条任务，跨项目页仍为 13 条 CTSK 语句。无 Studio 的单项目 1,000 条样本为 21 条 CTSK 语句，带 Studio 的 2,000 条跨项目样本为 13 条 CTSK 和 15 条 Studio 语句。此处测查询次数与事务数，不据此推算管道 P95。

本组未操作正式用户资料。Windows 确认器、多技能组合、配对桌面回退各自取证，结果及未开放的渠道见 [B2 实施记录](b2-implementation.md)。
