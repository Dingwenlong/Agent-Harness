# V0.2.2 B3 实施记录

**B3 本机隔离范围已签核。千根性能、双窗竞争、两项目双画布及 [BOT-24 三项修订](b3-knowledge.md#复核修订)均通过终验。BOT-17 按已签核的路径②交 CTSK 12 专项。** 参见[16 项主验与继承矩阵](b3-acceptance.md)和[综合验证记录](b3-verification.md)。 [技术评审](b3-tech-review.md#建议顺序)和[存储专项](ctsk11/README.md)已签核。第一批对应 `69d17e2`、`045a318`。分批签核覆盖隔离资料根中的开发与修订，整批另核 16 项主验、继承项及性能与回退。[B2 渠道及成对 Release](b2-channel-verification.md)继续独立验收。

## 整批补证

- [知识版本与容量](b3-knowledge.md)覆盖固定旧版、要求当前版、可选引用和运行时容量变化。
- [双窗学习竞争](b3-learning-race.md)与[两项目画布组合](b3-directory-boards.md)分别验证学习修订和目录回执。
- [千根末段拆分](b3-center-verify.md)区分首屏、连接关闭、重开和工作流核对成本。各项仍按[整批对照](b3-acceptance.md)的证据范围复核。

## 进入与退出

- [构建配对](../../apps/desktop/verify-build.mjs)与 [daemon](../../core/agent-daemon/src/main.rs) 约定 `schema=8`、`supported_schemas=[8,9,10,11]`。普通首启仍建 8，缺版、增版、错序、旧二进制或摘要不符均拒绝。现有资料不随构建升级。桌面 `--learning` 默认关闭，成员入口还需 `--task-center --bots`。
- [离线维护命令](../../core/agent-daemon/src/runtime/mod.rs)只从 10 接受 `runtime migrate --to-11`。`--rehearse-11` 在隔离库走安装和原位还原，`--verify-11` 用于中断后核验。迁移在独占锁内核对原库和备份、工作区登记与未决槽、目录文件身份和内容，安装后重新打开。遇到未决或不一致状态，保留恢复标记并停止。迁移不代为确认或清除未决槽，也不迁 DIR。
- [CTSK 11](../../core/agent-storage/src/local_tasks/store/ctsk11.rs)直接载入已签核的五份 SQL 和指纹。新的写入连接逐代注册函数，只读连接没有写函数。迁前水位、旧绑定、旧履历、旧分派和历史证据按封存集逐行核对。后续深度复核由 `review_seen` 首次插入与 `review_pair` 决定，重放及重复反馈不能再次消费同一对根。
- 关闭学习开关后停止新采纳和执行时引用。确认宿主可用时，保留查账、无正文的可撤销列表和撤销。宿主不可用时只提供原单查账与恢复状态。关闭成员开关不允许通过学习协议开通成员读写。回退功能开关不降库。禁止以旧程序打开升级后的库。

## 本机证据和写入路径

1. 在已验收的本机清单选择「告诉 AI 怎么改进」→「本机记忆」→「核对整组依据」。[整组核验](../../core/agent-storage/src/local_tasks/store/bots/learning/evidence.rs)按当前项目、会话、根、成果版本、验收事件、证据摘要和输入可读性重建整组。已失效或缺一件即拒绝。成员另核原委托与实际执行。预览只读，未确认不产生持久候选。
2. 「记录为学习依据」按独立根和对象版本写首证与归因。再选「采用为清单偏好」须单独确认。[原生 Lite](../../core/agent-daemon/src/runtime/lite/disclosure/learning.rs)按简中、英文、繁中披露对象、修订、正文、适用条件和来源。[存储端](../../core/agent-storage/src/local_tasks/store/bots/learning.rs)提交前重新计算权限、来源和披露摘要，在同一写事务落决定、依赖、回执和审计。同一旧修订的两项改写最多一项成功。
3. [四个范围](../../apps/desktop/web/features/learning/localLearning.tsx)分别为个人、项目、当前会话和当前项目中的成员。自由笔记仅供本机管理。只有明确采纳的项目或会话「详细说明步骤与依据」适用于本机普通清单。已有明确简洁或详细偏好优先，之后按会话、项目选取。执行路由固定实际选中来源与修订的摘要，工作线程重验，断线或来源变化后旧许可失效。不会把正文加入云端提示。
4. 新清单再申请学习，须重验原偏好并在同域记录限制边。旧采样器及尚不能保存此依赖的技能发布器不吸收这类清单。撤销记忆、撤回依据或撤回原组验收后，依赖链立即停止提供正文和执行资格。重启后再次按当前事实判定，按原登记和请求摘要仍能查回已提交操作。
5. [桌面主进程](../../apps/desktop/electron/tasks/learningHost.ts)只向页面签发限时引用。切换项目、会话和成员时拒收迟到结果。写入前持久化 [pending-learning-v1](../../apps/desktop/electron/security/learningPending.ts)，个人与项目分槽，按工作区隔离。已认证拒绝或原单回执核销对应槽。结果不明只按原键查账，用户明确解除时再次核对状态与回执，不自动重发。`/learn` 在发送前分流，既有技能发布保留原有恢复机制。

## 分层复验

| 证据 | 隔离范围 |
| --- | --- |
| [存储迁移](../../core/agent-storage/src/local_tasks/store/ctsk11/tests.rs)与[跨语言演练](../../core/agent-daemon/src/runtime/protocol/ctsk11_tests.rs) | 10 → 11、原位还原、中断重启与异常目录、孤立槽。复跑签核夹具，264 项旧任务写入拒绝及 385 项专项门槛通过 |
| [学习测试](../../core/agent-storage/src/local_tasks/store/bots/learning/tests.rs) | 真实本机清单、二次采纳、首证去重、原单查账、撤回前已发预览失效、下游屏蔽、重启、四域隔离及两个独立写连接竞争 |
| [桌面守护与 Lite](../../core/agent-daemon/src/desktop/bots/tests.rs) | 临时用户库与私有测试桌面，验证拒绝、取消、原单回读、开关降级、四种动作与三语披露。个人账本另跑 10 和 11 两套隔离夹具，未真实发送 |
| [主进程与预加载](../../apps/desktop/test/learningIpc.mjs)和[界面](../../apps/desktop/test/localLearning.mjs) | 在桌面目录执行 `npm run test:b3`。合成请求与确认回执覆盖恢复、取消保留草稿、维护态、失权与迟到回包。真实 Electron 面板检查三语，宽度 320、390、1024、1440 像素 |
| [隔离桌面升级](../../apps/desktop/test/learningCutover.mjs) | 在同一临时根真实运行 8 → 9 → 10 → 11。通过主窗口提交和验收合成本机任务，核对学习预览、切换个人域和缺少可信点击时拒写。原有的两次任务确认用 Electron 夹具回答，未代点 Lite。另复跑默认开关下 `learning.mjs`、`projectTasks.mjs` 和 `projectPlanFlow.mjs` |

### 复跑本机闭环

在仓库根用下列命令验证存储和原生确认。只在 Windows 运行带 `runtime-isolation` 的测试，隔离夹具负责生成合成身份和临时资料。

```text
cargo test --offline --locked -p agent-storage --lib --features ctsk9-rehearsal -- bots::learning:: store::memory::tests:: store::checklist::tests:: store::ctsk11::tests:: store::learn::tests::
cargo test --offline --locked -p agent-daemon --bin agent-daemon --features runtime-isolation -- desktop::bots::tests::desktop_learning_lite_three_languages_and_maintenance_only --exact --test-threads=1
cargo build --offline --locked -p agent-daemon --bin agent-daemon --features runtime-isolation
```

桌面专项在仅当前用户可写的临时目录内执行。仅对子进程设置 `TEMP` 与 `TMP`。将上述调试守护副本置于临时构建根的 `release/agent-daemon.exe`，`CARGO_TARGET_DIR` 指向临时构建根，`CENTAURUS_TEST_DAEMON` 指向该副本。使用独立的桌面构建目录和现有依赖，从桌面目录执行 `node build.mjs --learning` 和 `node test/learningCutover.mjs`。测试包禁用个人模型通道。默认兼容测试另用不带开关的桌面构建，串行运行以免相互抢占窗口焦点。调试副本不用于交付。

上述存储组通过 43 项，包含同一任务重复复核不重复配对、跨域派生拒绝和两个独立写者竞争。另跑历史、成员与驾驶舱定向用例、账本双版本、原位恢复和桌面宿主。不同测试组有交集，按脚本记录结果。

**构建复核。** 保持原桌面版本标识 `0.2.1-preview.1` 和 `task_space_v1`，重建默认 Release 守护进程与无开关桌面，`node verify-build.mjs` 核对二进制摘要及四版能力通过。确认窗口缺席时，原生宿主与桌面分别复验只查账、无正文读取和新写入被拒。TypeScript、585 项矩阵、20 个校验器测试和 33 组原型检查通过。未跑完整工作区全量回归，未打包或发布新版。

## 第一批复核修订

以下均用合成数据，维持已签核的 CTSK 11 定义及默认开关。验证范围限于第一批。

| 复核项 | 行为与复验入口 |
| --- | --- |
| P1-1 项目规则 | [学习决定与召回](../../core/agent-storage/src/local_tasks/store/bots/learning/tests.rs)统一读取 `task_profiles`。保存规则到修订 2 后采纳偏好，下一张清单确实引用。升至修订 3 后，列表、召回、在途确认和新清单都停止使用旧来源。 |
| P1-2 切换盘点 | [槽盘点](../../core/agent-daemon/src/runtime/root/cutover/audit.rs)仅在原生槽叶目录接受可读、空、单链接的常规锁文件。临时写入残留、伪目录、链接和无法读取的文件均阻断切换，不自动删除。 |
| P1-3 历史 | [按角色核权](../../core/agent-storage/src/local_tasks/store/history/tests.rs)覆盖查找、手选、定位和已用来源回显。更正回答后，单独引用原问题的下游仍能核实原文。最近轮次和上一轮成对引用继续核实双方。 |
| P1-4 成员范围 | [成员引用](../../apps/desktop/test/learningIpc.mjs)在暂停、归档、撤销、启用与恢复时失效。关闭成员能力时，守护拒绝成员域及携带 `use_id` 的请求。[方法归因](../../core/agent-storage/src/local_tasks/store/learn/tests.rs)按对象、版本及摘要核实专属或共享范围，项目和会话不能借用成员专属方法。 |
| P1-5 本机命令 | 普通会话的新输入保留 `/learn` 分流。[编辑旧消息](../../apps/desktop/test/conversation.mjs)、[改写与另建任务](../../apps/desktop/test/projectTasks.mjs)、[画布预览](../../apps/desktop/test/projections.mjs)保留输入并提示使用会话入口。主进程与存储层独立阻断写入轮次、提交及改写，草稿和 `/learner` 等普通文本仍可使用。 |
| P2-1 资格与查账 | [确认宿主](../../core/agent-daemon/src/desktop/bots/tests.rs)失活立即关闭执行召回及学习正文读取，保留原单查账。个人与默认项目共用物理键时，跨域命中返回幂等冲突，不返回另一域的回执。维护态按原范围提供脱敏撤销条目。 |
| P2-2 在途与断线 | [展示引用](../../apps/desktop/test/learningHost.mjs)在提交前核实时效，派发后按有效登记、代次和请求摘要核销已确认结果。[面板](../../apps/desktop/test/localLearning.mjs)在操作期间锁住折叠和切页，断线后清空并保持锁定。 |
| P2-3 附加校验 | 封存试跑在重新启用前即失效。有方法的运行缺少内联回执时，详情和单项、批量成果均拒读。只读快照核实打开时版本和注册函数。主进程先验字段再切项目，撤销披露中的成员显示名和会话代次必须为空。 |

本轮定向回归通过。存储复跑学习、单角色历史、旧试跑、方法回执、只读快照和驾驶舱批查。守护复跑 Lite、切换盘点及恢复，另用 [Junction 夹具](../../core/agent-daemon/tests/junction.ps1)验证锁名与临时文件名下的真实目录联接。桌面复跑四个 B3 脚本、`botHost.mjs`、`runtimeAuthority.mjs`、`conversation.mjs`、`projectTasks.mjs`、`projections.mjs`、`learning.mjs` 和 `learningCutover.mjs`。其中 `projectTasks.mjs` 首轮第三次启动超时，单独复跑四次启动完整通过。默认 Release 守护与桌面配对校验、TypeScript、585 项矩阵、20 个校验器测试和 33 组原型检查通过。

## 第二批方法与交接

**独立复核已签核。** 第二批对应 `044b971`、`f5747da`、`475e205`，范围为隔离资料根下的方法与交接、目录授权协调和再次复验。慢盘下 `ordinary` 同步预取的 P95 留到 B3 整批验收。

### 目录的离线切换

[维护入口](../../core/agent-daemon/src/runtime/root/directory_upgrade.rs)要求独占原资料根、CTSK 11、登记与未决槽盘点通过且尚无目录协调单。以 `agent-daemon runtime migrate <动作> --profile-stdin` 运行，从标准输入读入一行资料根。隔离构建另传 `--test-app-root <独立配置目录>`。所有演练使用一次性资料，未对正式资料执行以下动作。

| 动作 | 成功条件与结果 |
| --- | --- |
| `--init-dir3` | 仅限目录文件及其 SQLite 旁文件均不存在，创建并独立重开 DIR3。日常启动不建目录库 |
| `--rehearse-dir3` | 校验 DIR2，独立备份并回读。安装 DIR3 后，持续独占同一个文件，在无后续写时原位还原并复核八张表，结果为 2 |
| `--to-dir3` | 从已核实的 DIR2 升级。备份和切换凭据按实例保留在 `dir3-backups`，重开后结果为 3 |
| `--verify-dir3` | 有 `dir3.pending` 时只核验原实例、工作区、配置、物理身份、备份与完整内容。仅匹配原状态或约定的目标状态才能结束维护。异常时保留标记，不跨重启强制覆盖 |

[迁移器](../../core/agent-storage/src/local_tasks/store/gateway/migration.rs)直接使用签核的 [DIR3 DDL](ctsk11/dir3.sql) 和 [指纹](ctsk11/dir3.sha256) `291fe547282b42bacf5a8cbb0779d4f09d15b0b6e7de5937e09a60aa194722da`。CTSK 11 和 DIR3 的签核 SQL 均未修改。旧记录保留，迁移不签发成员权限。旧项目根的 32 位发现标识只可移除，重新选择目录并明确授权后才可用于新引用。

### 授权变更与恢复

1. [桌面协商](../../apps/desktop/electron/extensions/directoryGateway.ts)区分 8–10 的 `directory_legacy_v1` 与 11 的完整入口 `directory_gateway_v1`、维护入口 `directory_maintenance_v1`。完整入口要求启用学习、受信连接和确认宿主可用。未建目录库时，只有 `directory_absent_v1` 加删除前再次核实目录库不存在，才可略过画布协调。能力缺失或冲突、目录未独立升级、协议失败均不回落到 Electron 写库。目录授权沿用项目预览和原生确认，方法授权还需单独的 Lite 确认。首次登记版本前，[守护按来源重新扫描](../../core/agent-storage/src/local_tasks/store/gateway/source.rs)，不采纳无法复现的摘要。
2. [三段提交](../../core/agent-storage/src/local_tasks/store/gateway/ledger.rs)先在内存副本求变更摘要，再由 CTSK 预留并阻断旧键和子项。DIR3 在一个事务中核对原修订、级联变更、保存原操作回执。第三段新开只读连接核对两侧顺序、结果摘要、原文、父许可和项目代次，再由 CTSK 按原预留开放。独立的权限收紧优先于迟到回读。
3. 目录出现未决单时暂停使用。用户在扩展中心确认查账后，`reconcile` 只处理原单。目录未提交则结为中止，已提交且仍满足前提才允许核销。失权时追加隔离记录，按最新隔离单收尾，已撤的父子许可都需重新申请。查账不重发，单侧还原或目录实例不符时停止开放。
4. [草稿与画布](../../core/agent-storage/src/local_tasks/store/gateway/ancillary.rs)经同一守护写入，独立核对草稿键、布局修订和画布所属库。删除画布先隔离，再凭原操作键和 Studio 删除事实清理。中途失联继续隔离。布局和草稿都不产生方法许可。

### 成员交接与适用范围

| 路径 | 可观察的结果 |
| --- | --- |
| BOT-49、WORK-06 | [按成员分配方法](../../core/agent-storage/src/local_tasks/store/bots/method_scope.rs)先核项目、版本和摘要。专属方法只给指定成员，共享逐人确认。可单独移除或整版停用。选择列表分页，每页至多 64 项、192 KiB。另从最近 64 条使用记录筛出可核履历，按任务分组并按方法顺序展示。分组号只在本次展示中有效。归档方法只保留获准的历史核对或撤权入口 |
| BOT-20、21 | 从已验收成果或 `/learn` 进入。[差异与履历](../../apps/desktop/web/features/bots/methodPanel.tsx)显示职责、绑定与候选方法顺序。已有成员须独立试跑、批准版本、另行批准项目启用，沿用 B2 两次独立回读。查看目录说明、本人采用和本机检查器执行分别留证，单纯查看不计归因。撤权会阻断依赖该方法的后续使用及衍生技能 |
| BOT-20、21 的延期部分 | [新成员和例行](../../apps/desktop/web/features/learning/handoff.tsx)绑定已核实的来源及修订。允许保存、修改和撤回，标明「草案 · 未启用」。没有身份、绑定、订阅、预算预占或任务。启用分别留给 B5、B4 |
| BOT-22 | 演示只记录本窗口内核对验收任务及整组成果数的受控回执。支持暂停、删步、停止、选步和放弃，90 秒后清理。参数化后可起草岗位说明。补齐前提、成功证据、例外和失败处理并另行确认，才用两份本机合成成果核对参数。不会重放源动作或形成验收贡献 |
| BOT-23 | [岗位模板](../../apps/desktop/electron/tasks/roleTemplate.ts)限定 `centaurus.role.v1` 的通用字段。读写前核对路径与实际内容，导出仅新建，导入按可见目录提示缺失、同名冲突、无权和待核。名称相符仍须核实版本并授权。导入不携带原成员标识和许可，不自动安装或启用 |

### 第二批复验范围

- [目录用例](../../core/agent-storage/src/local_tasks/store/gateway/tests.rs)用同一修订的两份申请交错提交。验证旧插件与两个子项立即受阻、原操作中断或重复、隔离后迟到回执、源内容改后还原、项目关闭再开启、单侧旧快照、布局冲突和画布隔离。并发由确定性事务交错复现，未同时操作两个真实桌面窗口。
- [双成员用例](../../core/agent-storage/src/local_tasks/store/bots/learning/tests.rs)使用[产品共创原文](skills/product-co-creation/SKILL.md)，在隔离库分别授权、试跑、双回读、委托和验收。对照查看与采用，单方撤权不影响另一方，关闭目录后衍生方法也不可读。[多方法回执](../../core/agent-storage/src/local_tasks/store/learn/tests.rs)另验顺序、摘要、归档与缺失证据。
- [桌面切换](../../apps/desktop/test/learningCutover.mjs)用独立应用配置从 8 逐级升级至 11，断言没有隐式建目录库。显式初始化后，经真实 Electron、预加载和守护核对目录导入、授权、读取、停用、同版内容变动、整组验收与切域。目录文件选择和确认使用隔离夹具，未替用户批准学习持久写入。[交接测试](../../apps/desktop/test/methodHandoff.mjs)与[目录协议测试](../../apps/desktop/test/directoryGateway.mjs)另用合成回执验证消息边界。

本批复跑时，桌面隔离构建使用 `node build.mjs --learning --task-center --bots`。在上文的隔离环境运行 `node test/learningCutover.mjs`，另在桌面目录运行 `npm run test:b3` 的六个脚本。存储与守护的定向复跑命令如下。

```text
cargo test --offline --locked -p agent-storage --lib --features ctsk9-rehearsal -- gateway:: bots::learning::tests:: ctsk11_method_receipts_bind_the_checked_output_and_order
cargo test --offline --locked -p agent-daemon --bin agent-daemon --features runtime-isolation -- dir3_cutover gateway_scan
node --no-warnings docs/v0.2.2/ctsk11/legacy.mjs
```

网关六项、双成员用例、方法与学习存储回归、Lite 披露、目录原位演练和根扫描通过。旧端 13 条写语句、1 条预编译语句和 33 个表级写入均遭拒。桌面教学实测暂停、删步、合成样例和取消草案，取消后项目学习列表仍为空。首轮隔离桌面启动超时，单独复跑通过。默认入口复跑 `directory.mjs`、`distribution.mjs` 和 `botComposer.mjs`，最后一项的成员模型调用为模拟。默认 Release 守护、桌面构建校验、TypeScript、585 项回归矩阵、20 个校验器测试、33 组原型检查通过。

### 第二批独立复核修订

复验基线为 `044b971`。所有升级、切换与中断用例均在一次性资料根中运行。保留已签核的 CTSK 11 与 DIR3 模式及默认构建开关。

| 事项 | 实施与复验入口 |
| --- | --- |
| P1-1 旧绑定 | [跨版测试](../../core/agent-storage/src/local_tasks/store/learn/tests/legacy.rs)从 10 的旧试跑、绑定及本机委派升级到 11，旧绑定继续产生新委派。分别全局停用、移除成员、转为他人专属。新旧任务的验收、溯源和提炼都按当前方法资格复核，旧配置缺少 `methods` 也不例外 |
| P1-2 来源隔离 | [模型成员用例](../../core/agent-daemon/src/personal/ledger/tests/member.rs)拒绝已验收的成员回答进入普通模型提炼。10 的本机成员任务尚无方法证据，同样拒入。11 的本机委派需逐项复核采用与检查回执 |
| P1-3 本机委派 | [双成员用例](../../core/agent-storage/src/local_tasks/store/bots/learning/tests.rs)预置项目与会话详细度、会话备注。普通对话仍能读，委派路由排除普通会话学习来源。只读说明不计采用，明确采用才可派生 |
| P1-4 召回关闭 | [激活与恢复](../../core/agent-storage/src/local_tasks/store/bots/tests/maintenance.rs)覆盖第一次或第二次回读前失活、重启关闭学习和重新核权。查询、独立连接和最终提交共用召回资格。失权时旧试跑不显示为有效，方法绑定不可用，不扫描源文件恢复指针 |
| P1-5 回退 | 关闭学习或成员后，确认宿主可用时保留[脱敏方法清单与收紧](../../core/agent-storage/src/local_tasks/store/bots/method_scope/maintenance.rs)。目录维护仅允许状态与授权查阅、停用、移除、关闭发现、原单查账和画布删除协调。中断的启用在维护态查账时不得重新放行。[桌面切换](../../apps/desktop/test/learningCutover.mjs)在同一隔离库关闭两个开关后重新进入，核实撤权与画布删除 |
| P1-6 并发与提交 | [目录网关](../../core/agent-storage/src/local_tasks/store/gateway.rs)与 Studio 共用有界工作队列，使用独立核验的非创建连接。每次 CTSK 或 DIR3 提交均复核执行端和 Lite，失败不发成功通知。[预取](../../core/agent-storage/src/local_tasks/store/gateway/snapshot.rs)在事务外按源读取，事务内检查实例、项目授权代次、预留水位、完整引用及正文摘要。激活回读和恢复按阶段重新取证。[网关测试](../../core/agent-storage/src/local_tasks/store/gateway/tests.rs)在扫描回调中以零等待另取写锁，另验失联、宿主失活、预留抢先及关停后重新开启 |
| P2-1、2 目录 | [Windows 扫描](../../core/agent-daemon/src/local_tasks/directory.rs)覆盖隔离用户目录的规范盘符路径。项目根失联时[主进程](../../apps/desktop/electron/extensions/distributionHost.ts)拒绝保存包，不进入写入流程 |
| P2-3、4 交接和履历 | [主进程用例](../../apps/desktop/test/learningIpc.mjs)按任务所属项目核验跨项目资格。[渲染层用例](../../apps/desktop/test/localLearning.mjs)覆盖嵌套交接时的 119 秒刷新。履历按种类、标识、版本及摘要区分。溯源合并同一技能的四字段与五字段形式，仍复核名称，保留目录的完整授权引用 |

**复跑记录。** 在首次存储与守护定向回归后，增加了目录衍生技能的普通任务用例。该用例先复现了提交或执行时丢失已核验方法的问题。修复后，预览、提交、推进、步骤认领和结算均通过。暂停等待不保留方法快照，恢复后重新取证。关闭召回时找不到已加载技能，重新开启须再次核验。

- 存储使用 `ctsk9-rehearsal` 夹具。首轮 39 项覆盖迁前旧试跑、三种权限收紧、技能与方法来源、目录和维护。扩展后 35 项复跑双成员、方法回执、维护、目录、独立清单与派发控制。两轮有重叠，不加总。
- 守护使用 `runtime-isolation`。首轮覆盖模型成员来源拒入、DIR3 原位恢复、用户与项目目录扫描及 Lite。另复跑原生清单、派发拒绝和断线、目录扫描及 Lite。模型测试使用隔离账本，无真实模型请求。
- 桌面通过 `test:b3` 的六个脚本、`botBindings.mjs`、`runtimeLocale.mjs` 和隔离配对的 `learningCutover.mjs`。后者使用真实 Electron 和调试守护，未代为批准 Lite 学习写入。默认 Release 守护构建、桌面构建、`verify-build.mjs`、`tsc --noEmit` 通过。
- 旧端拒写覆盖 13 条旧语句、1 条预编译语句和 33 个表级写入。585 项矩阵、20 个校验器测试及 33 组原型检查通过。当前为第二批定向回归，未开展第三批。

### 第二批再次复验 · 目录取证与交接

- **退回与个人复核。** 通过和退回都在写事务前准备该项目的目录证据。个人端在核实物理资料库后共享只读回调和实时召回开关。提示预览、派发、历史核验与结算在各自事务中复核。缺少快照时隐藏依赖项，跳过基于残缺样本的持久降级和摘要覆盖。已核实的撤权仍阻断使用。
- **派发恢复。** 控制台整页快照、观察与非锚定详情按同一项目核验暂停任务和未认领的 R1 根。按键查询只准备目标所需的证据。配对清单即使早于桌面协商打开，也按当前召回开关验证读取、放行检查和接管预览。
- **中断发布。** CTSK 11 桌面在成员协商后恢复发布。缺少快照时保留 `publishing` 及已消耗的原回执，待可核验时再完成。有效快照确认引用失效时仍封存失败。
- **受控教学。** 教学与成员、角色模板共用计数锁。119 秒列表刷新不能卸载教学或清掉主进程引用。样例到期、用户取消和离开页面的清理独立生效。

**性能边界。** 目录网关已由 `library` 处理，但 `ordinary` 仍同步等待 `Access::prepare`、`Access::learning` 和 `Access::recover_bindings` 的磁盘扫描。扫描期间不持有 `Tasks.inner` 或写事务，慢目录仍可能延后同一队列的后续命令。此轮未验证慢盘下的首屏 P95。

**定向复验依据**

| 场景 | 夹具和断言 |
|---|---|
| 同会话混合复核 | [双成员目录用例](../../core/agent-storage/src/local_tasks/store/bots/learning/tests.rs)在新会话中以两个目录衍生样本采纳偏好。退回第三项，再由独立个人连接复核合成套餐回执。分别在读取上下文前验证摘要有 3、4 条引用。个人连接和只读 WAL 仅返回批准的提示，关闭召回后隐藏，重新开启后恢复，读连接没有 CTSK 11 写函数。[个人账本](../../core/agent-daemon/src/personal/ledger/tests/ctsk10.rs)用第二个写连接核验预取发生在复核写事务之前。 |
| 同项目两项中断 | [派发恢复用例](../../core/agent-storage/src/local_tasks/store/checklist/recovery/tests.rs)同时保留未认领和已暂停根，检查列表、观察、详情及配对读端的 `task_get`、`inspect_release`、`takeover_preview`，并验证错库拒绝、召回撤销及重协商。 |
| 重启恢复 | [发布用例](../../core/agent-storage/src/local_tasks/store/learn/tests.rs)在发布意图提交后关闭并重开物理库。未协商和召回关闭时保留中间态，开启后核对技能、工具日志和审批记录，拒绝再次批准。 |
| 教学与验证样例 | [渲染层](../../apps/desktop/test/localLearning.mjs)推进定时器并保持验证请求在途，覆盖重叠锁与独立到期。[隔离桌面](../../apps/desktop/test/learningCutover.mjs)提前触发父面板的 119 秒回调，随后仍可用原主进程引用完成样例核验并取消草稿。 |

存储定向回归通过记忆、技能、目录 25 项及清单恢复、控制台、事件、派发 22 项。扩展后的同会话用例另用 `ctsk9-rehearsal` 复跑，计数不重复累加。守护进程 `runtime-isolation` 通过 7 项，含套餐及四家 API 的合成账本复核、目录扫描、原生清单、派发与 Lite。桌面通过 8 个脚本和隔离配对用例。默认 Release 守护构建、桌面构建、`verify-build.mjs` 和 `tsc --noEmit` 通过。本轮未变更 CTSK 11 或 DIR3 模式，未连接真实模型。

## 第三批长会话更正与预算对照

**第三批独立复验已签核。** 第二批签核记录为 `34fa139`。第三批对应 `c42969a`、`bcfd05a`，覆盖 CTX-07、WORK-10 及下列两项 P1 和六项 P2 修订。沿用冻结的 CTSK 11 与 DIR3。默认建库仍为 CTSK 8，两个构建开关 `--learning`、`--bots` 默认关闭。

### CTX-07 验证路径

1. **找回原文。** 在普通对话的「找回历史」中打开[更正历史](../../apps/desktop/web/features/chat/corrections.tsx)。本机路径不要求 ChatGPT 账号或启用成员。输入关键词后分页核对，选择旧原文和替代原文。每页至多 12 条，每端须有完整、非空且不超过 4096 个 UTF-16 单元的可披露正文。超长消息不截断作更正。成员收件模式、跨项目、跨受众、跨驻留、仅限本会话却跨会话的组合均不得提交。普通正文里的「更正」不赋予决定权。
2. **本人确认。** [守护进程](../../core/agent-daemon/src/desktop/bots.rs)协商 `history_correction_v1`。只读 `history.list` 由主进程转换为窗口内短引用。[Lite](../../core/agent-daemon/src/runtime/lite/disclosure/learning/history.rs)单列两端原文、角色、轮次、版本、原关系、接收范围和修订。取消不追加记录。实际写入仅走项目域 `history.correct` 或 `history.withdraw`，沿用 `pending-learning-v1` 和 `operation.get`。个人执行端仅重验历史。
3. **写入与撤销。** [同一任务事务](../../core/agent-storage/src/local_tasks/store/bots/learning/corrections.rs)重查两端、原头修订及上游。确认期间本项目任何更正变化都会要求重新核对。原件保持不变，`history_corrections` 追加决定，本机审计只记绑定回执，不复制正文。关闭学习后仅列双方仍可读的可撤关系。撤销保留原文和否决历史，不自动恢复旧结论，不写记忆、技能或联网许可。
4. **查用分离。** [本机检索](../../core/agent-storage/src/local_tasks/store/checklist/history.rs)允许回看有权原件。本机更正只引用能核实的请求，不将本机回复当作可信答案。[云端候选](../../core/agent-storage/src/local_tasks/store/history/source.rs)另核接收方、复用许可、来源清单和全部依赖。[关键词筛选](../../core/agent-storage/src/local_tasks/store/history/assembly/ranked.rs)先核名称、版本和数字再限定候选，更正优先，冲突要求手选。「上一条」仍只认真实尾轮。没有启用联网索引或语义服务。

| 层次 | 隔离复核依据 |
|---|---|
| 检索与撤权 | [长会话样本](../../core/agent-storage/src/local_tasks/store/history/tests/ranked.rs)覆盖第 66 轮回找首条、前缀相似版本与数字、伪更正、在途失效及两级引用撤权重开。[本机样本](../../core/agent-storage/src/local_tasks/store/checklist/history/tests.rs)核置顶、翻页、原文回看及原件变更。 |
| 决定与查账 | [写入回归](../../core/agent-storage/src/local_tasks/store/history/tests/corrections.rs)核同键查账、摘要冲突、维护撤销、双端范围隔离、并发改指及原文编辑。即使外发文本相同，决定变化也使旧审批摘要失效。 |
| 桌面与原生端 | [桌面隔离](../../apps/desktop/test/learningCutover.mjs)从 8 顺序迁至 11，检查本机入口、拒绝非法目标和关开关回接。[原生测试](../../core/agent-daemon/src/desktop/bots/tests.rs)在测试专用确认宿主走提交、查读和撤销。[三语披露](../../core/agent-daemon/src/runtime/lite/disclosure/learning/tests.rs)覆盖原文、角色和范围被调换。 |

### WORK-10 对照范围

[等预算对照与复跑命令](work-comparison.md)单列记忆开关、技能开关、技能版本、模型版本和上下文粒度。每组 7 个合成根，关键样本每侧重复 5 次，合计 75 对、150 次执行。保留失败和消耗，样本、授权、预算或结算不完整时不作收益推断。真实后续任务观察为 0，模拟计量不计入渠道实测。

### 第三批初验

- Release 存储回归 30 项通过。复跑命令为 `cargo test --release --offline --locked -p agent-daemon -p agent-storage --lib -- history::tests:: history::assembly::ranked --test-threads=3`。单搜数字允许多个完整命中，完整词优先于前缀。组合查询另验名称、版本和数字必须同时匹配。
- 默认 Release 守护构建、桌面默认构建、`verify-build.mjs` 和 `tsc --noEmit` 通过。冻结 SQL 与第二批一致。
- `runtime-isolation` 下 `runtime::lite::disclosure::learning` 与 `desktop::bots::tests::desktop_learning_lite` 共 6 项通过。原生确认仅使用测试宿主。桌面 `test:b3` 的 8 个脚本、`test:b2` 的 2 个脚本及 `runtimeLocale.mjs` 三语 855 键通过。
- `learningCutover.mjs` 在隔离桌面验证从 CTSK 8 迁到 11、建立 DIR3、打开更正页和关闭双开关回接。`planCatalog.mjs --isolated` 验证切换接收方后拒用旧预览及定位引用。初验首次重开会话时等待回执原文超时，随后三次通过。复核时定位到读取竞态，修订见下。该脚本使用模拟回包。
- [逐次数据](work-comparison.tsv)共 75 对，两侧按执行序号互相定位。跨进程复算通过，逐对核验工具次数、解析次数、用量、耗时和模拟费用差值。

### 第三批复核修订

相对 `c42969a` 收口两项 P1 和六项 P2，沿用冻结表、视图及指纹。

| 复核项 | 行为与复验依据 |
|---|---|
| P1-1 成员任务 | [本机可见性](../../core/agent-storage/src/local_tasks/store/checklist/history/source.rs)先排除成员委派。普通找回、列举及更正两端都不能使用该轮。保留普通清单正例，同时覆盖成员暂停、[方法失权](../../core/agent-storage/src/local_tasks/store/bots/learning/tests.rs)和[关闭成员入口](../../core/agent-daemon/src/desktop/bots/tests.rs)。 |
| P1-2 披露 | [存储与 Lite](../../core/agent-proto/src/local_tasks.rs)和[主进程](../../apps/desktop/electron/tasks/learningHost.ts)允许 LF、Tab，拒绝其余 C0/C1、DEL、双向控制符及行段分隔符。含 CRLF 的原文照常保存，更正页在分页前跳过该项，不替换换行或改写摘要。仅含空白或 BOM 的正文不占名额。查询、伪造短引用、维护撤销和匹配摘要的原生披露分别验证。 |
| P2-1、2 读取与确认 | [桌面时序测试](../../apps/desktop/test/localLearning.mjs)在重开时占用模型通道，再让预览与读取重叠。新会话重新核权，原文仅对通道忙退避重试至多五次，失权立即清空。更正确认跨过 110 秒仍等本次结果，分别验证成功、取消和未决。不会重发写请求。 |
| P2-3 范围 | 按用途检查上游。跨会话的每个上游与新终点都须允许项目复用。同会话 B → C 单独可用，加入另一会话 A → B 后，若 C 仅供本会话，拒绝新提交与之前准备的旧意图。 |
| P2-4、5、6 排序 | 更正请求与未更正回复独立匹配、排除和去重。普通检索允许回复单独命中，查询最新决定时不提升它。本机按角色分页，只置顶请求。裸版本号和带 v 的版本均核对相邻产品名，覆盖 `Atlas 2.1` 与 `AI v2.1`。 |

[模型目录脚本](../../apps/desktop/test/planCatalog.mjs)直接启动时遇到的启航遮挡另有原因。Windows 开发入口只打开已初始化的任务库。先用带 `runtime-isolation` 的调试守护初始化空白临时资料和独立配置，再由 Release 守护启动开发窗口。传入 `--isolated` 时仍用成对夹具。未修改产品首启权限或延长点击超时。

**修订复跑。** 初次修订的 37 项 Release 存储回归通过。随后补齐纯 BOM 正文判空。再跑时 Windows 拒绝启动测试程序，重试后测试进程中断，未把该次退出计为通过。默认 Release 守护重新构建完成，桌面默认构建、TypeScript 和 `verify-build.mjs` 核验通过。

- 最终修订的 8 项存储定向测试在调试构建全部通过。覆盖成员委派、方法失权、按角色分页、异常字符与维护撤销、两级跨会话、问答分开计分及产品版本边界。
- `runtime-isolation` 守护与 Lite 9 项通过。包括将成员委派执行至完成，再用只开启学习的通道读同一项目。能读普通清单，不能读委派正文。复跑命令为 `cargo test --offline --locked -p agent-daemon --bin agent-daemon --features runtime-isolation -- runtime::lite::disclosure::learning desktop::bots::tests::desktop_learning_lite desktop_member_approval_replay_maintenance_and_connection_fences --test-threads=2`。
- 桌面 `test:b3` 8 组、`test:b2` 2 组和 `runtimeLocale.mjs` 通过。`planCatalog.mjs` 的 Windows 直接启动与隔离配对两条路径通过，均使用合成回包。`learningCutover.mjs` 一次随窗口关闭中断，独立重跑通过 CTSK 8 → 11、DIR3、更正入口与关闭双开关后的维护回接。
- WORK-10 权限受限运行、跨进程复算通过，重跑 150 行与存档在除 `us`、`B-A_us` 以外的全部列一致。未用合成计量代替真实渠道验收。
- 585 项矩阵、20 项校验器测试、33 组原型、三份记录的本地链接及 `ctsk11/legacy.mjs` 通过。CTSK 11 和 DIR3 的 SQL 与指纹相对 `f7785a6` 无差异。

## 后续验收

- 目录说明仅供本机阅读与明确采用。未开放外部脚本执行或模型任务正向提炼。各编号和继承项的签核范围见[整批验收对照](b3-acceptance.md)。
- 慢盘及千根数据单列在[综合验证记录](b3-verification.md)。B2 真实渠道、供应商账单和成对 Release 仍按原清单单列。本轮未操作正式用户库或发起真实模型请求。
