# Phase 1 本地存储与事务契约

[架构 v2.1](../architecture-v2.md) §7 规定持久化边界。[schema.sql](schema.sql) 是版本 1 的空库初始化 DDL，包含 15 张 STRICT 普通表、2 张 FTS5 虚表及约束。表结构与状态枚举以 DDL 为准。本文规定调用方必须完成的验证、事务边界与恢复操作。

## 1. 连接与编码

仅已取得数据根排他锁的 daemon 可以开库。用包含 JSON 函数及 FTS5 的 bundled SQLite，验证基线为 SQLite 3.49.1。空库初始化前确认 `user_version=0` 且无业务表。已有同版本库只读检查版本、结构及约束，不重跑建表脚本。未知结构或更高版本停止写入。迁移出错时回滚，禁止删除旧库重建。

- 逐连接在事务外启用并回读 `foreign_keys=ON`、`recursive_triggers=ON`。文件库验证 `journal_mode=wal`，写连接验证 `synchronous=FULL`。成功迁移后检查 `user_version=1`、`foreign_key_check` 无行及 `integrity_check` 返回 `ok`。
- 所有 ID 都是非空不透明 TEXT。`owner_id` 同时隔离租户和用户，所有读写先限定 owner 与 space。毫秒时间使用 UTC INTEGER，跨端整数必须能被 JavaScript 精确表示。摘要为 64 位小写 SHA-256 十六进制。
- `scope_json` 保存完整的 `DataScope`，`privacy_mode` 是其可索引副本。按 [执行契约](execution.md) 验证 DTO、来源版本、可见范围、端点和凭据。DDL 只检查基本形状与部分一致性。空对象测试占位或缺失来源不能产生运行时权限。`grant_json` 和 `permission_ceiling_json` 为空时无可用能力。
- 统一使用参数化语句，禁止 `INSERT OR REPLACE` 覆盖原对象。写事务用 `BEGIN IMMEDIATE`，每个要求单行命中的条件写都检查直接受影响行数。约束错误或行数不符必须显式回滚整个工作单元。I/O、模型推理、人工等待和耗时验证均在事务外进行。只在成功提交后唤醒消费者。
- 偏好、证据、账本与历史记录禁止原地改写已提交内容。工作单元内先复核预期修订与绑定值，再写新状态、必要的 `audit_logs` 和 `event_outbox`。本地审计只追加，凭据和敏感正文使用受限引用或不记录。

## 2. 任务、验收和证据

`sessions` 绑定空间和会话权限上限。`messages.body_json` 保存输入或输出，`plan_json` 保存完整有序调用数组。`context_compactions` 绑定原消息序号区间和上下文摘要，`session_summaries` 保存可失效的摘要。读缓存时再校验来源。撤销、权限或隐私变化后标记相关行的 `invalidated_at_ms` 并停止复用旧缓存。

新任务使用 `(owner_id,space_id,task_id)`。根行的 `root_space_id,root_task_id` 指向自身，父列均为空。子行携带真实父空间和父任务 ID，继承该父记录的根身份。先插父再插子，只有同账户受权派单可跨空间。父子关系不授予原文访问。入口提交校验 `submit_hash`。重用任务身份时摘要、请求范围及来源必须一致。

[任务契约](task.md) 中的 `TaskAcceptance` 和 `OutcomeEvaluation` 分别对应 `acceptance_json` 与 `evaluation_json`。`ExecutionEvidence` 按提交顺序追加到 `evidence_json` 数组。保存证据时固定对象字段顺序，已有元素保留原始 JSON 值。按 `evidence_id` 排重，禁止拿新内容覆盖旧 ID。DDL 检查数组前缀、修订与外层字段是否一致。Kernel 还需验证每条条件、原始清单、证据归属、内容摘要和验证结果。

执行未到终态时，验收只能为 `pending`。执行取消与验收 `cancelled` 必须同时写入。`completed` 和 `failed` 可等待验证或进入 `partial / rejected / inconclusive`。DDL 只有在执行为 `completed` 且证据、检查数组均非空时才允许 `accepted`。Kernel 仍须逐条比对冻结的必需条件，核实每项均有唯一有效的通过结果。执行失败且没有明确失败项时按任务契约写 `inconclusive`。

| 工作单元 | 必须原子提交的状态 |
|---|---|
| 创建或变更验收 | 写入目标及条件并保存本地 `task.acceptance` 审计快照。变更前停派并结算在途，确认未结案且无待核对动作。条件修订加一，旧证据保留，已发批准失效，当前结论重置为 `pending`、`evaluation_json=NULL`。评价修订保持不变。 |
| 追加或撤回证据 | 校验任务、验收与权限修订，追加证据或失效事件。旧结论失效时重置为待评估或在同事务提交新结论。登记本地验证待办和 UI 通知。 |
| 评价 | 读取快照后在事务外验证。提交时按下方条件写入，并将完整评价快照或不可变引用追加至 `task.evaluation` 本地审计。登记 UI 和允许产生的学习事件。 |
| 人类裁决 | 可信挑战只在内存保留。用 `review_id` 作为 `feedback_events.event_id`，类型为 `task.review`，载荷绑定任务、条件、验收版本、交付版本、证据摘要、主体和决定。回执、证据、评价和待投项同事务。相同请求重复提交只读回执，异参拒绝。 |

评价写入示例为事务片段。需在同一工作单元比较证据摘要、来源权限与职责边界。`revision` 是任务并发版本，业务更新一律递增。

```sql
UPDATE tasks
   SET evaluation_json=:evaluation, evaluation_revision=evaluation_revision+1,
       outcome=:outcome, revision=revision+1
 WHERE owner_id=:owner AND space_id=:space AND task_id=:task
   AND revision=:expected_task AND acceptance_revision=:expected_acceptance
   AND evaluation_revision=:expected_evaluation AND state=:observed_state;
```

## 3. 调用、审批与交付

`tool_journal` 根记录与调用计划同事务创建。`request_json` 存已校验的 `arguments` 对象，`target_refs_json` 存排序去重的资源版本数组。二者与独立的 `tool_name,tool_version` 一起按 [执行契约](execution.md) 计算 `request_hash`。`step` 从 1 起。根调用保留模型的 `tool_call_id`，子调用该列为空，以父执行 ID 和从 1 开始的顺序号去重。子行只能在同任务、同会话、同一步的 `run_code` 父行处于 `dispatched` 时创建。

1. 首次认领只写 `planned`。开始执行前按状态、操作摘要、当前策略修订和上下文做条件更新。PTC 每个子动作单独记账和结算。
2. 待批时先把动作置 `pending_approval`，再插入 `approvals`。子动作待批时同时把父行置 `suspended`，任务置 `waiting_approval`。每个执行 ID 只能绑定一次审批。`challenge_hash` 固定为 `SHA-256(JCS({owner_id,space_id,approval_id,actor_id,execution_id,request_hash,policy_revision,expires_at_ms}))`。连接级一次性挑战只存在内存，不修改绑定摘要。
3. 确认前校验主体与挑战，使用 `state='pending'`、绑定摘要和期限条件更新为 `approved`，写入 `decided_at_ms`。拒绝、失效或过期需同步关闭关联动作。重启后旧挑战失效，已提交的有效决定保留。
4. 续办按下方顺序执行。重新检查有效权限、文件对象、工具版本、原请求及策略。每条语句须命中一行，任何一步失败均回滚。补齐任务状态、审计与待投记录并提交后，只有提交成功者可派发该次动作。

```sql
UPDATE approvals
   SET state='consumed', consumed_at_ms=:now
 WHERE owner_id=:owner AND space_id=:space AND approval_id=:approval
   AND execution_id=:execution AND actor_id=:actor AND request_hash=:hash
   AND policy_revision=:policy AND state='approved' AND expires_at_ms>:now;

UPDATE tool_journal
   SET state='dispatched'
 WHERE owner_id=:owner AND space_id=:space AND execution_id=:execution
   AND request_hash=:hash AND policy_revision=:policy AND state='pending_approval';
```

结果用 `result_json` 或 `result_ref` 二选一并保存 `result_hash`。未知副作用置 `needs_review`，核对后绑定 `review_json` 才能结算。禁止从终态恢复为可派发状态。`deliverables` 以任务和不可变版本记录产物。先认领准备意图，再写入校验过的内容，最后提交 `ready` 与授权投影。可见内容按引用和摘要验证，损坏时置 `invalidated`。未准备完成的产物不计入验收。

## 4. 经验与技能

- `feedback_events` 及 `evidence_candidates` 保存不可变事件和归因依据。`target_ref` 定位具体对象版本与步骤，`independence_key` 绑定独立根任务或采用对象版本。相同对象版本的同类证据不得重复计数。重评、撤回和纠正追加新事件，重建有效贡献。跨线在各自授权范围内保留局部记录。
- `memories` 的内容按条目和版本追加。先按预期 `spaces.profile_revision` 加一，在同一事务清除受影响旧头的 `is_head` 并追加新头。回滚按目标画像修订取每个条目的最后版本，恢复时生成新版本并保留撤销抑制。撤销或抑制保留槽位、规范值摘要及来源，自动任务不能解除。回滚不影响技能。
- `skills` 按 `slug,version` 发布。冻结完整包摘要与预期旧活动版本。`skill.publish` 的 `request_json` 必含 `slug,version,package_hash,previous_active_version`，首次发布最后一项为 JSON null。批准后引用对应审批。消费批准和动作认领时同步置 `publishing`，冻结 `publish_id,archive_ref`。事务外核验归档。再次比较旧活动头和发布意图，在同一事务先归档旧头，再激活新头、结算动作并提交事件。重启先按意图和归档核对，禁止从工作副本直接激活。
- `quality_state` 与版本激活分开。按 [经验治理](learning.md) 比对目标版本、授权、最新评价及 `quality_revision` 后更新质量投影，增加质量修订并记录审计。只有验证使用可推进 `last_used_at_ms`。不因隔离自动更换活动技能。
- Rust 侧对输入和检索词使用同一 CJK 2+1-gram 规范化器，产出空格分隔的 `search_tokens`。触发器按 `row_id` 维护 FTS。查询时连接权威表，过滤工作线、当前头、状态及权限，之后才返回片段或计数。无法验证索引时先阻断检索，再依据同一规则清空重建投影。

## 5. 出站投递与 SSE

每个目的地独立保存 `event_outbox` 行，以 `(owner_id,space_id,event_id,destination,audience)` 标识。载荷按目的地重新构建。平台审计只使用 [白名单事件](gateway.md)，不透传本地信封。

| 目的地 | 应用及回收 |
|---|---|
| `local` | 本地消费者在同一事务写入业务结果并将投递置 `acked`，记录 `acknowledged_at_ms`。重复投递只读已提交结果，未完成扫描可重新唤醒。 |
| `platform_audit` | 发送前按最新来源和权限复核。敏感内容不入队。变更工作线驻留时触发器取消本线待发审计，单条记忆和跨线来源变更还须由写入方按来源撤销相关项。只按本行稳定 ID 和目的地确认。 |
| `sse` | 每个工作线一条受权流。事务内插入 `seq=head_seq+1`，成功后触发器推进 `spaces.head_seq`。客户端水位不删除事件。仅通过推进 `spaces.trimmed_through` 原子裁去连续前缀。 |

以下为追加 UI 投影的写入片段。发生重复事件时先按稳定投递身份检查原结果。禁止为了重投而分配新序号。

```sql
INSERT INTO event_outbox
    (owner_id,space_id,event_id,destination,audience,event_type,payload_json,
     seq,privacy_mode,scope_json)
SELECT owner_id,space_id,:event,'sse',:audience,:kind,:projection,
       head_seq+1,:mode,:scope
  FROM spaces WHERE owner_id=:owner AND space_id=:space AND policy_revision=:policy;
```

检查游标与授权代次后按 `seq > cursor` 顺序读取。游标越窗或权限变化时，同一读事务读取授权快照和 `head_seq`，提交读事务后再补读后续记录。不可通过其他目的地的确认状态推断 SSE 已消费。超限重试进入 `blocked`，禁止因空间不足丢弃待处理记录。

## 6. 同步预留与验证

Phase 1 仅预留工作线、消息、摘要和偏好条目的同步基线。既有稳定 ID 对应 `entity_id`，`deleted_at_ms` 为删除墓碑。业务内容修改更新 `revision,base_revision,operation_id,origin_device_id`，以稳定操作 ID 区分并发分支。记忆的 `base_revision` 指向本地适用的前序行。回放水位、质量状态或画像修订独立于内容修订。Phase 3 接入时再设计远端操作到本地版本的映射、冲突分支与分账户游标，禁止以当前时间直接覆盖不同设备的同号修订。

在本文目录运行 `python -B check_storage.py`。脚本仅使用 SQLite 内存库，覆盖建表、父子调用、重复与迟到回调、消费回滚、到期及策略失效、发布冻结、FTS、审计确认、SSE 裁窗、外键与完整性。此验证不涵盖文件 WAL、断电、进程强杀、真实文件句柄、平台投递或端到端权限。
