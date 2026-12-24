# V0.2.0-alpha.3 技术评审

[实施顺序](README.md) · [控制台契约](agent-console-contract.md) · [验收表](acceptance.md) · [Alpha.2 基线](alpha.2.md)

评审基线为 `codex/v0.2` 的 `46c43c9`，桌面与 daemon 配对版本为 `0.2.0-alpha.2`，任务库为 CTSK 6。Alpha.2 已复验通过。下文保留该基线的诊断和设计约束。**[Alpha.3a 实施与复验记录](alpha.3a.md)** 对应 CTSK 7、只读订阅和后台重连。Alpha.3a 已复验通过，CTSK 7 冻结于 `7f011f1`。CTSK 8 的实施范围、迁移演练与未测项见 [Alpha.3b 暂停与继续执行](alpha.3b.md)。

**Alpha.3a 实施 C1b，Alpha.3b 单独评审与交付 C2。** Alpha.3a 的产品范围是单主窗口、单项目、单个 Agent。控制台、会话和任务记录共用原任务事实。三窗口为后续扩展压力测试，单窗口结果单列。

| 评审项 | 现有约束 | 推荐决定 |
| --- | --- | --- |
| 持久事件水位 | 本地事件无序号，任务修订也无法覆盖审批到期、工作线程退出与外部来源失效 | 为每项目增加本地变更序列。另行校验权限、来源、存活状态和时间边界。无法证明完整性时沿用 C1a |
| 派发开关 | 编辑暂停、计划暂停、项目停派和写入方冻结各有职责。已连接的旧写入方可能继续写入 | Alpha.3b 使用 CTSK 8 原位升级，先隔离旧写入方。按根任务与本轮执行单独授权，分开处理新认领和旧票据结算 |
| 推送帧 | 未关联请求的普通响应会导致主进程断开共享连接 | 保留现有请求帧，先协商并显式订阅，再发送独立的单向失效通知。重连只恢复读取 |

## 1　基线实测

在 Windows x64 使用独立临时资料目录和现有 release daemon，未操作用户任务库、模型账号或系统配置。下表的版本号试验只用于核对旧端行为，没有安装候选 DDL。

| 试验 | 观察到的结果 |
| --- | --- |
| 按 `task_space_v1` 绑定、保存对话、提交清单、执行、验收 | 绑定、提交、完成、验收四个时点的本地 outbox 行数分别为 1、2、4、5。四次 `count(seq)` 和 `spaces.head_seq` 均为 0。队列从活动到待验收再到已结束，旧详情引用返回 `ERR_CONSOLE_STALE` |
| 批准自然到期 | 提交后保持队列不动，等到 `expires_at_ms` 之后再读，约 120 秒。`active` 从 1 变 0，`attention` 从 0 变 1，阶段变为 `approval`，快照指纹改变。任务状态、修订、批准状态和期限未变，本地 outbox 仍为 2 行，`head_seq` 仍为 0 |
| 旧写入方与版本号 | 单独创建空白 CTSK 6 样本，保持 daemon 已绑定。另一连接只将该样本的 `user_version` 改为 7。原连接仍能保存草稿并返回代次 1。关闭重开后旧端以 `ERR_SCOPE_INVALID` 拒绝绑定。该试验未验证实际迁库或新端门禁 |
| 多步计划与任务修订 | 仿照[管道测试](../../crates/agent-daemon/tests/desktop.rs)在两个临时库通过兼容接口模拟模型回执。在 `inspect` 后暂停、继续，再执行 `prepare → verify → finish`。对照组修订为 1，交付 1 份。另一组仅模拟开关每次递增任务修订，修订达到 3 后 `finish` 返回 `ERR_APPROVAL_STALE`，交付 0 份。在对照组的独立事务内把完成行修订从 1 改为 3，`local_entries` 从 1 行变 0，回滚后恢复为 1 行 |
| 主进程对未知帧的处理 | 将现有 [daemon.ts](../../apps/desktop/electron/daemon.ts) 接到内存模拟子进程。普通匹配请求成功。分别先送未知 ID 的 `tasks`、`events` 帧，两次都关闭连接并拒绝在途请求。迟到的其他 `personal` 租约帧被忽略。此项测试的是旧路由器 |
| 原有 Rust 回归 | release 定向执行 40 项，通过 40 项。覆盖私有管道、后台交接、停止与失联、防重、写入方转移、项目开关、控制台、会话、工作线程、计划交付及撤回。未运行 Alpha.3 候选能力或完整压测 |

## 2　C1b 持久事件水位

### 2.1　新增本地变更序列

[基础 DDL](../../crates/agent-storage/migrations/001-base.sql)规定只有 `destination='sse'` 才能有序号。[任务库](../../crates/agent-storage/src/local_tasks/store.rs)的 `event()` 写本机审计和 `local` 投递，[统一账本](../../crates/agent-storage/src/local_tasks/store/cloud.rs)与任务库均拒绝含非本地投递的库。保留这些约束，不改旧迁移文件。沿用[执行协议 §4.3](contracts/execution.md#43-sse-与快照交接)的交接语义，候选方案不启用 HTTP 或 SSE。

| 候选记录 | 键与约束 |
| --- | --- |
| `console_heads` | 每个 `(owner_id, space_id)` 一行，包含流实例、`head`、已裁剪上界 `trimmed_through` 和权限代次 `auth_epoch`。满足 `0 ≤ trimmed_through ≤ head`。库重建、恢复或替换须让旧游标失效 |
| `console_changes` | 主键为 `(owner_id, space_id, seq)`，外键指向项目头。只记变化类别、可确定的根任务键及必要修订。无法精确定位时使项目快照失效。禁止正文、文件路径、模型凭据、私有标记和提示词 |

[受控触发器](../../crates/agent-storage/src/local_tasks/store/events.rs)覆盖影响投影的权威表变更。先建立项目头，再在**同一业务事务**内分配下一序号、写变化、推进水位。任一步失败整笔回滚。一个事务可产生多条连续记录，读端只看已提交前缀。禁止以时间戳、审计行号、任务修订或提交后异步补记替代。新安装与历史迁移从新流的空水位开始，以首份快照覆盖历史，不虚构旧事件。首轮按每项目最近 10,000 条试验，推进裁剪上界与删除连续前缀同事务完成。

| 变更来源 | 必须覆盖的路径与失效范围 |
| --- | --- |
| 任务与步骤 | [创建和验收](../../crates/agent-storage/src/local_tasks/store/record.rs)、[生命周期](../../crates/agent-storage/src/local_tasks/store/lifecycle.rs)、[工作线程](../../crates/agent-storage/src/local_tasks/store/context/run.rs)会分别写 `tasks`、`task_runs`、`task_units`、批准和工具日志。子工作归入所属根，单元认领与完成各自提交，均需触发 |
| 计划与模型 | [计划步骤](../../crates/agent-storage/src/local_tasks/store/plans/steps.rs)的 `mark_loop` 会独立更新暂停标记、预算与日志。[API 轮次](../../crates/agent-storage/src/local_tasks/store/calls.rs)与个人账本还有独立连接。只处理影响获权投影的变化，不能把个人文本任务自动加入控制台 |
| 成果和继承 | 交付版本、裁决、撤回、消息可见性、投影选择和[上游依赖](../../crates/agent-storage/src/local_tasks/store/outcomes/inputs.rs)可能影响多个下游根。首版对这类变化保守地使相关项目失效，重新核权并计算计数。撤回与失权分别按现有规则处理 |
| 授权与调度 | 项目、会话可见性、权限与策略、`submission_gates`、`task_writers` 及新开关变化均入覆盖表。权限收缩必须先撤销旧引用。会话归档按[现有规则](../../crates/agent-storage/src/local_tasks/store/sessions.sql)隐藏对话，关联任务仍可按权限查阅 |

在 `recursive_triggers=ON` 下，`task_units` 以 `execution_id` 经 `task_runs` 反查任务，`tool_journal`、批准、成果及权限变化按所属根或项目失效。触发器只写 `console_heads` 与 `console_changes`，不反写业务表，不监听这两表自身。CTPA 4/5 导入保留准入触发器原有恢复检查，历史个人文本不进入控制台，不从导入行补造旧事件。新项目头只初始化一次，导入失败连同水位回滚。审计与变更序列各自保留职责。刷新、订阅、心跳、读回执和打开详情都不得推进业务水位。

### 2.2　水位之外的失效条件

- **时间到期。** [project_status](../../crates/agent-storage/src/local_tasks/store/lifecycle.sql)用当前时间解释审批。快照记录全筛选范围中最早会影响排序、计数或可见性的期限。daemon 到点通知重读，主进程同时设置本地失效期限。睡眠唤醒、时钟跳变、过期详情均先重新核权。到期不虚构写事件。
- **活动许可。** [project_progress](../../crates/agent-storage/src/local_tasks/store.rs)依赖原 Store 的计划和[工作线程归属](../../crates/agent-storage/src/local_tasks/store/workers.rs)。保留先捕获活动键再固定读事务的顺序。为存活变化维护进程内代次，观察线程退出和计划许可释放。启动实例变化或无法确认归属时重新取快照，未结效果进入待核对。不能靠第二个 Store 推断仍在运行。
- **跨库来源。** [画布来源复核](../../crates/agent-storage/src/local_tasks/store/projections/selection.rs)需要另读 Studio。仅有 CTSK 水位无法证明外部库未被替换或撤权。当前项目无 `projection_selections` 时直接启用 C1b 增量和按任务键读取。含画布选择的项目保持 C1a 完整复核，直到 Studio 提供可核验的实例和水位。选择发生变化须立即废弃旧锚点，重新判断资格。

### 2.3　快照交接与详情优化

1. 在同一个短读事务内核权，取项目水位 H、权限代次、筛选排序摘要、计数和首屏。主进程绑定当前窗口、连接、任务库实例和上述失效条件。先安装快照，再从 H 之后补读。订阅建立前提交的变化必须可追回。
2. 主进程只推进已经成功应用的连续前缀。重复丢弃，缺口、越窗、不可见事件、权限变化或错代使该域失效，先清除旧详情、计数和引用，再从新快照恢复。普通进度可合并重绘。撤权、待审批、待核对与终态不得被合并掉。每个窗口独立维护可用视图，切 A → B → A 也要换代。
3. 由主进程按视图发起只读请求 `console.changes`，带本页锚点和已应用水位。daemon 在同一读事务内取连续变更至当前水位，按原筛选重新核权。只有可证明成员、顺序和分组计数均未变时，才返回受影响行的最新授权摘要、新水位与轮换后的页面引用。连接内的原锚点推进到新水位。成员、排序、计数或范围变化时重新取页。不能拼接两个时点的行。各窗口独立应用，某个窗口失败不能推进它的游标。
4. [C1a 详情查询](../../crates/agent-storage/src/local_tasks/store/console.rs)复核全项目指纹。已协商 C1b 且无画布选择时走[按任务键读取](../../crates/agent-storage/src/local_tasks/store/console/live.rs)。主进程只能提交已发给该页的短时引用。daemon 在读事务中验证快照全部约束，按完整任务键重查根、执行身份、来源、候选和证据，不能只信任任务修订。水位或期限变化返回过期，重新取页。通过撤权和性能回归后才取消该路径的全项目扫描。
5. 会话仍按消息位置、版本和任务绑定使用 `session.execution`，与控制台共享事件源。主进程只通知对应视图重新读取。原有 120 秒引用和 8 秒读超时继续有效。超时不取消任务、不关闭共享管道、不把旧快照标为实时。

## 3　C2 派发开关与 CTSK 迁库

### 3.1　生效点与结算边界

暂停的生效点为关闭根任务派发开关的事务提交。每次新认领在写入预算预留和执行票据的同一事务内核对开关。暂停先提交则禁止新认领，既不扣额度也不消耗批准。认领先提交则保留原票据，已发出的调用允许结算一次。若已预留但还没发出，发送前再次检查许可，只有能证明未发送才可按原规则撤销预留。无法证明时保持待核对，禁止补发。

| 既有路径 | 需要改动的边界 |
| --- | --- |
| [项目与写入方](../../crates/agent-storage/src/local_tasks/store/transition.sql) | `submission_gates` 按项目停派，`task_writers` 按根转移写入权。`allowed_dispatches` 只检查启用与未冻结。新认领还要匹配项目代次、预期写入方和代次、根任务、run 与开关修订，覆盖子任务、日志插入、认领及返工。开关先关再开，旧凭据仍失效 |
| [任务控制](../../crates/agent-storage/src/local_tasks/store/lifecycle.rs) | `task.control` 的暂停、恢复与 `$.hold_generation` 保护编辑流程。保留编辑凭据。根开始执行前须在消费批准、根日志进入 `dispatched` 之前检查派发资格。解除编辑或项目停派不能同时释放根开关 |
| [本机步骤](../../crates/agent-storage/src/local_tasks/store/context/run.rs) | `claim`、`complete` 和最终收尾共用 [workers::gate](../../crates/agent-storage/src/local_tasks/store/workers.rs)。直接在共用函数加等待会卡住已执行步骤的回执。拆开认领检查与原票据结算，认领时连同 `task_units` 及额度一次落库。等待时释放事务、服务锁和输出锁 |
| [套餐多步计划](../../crates/agent-kernel/src/orchestration.rs) | `agent.hold` 先进入内存队列，随后 [mark_loop](../../crates/agent-storage/src/local_tasks/store/plans/steps.rs) 写 `$.hold='loop'`，该写入未递增任务修订。模型请求在 `text.loop_step` 之前已预留预算并登记。需覆盖预留、发送前检查、工具动作和步骤推进。暂停须保留原有效执行许可，不得消费下一步、误报失败或重新发起模型调用 |
| [API 与工具回调](../../crates/agent-storage/src/local_tasks/store/calls.rs) | `Run::check` 也被 `complete` 调用。若把暂停直接并入共享视图，将同时禁止工具回执。关闭期间禁止新轮次和新效果，仅按原票据结算。仍须核对原调用、输入和授权边界。[个人文本状态触发器](../../crates/agent-storage/src/local_tasks/store/model_triggers.sql)也限制纯修订更新，不能直接把这类任务纳入新控制范围 |

**多步计划须先通过版本兼容测试。** [record::finish](../../crates/agent-storage/src/local_tasks/store/record.rs) 写交付时要求 `revision=1`，完成事件也固定写 1。[local_entries](../../crates/agent-storage/src/local_tasks/store/tasks.sql) 的待验收和已裁决行分别要求修订 1、2，[withdrawn_plan_entries](../../crates/agent-storage/src/local_tasks/store/outcomes.sql) 对撤回行要求 3。现有 `loop.mark` 保留修订号，所以没有触发第 1 节模拟的冲突。

**保留现有完成、验收与撤回路径。** `dispatch.hold / dispatch.release` 在同一事务检查 `tasks.revision == expected_revision`、`dispatch_gates.gate_revision == expected_gate_revision`，仅递增 `dispatch_gates.gate_revision`，不改写 `tasks.revision`。由 CTSK 8 开关触发器写 `console_changes`，把 `gate_revision` 纳入列表指纹、详情引用和缓存失效条件。第 1 节的失败样本作为反例保留。

**可恢复范围。** 尚未认领的排队任务只恢复调度资格，仍要满足原有启动条件。本机多步流程把中间输出保留在执行线程中，步骤摘要无法重建原输出。套餐计划也依赖原连接持有的活动许可。已开始的执行只有在原执行者仍在或有经验证的恢复点时才开放继续。进程丢失后先核对原票据，不能重演已完成前缀。四个本机工作槽同时暂停时要测试无锁等待、停止与释放，不能悄悄再启动执行者。

**主窗口呈现。** 在任务详情和会话状态行复用同一份允许动作。请求结果未明显示“核对中”。关闭已提交且有在途效果显示“暂停中”，无在途效果且能确认停在步骤边界才显示“已暂停”。本机根日志可能覆盖整轮执行，需结合具体步骤票据与执行者状态判断。未知效果优先显示“待核对”，最后一步已完成则展示真实终态。继续成功后展示实际队列或阻塞原因。旧计划仍由[原入口](../../apps/desktop/electron/projectLoop.ts)处理，支持新协议的执行必须统一走同一开关，不能保留旁路。

### 3.2　候选存储与命令

- `dispatch_gates` 按 `(owner_id, space_id, task_id)` 唯一绑定根，记录当前 `run_id`、开关状态与单调递增的 `gate_revision`。本机可绑定 `task_runs.execution_id`，无此记录的计划须在权威库分配稳定的执行身份。旧 run 永远不能控制新 run。重试、换轮次及重连不得隐式打开已关闭的开关。
- 仅在新协议覆盖全部认领路径时登记受控执行，并将其与开关原子创建。受控执行缺行、错代或未能确认写入权时禁止派发。历史终态不造新 run，不替历史任务补发授权。未支持的任务不给出新操作。
- `dispatch_receipts` 以 `(owner_id, operation, operation_id)` 唯一，保存规范参数摘要、目标、决定及提交修订。审计身份须包含操作键，现有 [event()](../../crates/agent-storage/src/local_tasks/store.rs) 对大多数同根同类型事件计算相同 ID，连续“暂停、继续、再暂停”需产生三份独立决定。

按[操作契约 §4](agent-console-contract.md#4-操作契约)独立协商 `agent_dispatch_gate_v1`。只允许 `dispatch.hold` 和 `dispatch.release`，逻辑参数为 `{space_id, task_id, run_id, expected_revision, expected_gate_revision, operation_id}`。主进程从本窗口有效引用解析参数，绑定当前身份、授权代次、意图和有效期。渲染进程不能指定内部键或构造任意请求。

1. 进入短写事务 `BEGIN IMMEDIATE`。先重新核对身份、作用域、访问权与来源，再查原操作键。同键同参仅返回仍有权读取的决定，附当前状态。同键异参拒绝。撤权后不透露回执是否存在。
2. 新决定核对一次性确认、执行身份、项目和写入方代次、任务与开关修订。继续还要求批准、预算、依赖、期限及当前执行资格仍有效。停止、取消、未决效果及旧身份不能通过继续绕过。允许关闭派发时不强求具备继续执行的额度。
3. 按双修订条件更新开关状态及开关修订，写回执、审计、本机变更。任一写入冲突则整体回滚。提交后才唤醒调度，重新执行认领检查。响应丢失只按原操作键查询决定，禁止自动换键重试。决定回执只能证明开关写入结果。

### 3.3 迁移前置、启用与回退

**方案 A 分两次原位迁移。** Alpha.3a 的 CTSK 6 → 7 仅新增 `console_heads`、`console_changes` 和受控触发器。Alpha.3b 的 CTSK 7 → 8 才引入 `dispatch_gates`、`dispatch_receipts` 及其准入与失效约束。两版分别生成权威结构并逐字校验，禁止给 CTSK 7 预置 C2 表、派发状态或写入口。

| 环节 | 必须满足的条件 |
| --- | --- |
| 结构校验 | [Store::open_with](../../crates/agent-storage/src/local_tasks/store.rs) 和 [cloud::check](../../crates/agent-storage/src/local_tasks/store/cloud.rs) 都校验结构。保留 1–6 的历史 DDL 与逐版比对，追加独立迁移。空库与升级库生成同一份 `sqlite_schema`。复核应用 ID、主体、外键、完整性、本机投递限制和权限行 |
| 个人账本 | [ledger.rs](../../crates/agent-daemon/src/personal/ledger.rs) 有两处独立版本判断。`version()` 识别 CTPA 4/5 与 CTSK 6，项目许可结算又以 `version(tx)? == 6` 调用 `calls::close`。只放宽前者会漏结算 API 轮次与用量。两处都要按已验证的库类型和版本处理，未知版本拒绝 |
| 历史导入 | 走完 `profile.prepare`、[统一账本绑定](../../crates/agent-daemon/src/personal/store/unified.rs)和 `Binding::migrate`。旧 CTPA 保持只读。检查导入期间临时撤下再恢复的准入触发器，验证不绕过新门禁、不增加可派发任务、不重复建流 |
| 构建与身份 | [daemon 构建信息](../../crates/agent-daemon/src/main.rs)、[桌面配对](../../apps/desktop/verify-build.mjs)和[拒配测试](../../apps/desktop/test/verify-build.mjs)同步升级。[主进程绑定](../../apps/desktop/electron/projectTasks.ts)涉及物理文件身份，原位迁移并验证项目、账本与私人标记仍指向正确实例，禁止靠换文件或忽略绑定完成升级 |

**分阶段执行**

1. 在非生效位置用隔离样本验证升级、失败注入和恢复。正式迁移前阻止新认领和新连接，等待在途调用结算，核对后台许可、未明效果及所有旧写入方。独占资料锁只能约束其他 daemon，还要排空本进程的工作线程、个人账本和其他数据库连接。无法证明已隔离时保留原版本。
2. 在停止写入后制备包含已提交 WAL 内容的一致性副本，在非交付目录用独立进程回读并演练恢复。验证恢复后的身份绑定和访问范围。任一检查不通过则停止。不得只拷贝正在使用的主库文件。
3. 在同一写事务重新核对 CTSK 6，安装 C1b 结构、初始化项目头，验证结构和业务计数后设置版本并提交。失败回滚并复核原结构。独立进程重开验证结构、回执、旧端拒入、权限与快照。CTSK 8 的启用与派发冻结另验。
4. **提交后的回退。** 保持派发关闭，用识别当前库版本的兼容端只读核对或结算原票据。仅在能证明没有后续变更和外部效果、且恢复演练通过时，才可恢复升级前一致副本并重新核对身份与流实例。已有新决定或效果时保留新版事实，修复后前向恢复。禁止直接降版本号、删掉关闭记录或用旧副本覆盖新回执。

## 4　桌面私有管道事件帧

### 4.1　协商和交接

[desktop.rs](../../crates/agent-daemon/src/desktop.rs) 目前按行收发 `{lane,id,payload}`，`tasks` 与 `studio` 的回复必须匹配请求，`personal` 有单独租约。保留启动握手、Windows 证明、原有上限和请求关联规则。新增 `events` 只允许 daemon 向主进程发送，客户端不得向此通道写入。

1. [task_space_v1](../../crates/agent-daemon/src/local_tasks.rs) 在桌面通道声明 `agent_console_events_v1`。主进程要同时识别原读能力。旧客户端未显式订阅时，服务端绝不主动推送。新客户端遇到旧端维持 C1a。事件能力不授予控制权。
2. 已协商的主进程在 `tasks` 请求 `console.snapshot` 时可加 `watch:true`。除原响应外，取得 `{anchor, stream, epoch, head}` 和最近失效期限。`anchor` 为 daemon 签发的短时不透明引用，绑定连接、主体、项目、流实例、授权范围、读水位和失效条件。先安装快照，再以原锚点和水位发起 `console.subscribe`。daemon 重新核权，检查回放窗口，把该订阅置于待确认状态。
3. 订阅成功响应必须先写完并刷新，再从持久序列读取严格大于 H 的记录，补到最新后持续追赶。主进程在路由确认帧时**同步登记**订阅，再完成请求 Promise，防止同一批字节中的首个事件早于订阅登记。失败、超时或视图已销毁时不安装订阅，迟到成功响应只触发释放。
4. 订阅只传变化提示。发送每帧和应用响应前分别复核授权与代次。每条需处理或终态变化保留顺序和类别，必须按权限核对原始事实。增量读取可先暂存结果，等对应连续通知全部处理后再推进游标。若历史状态无法重建，明确显示已重新同步，打开原记录核对，禁止用当前阶段推算中间结果。

### 4.2　C1b 报文

以下示例按顺序展示订阅、确认、变化、心跳和失效。每行一个 UTF-8 JSON 对象，以 LF 结束。示例标识仅用于说明帧间对应关系。

```jsonl
{"lane":"tasks","id":"7703b0ea-86ae-4bed-b892-802d34907ca1","payload":{"op":"console.subscribe","anchor":"373de98b-188a-47c3-9d74-83ac4597db0c","after":"42"}}
{"lane":"tasks","id":"7703b0ea-86ae-4bed-b892-802d34907ca1","payload":{"ok":{"v":1,"subscription":"932ea429-a43e-43c7-84e3-6c1018546580","epoch":"4","stream":"ec11af73219c4e759ff491f58077c15e","after":"42"}}}
{"lane":"events","id":"932ea429-a43e-43c7-84e3-6c1018546580","payload":{"v":1,"kind":"changed","epoch":"4","stream":"ec11af73219c4e759ff491f58077c15e","seq":"43","class":"attention"}}
{"lane":"events","id":"932ea429-a43e-43c7-84e3-6c1018546580","payload":{"v":1,"kind":"heartbeat","epoch":"4","stream":"ec11af73219c4e759ff491f58077c15e"}}
{"lane":"events","id":"932ea429-a43e-43c7-84e3-6c1018546580","payload":{"v":1,"kind":"reset","epoch":"4","stream":"ec11af73219c4e759ff491f58077c15e"}}
```

- `tasks.id` 是一次 RPC 的请求 ID，`events.id` 是本连接的订阅 ID，两者独立且不复用。`stream` 为 32 位小写十六进制项目流实例标识，`epoch` 是快照时的授权代次。连接代次另由两端本地绑定。水位与代次按非负十进制字符串传输，除零外无前导零，限制在 SQLite 有符号 64 位正数上界以内，`seq` 从 1 开始，主进程按整数比较。
- 仅 `changed` 有 `seq` 和 `class`。类别限定为 `progress / attention / terminal`。`heartbeat` 仅说明订阅传输仍在工作，不能推进游标或证明任务存活。`reset` 结束旧订阅并废弃该域，适用于越窗、失权、期限、活动许可变化和积压溢出。按旧绑定发出通用失效信号，不携带新权限或隐藏对象信息。
- 主进程在普通请求表之前分流事件，逐种校验字段、版本、方向、长度及订阅归属。已关闭订阅的迟到合法帧丢弃。错代或缺口丢弃旧视图并重读。协议畸形、未协商推送、伪造关联或超长帧按协议错误关闭，禁止把未知帧当作 RPC 响应。`apps/desktop/electron/daemon.ts` 的标准输出与交接管道统一用有界 `Buffer` 拆行器替换 `readline.createInterface`，事件单帧上限 1 KiB，按字节在累积整行之前限长，保留其他通道既有负载限制。
- `console.unsubscribe` 经 `tasks` 发送 `{op, subscription}`，按原请求 ID 回复，重复释放安全。断线时服务端释放全连接订阅。事件中禁止任务键、原文、路径、金额、令牌、快照引用及计数。[主进程读模型](../../apps/desktop/electron/agentConsole.ts)按窗口隔离页面、引用和请求代次，同一权限范围内复用订阅，最后一个消费者离开后释放。渲染层只接收本窗口的刷新或清除信号及核权后的读模型。

### 4.3　阻塞与后台重连

- **输入。** 原 `ordinary` 线程串行处理 `tasks` 与 `studio`。Alpha.3a 为两个通道各设容量 32 的独立队列，保留各自受理顺序，满时按请求 ID 返回 `ERR_SERVICE_BUSY`，避免堵住后续 `personal` 输入。对跨通道依赖使用显式完成确认。原任务许可与服务锁仍归同一实例，禁止复制任务服务绕过锁。
- **输出。** `workers.rs`、`ledger.rs` 和任务服务共享进程内唤醒器，提交后通知。事件读者使用独立只读 WAL 连接，不获取 `Tasks.inner`，释放读事务和订阅锁后才接触 `Output`，按持久水位追赶，定期复核以覆盖漏唤醒。持锁或持有 SQLite 事务时不等待管道。用单一写出方保持完整行，优先回复和个人租约，保证事件不被饿死。积压超过上限时停止该订阅并发送一次 `reset`，不能静默跳号。若输出本身停止，主进程按心跳超时清除视图并禁用命令。单次读超时沿用现有局部失败语义。
- **重连。** 只有原先已授权后台运行的 Windows 驻留进程能走[既有交接](../../crates/agent-daemon/src/desktop/handoff.rs)。`desktop-resident` 在接受下一次交接前撤销旧订阅和锚点、停止并回收事件读者，旧输出不得改投新连接。主进程沿用私有证明和原主体 `create:false` 绑定，重新协商能力、核对当前执行者与已结算结果，先快照再订阅。旧连接和旧窗口的引用一律作废。任务已结束时按现有记录展示，不能因打开控制台、重连或重新聚焦而派发、续办、自动批准或重放写请求。

## 5　实施顺序与放行证据

以下是完整验收要求。沿用[验收表](acceptance.md)编号，已测范围与未测项分列于 [Alpha.3a 实施记录](alpha.3a.md) 和 [Alpha.3b 实施记录](alpha.3b.md)。后两行包括正式迁移和 Alpha.3b 放行条件。

| 顺序 | 对应验收项 | 放行前必须看到的结果 |
| --- | --- | --- |
| 1　隔离库验证水位 | C1-01、02、04、06、07、08、09 | 新建、历史升级、事务回滚、并发提交、来源失效、审批自然到期、活动许可退出与可见性变更逐项对照全量快照。未覆盖来源退回 C1a。无隐藏计数或新增业务副作用 |
| 2　只读订阅与重连 | C1-03、05、07、RUN-06 | 在快照与订阅间提交、确认和首事件同批到达、重复、缺口、裁剪、错代、撤权、睡眠唤醒、慢消费者、A → B → A、旧端双向兼容及真实 Windows 后台交接均通过。异常只重建读取。按任务键读取的详情与旧全扫结果一致 |
| 3　迁库与回退演练 | C2-05、07 | 覆盖空库、历史版本至 6、CTPA 4/5 导入、旧连接驻留、错误主体、结构变化、磁盘失败及提交前后崩溃。旧端不能再写。回退保持关闭，原票据与项目 API 用量结算一次。正式迁库前完成独立恢复演练 |
| 4　逐条开放受控执行 | C2-01 至 07 的相关边界 | 用事务屏障固定暂停先提交、认领先提交、结算与停止竞争。双窗口同键只生效一次，异参、旧代次、批准到期、上游撤回、失联与未知效果均有拒绝证据。四槽暂停仍能收尾。多步计划反复暂停、继续后须能完成、验收、撤回并重启核对。未覆盖的执行类型隐藏新动作。既有审批、PTC 回调和整组验收只做兼容回归 |

**性能对照。** 按[契约 §6](agent-console-contract.md#6-放行前的工程验证)使用 1,000 条可见历史、每页 50 条、2 个活动根任务和 1 个主窗口验收 Alpha.3a。3 个真实窗口的扩展压测另列。热态首屏 P95 目标 ≤ 300 ms，从需处理事件提交到主窗口可见的 P95 目标 ≤ 1 s。分别测空闲、并发写入、长时间 Studio 操作、队列饱和及后台重连。分列管道往返、渲染、详情查询、重新收敛时间、内存和唤醒。开关视图 50 次后订阅回到基线，空闲 10 分钟新增模型请求与业务工具派发均为零。单连接模拟消费者不能代替三窗口实测。

**基线复核。** 在仓库根目录可复跑本轮 Rust 定向集。第 1 节其余试验使用临时任务库、独立 SQLite 连接与内存管道。真实迁库、候选帧的端到端通信和上述负载尚未执行。

```sh
cargo test --offline --locked --release --workspace --no-fail-fast -- "desktop::handoff" "orchestration::tests" "store::transition::tests" "console_tests::" "conversation_tests::" "exclusive_profile_and_owner_binding" "pipelined_lanes_correlate" "crash_mid_request" "crash_does_not_resume" "worker" "live_owner_pause_resume" "lifecycle_racing_keys" "lifecycle_versioned_rework" "lifecycle_root_budget" "decisions_use_only_counts" "failed_publish_keeps_consumed_plan" "plan_inputs_change_before_confirmation_only" "store::outcomes::tests"
```
