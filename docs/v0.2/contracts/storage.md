# 本地存储与事务

> **[V0.2.0 适用范围](../README.md)**　当前任务库为 CTSK 8。CTSK 6、7 用于升级和兼容验证。离线基表不代表桌面任务库的完整结构。

[架构 v2.2](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.2.md) 与[身份契约](identity.md)规定工作区和持久化的目标边界。[schema.sql](../../../crates/agent-storage/migrations/001-base.sql) 是离线基线版本 1 的空库初始化 DDL，包含 15 张 STRICT 普通表、2 张 FTS5 虚表及约束。身份索引独立于业务库。本文规定调用方必须完成的验证、事务边界与恢复操作。

v2.3 的 [002-review.sql](../../../crates/agent-storage/migrations/002-review.sql) 在版本 1 上增加 `tasks.review_json` 与仅根任务持有的 `tasks.budget_json`，保留原有 15+2 表。旧任务两列均为 NULL。新建离线库按版本 1、2 顺序建库。已存在的版本 1 库须先核对归属和结构，再在 `BEGIN IMMEDIATE` 事务内迁移，失败时回滚。详见[运行时存储边界](review-runtime.md)。

**V0.1 Beta 桌面版存储**　下文的离线基线版本、目标工作区路径与桌面库版本分开解释。

- [`project-tasks/tasks.sqlite3`](../../../crates/agent-storage/src/local_tasks/store.rs) 是唯一权威任务库。CTSK 4 → 5 合入 `personal_text`、`personal_inference`、来源绑定和会话授权。5 → 6 增加记忆索引、技能选择与 `api_rounds`，仅允许合格 API 任务预留多轮请求。升级在同一事务比对标准结构并检查外键。唯一 `personal_home` 只定位默认项目与会话。
- [个人旧库迁移](../../../crates/agent-storage/src/local_tasks/store/cloud.rs)只读打开 CTPA `agent_local.db`。先核对身份和物理文件，再按快照导入，保留旧标识及未决结算，禁止从旧记录发起新请求。导入与 `model_origin` 回执同事务提交。受保护绑定中断时先核对回执，不重复导入。
- [内容库](../../../crates/agent-storage/src/studio/content.rs)从只读 `studio.sqlite3` 校验复制到 `content/content.sqlite3`。画布、资料、知识笔记与旧记录留在内容库。`board_spaces` 和 `asset_spaces` 分别保存画布与资料的项目归属，历史未标注对象归默认个人项目。个人通用知识的引用范围与原件归属分别校验。历史任务仅供查阅与未决结算，不创建第二套新任务。

## 1. 连接与编码

### 1.1 先验证身份，再开放工作区

目标工作区布局中，由 OS 用户保护的 `<app_data>/profiles.index` 记录已验证的工作区身份、`mode` 和模型配置。个人工作区和每个企业工作区各有稳定、不透明的 `owner_id`，对应独立的 `<app_data>/profiles/<owner_id>/agent_local.db`。不得从服务商、订阅账号、API Key、端点、工作线名称或数据库首行推导归属。切换模型授权或计费来源不迁移工作区数据。

1. 按身份契约验证绑定和可用状态，核对规范化数据根及数据库真实文件身份，拒绝路径别名把两个身份指向同一份数据。未绑定报 `ERR_PROFILE_UNBOUND`，归属或范围不一致报 `ERR_SCOPE_INVALID`，企业身份锁定报 `ERR_AUTH_REQUIRED`。失败时不开放业务连接、不恢复后台任务。
2. 每个 owner 独占数据根、数据库及其 WAL、索引、交付物、技能、缓存和连接池。同一时刻只开放一个工作区。切换时停止旧任务新派发和异步投递，记录在途状态，失效旧会话授权，关闭连接和订阅，释放凭据句柄。旧队列留在原库。禁止给原连接换绑身份、复制旧待投项、共享 FTS、跨库 `ATTACH` 或凭相同 `space_id` 复用状态。
3. v2.1 旧库缺受保护身份绑定时保持隔离。只允许离线核验，禁止猜测个人或企业模式、批量改写 `owner_id`、重放或发送积压事件。经用户确认绑定、验证原身份与文件归属并复核各表和来源后才能恢复。归属混杂、无法确认的引用及个人库中的历史平台投递记录均阻断直接启用，需单独核对。DDL 版本相同也不能跳过此步骤。

### 1.2 逐连接守卫

仅已取得数据根排他锁的 daemon 可以开库。用包含 JSON 函数及 FTS5 的 bundled SQLite，验证基线为 SQLite 3.49.1。空库初始化前确认 `user_version=0` 且无业务表。已有同版本库只读检查版本、结构及约束，不重跑建表脚本。未知结构或更高版本停止写入。迁移出错时回滚，禁止删除旧库重建。

- 逐连接在事务外启用并回读 `foreign_keys=ON`、`recursive_triggers=ON`。文件库验证 `journal_mode=wal`，写连接验证 `synchronous=FULL`。离线基线成功初始化后检查 `user_version=1`，完成审查循环迁移后检查 `user_version=2`、`foreign_key_check` 无行及 `integrity_check` 返回 `ok`。
- 每个连接从可信绑定获取不可变的 owner 和模式，核对已有行及 `scope_json.owner_id`。在恢复、查询和业务写入前安装连接级守卫，禁止附加其他数据库。连接初始化或校验失败立即丢弃。只允许可信存储层持有原始连接，禁止模型、插件或界面提交任意 SQL。
- [可执行参考](check_storage.py) 的 `bind_connection` 用私有零参数函数保存绑定值，在 `main` 的 15 张普通表上为 INSERT、UPDATE、DELETE 各装一个 TEMP 触发器。校验新旧行 owner、来源 owner，拒绝原地移动工作线归属，并且只允许 `enterprise` 写入 `platform_audit`。这些触发器不持久化，关闭后再次打开须重新安装。实现可采用等价的强制存储接口。
- **边界**。持久 DDL 约束复合外键、驻留列、工作线状态和投递唯一性。TEMP 守卫防止连接写错身份，不能过滤 SELECT 或验证 OS 登录、真实文件身份、服务端点和权限。所有读取先限定当前 owner 与授权 space，FTS 必须回查权威行，派发前由应用复核身份、全部来源及目标。切换或锁定后旧连接的绑定值不构成继续使用权。
- 所有 ID 都是非空不透明 TEXT。毫秒时间使用 UTC INTEGER，跨端整数必须能被 JavaScript 精确表示。摘要为 64 位小写 SHA-256 十六进制。
- `scope_json` 保存完整的 `DataScope`，`privacy_mode` 是其可索引副本。按 [执行契约](execution.md) 验证 DTO、来源版本、可见范围、端点和凭据。DDL 只检查基本形状与部分一致性。空对象测试占位或缺失来源不能产生运行时权限。`grant_json` 和 `permission_ceiling_json` 为空时无可用能力。
- 统一使用参数化语句，禁止 `INSERT OR REPLACE` 覆盖原对象。写事务用 `BEGIN IMMEDIATE`，每个要求单行命中的条件写都检查直接受影响行数。约束错误或行数不符必须显式回滚整个工作单元。I/O、模型推理、人工等待和耗时验证均在事务外进行。只在成功提交后唤醒消费者。
- 偏好、证据、账本与历史记录禁止原地改写已提交内容。工作单元内先复核预期修订与绑定值，再写新状态、必要的 `audit_logs` 和 `event_outbox`。本地审计只追加，凭据和敏感正文使用受限引用或不记录。

### 1.3 模型授权和凭据槽

[身份契约 §2.1](identity.md) 列出允许的组合，[服务商授权契约](provider-auth.md) 规定接入条件。索引在同一 owner 下分别维护端点、用途授权和凭据槽元数据。一个端点可对应多条不同的授权，选用其中一条不能覆盖另一条。

| 位置 | 保存内容与限制 |
|---|---|
| 受保护索引中的端点与授权 | 按 `owner_id`、`backend`、`endpoint_id`、`provider`、`auth_method`、`billing_source`、模型、用途和完整来源范围核对。服务商、认证方式、计费来源独立记录，禁止从域名、模型别名或“有订阅”推断。授权还须匹配当前配置修订。 |
| 索引中的 `plan_binding` | 仅个人区保存经核验的套餐渠道注册、账号绑定、授权范围及额度信号。登录完成不授予模型调用权，套餐额度也不能折算成 API 项目额度。 |
| 索引中的 `vault_slots` | 仅存不可用于认证的内部槽引用及绑定元数据。按工作区、用途、精确接收方、所选授权及账号或项目隔离。个人订阅、同厂商项目 Key、企业推理及企业审计分别取槽。本机计算无远程槽。 |
| 当前 owner 的受保护凭据区 | 只由对应认证适配器读写受保护的持久凭据和内部 `credential_generation`。原始输入、临时挑战和一次性许可不写入业务数据库。 |

同一账号、客户端注册、有效授权范围及路由均未改变的 OAuth 短期续期只在凭据区原子轮换，递增 `credential_generation` 并撤销旧发送许可。此时 `config_revision` 不变，发送前仍需申请新许可。更换注册或账号、断开或撤销授权、变更权限范围、认证方式或计费来源、增删或替换 Key 均要条件更新索引并递增 `config_revision`。切回原组合也不能复用旧修订。

凭据区以外禁止落盘 OAuth 授权码、访问或刷新令牌、验证器、Key 原文、认证头、可兑换凭证的链接及一次性发送许可。业务库还禁止保存槽引用、凭据指纹和 `credential_generation`。写入前按白名单构建可持久化字段，覆盖嵌套工具参数、结果、错误、缓存和审计。发现认证材料时拒绝该载荷，仅记录受限错误。不得把密钥写入 SQLite 后再删除或脱敏。

## 2. 任务、验收和证据

`sessions` 绑定空间和会话权限上限。`messages.body_json` 保存输入或输出，`plan_json` 保存完整有序调用数组。`context_compactions` 绑定原消息序号区间和上下文摘要，`session_summaries` 保存可失效的摘要。读缓存时再校验来源。撤销、权限或隐私变化后标记相关行的 `invalidated_at_ms` 并停止复用旧缓存。

**V0.1 Beta 多会话与交付演进。** [统一任务契约](task-space.md) 在现有 Space 和 TaskKey 上增加逻辑关联。以下迁移不改变 Phase 1 离线基线 DDL。

- [早期项目库](../../../crates/agent-storage/src/local_tasks/store/tasks.sql) 的 `local_session` 曾限制每项目一个会话。[多会话迁移](../../../crates/agent-storage/src/local_tasks/store/sessions.sql) 已解除该限制。迁移须验证首会话绑定，分别提供每项目一行的项目查询与按会话键分页的会话查询。不得仅移除索引而保留会复制项目行的连接。只读旧库或未迁移库保持原约束，不能把首会话兼作所有新会话的身份。
- 新任务列表直接从已授权任务集起查。交付、消息、验收和画布关联独立查询或按任务键聚合。旧 `local_entries` 只读已完成且满足首版消息和成果约束的记录，不能据其判断新任务是否存在。无成果任务、受阻任务和新版本不得漏计。
- 保存消息版本与触发关系、暂停代次、任务尝试、步骤回执及成果版本来源。复用 `deliverables` 不可变版本语义，按任务修订核验引用，保留内容驻留。核心事务写入交付和可选回填待办，布局及插入回执由视图库在独立事务中提交。
- 迁移前对旧项目库、Studio、个人模型库和离线审查库分别核验类型、主体、版本及结构。按[迁移边界](workspace-contracts.md#61-核心记录与-studio)在可恢复副本验证。跨库只按唯一映射交接，保留原始事件和未决动作。已有新写入时禁止用旧快照覆盖。

新任务使用 `(owner_id,space_id,task_id)`。根行的 `root_space_id,root_task_id` 指向自身，父列均为空。子行携带真实父工作线和父任务 ID，继承该父记录的根身份。先插父再插子，仅同一 owner 内已授权的派单可跨工作线。父子关系不授予原文访问。入口提交校验 `submit_hash`。重用任务身份时摘要、请求范围及来源必须一致。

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

### 3.1 请求、计划和账本的关联

模型参与时，daemon 冻结 `RouteBinding {mode, owner_id, session_epoch, config_revision, backend, endpoint_id, provider, auth_method, billing_source}`。九个字段同级，`endpoint_id` 只标识目标配置。实际授权、凭据和一次性许可不随绑定保存。手工发起且无需模型的本地动作独立校验执行上下文，不填虚构的模型路由。

| 写入时机 | 持久化内容 |
|---|---|
| 每次模型尝试发送前 | 在 `audit_logs` 追加本地 `model.attempt`，绑定 owner、空间、任务及来源。`payload_json` 只含 `request_id, attempt_id, purpose, model_alias, route`。重试沿用同一请求与绑定，另起尝试 ID。记录发送意图不能证明请求已送达或已扣费。 |
| 完整模型结果校验通过 | 同事务写入 `messages.plan_json` 有序调用数组、各根动作 `tool_journal` 与本地 `tool.route` 记录。后者在 `audit_logs.execution_id` 指向本动作，`payload_json` 只含 `attempt_audit_id, plan_message_id, request_hash`。每次创建 PTC 子行时沿用父计划及尝试引用，绑定子动作自身的请求摘要。 |
| 恢复、审批或派发 | 在同一 owner、空间和任务下按 `execution_id` 取得唯一 `tool.route`，回查对应尝试、消息及账本，核对原始调用、顺序和摘要。记录缺失、重复冲突、旧数据少字段或跨范围均不得自动续跑。仅能通过可信本地命令来源证明某动作无需模型，不能凭缺少绑定推定。 |

上述记录沿用现有业务表及 JSON 字段。由应用层为两种审计各分配稳定的专用 `audit_id`，分别按尝试 ID 和执行 ID 去重。审计只追加，计划保留原始来源，禁止把当前端点配置回填到历史记录。路由审计留在本机，不进入提示词、企业投影、SSE 内容或对外诊断。

### 3.2 同目标换授权后的恢复

在身份与配置切换共用的临界区，应用层复核实例、当前授权、实际用途和来源，并逐字段比较冻结的路由与当前可信解析结果。首发、重试、接收迟到响应、保存计划、恢复、审批消费、工具派发和结果提交均执行此检查。SQLite 的主外键和条件更新无法独立证明受保护索引仍有效。索引与 SQLite 之间不依赖跨文件原子写，发生中断时以已提交的配置修订重新核验所有未结工作。

- 同一目标由订阅换为项目 Key、换模型账号或替换同类型 Key 时，旧尝试、未执行计划和未消费批准均不得沿新路由继续。阻断旧任务，未发的 `planned` 行置 `cancelled`，失效的待批或已批许可按 §3.3 结算。需要继续时重新授权并创建新请求，禁止复制旧计划、借用旧远程缓存或自动更换计费来源。
- 迟到的模型输出不得生成新计划。已派发外部动作只按原执行 ID 和幂等键核对，结果未知保留 `needs_review`。已完成操作保留原证据，不因重新选路而重发。模型开销未获确认时按原尝试记为未知，禁止算到新计费来源。

### 3.3 工具认领和审批

`tool_journal` 根记录与调用计划同事务创建。`request_json` 存已校验的 `arguments` 对象，`target_refs_json` 存排序去重的资源版本数组。二者与独立的 `tool_name,tool_version` 一起按 [执行契约](execution.md) 计算 `request_hash`。`step` 从 1 起。根调用保留模型的 `tool_call_id`，子调用该列为空，以父执行 ID 和从 1 开始的顺序号去重。子行只能在同任务、同会话、同一步的 `run_code` 父行处于 `dispatched` 时创建。

1. 首次认领只写 `planned`。开始执行前按状态、操作摘要、当前策略修订和上下文做条件更新。PTC 每个子动作单独记账和结算。
2. 待批时先把动作置 `pending_approval`，再插入 `approvals`。子动作待批时同时把父行置 `suspended`，任务置 `waiting_approval`。每个执行 ID 只能绑定一次审批。`challenge_hash` 固定为 `SHA-256(JCS({owner_id,space_id,approval_id,actor_id,execution_id,request_hash,policy_revision,expires_at_ms}))`。连接级一次性挑战只存在内存，不修改绑定摘要。
3. 确认前校验主体与挑战，使用 `state='pending'`、绑定摘要和期限条件更新为 `approved`，写入 `decided_at_ms`。批准时由 daemon 暂存与该审批 ID 关联的实例、工作区、会话代次和配置修订。模型动作还须核对 §3.1 的完整绑定。历史决定可追溯，失去该绑定后不得恢复其执行许可。
4. 切换、注销、配置变化或重启时，在重新开放派发前清理失效许可。对旧代次未消费的 `approved` 及原计划已失效的 `pending`，同事务将许可置 `invalidated`、关联待批动作置 `denied`，归并父行并登记审计。仅原计划仍有效的 `pending` 动作可经重验重新签发挑战。已消费的动作只按原执行 ID 核对结果。已提交的任务主观验收独立保留。
5. 续办前在身份切换与派发共用的临界区检查上述内存绑定、有效权限、文件对象、工具版本、原请求及策略。校验失败时走失效流程，不得进入下方事务片段。每条语句须命中一行，任何一步失败均回滚。补齐任务状态、审计与待投记录并提交后，只有提交成功者可派发该次动作。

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
- `memories` 的内容按条目和版本追加。桌面版按会话内验收、反馈、记忆与质量修订校验写入。目标画像回滚先按预期 `spaces.profile_revision` 加一，在同一事务清除受影响旧头的 `is_head` 并追加新头。回滚按目标画像修订取每个条目的最后版本，恢复时生成新版本并保留撤销抑制。撤销或抑制保留槽位、规范值摘要及来源，自动任务不能解除。回滚不影响技能。
- `skills` 按 `slug,version` 发布。冻结完整包摘要与预期旧活动版本。`skill.publish` 的 `request_json` 必含 `slug,version,package_hash,previous_active_version`，首次发布最后一项为 JSON null。批准后引用对应审批。消费批准和动作认领时同步置 `publishing`，冻结 `publish_id,archive_ref`。事务外核验归档。再次比较旧活动头和发布意图，在同一事务先归档旧头，再激活新头、结算动作并提交事件。重启先按意图和归档核对，禁止从工作副本直接激活。
- `quality_state` 与版本激活分开。按 [经验治理](learning.md) 比对目标版本、授权、最新评价及 `quality_revision` 后更新质量投影，增加质量修订并记录审计。只有验证使用可推进 `last_used_at_ms`。不因隔离自动更换活动技能。
- 通用 FTS 的目标实现对输入和检索词使用同一 CJK 2+1-gram 规范化器，产出空格分隔的 `search_tokens`。触发器按 `row_id` 维护 FTS。查询时连接权威表，过滤工作线、当前头、状态及权限，之后才返回片段或计数。无法验证索引时先阻断检索，再依据同一规则清空重建投影。

## 5. 出站投递与 SSE

每个目的地独立保存 `event_outbox` 行，以 `(owner_id,space_id,event_id,destination,audience)` 标识。载荷按目的地重新构建。平台审计只使用[白名单事件](gateway.md)，不透传本地信封。工作区模式与数据驻留分别校验，`sync_to_platform` 本身不产生平台投递权。

| 工作区模式 | 有效驻留 | 可持久化的投递 |
|---|---|---|
| `personal` | `sync_to_platform` | 仅 `local` 与 `sse`。即使配置了远程模型，也不创建平台审计投递，不运行平台审计消费者。 |
| `enterprise` | `sync_to_platform` | `local`、`sse`，以及身份、来源和治理策略均允许的 `platform_audit`。 |
| 两种模式 | `local_only` 或混合敏感来源 | 仅 `local` 与 `sse`。完整审计保留在本机，禁止模型、遥测、同步、外部工具及平台审计外发。 |

| 目的地 | 应用及回收 |
|---|---|
| `local` | 本地消费者在同一事务写入业务结果并将投递置 `acked`，记录 `acknowledged_at_ms`。重复投递只读已提交结果，未完成扫描可重新唤醒。 |
| `platform_audit` | 企业工作区入队、发送及每次重试均复核当前 owner、企业授权、目标、全部来源和驻留。身份锁定时停止发送，恢复原身份后再复核。敏感内容不入队。收紧工作线驻留时持久触发器取消本线待发审计，单条记忆和跨线来源变更还须由写入方按来源撤销相关项。回执按完整投递键确认，不得跨身份消费。 |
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

Phase 1 仅预留工作线、消息、摘要和偏好条目的同步基线，不启用个人工作区平台同步。既有稳定 ID 对应 `entity_id`，`deleted_at_ms` 为删除墓碑。业务内容修改更新 `revision,base_revision,operation_id,origin_device_id`，以稳定操作 ID 区分并发分支。记忆的 `base_revision` 指向本地适用的前序行。回放水位、质量状态或画像修订独立于内容修订。Phase 3 接入时再设计远端操作到本地版本的映射、冲突分支与分账户游标，禁止以当前时间直接覆盖不同设备的同号修订。

在本文目录运行 `python -B check_storage.py`。脚本使用独立 SQLite 内存库模拟个人和两个企业身份，覆盖首次初始化与重试、同名工作线、错 owner、错误来源、跨库附加、个人和敏感数据禁投、企业普通审计入队、连接守卫与旧库隔离。另用临时文件库重开验证未消费批准失效，并检查父子调用、消费回滚、技能发布、FTS、审计确认、SSE 裁窗、外键与完整性。

`route_bound_plan` 从本地审计、消息和账本读回同一动作，验证绑定一致时允许消费，而缺字段、同目标换认证或计费、仅配置修订变化等情况使原批准失效。测试只使用非敏感元数据，不验证实际订阅接入、OS 身份与凭据保护、断电、进程强杀或网络投递。
