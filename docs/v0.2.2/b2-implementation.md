# V0.2.2 B2 实施记录

**本机清单阶段，整体待验。** [技术评审](b2-tech-review.md) `3aa58d8` 与 [CTSK 10 存储专项](ctsk10/README.md) `540372c`、`afecdfe` 已签核。冻结指纹为 `52d9a1d644acb9efe63624aa337ac2f4adcff7d5fe024d07b28cec616d192608`。本轮使用 Windows 本机合成项目、私有临时资料根和隔离应用配置，未升级正式资料库。下表只记录已执行的路径，不改变[回归矩阵](../regression/v0.2.2.md)的签核状态。

## 启用与退出

- [内核、版本分派与投影](b2-kernel.md)覆盖旧库开读、原文件身份、三代写函数、历史撤权、事件和驾驶舱。普通建库仍为 8。9 → 10 必须停写、独占并使用独立备份。迁移遇到可执行批准、待结效果或未清理记录会停止。重启后只允许按绑定和清单核对，不能从旧副本覆盖已有写入。
- 桌面构建须同时有 `--task-center --bots`、CTSK 10 及宿主逐项协商。默认不启用。当前只开放本机清单，限定手选一位、当前会话纯文本和已核验的本项目方法。预览不建正式任务。写操作由 [Win32 宿主](../../core/agent-daemon/src/desktop/bots.rs)展示冻结内容并核销；渲染层不能提交批准值。
- 回退时关闭新入口并重启宿主，同一份 10 库保留读取、原单查账和 `bot_maintenance_v1` 的暂停、解除等收紧操作。未核对的接收方阻止普通发送，不能把恢复草稿自动转交模型。确切未提交才清除槽位，未知结果先用原登记和摘要查账，解除前须明确确认并回读状态。禁止自动重发。

## 13 项本轮证据

| 编号 | 已核对 | 保留项 |
| --- | --- | --- |
| BOT-06 | [成员生命周期](../../core/agent-storage/src/local_tasks/store/bots/tests.rs)覆盖试跑、发布、两次回读、中断后条件恢复及撤权。三语[渲染夹具](../../apps/desktop/test/botBindings.mjs)核对四档宽度、六页签、选择、维护与断线 | 真实账户配置未验 |
| BOT-07 | 同一成员跨项目须各自试跑，越域读与过期试跑拒绝 | 模型账户和素材重放待验 |
| BOT-08 | [分派测试](../../core/agent-storage/src/local_tasks/store/bots/assignment/tests.rs)核对单根、运行、原单回执和竞争意图。[项目技能](../../core/agent-storage/src/local_tasks/store/learn/tests.rs)核验实际输出顺序、覆盖和漏项 | 模型版本与实账待验 |
| BOT-09 | [模型占用与恢复](../../core/agent-daemon/src/personal/ledger/lane.rs)核对同属主试跑与正式推理互斥，跨项目恢复保留未知用量，重复恢复无写入 | 套餐、直连 API 均未开放给成员 |
| BOT-10 | [接收方](../../apps/desktop/test/botRoutes.mjs)和 [主进程与预加载](../../apps/desktop/test/botHost.mjs)覆盖同名手选、文本中出现 @、过期手势、重开、切项目、迟到回包和断线 | 暂不交接附件和历史片段 |
| BOT-11 | [对照测试](../../core/agent-storage/src/local_tasks/store/bots/tests/ordinary.rs)核对 0 与 100 个闲置成员下普通任务的交付、验收及画布增删，新增分派、认领、模型推理均为零 | 未单独量测系统线程和长期空闲定时器 |
| BOT-12 | 同修订竞争、旧挑战拒绝、已发布草稿冻结和同键回执复用。桌面模拟保存冲突后，需重新核对同一成员才能查看刚提交的修改副本。不会覆盖新修订或自动重发 | 别名、同名重建、丢通知下双端改稿待验 |
| BOT-13 | 两项目叠加成员与绑定暂停、两种顺序恢复，撤权后旧决定失效 | 例行触发随 B4 |
| BOT-14 | 按原单查询、拒收异摘要、断开后保留未决，核对不重复执行 | 在途模型解除、归档和迟到结算待验 |
| BOT-15 | 本机分派、关闭入口拒绝新单、原登记恢复、旧授权与普通调用不能代领 | 模型已发及结算后中断待验 |
| WORK-03 | 本机职责、交付条件、技能证据和本机动作受限，不能写源码 | 源码写入、其他外部资源不开放 |
| WORK-04 | 只读名单与驾驶舱、原生批准、实际执行前复核、失权阻断 | 更广动作级授权组合待验 |
| WORK-05 | 失效依赖、试跑和启用分离，未核对绑定不可认领 | 多渠道配置变化与重审待验 |

## 模型渠道前置条件

1. 当前本机试跑不扣费。按[当前许可](../../core/agent-storage/src/local_tasks/store/cloud.rs)计算规则，许可摘要包含会话。[分派约束](ctsk10/assignment.sql)要求路由与试跑配置逐字相同且许可仍在。因此本版模型绑定只能用于试跑时获权的会话，换会话要重新核对、试跑和绑定。若要跨会话共用绑定，须另审冻结路由和逐次许可的分离方案。
2. [本机确认](../../core/agent-daemon/src/runtime/lite/disclosure/bot.rs)只呈现本机、零费用、单次清单，缺配置或换成套餐、API 一律拒绝。模型须先增加独立的接收方、会话、正文、授权、计费与上限披露。账号绑定须用宿主的 OAuth 授权身份或 API Key 槽位与版本，不能用显示名称代替。试跑须单列 `bot_trial_call`，至多一次无工具请求，结算后才可写验证结果，不能借用正式推理或 `api_rounds`。
3. 正式发送须在[原账同一事务](../../core/agent-daemon/src/personal/ledger.rs)依序预留 `assignment_origin`、建根及消息、插入 `personal_inference`、分派、依赖、开关和认领，全部核验后才能从 `blocked` 进入 `running`。调用普通入口后再补分派不成立。套餐只登记一次尝试。API 每轮与工具均消耗动作预算，另受六轮模型上限限制。每步复核会话许可、运行、持有者、代次和开关。当前[普通轮次](../../core/agent-storage/src/local_tasks/store/calls.rs)拒绝委托根。专用认领、暂停与继续、撤权后原单可见性和迟到结算需同步接入，两条模型发送路径目前均关闭。
4. 真实渠道须单独授权。原有普通模型测试、SQL 夹具和模拟回执不抵扣渠道验收。未执行真实网络、计费、取消、撤权或凭据切换。

## Windows 隔离回归

- 内核与宿主见 `66d5e9e`。Windows Release 工作区回归通过 655 项，失败 0 项，按配置忽略 10 项。另跑 B1 两千条查询计数压测通过。定向验证包括迁移与恢复 7 项、Python 联练 1 项、[Bot 宿主与后台交接](../../core/agent-daemon/src/desktop/bots/tests.rs) 6 项、模型占用与原账切换 11 项。存储侧合并筛选 `bots:: bot_methods_are_ordered task_center_tests::` 通过 28 项。各组有交集，不能相加。
- 桌面见 `0cfc648`。按 [package.json](../../apps/desktop/package.json) 执行，5 个前置脚本和 43 个常规脚本均有通过记录。修复测试子进程的 Node 搜索路径后，`npm test` 跑完前置及前 32 个常规脚本，第 33 个 `projectPlanFlow` 等待「保存计划」超时。从该脚本开始按原顺序单独续跑 11 项全部通过。较早并行运行时技能分发保存、控制台原地刷新各有一次失败，后续均通过。未确认偶发原因，不记为单次全绿。B1 四个专项、TC-04 后台原单直达、CTSK 9 回接、B2 主进程与渲染夹具通过。
- 默认构建和显式开启驾驶舱、启航、成员的构建完成。TypeScript、改动的 Rust 文件格式、桌面版本配对与三语键检查通过。文档矩阵 585 项、8 份明细，校验器 20 项测试及 33 组页面检查通过。
- Windows 调试套件首次使用普通临时目录时遇到授权和 Junction 创建失败。桌面交接改用私有测试根，另以父进程创建测试 Junction。Release 复跑缩短了临时根，避免三层未决目录超长。跨进程语言恢复测试改为有时限地等待同一管道可用，保留原进程与端点校验，未重发设置请求，单用例连续通过 5 次。

- 补充提交 `4ba43a6` 后，Release 定向复跑 5 项均通过。其中 2 项为既有宿主用例，新增 1 项本机披露校验和 2 项 [CTSK 10 原账对照](../../core/agent-daemon/src/personal/ledger/tests/ctsk10.rs)。在真实迁移的临时库中，普通套餐按一次计，OpenAI、Claude、Gemini、DeepSeek 的普通 API 分别按两轮和一次工具回执核验，检查用量汇总、计费方式与查重。另在试跑已占用时核对同键冲突、异键忙碌及正式账零变更，异常恢复后保留未知用量并允许新请求。所有输入和提供方回执均为合成样本。未再次执行完整工作区。

## 继承与复跑

仓库根目录可独立复跑模型账、本机确认与桌面宿主的 5 项检查。

```text
cargo test --offline --locked --release -p agent-daemon --bin agent-daemon -- personal::ledger::tests::ctsk10:: local_disclosure_cannot desktop::bots::tests:: --test-threads=1
```

隔离测试先按 [B1 复跑说明](b1-implementation.md)生成调试隔离和发布两个 daemon，给测试子进程设置私有临时根和隔离 daemon。桌面命令在 `apps/desktop` 执行。

```text
node node_modules/typescript/bin/tsc --noEmit
node build.mjs
node test/botHost.mjs
node test/botBindings.mjs
node test/botCutover.mjs --isolated ../../target/debug/agent-daemon.exe
node build.mjs --task-center --launch
node test/centerProtocol.mjs
node test/taskCenter.mjs
node test/launch.mjs
node test/launchHost.mjs
node build.mjs --task-center --launch --bots
node verify-build.mjs
```

[桌面回退夹具](../../apps/desktop/test/botCutover.mjs)在一个临时资料根内迁移，分别启动开启和关闭成员功能的主进程，检查同一物理任务库、原任务统计、完整性及零新增成员副作用。带有可执行批准的样本在 9 → 10 关口返回 `ctsk_cutover_busy`，成功路径只放入已执行完成的样本。Win32 审批和旧单恢复另由 [宿主测试](../../core/agent-daemon/src/desktop/bots/tests.rs)核对。

TC-08 的双窗口裁决、B1 的长时观察、INT-03/05 跨端联验、本轮未执行的其他继承专项仍单列待验。B3 学习、B4 例行、B6 的历史扩展按原批次安排。
