# V0.2.2 B3 实施记录

**第一批 · 本机可撤回闭环，待独立复核。** [技术评审](b3-tech-review.md#建议顺序)和[存储专项](ctsk11/README.md)已签核。本页记录在隔离资料根中验证的能力。B3 的 16 项主验仍需分批取证，[B2 渠道及成对 Release](b2-channel-verification.md)继续独立验收。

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

## 后续批次

- **方法与交接。** 已有有序本机技能使用记录和空方法兼容测试。方法作用域由夹具预置。尚需真实目录协调网关、并发屏障与恢复、候选差异和换版、专属与共享、教学、导入导出及两类仅保存草案。DIR3 仍为已签核的隔离模式。未开放目录方法执行或模型任务正向提炼。
- **长会话与对照。** 11 的历史读写证明已接入，覆盖迁前来源、空清单、代次变化和撤权。尚需 CTX-07 更正写入口与本机定位、WORK-10 同等预算对照、性能与完整继承项。未执行正式用户库升级或真实渠道验收。
