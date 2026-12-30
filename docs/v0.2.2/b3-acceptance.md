# V0.2.2 B3 整批验收对照

**三批开发已独立签核，整批未通过。** 本页按[主验要求](acceptance.md)和[技术评审的 16 个场景](b3-tech-review.md#16-项主验)核对截至 `bcfd05a` 的分批记录、实现和测试。保留[跨版回归表](../regression/v0.2.2.md)原编号及状态。新增实测以[综合验证记录](b3-verification.md)为准，未列结果的用例仍待取证。

[分批记录](b3-implementation.md)覆盖第一批 `69d17e2`、`045a318`，第二批 `044b971`、`f5747da`、`475e205`，第三批 `c42969a`、`bcfd05a`。隔离夹具使用合成资料、独立应用配置和测试确认宿主。普通首启仍建 CTSK 8，`--learning` 和 `--bots` 默认关闭。学习验收显式使用 CTSK 11，成员入口另开 `--task-center --bots`，目录协调另行初始化 DIR3。切换入口不降库。

## 16 项主验

**2 项已签核隔离范围，10 项待联合补验，4 项缺少关键能力证据。** 优先核对 BOT-17 跨项目另存与撤源、WORK-07 分层预算、WORK-08 失败治理、WORK-09 推广门槛。其余补验将分散断言放在同一场景复核。

| 编号 | 分批证据及可核对入口 | 整批判定与复验动作 |
|---|---|---|
| BOT-16 | [作用域及竞争写入](../../core/agent-storage/src/local_tasks/store/bots/learning/tests.rs)覆盖个人与项目键碰撞、会话归档和维护撤销。[学习接口](../../apps/desktop/test/learningIpc.mjs)核对可见字段。[四域界面](../../apps/desktop/web/features/learning/localLearning.tsx)区分个人、项目、会话和项目内成员。普通会话偏好和备注不会随成员委派带走。 | 补验同名甲乙项目中同一成员的不同绑定。逐项解释个人、项目、成员、临时要求的来源，换会话与版本后核对乙的标题、数量及排序不受甲影响。 |
| BOT-17 | [交接写入](../../core/agent-storage/src/local_tasks/store/bots/learning/write.rs)限制私有引用，草案依赖有效来源。[岗位模板](../../apps/desktop/electron/tasks/roleTemplate.ts)只传通用字段。 | **缺口** 需打通或证明同实例跨项目另存通用经验。取消零写，批准后只建本机草稿，目标看不到原证据、评分或许可。验证受限来源索引只供失效检查，撤源后阻断派生复用。[技能另存](../../apps/desktop/electron/extensions/distributionHost.ts)和[通用步骤](../../core/agent-storage/src/local_tasks/store/learn.rs)可核对脱敏。现有 [learning_input](ctsk11/learning.sql) 两端共用同一项目键，无法直接证明跨项目失效。 |
| BOT-18 | [偏好测试](../../core/agent-storage/src/local_tasks/store/memory/tests.rs)检查独立根、显式要求与反对票。[水位夹具](ctsk11/learning_tests.py)覆盖迁前封存及第 48 至 50 根，按 `review_seen` 和 `review_pair` 去重。 | 补验从桌面切换混合与深度模式并重放第 48 至 50 根，核对切入深度模式只复核一次，之后每两个独立有效根再复核一次。接收方改变后旧缓存失效，无基线时重组获准集合。 |
| BOT-19 | [抑制与恢复](../../core/agent-storage/src/local_tasks/store/memory/tests.rs)拒绝恢复未采纳项和替换旧证据。[技能回归](../../core/agent-storage/src/local_tasks/store/learn/tests.rs)核对两级撤回，[学习回归](../../core/agent-storage/src/local_tasks/store/bots/learning/tests.rs)覆盖重启。 | 补验第二窗口仍持原审核引用时撤权、补同类证据、重启后倒放通知。旧引用和缓存应立即拒用，仍获权的历史可查。 |
| BOT-20 | [整组依据](../../core/agent-storage/src/local_tasks/store/bots/learning/evidence.rs)重验成果与验收事件。[交接草案](../../apps/desktop/web/features/learning/handoff.tsx)可改可撤，[协议回归](../../apps/desktop/test/methodHandoff.mjs)核对请求。已有成员独立批准，新成员和例行只留草案。 | 补验 A-17 两件交付的查看、存技能、交成员及设例行，逐次引入半验、拒收、换版、撤回、确认中失权。核对草案未增加授权、任务、发生或计时。例行启用留 B4，新成员启用留 B5。 |
| BOT-21 | [发布恢复](../../core/agent-storage/src/local_tasks/store/learn/tests.rs)核对持久意图及固定版，[绑定回读](../../core/agent-storage/src/local_tasks/store/bots/tests/maintenance.rs)覆盖两阶段失活。[保留命令](../../core/agent-storage/src/local_tasks/store/bots/learning/tests.rs)不能变成普通任务或改稿。 | 补验选中成员时输入 `/learn`，调整顺序、删除依赖、取消绑定、破坏第二次回读。核对零外发、原交付不变、已发布未绑定可查及恢复失败时冻结。 |
| BOT-22 | [隔离桌面](../../apps/desktop/test/learningCutover.mjs)验证演示暂停、删步、两份合成成果及取消零写。[本机时序](../../apps/desktop/test/localLearning.mjs)覆盖演示期限。样例核对另需确认。 | 补验放弃后关闭窗口并重启，检查临时记录、原始输入及敏感步无残留，缺例外或失败处理时不能验证，已批准样例不重放原动作。 |
| BOT-23 | [模板交换](../../apps/desktop/test/methodHandoff.mjs)验证取消未建文件、拒绝覆盖、源文件不变和确认时被改写。路径、凭据、脚本、未知或重复字段均被拒绝。 | 补验在乙项目缺一种工具时导入并另存草案。核对依赖提示、新身份与甲隔离，安装、授权、原件写回和例行均无新增。 |
| BOT-24 | [知识边界](../../core/agent-storage/src/local_tasks/store/tests/knowledge.rs)、[旧版依赖](../../core/agent-storage/src/local_tasks/store/learn/tests/legacy.rs)和[路由](../../apps/desktop/test/projectRouting.mjs)可核对必需项、版本与内容变化。 | 补验固定 v1 和要求当前版的任务并行，依次发布 v2、撤 v1、停工具、压缩容量。关闭通知重启后逐单核对实际版本、必需项阻断和可选项缺失提示。 |
| BOT-49 | [双成员用例](../../core/agent-storage/src/local_tasks/store/bots/learning/tests.rs)区分阅读、采用、解除和整版停用。[授权范围](../../core/agent-storage/src/local_tasks/store/bots/method_scope.rs)按成员核项目、版本和摘要。 | 补验以[产品共创 v1](skills/product-co-creation/SKILL.md)分别绑定 AI Chief 与技术架构师，另配专属方法及未绑定第三人。单方解绑和整版撤回后复盘旧根，核对不互授资料、记忆或权限且不自动升版。 |
| WORK-06 | [贡献夹具](ctsk11/credit_tests.py)与[整组核验](../../core/agent-storage/src/local_tasks/store/bots/learning/evidence.rs)按根、作用域内学习对象和版本核验贡献。[成员账本](../../core/agent-daemon/src/personal/ledger/tests/member.rs)可对照原任务。 | 补验同根两件交付经历返工、复核、重复通知和归因改判后，贡献始终至多一份，撤回归零。未验收好评及试跑零贡献。原交付与后续收益各列一栏。 |
| WORK-07 | [本机学习](../../core/agent-storage/src/local_tasks/store/bots/learning.rs)与[提示生成](../../core/agent-storage/src/local_tasks/store/memory/prompt.rs)限制可用范围，[历史组装](../../core/agent-storage/src/local_tasks/store/history/assembly.rs)有总预算，隔离对照可切换上下文粒度。 | **缺口** 需记录实际 L0 提示、L1 方法、L2 条件和反例、L3 原引用的逐层取用、编码后预算及停止依据。按评审夹具给前三层 1、2、2 KiB，L3 默认 0。强制项超限须返回 `required_context_unavailable`，换项目或 L3 前撤权时缓存同步失效，本机摘要禁止外发。 |
| WORK-08 | [闲置边界](../../core/agent-storage/src/local_tasks/store/memory/tests.rs)中 `exact_idle_thresholds` 覆盖偏好 89、90、179、180 日的状态变化。另有反对票、撤销及重启断言。[技能试验](../../core/agent-storage/src/local_tasks/store/learn/tests.rs)直接置入隔离态，只能证明隔离后的行为。 | **缺口** 本人核实同版独立工作流连续失败 2 次降权、3 次隔离，30 日内同步骤同原因只合成一个候选。失败与否决的前提变化只提示复核。重启后撤销错误归因不解除独立禁令，单次返工、断网、取消、限额、拒权均不计失败。 |
| WORK-09 | [技能版本反馈](../../core/agent-storage/src/local_tasks/store/learn/tests.rs)按独立根核对可撤回反馈，[同版本反馈](../../core/agent-storage/src/local_tasks/store/memory/suggestions.rs)可出复核建议，候选、发布及绑定可分别核验。 | **缺口** 两个根还须来自不同场景，需留不适用反例及越界回归结果。验证同根两次重试不提高门槛计数，旧版能拒绝而新版误放时禁止推广，保持当前绑定。 |
| WORK-10 | [对照说明](work-comparison.md)和[逐次数据](work-comparison.tsv)记录记忆、技能、技能版本、模型版本、上下文粒度五组单因素试验。每组 7 个合成根，合计 75 对、150 次，跨进程复算通过。 | **隔离对照已签核**。重复运行不扩大独立样本数，预算不同、缺样或结算不全时不可比。真实后续任务观察为 0，不能据此推断生产收益。 |
| CTX-07 | [第 66 轮定位及两级撤权](../../core/agent-storage/src/local_tasks/store/history/tests/ranked.rs)、[更正写入](../../core/agent-storage/src/local_tasks/store/history/tests/corrections.rs)、[本机检索](../../core/agent-storage/src/local_tasks/store/checklist/history/tests.rs)覆盖远处版号、伪更正、两端范围和重启。成员委派排除，本机回复不提升为决定。 | **隔离链路已签核**。语义检索不可用时仍按原文核对，引用不转成学习依据。纯 BOM 修订后的调试定向 8 项和隔离守护 9 项通过，分批中断的 Release 复跑不计通过。整批 Release 另复跑历史更正 5 项及总包预算 1 项。 |

## 继承与故障复验

按[继承清单](b3-tech-review.md#继承与故障复验)分别记录原有断言和需要联合核对的结果。脚本路径供定位，不代表本轮全部重跑。

| 范围 | 可复用证据 | 整批取证要求 |
|---|---|---|
| CTSK 11、DIR3 与个人账本 | [迁库与恢复专项](ctsk11/README.md)、[依赖图](ctsk11/graph_tests.py)、[旧写端](ctsk11/legacy.mjs)、[成员根](../../core/agent-storage/src/local_tasks/store/bots/assignment/tests.rs)、[历史撤权](../../core/agent-storage/src/local_tasks/store/history/revoke_tests.rs) | 成员账本 9 项离线回归通过。核对冻结指纹、缺原单、伪来源、菱形与环、深度边界、混代拒写。目录中断后按原预留结案，故障时不开放旧授权或自动降库。 |
| B1、B2、INT-03/05/06 本机段 | [桌面守护测试](../../core/agent-daemon/src/desktop/bots/tests.rs)、[学习接口](../../apps/desktop/test/learningIpc.mjs)、[目录协议](../../apps/desktop/test/directoryGateway.mjs) | [双窗同槽换版](../../apps/desktop/test/learningPair.mjs)一笔生效、一笔过期，两库 9 组回执相符。学习写入另计。两窗持同修订竞争采纳与撤销，发布与撤回两种次序均需覆盖。丢回包重启后仅原登记可查账。比对根、回执、计费及贡献，重复拉取零新增，观察端不增权。跨端联合另验。 |
| AD32、AD33、DIR2-01–04、AD53 | [目录](../../apps/desktop/test/directory.mjs)、[分发](../../apps/desktop/test/distribution.mjs)、[规则](../../apps/desktop/test/projectRouting.mjs)、[隔离切换](../../apps/desktop/test/learningCutover.mjs) | 本轮隔离双窗已核对换版时的父插件、子技能和小工具撤权。仍需对照两项目、两画布与无画布，覆盖父插件停用、同名重建、同版换内容后还原、旧审批与迟到开放。目录阅读、明确采用及本机检查分别计。外部脚本执行与模型任务正向提炼未开放。 |
| CTX-01–06、CTX-08 前置及三语 | [普通历史](../../apps/desktop/test/context.mjs)、[预览](../../apps/desktop/test/planCatalog.mjs)、[会话](../../apps/desktop/test/botComposer.mjs)、[路由](../../apps/desktop/test/botRoutes.mjs)、[学习](../../apps/desktop/test/learning.mjs)、[成果](../../apps/desktop/test/outcomes.mjs)、[语言](../../apps/desktop/test/runtimeLocale.mjs) | 对照手选、接收方变化、在途撤权、迟到回执及重开读原文。核对三语必显风险与冻结说明，原文不受切换影响。模拟回包不计真实渠道。 |
| 性能与回退 | [综合验证记录](b3-verification.md) | **未通过**。同盘 1,000 根，丢通知后重开驾驶舱首屏 P95 两次分别为 407.16 和 352.90 ms，均超过 300 ms。原控制台通过。撤回后首请求阻断及补读通过。慢盘 `ordinary` 两个实际预取组串行 P95 为 98.25 和 87.69 ms。启用和维护包已核实目录失权、维护态拒绝新增和旧清单可验收，成员未结回执仍需成对复验。 |

**交回复核前**，为缺口补实现或可复现实证，按新增记录逐条更新补验结果。B3 的功能开关回退与 [B2 真实渠道和成对 Release](b2-channel-verification.md)分别签核。
