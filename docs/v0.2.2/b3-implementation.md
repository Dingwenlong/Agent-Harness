# V0.2.2 B3 实施记录

**第一批 · 本机可撤回闭环，修订后待独立复验。** [技术评审](b3-tech-review.md#建议顺序)和[存储专项](ctsk11/README.md)已签核。本页记录在隔离资料根中验证的能力。B3 的 16 项主验仍需分批取证，[B2 渠道及成对 Release](b2-channel-verification.md)继续独立验收。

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

## 后续批次

- **方法与交接。** 已有有序本机技能使用记录和空方法兼容测试。方法作用域由夹具预置。尚需真实目录协调网关、并发屏障与恢复、候选差异和换版、专属与共享、教学、导入导出及两类仅保存草案。DIR3 仍为已签核的隔离模式。未开放目录方法执行或模型任务正向提炼。
- **长会话与对照。** 11 的历史读写证明已接入，覆盖迁前来源、空清单、代次变化和撤权。尚需 CTX-07 更正写入口与本机定位、WORK-10 同等预算对照、性能与完整继承项。未执行正式用户库升级或真实渠道验收。
