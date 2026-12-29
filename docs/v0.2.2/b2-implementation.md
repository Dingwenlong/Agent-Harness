# V0.2.2 B2 实施记录

**B2 已接通成员传输，OpenAI API 已完成部分隔离实测，整体待复核。** [技术评审](b2-tech-review.md) `3aa58d8` 与 [CTSK 10 存储专项](ctsk10/README.md) `540372c`、`afecdfe` 已签核。`20e9d7c` 将项目模型路由与会话许可分离，新指纹 `c5ab3bb200241590b8fa78c05d4f768cc211bba140cd7192782fac63bf80722d` 待复核。本轮使用 Windows 合成项目、私有临时资料根和隔离应用配置，未升级正式资料库。下表仅记录已执行的路径，不改变[回归矩阵](../regression/v0.2.2.md)的签核状态。

## 启用与退出

- [内核、版本分派与投影](b2-kernel.md)覆盖旧库开读、原文件身份、三代写函数、历史撤权、事件和驾驶舱。普通建库仍为 8。9 → 10 必须停写、独占并使用独立备份。迁移遇到可执行批准、待结效果或未清理记录会停止。重启后只允许按绑定和清单核对，不能从旧副本覆盖已有写入。
- 桌面构建须同时有 `--task-center --bots`、CTSK 10 及宿主逐项协商。默认不启用。本机清单限定手选一位、当前会话纯文本和已核验的本项目方法。模型入口另须协商 `bot_model_v1`，由受信个人版主进程确认可用。预览不建正式任务。写操作由 [Win32 宿主](../../core/agent-daemon/src/desktop/bots.rs)展示冻结内容并核销；渲染层不能提交批准值。
- 回退时关闭新入口并重启宿主，同一份 10 库保留读取、原单查账和 `bot_maintenance_v1` 的暂停、解除等收紧操作。未核对的接收方阻止普通发送，不能把恢复草稿自动转交模型。确切未提交才清除槽位，未知结果先用原登记和摘要查账，解除前须明确确认并回读状态。禁止自动重发。

## 阶段复核修订

- **历史归属**。[成员投影](../../core/agent-storage/src/local_tasks/store/center/members.sql)按不可变分派与原绑定版本核对执行身份，现职只按属主、项目和成员复核。升级或暂停保留旧单归属，不能用旧版本继续执行。解绑或归档后即使重建关系，也不能靠新关系让旧负责人重新出现在驾驶舱。原单按内容权独立核对。
- **短期引用**。[主进程](../../apps/desktop/electron/tasks/botHost.ts)按工作区或具体项目、字段、原标识与到期时间区分引用。项目读取不签发工作区权限。首次试跑可选择已获准的工作区档案和草稿，发布只接受声明的来源项目签发的试跑证据。会话切换、断线、导航与失权清理引用并作废在途回包。落盘未决继续用原登记查账。
- **无确认器**。[握手](../../core/agent-daemon/src/desktop/bots.rs)仍要求配对、受管桌面宿主与有效的 10 库。缺确认器时仅有按权读取和原单查账，不签发写挑战或维护许可，也不在只读握手中恢复绑定。单条恢复拒绝只在回读同修订且该绑定确实不可执行时隔离，其他项目继续恢复。系统禁写或提交不明时整条连接降为只读。
- **桌面计划**。[脚本](../../apps/desktop/test/projectPlanFlow.mjs)在提交、授权、采纳、保存前等候控件可用和原生窗口与文档获得焦点。采纳回包已交付到界面后再预置保存确认。错误会记录焦点和调用顺序，不重发，不放宽原超时。首次超时未留下错误码，不能据此断定唯一根因。

## 13 项本轮证据

| 编号 | 已核对 | 保留项 |
| --- | --- | --- |
| BOT-06 | [成员生命周期](../../core/agent-storage/src/local_tasks/store/bots/tests.rs)覆盖试跑、发布、两次回读、中断后条件恢复及撤权。三语[渲染夹具](../../apps/desktop/test/botBindings.mjs)核对四档宽度、六页签、选择、维护与断线 | 真实账户配置未验 |
| BOT-07 | 同一成员跨项目须各自试跑，越域读与过期试跑拒绝 | 模型账户和素材重放待验 |
| BOT-08 | [本机单根](../../core/agent-storage/src/local_tasks/store/bots/assignment/tests.rs)与[模型单根](../../core/agent-daemon/src/personal/ledger/tests/member.rs)核对分派、原单回执、拒绝重复执行和事务失败回滚。[项目技能](../../core/agent-storage/src/local_tasks/store/learn/tests.rs)核验实际输出顺序、覆盖和漏项 | OpenAI 合成单实测通过，成对桌面与提供方账单待验 |
| BOT-09 | [试跑](../../core/agent-storage/src/local_tasks/store/bots/tests/models.rs)与[模型占用恢复](../../core/agent-daemon/src/personal/ledger/lane.rs)核对同属主试跑与正式推理互斥、跨项目恢复、未知用量、幂等结算及路由变化 | OpenAI 直连已有用量回执，供应商账单、套餐、其他 API 与拒收待验 |
| BOT-10 | [接收方](../../apps/desktop/test/botRoutes.mjs)和 [主进程与预加载](../../apps/desktop/test/botHost.mjs)覆盖同名手选、文本中出现 @、过期手势、重开、切项目、迟到回包和断线 | 暂不交接附件和历史片段 |
| BOT-11 | [对照测试](../../core/agent-storage/src/local_tasks/store/bots/tests/ordinary.rs)核对 0 与 100 个闲置成员下普通任务的交付、验收及画布增删，新增分派、认领、模型推理均为零 | 未单独量测系统线程和长期空闲定时器 |
| BOT-12 | [双 WAL 连接竞争](../../core/agent-storage/src/local_tasks/store/bots/tests/revisions.rs)覆盖丢通知、别名、同名重建、旧挑战拒绝、同修订争抢和同键回执复用。已发布草稿冻结，旧稿不可改写发布基线。项目禁止降版，失败后仍可按条件恢复。桌面保存冲突后保留副本，重新核对同一成员后再处理 | 双窗口实机仍待验 |
| BOT-13 | 两项目叠加成员与绑定暂停、两种顺序恢复，撤权后旧决定失效 | 例行触发随 B4 |
| BOT-14 | 按原单查询、异摘要拒绝、断开后保留未决。[驾驶舱与 C2](../../core/agent-storage/src/local_tasks/store/tests/task_center_tests/model.rs)覆盖撤销联网授权后仍可核对原单、撤销内容权后隐藏，以及在途回复仅记账。OpenAI Sol 实测先暂停绑定并撤销会话联网许可，后处理真实回包，正文为空且拒绝二次结算 | 成对桌面中的在途解绑、归档待验 |
| BOT-15 | 关闭入口拒绝本机新单，原登记可恢复，普通入口不能代领。隔离模型单暂停后继续不续旧租约，迟到结算无权发布 | 真实发送后及结算后中断待验 |
| WORK-03 | 本机职责、交付条件、技能证据和本机动作受限，不能写源码 | 源码写入、其他外部资源不开放 |
| WORK-04 | 只读名单、驾驶舱、批准与执行前复核。隔离 API 工具逐次授权，报价、币种和累计开销越界时阻断 | OpenAI 纯文本走固定报价，工具确认及供应商扣费上限未独立核对 |
| WORK-05 | 失效依赖、试跑和启用分离，未核对绑定不可认领 | 多渠道配置变化与重审待验 |

## 成员模型传输与开放条件

1. 本机试跑不扣费。模型试跑按项目冻结八项路由配置，[分派约束](ctsk10/assignment.sql)单独验证目标会话的 [联网许可](../../core/agent-storage/src/local_tasks/store/cloud.rs)。同一项目内，另一个已获权会话可复用相同配置的合格绑定。不能重放原会话许可，不能借用其他项目或以同名模型替换凭据和计费。跨项目操作需要重新试跑和启用，手动改回相同工具集合也需发布新版本。
2. [本机确认](../../core/agent-daemon/src/runtime/lite/disclosure/bot.rs)不能批准联网。[模型披露](../../core/agent-daemon/src/runtime/lite/disclosure/bot_model.rs)将配置管理、试跑和正式委托分开，逐项核对项目与会话、成员版本、指令和正文、接收方、授权、计费、金额、工具范围和有效期。隔离用例用同一次意图产生 Lite 回执，核销后回读 `bot_operation.decision_digest`。自动化回归使用内部确认桩。OpenAI 的 GPT-5.4 nano 实测使用真实 Win32 输入及六次独立原生核对。
3. [模型试跑](../../core/agent-storage/src/local_tasks/store/bots/model_trial.rs)只登记一次 `bot_trial_call`，只用合成输入，不调用工具，不建正式任务、不写会话。回答符合样例、越界写入被拒、用量可核、原许可仍有效才可通过。断线或换路由后保留已知费用，不能启用。试跑通过不代替正式委托确认。
4. [原账事务](../../core/agent-daemon/src/personal/ledger.rs)内预留意图、创建根与消息、插入推理、绑定分派和开关并认领。套餐单次。API 未授权工具时单次，有工具时模型与工具合计最多六次动作。[每步认领](../../core/agent-storage/src/local_tasks/store/calls.rs)校验持有人、授权、修订与开关。工具仅限明确列入的 `calculate`、`text_stats`、`group_items`、`tool_search`，每次单独批准，须为返回结果的模型轮次留出额度。无法核实币种和单次费用上限时拒绝认领。
5. 模型历史只在协商成员投影后进入驾驶舱，点开重新核权后显示回执及可用的 C2 操作。[模型成员](../../apps/desktop/web/features/bots/modelMember.tsx)与本机清单分开，接收方须手选。试跑可以选择已配置的模型，正式委托只使用当前项目已核验的绑定。
6. [个人执行端](../../core/agent-daemon/src/personal/member.rs)只接受当前资料、项目、会话和连接的 `member.prepare`、`member.commit`、`member.cancel`。先核已有联网许可，预览仅返回短引用、摘要和期限。确认后提取凭据，按 OAuth 账号绑定或 API 密钥槽与修订重算路由，再由原写事务认领。等待确认和 HTTP 请求时不持任务库锁。查账先核在途引用再读原单，待确认时返回 pending。确认、查账、恢复都不会重发请求。结算不明时关闭文档，重开后处理原单。
7. [发送与结算](../../core/agent-daemon/src/personal/member/transport.rs)沿用套餐单次调用和 API 原轮次回执。认领后整单共用 120 秒，工具确认不延时。模型最多请求三次，最后一次只收答案。每轮只列冻结的纯工具并另行核对参数。API 在认领前及组包后复核[标准费率与单次预留](b2-channel-verification.md)，已知费用以微美元向上取整，作为本地预算核算值。供应商实扣须另验。完整终态有可核用量但正文或工具被拒时只保留计量，断流不补零。
8. **上线前缺口**。本机未找到 Windows 沙盒启动入口，当前账户无权查看 Hyper-V 实例，未取得可隔离登录态的 Windows 实例。已在当前用户的独立临时资料根、应用配置与临时密钥槽中完成 OpenAI 直连专项的部分验证。[分渠道复验清单](b2-channel-verification.md)逐项保留待验。当前隔离桌面禁用真实渠道，不能切换到正式库代验。实机须在隔离环境用合成文本和低成本模型，逐渠道核对试跑、正式发送、用量与费用、取消、权限撤回、凭据更换、恢复与迟到结算。普通模型测试、SQL 夹具及合成应答均不计入真实渠道通过。

## Windows 隔离回归

### 成员传输复核包

- [OpenAI 直连实测](b2-channel-verification.md#openai-直连实测记录)仅涉及合成项目、专用密钥和真实上游回执。在隔离测试程序完成，生产入口继续校验成对清单。实测结果、适用范围和未覆盖项分开记录。
- Windows 11 专业版，构建保留仓库清单版本 `0.2.1-preview.1`，协议 `task_space_v1`。两份个人版分别以 `--task-center --launch` 和额外的 `--bots` 生成，未覆盖现有安装。逐一回读各包中桌面、守护、主进程、预加载、渲染脚本、HTML 和 7 个独立资源的 SHA-256，均与清单相符。桌面构建目录已恢复为默认无开关状态。
- [执行端定向用例](../../core/agent-daemon/src/personal/member/tests.rs)核对凭据轮换、越权参数、断线保留计量和授权失效。[受信通道夹具](../../apps/desktop/test/memberChannel.mjs)连接两处主进程注册代码，验证模型互斥、权限、取消、纯工具和禁止重发。账本与 [API 解析](../../core/agent-daemon/src/personal/provider_wire/member/tests.rs)仅用合成数据，不计作联网验收。
- 成员传输提交 `d1e7ad5` 的 Windows Release 执行 `cargo build --release --workspace --offline --locked` 和 `cargo test --release --workspace --offline --locked -- --test-threads=3`。696 项通过，0 项失败，10 项按配置忽略。编译未报告警告，原 6 条未使用代码警告已通过接入调用消除。
- 以上忽略项中另以 Release 串行复跑 `dual_entry_reads`、`console_latency`、`center_latency`、`task_center_query_counts`，4 项通过。双入口 100 次读取无超时，P95 为 193.853 ms。千条历史控制台热读、二页、并发写入、排在 8 次 Studio 读取后的 P95 分别为 62.765、66.421、69.298、74.210 ms，按键详情 2.591 ms。外部验收变更到通知 218.125 ms，到快照完成 308.380 ms，后者含通知等待，单独记录。千条驾驶舱单项目、含 Studio、跨项目热读 P95 分别为 105.746、113.272、117.156 ms，排队写入场景最高 217.137 ms。2,000 条全局查询 CTSK 13 次，含 Studio 时另有 15 次。
- 增加隔离实测入口后重建 Release 工作区，未报告警告。另跑受影响的 Release 成员、确认框、传输与处置回归 20 项通过，调试隔离版计量与输入框 12 项通过。新入口仅在测试、调试断言和 `runtime-isolation` 同时开启时编译，最终发布构建不含专用授权标志。复核包重新生成并逐一核对下表摘要。
- `tsc --noEmit`、B1 的 4 个脚本、B2 的 2 个脚本及 CTSK 8 → 9 → 10 后的维护回退通过。首次默认桌面回归受并行编译替换隔离 daemon 影响，停在工作区初始化。重新构建带 `runtime-isolation` 的调试版并在私有临时目录固定等摘要副本，随后重新执行迁库回退和完整 `npm test`，5 个前置、43 个常规脚本单轮通过。

| 对象 | SHA-256 |
| --- | --- |
| 维护版 `personal-preview.json` | `89faeea4cd31f0d58138de3b182e92653e67cb70ea4fe7f624ab0c165faba4c0` |
| 成员版 `personal-preview.json` | `2a7bc3c61bde28dd71c1a66e2600935c0784faa1bb6b871dc89bffce55d3ceda` |
| 共用 Release 守护 | `a184726dee2604cafe362482dab2257f8676bae4e5c5e91c8ee5c005ee956185` |

### 成员传输接入前的检查点

- `20e9d7c` 重新演练 9 → 10、旧库恢复与故障重开。身份 66 项、委托 87 项拒绝断言，11 个中断点，详见[演练记录](ctsk10/README.md)。
- `757ab8d` 修复历史、引用、确认器降级、恢复隔离和计划测试同步。`0336297` 进一步防止旧订阅的迟到应答清空新订阅。修复后及第三批隔离改动完成后，分别跑通默认桌面 `npm test`。最终构建按顺序执行 `npm run build`、`npm run test:b2:cutover` 和 `npm test`，5 个前置脚本与 43 个常规脚本单次全部通过，包括 `projectPlanFlow` 和 `agentConsole`。未拆段续跑。
- `84894ba` 最终调试版存储定向 48 项通过，守护进程定向 26 项通过。补充凭据再核和停止竞态前的 Release 定向分别为 41 项和 24 项。单列的 `task_center_query_counts` 用 Release 另跑通过。全局 2,000 条任务下 CTSK 查询 13 次，含 Studio 时另有 15 次。此项测查询次数，未测真实模型延迟。
- `0a0bb3c` 桌面 `tsc --noEmit`、三开关构建校验、B2 主进程与渲染夹具、驾驶舱协议专项通过。模型原单仅显示允许字段，拒绝渲染层自行请求扩权。渲染夹具实点模型行、暂停和继续，核对每次使用新令牌，失权清空回执，不转入普通任务详情。
- B1 四项桌面专项和 `test:b2:cutover` 通过。同一临时库依次升级 8 → 9 → 10，在启用成员和仅维护的构建中分别打开。原单、文件身份和完整性保持一致，未产生新成员操作。另验已核验的模型成员在本机清单入口不可发送，历史不跳转到普通任务。
- [凭据与结算回归](../../core/agent-daemon/src/personal/ledger/tests/member.rs)增加两类竞争场景。正式认领在原事务复核当前凭据路由与限额，每个 API 轮次另比对当前路由。账号标签和配置修订相同也不能沿用旧凭据的确认。停止遇在途模型轮次或已派发工具时先等原键结算，随后才能关账。崩溃恢复仍独立标记中断。
- 调试隔离版和 Release 守护进程均构建成功。该检查点尚未接通成员传输，构建曾报告 6 条未使用代码警告，涉及模型委托的分派、结算和 Lite 确认。未抑制警告，未将测试入口注册到生产协议。

## 早期基线记录

- 内核与宿主见 `66d5e9e`。Windows Release 工作区回归通过 655 项，失败 0 项，按配置忽略 10 项。另跑 B1 两千条查询计数压测通过。定向验证包括迁移与恢复 7 项、Python 联练 1 项、[Bot 宿主与后台交接](../../core/agent-daemon/src/desktop/bots/tests.rs) 6 项、模型占用与原账切换 11 项。存储侧合并筛选 `bots:: bot_methods_are_ordered task_center_tests::` 通过 28 项。各组有交集，不能相加。
- 桌面见 `0cfc648`。按 [package.json](../../apps/desktop/package.json) 执行，5 个前置脚本和 43 个常规脚本均有通过记录。修复测试子进程的 Node 搜索路径后，`npm test` 跑完前置及前 32 个常规脚本，第 33 个 `projectPlanFlow` 等待「保存计划」超时。从该脚本开始按原顺序单独续跑 11 项全部通过。较早并行运行时技能分发保存、控制台原地刷新各有一次失败，后续均通过。未确认偶发原因，不记为单次全绿。B1 四个专项、TC-04 后台原单直达、CTSK 9 回接、B2 主进程与渲染夹具通过。
- 默认构建和显式开启驾驶舱、启航、成员的构建完成。TypeScript、改动的 Rust 文件格式、桌面版本配对与三语键检查通过。文档矩阵 585 项、8 份明细，校验器 20 项测试及 33 组页面检查通过。
- Windows 调试套件首次使用普通临时目录时遇到授权和 Junction 创建失败。桌面交接改用私有测试根，另以父进程创建测试 Junction。Release 复跑缩短了临时根，避免三层未决目录超长。跨进程语言恢复测试改为有时限地等待同一管道可用，保留原进程与端点校验，未重发设置请求，单用例连续通过 5 次。

- 补充提交 `4ba43a6` 后，Release 定向复跑 5 项均通过。其中 2 项为既有宿主用例，新增 1 项本机披露校验和 2 项 [CTSK 10 原账对照](../../core/agent-daemon/src/personal/ledger/tests/ctsk10.rs)。在真实迁移的临时库中，普通套餐按一次计，OpenAI、Claude、Gemini、DeepSeek 的普通 API 分别按两轮和一次工具回执核验，检查用量汇总、计费方式与查重。另在试跑已占用时核对同键冲突、异键忙碌及正式账零变更，异常恢复后保留未知用量并允许新请求。所有输入和提供方回执均为合成样本。未再次执行完整工作区。

## 继承与复跑

仓库根目录可独立复跑以下存储、模型账、确认与桌面宿主检查。

```text
cargo build --offline --locked --release --workspace
cargo test --offline --locked --release --workspace -- --test-threads=3
cargo test --offline --locked -p agent-daemon --bin agent-daemon --features runtime-isolation -- member_lease_requires personal::member:: personal::provider_wire::member::
cargo test --offline --locked -p agent-storage --lib --features ctsk9-rehearsal -- ctsk10_tests:: ctsk9:: task_center_tests:: bots:: --test-threads=3
cargo test --offline --locked -p agent-daemon --bin agent-daemon -- personal::ledger::tests::member personal::ledger::tests::ctsk10:: personal::ledger::lane:: runtime::lite::disclosure::bot runtime::lite::disclosure::catalog:: desktop::bots:: --test-threads=4
cargo test --release --offline --locked -p agent-storage --lib --features ctsk9-rehearsal -- ctsk10_tests:: ctsk9:: task_center_tests:: bots:: --test-threads=3
cargo test --release --offline --locked -p agent-storage --lib --features ctsk9-rehearsal -- task_center_query_counts --ignored --nocapture
cargo test --release --offline --locked -p agent-daemon --bin agent-daemon -- personal::ledger::tests::member personal::ledger::tests::ctsk10:: personal::ledger::lane:: runtime::lite::disclosure::bot runtime::lite::disclosure::catalog:: desktop::bots:: --test-threads=2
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
