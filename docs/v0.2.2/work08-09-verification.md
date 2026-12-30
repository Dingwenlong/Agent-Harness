# WORK-08、WORK-09 失败归因与扩大复用复验

范围为隔离的 CTSK 11 本机清单。沿用已冻结的学习决定、反馈事件和技能质量修订，未修改模式。仅在启用学习、成员和本机确认器后显示项目工作流面板。没有升级正式库或访问联网渠道。

## 判定和撤回

- [工作流归因](../../core/agent-storage/src/local_tasks/store/bots/learning/workflow.rs)从 `review_live`、实际运行和冻结路由反查技能。只展示迁入基线后的普通本机清单首轮拒收记录，核对属主、项目、可读会话、根、交付证据、运行单元和确切版本。未使用方法、仅返工、模型、委托、断网、限额、拒权、取消、已撤回和含无法交代的记忆依赖均不补作失败。
- 本人核实失败或明确否决后才写入。稳定目标由属主、项目、技能、版本、包摘要和根任务派生，独立于授权和成功贡献。沿用 `learning.propose` 与 `learning.withdraw`。原生确认显示当前目标、根、方法、核对步骤、具体原因、证据、变更前后质量和项目范围。只有通过 `commit_if_current` 和原有短期确认校验才写决定。错误归因通过新修订冲销，不能重放第一次的操作。
- 同版本按原始验收事件顺序计算最后一次有效成功之后的独立失败，晚确认较早的失败不会颠倒顺序。连续两次降权、三次隔离，否决立即隔离。复用现有搜索排序和隔离检查。另按本人确认时间，在左开右闭 30 日窗口按同方法版本、清单步骤、相同原因保留一个纠错提示，要求至少两个独立失败。提示只供复核，不自动生成新版本。
- 项目策略或版本改变只提示复审。重算时按任务、原拒收事件、顺序和证据摘要重查 `review_live`。会话归档或原事件撤回后，该失败不再参与连续计数和 30 日候选。按原始根集合核对待确认决定，不能用数量相同的新根替换。只读复算不解除既有隔离，归档也不能撤销本人否决。须在恢复原会话、仍有权核对该条决定时，由本人另行确认冲销。保留独立质量限制、成员停用和另行禁令。撤销可能放宽访问，维护态不提供这条写入路径。原有维护态的授权收紧入口保留。

## 扩大使用范围

- 原项目人工草稿、发布及单成员专属授权保留原审批条件。无论经验数量，已专属的方法不能直接改为共享。外部人工目录方法仍走目录许可与试跑。
- [共享核验](../../core/agent-storage/src/local_tasks/store/bots/learning/workflow/promotion.rs)要求两个不同场景的独立、仍有效的整组验收，均实际冻结使用同版技能。当前类别为清单，按解析后的单项或多项、是否需要处理重复项区分输入结构及前提。换名、换会话或同根重试不能增加场景数。
- 用实际执行器对新旧守卫重放相同输入及正确结果、乱序、重复、遗漏、替换、额外越界项目。正例失败、越界项未被拒绝、前版能拒绝而新版放过任一反例，均拒绝扩大使用。该判断不改变活动头，方法发布、成员授权、试跑和绑定仍须各自核准。
- [方法授权](../../core/agent-storage/src/local_tasks/store/bots/method_scope.rs)在准备和提交时重建证据，再将原始两组验收和反例对照摘要绑定到本次项目成员授权。试跑、激活、派发和上游复用按相同证据重验。失去一个原始根时，不能自行替换为后来的根。存量缺少推广证据的共享技能保留历史和收紧入口，不能按新规则取得执行资格。单次失败不直接冻结，曾被降权或隔离的原推广资格不会自动复活。

## 独立复核修订

`6ca1db2` 的 1 项 P1 与 4 项 P2 已在 `8393499` 修复并通过独立复验。沿用 [五项对抗自检](../regression/precommit.md)。

| 自检项 | 本轮修订及反例 |
| --- | --- |
| 存量入口与隔离 | [质量复核](../../core/agent-storage/src/local_tasks/store/bots/learning/workflow/quality.rs)限 CTSK 11。会话归档、恢复、撤回验收在原事务内复算有关项目的已判定版本，覆盖依赖失效。只写更严的状态、递增修订并记本地 `workflow.reconcile`，维护态也生效。旧库漂移在已核验桌面恢复时修正。读端只核对，不补写。清单成功与新失败归因都核对实际执行器，带同一技能的海报不计入。 |
| 跨层口径 | [只读卡片](../../core/agent-storage/src/local_tasks/store/bots/method_scope.rs)要求项目、接收方及源技能本身仍可读。旧授权缺证明或原根失效时保留名称、原因、履历和收紧入口，清空正文和检查，停发试跑引用。原证据已失效时，即使新样本够数也不恢复旧授权。列表和撤回预览共用 `changed` 判定。 |
| 脏输入 | [分层取证](work07-verification.md#独立复核修订)覆盖 CRLF、C0/C1、DEL、Bidi、行段分隔符、空白、BOM、代理项、512/513 码点和伪造引用。必需项错误优先，保留原始序号。 |
| 多跳、撤权与重放 | [归档反例](../../core/agent-storage/src/local_tasks/store/learn/tests/workflow/drift.rs)覆盖隐藏两个失败再确认第三个、隐藏期间撤回再恢复、撤回或归档打断连败的成功根、旧缓存漂移和重复恢复。新增失败不能放宽限制。只有显式撤回可重新计算较宽状态，独立质量下限和否决仍生效。自动收紧也使旧共享证明失效。[跨版本反例](../../core/agent-storage/src/local_tasks/store/learn/tests/workflow/prior.rs)逐跳核对已发布前版和审批回执，合并所有可执行清单的拒绝反例，覆盖空检查、非清单、连续宽松版本及恢复严格检查。 |
| UI、并发和性能 | [工作流提交](../../core/agent-storage/src/local_tasks/store/learn/tests/workflow/recall.rs)在事务末端失去学习资格时回滚决定、质量和回执，旧预览在归档变化后失效。刷新清空旧履历预览，整组中任一方法失去推广依据均禁止继续学习。未新增目录扫描或定时器。质量联动成本随已判断版本和证据数增加，本轮未重测千根或慢盘长尾。 |

### 本轮定向结果

- Release 下 `agent-storage --lib` 的 `workflow`、`work07_` 共 21 项通过，`agent-proto --test disclosure` 1 项通过。首次新增的三个恢复用例误用仅查未归档会话的接口，现按可见范围和预期归档态查出修订，再经正式接口恢复，三项均已复跑通过。
- 另有 6 项继承回归通过，覆盖归档后维护读取、同域两端写入、整组返工与撤回、双跳来源撤回、读取端失活后的方法恢复和控制台与配对读端重连。这些存储用例不代替双窗竞争同一学习修订的实机验证。
- `agent-daemon` 隔离构建的桌面成员与 Lite 学习披露测试 13 项通过。磁盘基准按原标记跳过，不能用本轮耗时代替性能记录。
- 桌面 `test:b3` 全 8 组和 `test:b2` 全 2 组、`tsc --noEmit` 通过。旧桌面构建与当前守护进程摘要不符，从源码按默认开关重建 Release 守护进程与桌面，`verify-build.mjs` 已通过。未执行正式资料升级、真实模型调用或 B2 成对发行验收。

## 提交前五项自检

| 项 | 核查与定向复验 |
| --- | --- |
| 入口反查 | 核对 `learning.list`、`method_scope`、`trial::verified`、`order::check_scope`、`learn::ancestry`、`quality_state`、`learning_accepted`。普通、成员、旧记录、只读、维护和收紧入口分开。沿用 CTSK 8/9/10 和目录包策略。 |
| 跨层对齐 | [主进程](../../apps/desktop/electron/tasks/learningHost.ts)只给项目内的短引用。Rust 与主进程只接收列举的两种裁决和三种原因。[三语原生窗口](../../core/agent-daemon/src/runtime/lite/disclosure/learning/tests.rs)覆盖裁决、撤销和篡改。 |
| 脏输入 | Rust `workflow_never_interprets_free_text_or_member_receipts_as_failure_reasons` 和 [methodHandoff.mjs](../../apps/desktop/test/methodHandoff.mjs)校验 CRLF、控制字符、双向标记、空白、BOM、长度边界和伪造引用。 |
| 多跳、撤权与重放 | [存储测试](../../core/agent-storage/src/local_tasks/store/learn/tests/workflow.rs)覆盖相同操作重放与冲突、撤根后拒绝新样本替补、策略变化、旧审批、连续失败、重启、错误撤销与独立隔离。沿用已有两级来源撤销回归。 |
| 生命周期与性能 | 切项目、短引用过期、列表局部变化都须重新核对。按 64 条分页，页内每版汇总一次。负面归因只沿现有资料库的证据链核对，不在写事务重新扫描归档文件。窗口和性能数据分别以实跑记录为准。 |

## 定向复验记录

首轮 Rust Release 定向回归含 `workflow_` 在内 13 项通过。对应的 `tsc --noEmit`、`localLearning.mjs` 和 `methodHandoff.mjs` 通过。结论限于离线存储、隔离客户端与合成数据，不覆盖成对 Release 或 B2 渠道。随后复跑 6 项 `workflow_` 回归全部通过，含成员推广后撤销依据、归档后剔除失效失败和保留独立的否决。Lite 三语披露测试通过。两项联合测试单列复跑。

| 补验 | 隔离断言和边界 |
| --- | --- |
| BOT-24 | [explicit_knowledge_seals_survive_restart_without_substitution_or_truncation](../../core/agent-storage/src/local_tasks/store/tests/knowledge.rs) 在 CTSK 11 启动两条会话，拒绝将未批准 v2 单独或混入有效 v1 使用。批准 v2 后 v1 自动失效，停通知重开核对旧单零消耗、v2 单独交付。第 5 与第 6 个独立引用核对真实容量上限，停用技能和显式退役 v2 分别阻断新读取。当前 Studio 只接收显式且仍有效的必需引用。该用例未覆盖仍可授权的固定旧版与必须当前版并用、可选项缺失提示、运行时动态缩容。 |
| BOT-49 | [directory_members_share_only_explicit_read_and_adoption](../../core/agent-storage/src/local_tasks/store/bots/learning/tests.rs) 联合复跑通过。使用产品共创 v1、AI Chief 专属方法、技术架构师及未绑定第三人。分开核对阅读、采用、实际检查，禁止借共享读取专属方法和普通会话记忆。分别解除单个成员、停用整版及项目目录，按原根复查交付摘要与原方法版本。场景未另授权文件或实际安装同名 v2。配套[旧版依赖](../../core/agent-storage/src/local_tasks/store/learn/tests/legacy.rs)核对 10 迁入与 11 新委托的原版本、用途和摘要。 |

### BOT-24 可达性核对

[Studio](../../core/agent-storage/src/studio/library.rs)批准新版本即取代旧版，核对引用要求仍有效且来源新鲜。[清单上下文](../../core/agent-storage/src/local_tasks/store/context.rs)只接收必须可核对的具体版本。[成员委托](../../core/agent-storage/src/local_tasks/store/bots/assignment.rs)没有携带 Studio 知识列表。[桌面预览](../../apps/desktop/electron/ipc/projectTasks.ts)的 8,000 字节减附件逻辑仅用于 `write`，而当前本机预览没有开放这个执行器。因此不能把这段提示、五条静态上限或 WORK-07 的本机分层展示计作动态缩容通过。

保留原有停用和撤权行为。补验须先区分“明确固定且仍获许可”和“要求当前版”，在预览、执行和失效回读中绑定同一选择及容量。即使用户固定了旧版，已失权的引用也必须停止。可选项跳过需标明原因和覆盖条数。此处没有放宽旧版的授权。

关联 [B3 整批验收表](b3-acceptance.md) 和 [提交前自检](../regression/precommit.md)。
