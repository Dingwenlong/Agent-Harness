# V0.2.2 B3 整批验收对照

**B3 本机隔离范围已通过整批终验。BOT-17 按签核决定延期至 CTSK 12 专项评审。** 本页按[主验要求](acceptance.md)和[技术评审的 16 个场景](b3-tech-review.md#16-项主验)核对截至 `bcfd05a` 的分批记录、实现和测试。保留[跨版回归表](../regression/v0.2.2.md)原编号及状态。首轮实测见[综合验证记录](b3-verification.md)。本轮以 `f527739` 为起点，短评审、分层回归、双窗及首屏性能分别列证，未列结果仍待取证。

[分批记录](b3-implementation.md)覆盖第一批 `69d17e2`、`045a318`，第二批 `044b971`、`f5747da`、`475e205`，第三批 `c42969a`、`bcfd05a`。隔离夹具使用合成资料、独立应用配置和测试确认宿主。普通首启仍建 CTSK 8，`--learning` 和 `--bots` 默认关闭。学习验收显式使用 CTSK 11，成员入口另开 `--task-center --bots`，目录协调另行初始化 DIR3。切换入口不降库。

## 16 项主验

**本轮复核**　`04149c0`、`6ca1db2`、`0be0625`、`8393499` 已通过独立复验，含 WORK-07–09 的 [1 项 P1 与 4 项 P2 修订](work08-09-verification.md#独立复核修订)。BOT-17 按已签核的路径②延期。下表同时记录另外 10 项联合补验的断言层级和边界。已签核的 WORK-10、CTX-07 保持原范围。

| 编号 | 分批证据及可核对入口 | 整批判定与复验动作 |
|---|---|---|
| BOT-16 | [作用域及竞争写入](../../core/agent-storage/src/local_tasks/store/bots/learning/tests.rs)覆盖个人与项目键碰撞、会话归档和维护撤销。[学习接口](../../apps/desktop/test/learningIpc.mjs)核对可见字段。[四域界面](../../apps/desktop/web/features/learning/localLearning.tsx)区分个人、项目、会话和项目内成员。普通会话偏好和备注不会随成员委派带走。 | [四域联合](work07-verification.md)通过。同名项目、成员换版与切换会话时复核原始说明和可见项，项目乙的完整列表保持原样。 |
| BOT-17 | [交接写入](../../core/agent-storage/src/local_tasks/store/bots/learning/write.rs)限制私有引用，草案依赖有效来源。[岗位模板](../../apps/desktop/electron/tasks/roleTemplate.ts)只传通用字段。 | **延期，未通过**。[短评审](bot17-review.md)已确认跨项目派生外键和撤源闭包交 CTSK 12 专项。现有模板交换不产生这类派生权，不能抵扣本项。 |
| BOT-18 | [偏好测试](../../core/agent-storage/src/local_tasks/store/memory/tests.rs)检查独立根、显式要求与反对票。[水位夹具](ctsk11/learning_tests.py)覆盖迁前封存及第 48 至 50 根，按 `review_seen` 和 `review_pair` 去重。 | [切换与水位](work07-verification.md)按桌面调用的存储入口核对。混合模式前 48 根零配对，深度模式只消费第 49、50 根一次。未以桌面点击重复 50 次。 |
| BOT-19 | [抑制与恢复](../../core/agent-storage/src/local_tasks/store/memory/tests.rs)拒绝恢复未采纳项和替换旧证据。[技能回归](../../core/agent-storage/src/local_tasks/store/learn/tests.rs)核对两级撤回，[学习回归](../../core/agent-storage/src/local_tasks/store/bots/learning/tests.rs)覆盖重启。 | [两端重启与倒序事件](work07-verification.md)通过。第二条独立连接持原审核引用，撤源后补同类根仍不能代替已失效证据。另有[成员推广](work08-09-verification.md)的两级撤源反例。另见[双窗学习竞争](b3-learning-race.md)的采纳、撤销和发布、撤回两组顺序。 |
| BOT-20 | [整组依据](../../core/agent-storage/src/local_tasks/store/bots/learning/evidence.rs)重验成果与验收事件。[交接草案](../../apps/desktop/web/features/learning/handoff.tsx)可改可撤，[协议回归](../../apps/desktop/test/methodHandoff.mjs)核对请求。已有成员独立批准，新成员和例行只留草案。 | [双成果交接](work07-verification.md)通过。整组审核、保存、专属授权及双回读后再撤源，旧批准失效。只核对草案，无新任务或授权。没有伪造可部分验收的状态。 |
| BOT-21 | [发布恢复](../../core/agent-storage/src/local_tasks/store/learn/tests.rs)核对持久意图及固定版，[绑定回读](../../core/agent-storage/src/local_tasks/store/bots/tests/maintenance.rs)覆盖两阶段失活。[保留命令](../../core/agent-storage/src/local_tasks/store/bots/learning/tests.rs)不能变成普通任务或改稿。 | [会话发送](../../apps/desktop/test/botComposer.mjs)补选中成员输入 `/learn` 的反例。核对普通与成员均未新增请求。方法次序、发布中断和二次回读分别在存储层复验。 |
| BOT-22 | [隔离桌面](../../apps/desktop/test/learningCutover.mjs)验证演示暂停、删步、两份合成成果及取消零写。[本机时序](../../apps/desktop/test/localLearning.mjs)覆盖演示期限。样例核对另需确认。 | [教学丢弃后重启](b3-pair-review.md)通过。原样例短引用两次被拒，决策为零，数据库与可用 WAL 没有样例原文。受控演示另用[切换脚本](../../apps/desktop/test/learningCutover.mjs)核验。 |
| BOT-23 | [模板交换](../../apps/desktop/test/methodHandoff.mjs)验证取消未建文件、拒绝覆盖、源文件不变和确认时被改写。路径、凭据、脚本、未知或重复字段均被拒绝。 | [模板交接](../../apps/desktop/test/methodHandoff.mjs)及[接收项目重验](../../apps/desktop/test/localLearning.mjs)通过。甲可见的工具在乙缺失，目录只读乙，用户确认前零提交，确认后只请求新建草案，无旧来源、授权或目标键。[存储回读](work07-verification.md)另验乙项目取得独立键、源项目无改动、无新增成员或授权。 |
| BOT-24 | [知识边界](b3-knowledge.md)、[协议及桌面复验](b3-directory-boards.md)和[版本反例](../../core/agent-storage/src/local_tasks/store/tests/knowledge/versions.rs) | 固定 v1 与必需当前版并行，换版后不暗换，退役后重开阻断两跳。独立容量修订、必需优先、可选缺失提示、修改目标不增权及提交前失活回滚通过。补验根任务各读入口、Studio 不可核实、修改目标后的历史轮次、维护态撤权及缩容原因，见[复核修订](b3-knowledge.md#复核修订)。仅本机知识入口，成员不继承。 |
| BOT-49 | [双成员用例](../../core/agent-storage/src/local_tasks/store/bots/learning/tests.rs)区分阅读、采用、解除和整版停用。[授权范围](../../core/agent-storage/src/local_tasks/store/bots/method_scope.rs)按成员核项目、版本和摘要。 | [三成员联合](work08-09-verification.md)通过。以[产品共创 v1](skills/product-co-creation/SKILL.md)核对专属、共享、未绑定、阅读与采用，单方解除和整版停用后旧根仍按原摘要解释。CTSK 10 迁入及 11 新委托分别拒绝已收紧的授权。目录真实换版另见[双窗](b3-pair-review.md)。 |
| WORK-06 | [贡献夹具](ctsk11/credit_tests.py)与[整组核验](../../core/agent-storage/src/local_tasks/store/bots/learning/evidence.rs)按根、作用域内学习对象和版本核验贡献。[成员账本](../../core/agent-daemon/src/personal/ledger/tests/member.rs)可对照原任务。 | [同根返工与贡献](work07-verification.md)通过。两件交付、重放及改判后有效贡献至多一份，撤销后归零，原交付单独核对。未验收和试跑不计入。 |
| WORK-07 | [本机学习](../../core/agent-storage/src/local_tasks/store/bots/learning.rs)与[提示生成](../../core/agent-storage/src/local_tasks/store/memory/prompt.rs)限制可用范围，[历史组装](../../core/agent-storage/src/local_tasks/store/history/assembly.rs)有总预算，隔离对照可切换上下文粒度。 | [本机逐层取证](work07-verification.md)已接入。按 UTF-8 编码后计量，先留执行及输出预算，再分配必需项及可选项。L3 需显式查看，失权、超额或证据不足停止，未开放向模型发送本机衍生内容。 |
| WORK-08 | [闲置边界](../../core/agent-storage/src/local_tasks/store/memory/tests.rs)中 `exact_idle_thresholds` 覆盖偏好 89、90、179、180 日的状态变化。另有反对票、撤销及重启断言。[技能试验](../../core/agent-storage/src/local_tasks/store/learn/tests.rs)直接置入隔离态，只能证明隔离后的行为。 | [失败治理](work08-09-verification.md)核对独立拒收、本人归因、两次降权、三次隔离、30 日同因合并和明确否决。支持撤销错误归因，保留其他禁令。归档后重核原始事件。 |
| WORK-09 | [技能版本反馈](../../core/agent-storage/src/local_tasks/store/learn/tests.rs)按独立根核对可撤回反馈，[同版本反馈](../../core/agent-storage/src/local_tasks/store/memory/suggestions.rs)可出复核建议，候选、发布及绑定可分别核验。 | [推广门槛](work08-09-verification.md)要求两类输入场景、独立有效根和越界对照，候选不自动替换活动版。撤去原根后拒绝替补，待验的成员交付和原交付的派生记忆均重新核对。 |
| WORK-10 | [对照说明](work-comparison.md)和[逐次数据](work-comparison.tsv)记录记忆、技能、技能版本、模型版本、上下文粒度五组单因素试验。每组 7 个合成根，合计 75 对、150 次，跨进程复算通过。 | **隔离对照已签核**。重复运行不扩大独立样本数，预算不同、缺样或结算不全时不可比。真实后续任务观察为 0，不能据此推断生产收益。 |
| CTX-07 | [第 66 轮定位及两级撤权](../../core/agent-storage/src/local_tasks/store/history/tests/ranked.rs)、[更正写入](../../core/agent-storage/src/local_tasks/store/history/tests/corrections.rs)、[本机检索](../../core/agent-storage/src/local_tasks/store/checklist/history/tests.rs)覆盖远处版号、伪更正、两端范围和重启。成员委派排除，本机回复不提升为决定。 | **隔离链路已签核**。语义检索不可用时仍按原文核对，引用不转成学习依据。纯 BOM 修订后的调试定向 8 项和隔离守护 9 项通过，分批中断的 Release 复跑不计通过。整批 Release 另复跑历史更正 5 项及总包预算 1 项。 |

## 继承与故障复验

按[继承清单](b3-tech-review.md#继承与故障复验)分别记录原有断言和需要联合核对的结果。脚本路径供定位，不代表本轮全部重跑。`test:b3` 的 8 个脚本及 `test:b2` 的 2 个脚本逐项执行。`context.mjs` 与 `botBindings.mjs` 引入的接收方路由、历史及在途失效用例均通过，另跑 `consoleEvents` 和 `centerProtocol`。

| 范围 | 可复用证据 | 本轮结果和剩余边界 |
|---|---|---|
| CTSK 11、DIR3 与个人账本 | [迁库与恢复专项](ctsk11/README.md)、[依赖图](ctsk11/graph_tests.py)、[旧写端](ctsk11/legacy.mjs)、[成员根](../../core/agent-storage/src/local_tasks/store/bots/assignment/tests.rs)、[历史撤权](../../core/agent-storage/src/local_tasks/store/history/revoke_tests.rs) | 复用迁库演练与图边界原证。本轮核对签核 SQL 与指纹无差异。守护定向 16 项通过，含成员单次认领、停止、撤权、超支、迟到计量和 Lite。另跑[维护包查账](b3-pair-review.md)，仅原登记可读取，旧执行键只结算一次。 |
| B1、B2、INT-03/05/06 本机段 | [桌面守护测试](../../core/agent-daemon/src/desktop/bots/tests.rs)、[学习接口](../../apps/desktop/test/learningIpc.mjs)、[目录协议](../../apps/desktop/test/directoryGateway.mjs) | [双窗同槽换版](b3-pair-review.md)一笔生效、一笔过期，9 组回执相符。桌面丢回包查账与维护、存储层两连接撤源、重放及贡献分别验证。[两个 Electron 窗口](b3-learning-race.md)共用同一桌面登记，采纳与撤销、发布与撤回各测两种顺序。丢回包后重开查账，不重复采纳。 |
| AD32、AD33、DIR2-01–04、AD53 | [目录](../../apps/desktop/test/directory.mjs)、[分发](../../apps/desktop/test/distribution.mjs)、[规则](../../apps/desktop/test/projectRouting.mjs)、[隔离切换](../../apps/desktop/test/learningCutover.mjs) | 隔离目录、分发、项目路由与切换脚本通过。双窗同槽替换核对父插件、子技能和小工具，另查同版变更、教学暂停、失权、维护态收紧和画布删除。[两项目各两画布及无画布](b3-directory-boards.md)验证跨项目拒绝、换版、父项停用和同名重建，重开后 20 笔回执一致，无悬挂预留。外部脚本执行与模型任务正向提炼未开放。 |
| CTX-01–06、CTX-08 前置及三语 | [普通历史](../../apps/desktop/test/context.mjs)、[预览](../../apps/desktop/test/planCatalog.mjs)、[会话](../../apps/desktop/test/botComposer.mjs)、[路由](../../apps/desktop/test/botRoutes.mjs)、[学习](../../apps/desktop/test/learning.mjs)、[成果](../../apps/desktop/test/outcomes.mjs)、[语言](../../apps/desktop/test/runtimeLocale.mjs) | 启用包 `botComposer`、`learningCutover`，默认包 `projectRouting`、`directory`、`distribution`、`learning`、`outcomes`、`planCatalog` 共 8 组通过。三语、四种宽度、L3 切域迟到、119 秒嵌套确认与普通会话禁入成员路径另验。复用前批历史与更正原证，模型回包为模拟。 |
| 性能与回退 | [综合验证记录](b3-verification.md) | [千根分段重测](b3-performance.md)两轮各 8 组通过。性能批次驾驶舱最高 P95 为 125.47 ms，合并工作树为 297.98 ms，合并后原控制台最高 57.35 ms。首次旧编辑被拒、补读成功。首屏不含开库和 Electron 绘制。慢盘 `ordinary` 原有两组 P95 为 98.25、87.69 ms。[成对演练](b3-pair-review.md)已补成员未结回执，维护端禁止新增，迟到结算 5 个合成 Token、2 微美元，未交付、未重复计费。 |

## `f02952b` 追加复验

- [知识引用](b3-knowledge.md)的 Release 存储测试 11 项通过，生命周期、成果、上下文及驾驶舱等定向测试另通过 20 项。两项标为忽略的千根基准均单独显式执行。[原八组](b3-center-verify.md)并发写重开首屏 P95 为 121.223 ms，未复现此前的 297.98 ms。工作流重验保持和恢复降权两组的随后首屏 P95 分别为 115.874 和 106.730 ms。恢复降权组在首屏前的存储就绪 P95 为 302.325 ms，单列跟踪。
- [双窗学习](b3-learning-race.md)、[两项目各两画布与无画布](b3-directory-boards.md)、知识策略与桌面选择均通过。默认 Release 守护构建、默认桌面构建与校验、TypeScript 类型检查、B1 四组、B2 两组、B3 八组、项目路由和目录回归通过。仅使用隔离数据，未执行全工作区回归。
- 驾驶舱夹具需用户私有临时目录及 `--local-build`，目录脚本用 `CENTAURUS_TEST_DAEMON` 指定初始化守护。纠正启动参数后，驾驶舱有一次切换语言等待超时，未修改脚本或产品逻辑，随后连续两次通过。未定位超时根因。
- 585 项矩阵、校验器 20 项、33 组页面、16 个主验编号与本地链接核对通过。旧写端隔离脚本通过，CTSK 11 / DIR3 SQL 与指纹相对 `f7785a6` 无变化。

## BOT-24 修订终验

`f02952b` 的千根性能、双窗学习竞争与两项目双画布已通过独立复核。`de6fec9` 修复的 1 项 P1 和 2 项 P2 均已通过终验，B3 按下列范围签核关闭。

| 复验项 | 本机隔离结果 |
|---|---|
| P1 根任务和来源 | [各入口对照](b3-knowledge.md#复核修订)验证退役、当前版被替代、旧轮次与两级下游。控制台计数和搜索一致隐藏，Studio 不可核实时驾驶舱只保留独立任务，不给出总数。 |
| P2 维护态 | [双开关回退](b3-directory-boards.md#关闭双开关后停用固定版本)使用原隔离库，取消保留 v2，确认停用后旧任务不可读，v3 保持生效，不能新固定或改容量。 |
| P2 修改目标 | 可选知识首轮实际使用，缩容后修改目标，下一轮显示容量不足。执行前扩容也不再补入该条。 |
| 桌面与文档 | `test:b3` 8 组、`test:b2` 2 组、策略、控制台事件、驾驶舱协议、维护包实测和类型检查通过。585 项、20 项校验器测试、33 组页面及旧写入方拒写检查通过。 |
| 首屏 | [千根基准复跑](b3-center-verify.md#bot-24-核权修订后复跑)原八组最高 P95 为 116.623 ms，另两组带工作流恢复的首屏最高 P95 为 119.896 ms。 |

修订后的 Release 存储定向回归共 111 项通过，按测试名去重。包括 15 项知识、91 项继承、2 项方法与资料库用例，另显式运行 3 项基准。实际引用从 1 个根增至 3 个根并加入无引用根时，每页各用一个 CTSK 和 Studio 事务，两库查询条数均未随任务数增加。默认守护与桌面重新构建并通过 `verify-build.mjs`。本轮未做全工作区回归或真实渠道验证。

**复核边界**　[千根末段拆分](b3-center-verify.md)保留原计时范围和 300 ms 门槛。BOT-17 路径②已签核，交 CTSK 12 专项评审，不以 BOT-23 抵扣。本次未对正式资料库执行迁移。B3 的功能开关回退与 [B2 真实渠道和成对 Release](b2-channel-verification.md)分别签核。
