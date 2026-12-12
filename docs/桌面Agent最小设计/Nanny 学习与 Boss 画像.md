# Nanny 学习与 Boss 画像

规格编号：API-001
规格类型：接口
版本：6
主规格：[主规格文件](主规格文件.md)

---

## 用途

Nanny 在常驻 DSH Daemon 内复盘已入库的人类反馈。复用 Hermes 的复盘判断规则筛选长期偏好候选，由本地画像服务决定候选的证据强度、生效范围与版本。

1. **只听真实人类信号**：在 Leader 或 Worker 会话中，捕获人类直接触发的三类反馈——显式自然语言规则/纠正、交付文件卡片「采用此版」、消息「赞 / 踩」。
2. **证据先沉淀、共性再升格**：隐式正负信号（单次采用、纯赞/纯踩）先记入证据池，同类特征多次出现共性后才升格为参考偏好，防止单次误点导致画像漂移；显式规则或带明确文字说明的赞/踩直接更新明确偏好。
3. **跨会话 Next Turn 增量生效**：画像在本地 SQLite 事务提交后，已打开的 Leader、Worker 会话无需重开，在下一轮新消息（Next Turn）边界通过 DSH `PromptContext` 缓存安全增量注入，既保护 KV Prefix Cache，又不撕裂执行中的草稿。
4. **用户可见可撤销**：偏好变更后弹出带 `[撤销]` 的短提示，并提供最小「Boss 画像」列表与撤销/版本回滚接口，形成可信闭环。

---

## 调用定义

### 1. 运行拓扑与洋葱分层

采用**方案 A（DSH 常驻 Daemon 即统一 Background Gateway + 同进程 Cordis 插件 + 纯业务核心包解耦）**：

```text
+-----------------------------------------------------------------------+
| Electron Desktop / Browser Web UI (DSH Web Client)                    |
|  - Deliverable Card Slot: 「采用此版」按钮                             |
|  - Native Message Rating UI: 「赞 / 踩」(可选备注)                     |
|  - Toast Slot: 「已记住：... [撤销]」 / Drawer Slot: 「Boss 画像」面板 |
+----------------------------------^------------------------------------+
                                   | WebSocket / RPC (DSH 原生通道)
+----------------------------------v------------------------------------+
| Persistent DSH Server / Daemon (Unified Background Gateway)           |
|                                                                       |
|  +-----------------------------------------------------------------+  |
|  | Adapter Layer: dsh-plugin-boss-nanny (Cordis Plugin)            |  |
|  |  - 监听人类消息 & 消息赞/踩 & 交付卡片采用动作                  |  |
|  |  - 在 Turn 起点调用 resolveTurnContext -> ctx.systemPrompt.context|
|  |  - 推送 profile:updated 到 UI / 暴露查询与撤销 RPC              |  |
|  +-------------------------------+---------------------------------+  |
|                                  | 纯 TypeScript 接口调用（无 Cordis 依赖）
|  +-------------------------------v---------------------------------+  |
|  | Core Domain Package: @agent/boss-nanny-core                     |  |
|  |  - FeedbackIngestService  (actor==='human' 门控 + 幂等落盘)     |  |
|  |  - NannyQueueWorker       (按 event_seq 严格串行消费与提炼)     |  |
|  |  - BossProfileService     (作用域查询 + 冲突合并 + 撤销/回滚)   |  |
|  +-------------------------------+---------------------------------+  |
|                                  | better-sqlite3 / sqlite (WAL)      |
|  +-------------------------------v---------------------------------+  |
|  | Local SQLite: boss_profile.db (Single Source of Truth)          |  |
|  +-----------------------------------------------------------------+  |
+-----------------------------------------------------------------------+
```

### 2. 核心时序分工

| 时点 | 发起方 | 调用接口 | 具体动作 |
| --- | --- | --- | --- |
| 人类发送消息 / 点击文件卡片「采用此版」/ 点击消息「赞 / 踩」 | `dsh-plugin-boss-nanny` | `FeedbackIngestService.ingest` | 校验 `actor === 'human'`，幂等落盘至 `feedback_events` 并立即发出 `feedback:ingested`（供 `API-003` 可回放消费，不依赖画像是否升版），立即返回不阻塞聊天，唤醒后台队列。 |
| 后台队列存在待处理事件（含 Daemon 重启恢复） | `NannyQueueWorker` | `processNextPendingEvent` | 按 `event_seq` 升序串行取一条记录，通过 [API-006](多模型路由与凭据治理.md) 的 `nanny_extract` 模型槽按复盘规则提取候选。本地按照触发源矩阵更新证据池，偏好生效或降权时在同一事务内更新 `boss_memories` 和 `profile_versions`。 |
| 画像版本成功提交 | `BossProfileService` | 事件 `profile:updated` | 通知适配层向来源会话展示短提示（附 `[撤销]`）；刷新在线会话的下轮注入检查依据。 |
| Leader / Worker / 巡检 Boss 收到新的一轮消息（Next Turn 起点） | `dsh-plugin-boss-nanny` | `BossProfileService.resolveTurnContext` | 按角色解析 `domain` / `taskType` / `conditions` 读取有效 `episodic_preference`；仅当 `hash` 相对本会话上次注入变化时写入 `ctx.systemPrompt.context`，并冻结为本轮快照。 |
| 本轮每次向模型发起请求（含多步工具调用） | `dsh-plugin-boss-nanny` | `BossProfileService.recordRequestTrace` | 记录 `(sessionId, turnId, stepIndex, profileVersion, injectedMemoryIds, injectionMode)` 到 `llm_request_traces`。 |
| 用户打开画像面板 / 点击 `[撤销]` 或回滚版本 | DSH Web Client -> 适配层 | `listMemories` / `revokeMemory` / `rollbackVersion` | 查看当前生效条目、撤销错误记忆（可恢复被取代的旧条并阻断误升格）或回滚至历史版本。 |

### 3. TypeScript 服务接口契约（`@agent/boss-nanny-core`）

```ts
export interface FeedbackIngestService {
  /** 仅接受人类在 Leader/Worker 会话中直接触发的事件；幂等落盘后发出 feedback:ingested 并异步唤醒 Nanny 串行队列 */
  ingest(input: HumanFeedbackInput): Promise<IngestResult>;
  /** 按 event_seq 游标顺序拉取已落盘的人类反馈记录，供 API-003 Learning Loop 断点续传与首次采用消费 */
  listFeedbackEventsSince(afterEventSeq: number, limit?: number): Promise<PersistedFeedbackEvent[]>;
}

export interface NannyQueueWorker {
  /** Daemon 启动时重置遗留 processing 状态并启动单队列消费循环 */
  start(): Promise<void>;
  /** 优雅停机，等待当前事务完成后退出 */
  stop(): Promise<void>;
  /** 非阻塞唤醒队列检查新事件 */
  notify(): void;
  /** 单步处理最小未完成 event_seq（便于集成测试与确定性验收） */
  processNextPendingEvent(): Promise<ProcessEventResult | null>;
}

export interface BossProfileService {
  /** 在 Next Turn 起点解析本轮应注入的 episodic_preference 快照（允许 leader / worker / 巡检 boss 读取） */
  resolveTurnContext(query: TurnContextQuery): Promise<TurnContextSnapshot>;
  /** 记录每次实际模型调用所使用的画像版本（审计与验收依据） */
  recordRequestTrace(trace: LlmRequestTraceInput): Promise<void>;
  /** 查询当前或历史 Boss 记忆条目（默认 memoryType='episodic_preference'；管理视图可查 skill_sop 指针） */
  listMemories(filter?: MemoryListFilter): Promise<BossMemoryListResponse>;
  /** 撤销单条生效偏好（仅限 episodic_preference）；默认恢复被其直接取代的前序条目，并对 inferred_ref 标记 rejected */
  revokeMemory(input: RevokeMemoryInput): Promise<ProfileMutationResult>;
  /** 原子回滚到指定历史偏好版本号（仅作用于 episodic_preference，绝不触碰 API-003 的 skill_sop 指针） */
  rollbackVersion(input: RollbackVersionInput): Promise<ProfileMutationResult>;
  /** 供 API-007 Dream 在 Nanny 单写事务边界内执行带行版本 CAS 校验的弱偏好/弱证据整理（严禁触碰 explicit_default） */
  applyDreamMemoryMutation(input: DreamMemoryMutationInput): Promise<ProfileMutationResult>;
  /** 供 API-007 rollbackDreamRun 逐项校验 post-Dream 行版本/状态后执行按对象逆操作回滚（绝不覆盖 Dream 后人类新改动） */
  rollbackDreamMemoryDelta(input: RollbackDreamMemoryDeltaInput): Promise<DreamMemoryRollbackResult>;
  /** 供 API-003 独立维护 memory_type='skill_sop' 轻量指针，不递增偏好 profile_versions */
  syncSkillMemoryPointer(input: SyncSkillMemoryPointerInput): Promise<{ memoryId: string }>;
  /** 预留单向导出接口：将当前 active 画像渲染为 Soul.md 只读视图文本 */
  renderSoulMarkdown(): Promise<string>;
}
```

### 4. DSH Cordis 插件挂载点清单（`dsh-plugin-boss-nanny`）

| 能力 | DSH 挂载方式 / 位置 | 行为约束 |
| --- | --- | --- |
| 人类消息采集 | DSH Session 人类输入事件监听 | 严格过滤 `actor === 'human'`；忽略一切 Leader 派给 Worker 的委派指令、Worker 汇报与工具回调。 |
| 交付物卡片「采用此版」 | `@deepseek-ai/dsh-client-ui-deliverables` 卡片操作区 Slot | 绑定 `(deliverable_id, content_sha256, filename, mimeType)`；同一回复含多个附件时，点击仅作用于对应卡片文件版本。 |
| 消息「赞 / 踩」采集 | 订阅 `@deepseek-ai/dsh-message-feedback` 写入事件（或包装交互处理） | **严格遵循 DSH 反馈隔离原则**：原生反馈记录绝不直接进入模型上下文；仅转为归一化 `HumanFeedbackInput` 进入 Nanny 证据队列。 |
| Next Turn 增量注入 | `agent.ctx` 作用域下的 `ctx.systemPrompt.context(...)` | 仅在 Turn 起点计算 `hash` 差异；未变更时跳过写入保持 Prefix Cache 命中；单轮中途多步调用复用冻结快照。 |
| 通知条与画像控制面板 | DSH Web Client Toast Slot + Sidebar/Drawer Slot | 仅在 SQLite 事务提交 `profile:updated` 后弹窗，自带 `[撤销]`；侧栏支持按领域筛选、查看依据类型与单条撤销。 |

---

## 请求

### 1. `HumanFeedbackInput`（`FeedbackIngestService.ingest`）

```ts
export type HumanTriggerType =
  | 'explicit_message'     // 人类在对话中发出的直接消息（用于识别显式长期规则或纠正）
  | 'deliverable_adopt'    // 人类在交付卡片点击「采用此版」
  | 'message_thumbs_up'    // 人类对某条回复点「赞」（可附文字备注）
  | 'message_thumbs_down'; // 人类对某条回复点「踩」（可附文字备注）

export interface HumanFeedbackInput {
  /** 幂等键，推荐格式：
   *  - explicit_message: `msg:${sessionId}:${messageId}`
   *  - deliverable_adopt: `adopt:${deliverableId}:${deliverableSha256}`
   *  - message_thumbs_up/down: `rate:${messageId}:${ratingVersion}`
   */
  eventId: string;
  /** 必须是 'human'；非 human 调用直接拒绝 */
  actor: 'human';
  triggerType: HumanTriggerType;
  roleContext: 'leader' | 'worker';
  sessionId: string;
  agentId: string;
  /** Leader 传其绑定领域；委派 Worker 继承任务领域；未绑定领域的直连 Worker 传 'global' */
  domain: string;
  /** 可选任务类型，如 'reconciliation' */
  taskType?: string;
  /** 来源人类消息 ID 或被评价的助手消息 ID */
  messageId?: string;
  /** triggerType === 'deliverable_adopt' 时必填 */
  deliverable?: {
    deliverableId: string;
    contentSha256: string;
    filename: string;
    mimeType?: string;
    /** 供 Nanny 提取呈现特征的受控文本摘要或片段（不落敏感全文） */
    excerpt?: string;
  };
  /** 用户原话，或赞/踩时填写的文字备注 */
  rawText?: string;
  /** 仅当 triggerType 为赞/踩且用户填写了有效文字说明时为 true */
  hasExplicitNote?: boolean;
  /** 用户实际触发时间（ISO-8601 UTC） */
  occurredAt: string;
}
```

### 2. `TurnContextQuery`（`BossProfileService.resolveTurnContext`）

```ts
export interface TurnContextQuery {
  sessionId: string;
  turnId: string;
  agentId: string;
  /** 允许 Leader、Worker 及 API-004 隔离巡检 Boss 读取偏好；反馈写入仍仅限 leader / worker */
  roleContext: 'boss' | 'leader' | 'worker';
  /** 由角色绑定或委派继承解析；未明时必须传 'global' */
  domain: string;
  /** 可选：当前已知任务类型（如 'reconciliation'） */
  taskType?: string;
  /** 可选：当前已知条件标签列表（如 ['audience:client']），未明时传空数组 */
  conditions?: string[];
  /** 当前会话上一次注入时的 hash，用于判断 PromptContext 是否需要增量更新 */
  previousContextHash?: string | null;
}

export interface SyncSkillMemoryPointerInput {
  skillId: string;
  slug: string;
  domain: string;
  summaryText: string;            // 如 "跨境发票核对 (v2)"
  skillVersion: number;
  active: boolean;                // true=写入/激活指针，false=归档/缺失时停用指针
}
```

### 3. `MemoryListFilter`、`RevokeMemoryInput`、`RollbackVersionInput`

```ts
export type MemoryType = 'episodic_preference' | 'skill_sop';
export type MemoryStrength = 'explicit_default' | 'inferred_ref';
export type MemoryStatus = 'active' | 'superseded' | 'revoked' | 'demoted' | 'rolled_back';

export interface MemoryListFilter {
  status?: MemoryStatus;          // 默认 'active'
  domain?: string;                // 不传则返回全部领域
  memoryType?: MemoryType;        // v1 默认 'episodic_preference'
  strength?: MemoryStrength;
}

export interface RevokeMemoryInput {
  memoryId: string;
  /** 若该条曾取代前序偏好，撤销时是否恢复前序条目为 active，默认 true */
  restoreSuperseded?: boolean;
  reason?: string;
}

export interface RollbackVersionInput {
  targetVersion: number;
  reason?: string;
}

/** API-007 Dream 受控条件写 DTO：复用 API-001 单写事务边界，CAS 防止与 Nanny 并发覆写人类刚升格的 explicit_default */
export interface DreamMemoryMutationInput {
  dreamRunId: string;
  domain: string;
  /** 仅允许对 collecting 弱证据或 inferred_ref 弱偏好执行条件更新/合并，严禁触碰 explicit_default */
  operations: Array<
    | {
        kind: 'retire_stale_candidate';
        candidateId: string;
        expectedRowVersion: number;
        expectedStatus: 'collecting';
      }
    | {
        kind: 'merge_inferred_memories';
        sourceMemoryIds: Array<{ memoryId: string; expectedRowVersion: number }>;
        mergedContent: string;
        targetDimension: string;
        taskType: string;
        conditionKey: string;
      }
  >;
}

/** API-007 按对象逆操作回滚 DTO：回滚前必须逐项确认所有对象仍处于 post-Dream 行版本与状态 */
export interface RollbackDreamMemoryDeltaInput {
  dreamRunId: string;
  expectedObjects: Array<{
    objectKind: 'boss_memory' | 'evidence_candidate';
    objectId: string;
    expectedPostRowVersion: number;
    expectedPostStatus: string;
    preDreamSnapshot: Record<string, unknown>;
  }>;
  reason?: string;
}
```

### 4. 标准结构化维度词表（v1 `dimension`）

为保证“同一维度覆盖、正交维度叠加”的确定性，Nanny 提取结果必须归入以下标准 `dimension` 之一（超出词表时使用 `custom:<snake_case_slug>`）：

| `dimension` | 语义说明 | 示例值 |
| --- | --- | --- |
| `report_structure` | 报告/回复的模块先后顺序与骨架 | 先列差异，再给建议 |
| `layout_format` | 呈现载体与排版格式 | 使用列表而非表格 |
| `detail_level` | 信息详略度与明细附带要求 | 对客版本必须附完整明细 |
| `tone_style` | 语气、称谓与表达风格 | 结论先行、简洁直白 |
| `data_convention` | 数值精度、日期、货币、口径规范 | 金额保留两位小数 |
| `custom:<slug>` | 上述未覆盖的领域专属维度 | `custom:invoice_highlight` |

---

## 响应

### 1. `IngestResult`（即时响应，不阻塞对话）

```ts
export interface IngestResult {
  accepted: boolean;
  deduplicated: boolean;
  eventSeq: number;
  status: 'pending' | 'already_exists';
}
```

### 2. `TurnContextSnapshot`（Next Turn 注入载荷）

```ts
export interface ActiveBossMemoryItem {
  memoryId: string;
  memoryType: MemoryType;
  domain: string;
  taskType: string;
  conditionKey: string;
  dimension: string;
  content: string;
  strength: MemoryStrength;
  updatedVersion: number;
}

export interface TurnContextSnapshot {
  profileVersion: number;
  resolvedDomain: string;
  /** 基于 (profileVersion + 排序后 active memories) 计算的 SHA-256 */
  contextHash: string;
  /** 是否需要通过 ctx.systemPrompt.context 写入新的增量节点 */
  shouldInjectDelta: boolean;
  injectionMode: 'prompt_context_delta' | 'prompt_context_unchanged' | 'none';
  memories: ActiveBossMemoryItem[];
  /** shouldInjectDelta === true 时生成的受控提示片段，不含任何原始会话记录 */
  renderedPromptBlock: string | null;
}
```

`renderedPromptBlock` 标准模板（Worker / Leader 仅收到适用偏好，不接触来源会话原文）：

```text
[Boss Profile v{profileVersion} | domain={resolvedDomain}]
优先级说明：本次用户明确要求 > 明确偏好(explicit_default) > 参考习惯(inferred_ref)。
- [明确偏好][通用/对客] 对客核对报告需附完整明细
- [参考习惯][财务/核对] 核对报告默认先列差异
```

### 3. `BossMemoryListResponse`、`ProfileMutationResult` 与 `ProfileUpdatedEvent`

```ts
export interface BossMemoryListItem extends ActiveBossMemoryItem {
  status: MemoryStatus;
  supersededBy: string | null;
  evidenceCount: number;
  createdVersion: number;
  updatedAt: string;
}

export interface BossMemoryListResponse {
  currentVersion: number;
  items: BossMemoryListItem[];
}

export interface ProfileMutationResult {
  committed: boolean;
  previousVersion: number;
  newVersion: number;
  changeType: 'upsert' | 'promote' | 'demote' | 'revoke' | 'rollback' | 'dream_consolidate' | 'dream_rollback';
  changeSummary: string;          // 如 "已记住：对客核对报告附明细" 或 "已撤销：使用列表呈现"
  affectedMemoryIds: string[];
}

export interface DreamMemoryRollbackResult {
  rolledBack: boolean;
  newVersion?: number;
  conflicts: Array<{
    objectKind: 'boss_memory' | 'evidence_candidate';
    objectId: string;
    expectedRowVersion: number;
    actualRowVersion: number | null;
    actualStatus: string | null;
  }>;
}

export interface ProfileUpdatedEvent {
  version: number;
  sourceSessionId?: string;
  changeType: ProfileMutationResult['changeType'];
  toastText: string;              // 仅事务提交成功后推送前端展示
  revocableMemoryId?: string;     // 供 Toast 上 [撤销] 按钮直接调用 revokeMemory
}
```

---

## 业务规则

### 1. 触发源门控与处理矩阵（仅 `actor === 'human'`）

Nanny 在已入库的事件和所关联的交付物中寻找可重复使用的用户偏好。例如，一个对客报告可以提供版式偏好的证据，其中的核账步骤则属于 [API-003 的技能提炼](技能记忆与%20Learning%20Loop.md)。复盘时略过只适用于本次的选择、偶发环境故障和缺少人类反馈佐证的推测。模型只提出可追溯到本次证据的候选，以下矩阵决定是否落盘为长期偏好。

本版**严格砍掉**模糊的“纯文本回复隐式采用”（例如用户回“好的，继续下一步”不触发采用判断），并**通过 `actor === 'human'` 门控免去转述关联**：Leader 给 Worker 的委派转述、Worker 汇报、工具返回成功一律不得进入 `FeedbackIngestService`。

| 人类触发源 | 细分情形 | 落盘与合并动作 | 画像版本与前端提示 |
| --- | --- | --- | --- |
| `explicit_message` | 仅约束本次（如“这次给我全量明细”） | 识别为 `current_turn_only`，`feedback_events.status = 'ignored'`。 | 不改画像，版本不变，无提示。 |
| `explicit_message` | 表达长期规则或纠正（如“以后核对都先列差异”“改用列表”“对客要附明细”） | 按 `(memory_type, domain, task_type, condition_key, dimension)` 槽位写入 `explicit_default`；同槽位旧条置 `superseded`，不同 `condition_key`/`dimension` 叠加共存。 | 事务提交并递增版本；推送提示 `已记住：<摘要> [撤销]`。 |
| `deliverable_adopt` | 点击具体文件卡片「采用此版」 | 绑定 `(deliverable_id, content_sha256)` 落盘证据；提取 1–3 个高信号可复用特征更新 `evidence_candidates`（`positive_count += 1`）。 | 未达升格阈值时不改画像、无弹窗；达到阈值时升格为 `inferred_ref`、递增版本并提示 `已归纳参考偏好：<摘要> [撤销]`。 |
| `message_thumbs_up` | 纯点「赞」（`hasExplicitNote = false`） | 同 `deliverable_adopt`：作为正向证据计入 `evidence_candidates`（`positive_count += 1`），达共性阈值才升格。 | 同上。 |
| `message_thumbs_down` | 纯点「踩」（`hasExplicitNote = false`） | 作为负向证据计入 `evidence_candidates`（`negative_count += 1`）；若对应某条活跃 `inferred_ref` 且净分跌破阈值，则自动降权为 `demoted`。**不静默删除 `explicit_default`**，仅记负向证据供审查。 | 发生自动降权时递增版本并提示 `已停用参考偏好：<摘要>`；否则无弹窗。 |
| `message_thumbs_up` / `message_thumbs_down` | **附明确文字备注**（`hasExplicitNote = true`，如点踩并写“太啰嗦，以后先给结论”） | 等同于 `explicit_message` 的显式规则/纠正路径，直接评估并更新 `explicit_default`。 | 事务提交并递增版本；推送提示 `已记住：<摘要> [撤销]`。 |

### 2. 共性升格与降权规则（防画像漂移）

- **默认阈值（可配置）**：`PROMOTION_THRESHOLD = 2`（同一 `(domain, task_type, condition_key, dimension, trait_signature)` 候选特征在至少 2 条**不同 `event_seq`** 的正向证据中出现，且 `positive_count - negative_count >= 2`）。
- **防冲突护栏**：若目标槽位已存在活跃的 `explicit_default`，候选池只累计证据，**禁止**以 `inferred_ref` 覆盖或降级 `explicit_default`。
- **防误升格死循环**：若用户对一条 `inferred_ref` 点击了 `[撤销]`，对应候选记录标记为 `status = 'rejected'`，后续隐式信号不再自动将其升格（除非用户后续以显式规则主动设定）。
- **升格升级**：若某条偏好先以 `inferred_ref` 存在，用户随后明确说出“以后核对都先列差异”，同一槽位直接升级取代为 `explicit_default`。

### 3. 冲突消解、叠加与读取优先级

- **同槽位覆盖、异槽位叠加**：通过 SQLite 唯一部分索引强制约束每组 `(memory_type, domain, task_type, condition_key, dimension)` 最多只有 1 条 `status = 'active'` 记录：
  - 示例叠加：“以后核对都先列差异”（`condition='*', dimension='report_structure'`）与“对客要附明细”（`condition='audience:client', dimension='detail_level'`）槽位不同，同时生效。
  - 示例覆盖：“以后用表格”与“改用列表”落在同一槽位（`condition='*', dimension='layout_format'`），后者将前者置 `superseded` 并生效。
- **读取作用域隔离**：
  - `Leader`：读取 `domain IN ('global', leader.domain)`。
  - `Leader 派出的 Worker`：继承父任务 `domain`（及已知 `task_type`），读取 `domain IN ('global', task.domain)`。
  - `用户直接打开的 Worker`：v1 按会话创建时选定的领域预设匹配；若未选定领域，**仅读取 `domain = 'global'`**（不做每轮额外分类模型猜测）。
  - 严禁向无关领域（如法务 Leader）返回财务领域的偏好，也不返回任何来源会话原文。
- **生效优先级**：`本次对话用户的明确要求` > `适用的 explicit_default`（条件更具体优先于 `*`，领域更具体优先于 `global`）> `适用的 inferred_ref`。

### 4. 热更新边界与 KV Cache 保护（Next Turn 增量注入）

- **Next Turn 生效**：画像提交至新版本 `vN` 后，已打开的空闲会话与运行中会话均无需重开，统一在**下一轮新消息（Next Turn）起点**读取 `vN`。
- **单轮中途冻结**：一个 Turn 内如发生多步工具调用（Step 0 -> Step 1 -> Step 2），本轮全程沿用 Step 0 冻结的 `TurnContextSnapshot`，避免任务执行到一半草稿被中途新偏好撕裂。
- **缓存安全增量写入**：仅当 `contextHash !== previousContextHash` 时通过 `ctx.systemPrompt.context(...)` 写入增量动态上下文快照（`injectionMode = 'prompt_context_delta'`）；若连续两轮画像无变化则跳过写入（`injectionMode = 'prompt_context_unchanged'`），保持 Prefix Cache 命中率。

### 5. 与 `Design_v2.txt` 长期演进对齐

- **SSOT 原则与记忆类型隔离**：本机 SQLite（`boss_profile.db`）是唯一权威真相源；未来生成的 `Soul.md` / Boss 画像文档由 `renderSoulMarkdown()` 单向导出渲染，不双向并发写盘。
- **三层记忆严格解耦**：
  - 第一层短期工作记忆由 DSH 会话上下文承担；
  - 第二层长期情景记忆对应 `boss_memories.memory_type = 'episodic_preference'`：`resolveTurnContext`、`profile_versions` 快照、`revokeMemory` 与 `rollbackVersion` **全部严格限定 `WHERE memory_type = 'episodic_preference'`**（读取历史混合快照时亦按记忆类型过滤），绝不误改第三层技能指针；
  - 第三层技能记忆指针对应 `boss_memories.memory_type = 'skill_sop'`，由 [API-003](技能记忆与%20Learning%20Loop.md) 通过 `syncSkillMemoryPointer` 独立维护（固定 `strength = 'explicit_default'`，`created_version / updated_version` 填技能自身版本号而非偏好版本号，且不递增 `profile_versions`）。
- **面向 `API-003` 的可回放事件流**：`FeedbackIngestService.ingest` 在落盘 `feedback_events` 后立即发出 `feedback:ingested` 并支持 `listFeedbackEventsSince(afterEventSeq)` 断点拉取；即便某次「采用此版」尚未触发画像升版（未发 `profile:updated`），`API-003` 仍能可靠捕获该首次正向采用并驱动 Learning Loop。
- **面向 `API-007` Dream 的串行互斥与命中水位契约**：
  - `evidence_candidates.last_hit_at`（新证据命中时更新）与 `boss_memories.last_hit_at`（`resolveTurnContext` 实际命中注入时更新）为 Dream 判断“超 30 天未命中”的唯一权威来源；
  - `API-007` 严禁绕过 `API-001` 直接写 `boss_memories` 或 `evidence_candidates`，必须通过 `applyDreamMemoryMutation` 在与 `NannyQueueWorker` 共享的单写事务边界内执行带 `row_version` CAS 与 `strength = 'inferred_ref'` 双重校验的条件写；
  - Dream 整批回滚通过 `rollbackDreamMemoryDelta` 逐项验证 post-Dream `row_version` 后仅逆转本批次触及的条目并生成新单调版本（`change_type = 'dream_rollback'`），绝不借全局 `rollbackVersion` 误擦除 Dream 之后其他领域的人类新增偏好。

---

## 异常

| 异常场景 | 处理策略 | 错误码 / 状态 |
| --- | --- | --- |
| 非人类来源调用 `ingest`（如 Leader 委派、Worker 汇报、工具回调） | 在接口入口与 SQLite `CHECK (actor = 'human')` 双重拦截，拒绝入库。 | `ERR_NON_HUMAN_ACTOR` |
| 同一反馈重复送达（网络重试、重复点击同一交付版本） | 依 `feedback_events.event_id` 唯一约束幂等返回 `{ accepted: true, deduplicated: true }`，不重复入队。 | `status = 'already_exists'` |
| 连续多条反馈短时间到达（如先“用表格”后“改用列表”） | **Single-Writer 串行单队列**：`NannyQueueWorker` 严格按 `event_seq ASC` 逐条消费、逐条提交事务，彻底杜绝并发乱序覆盖。 | 串行保序 |
| 后台 Daemon 在复盘中途崩溃或重启 | 启动时自动将残留 `status = 'processing'` 重置回 `'pending'`，从最小 `event_seq` 续跑；已提交的事务不会重复应用。 | 崩溃自恢复 |
| 提取模型超时、限流或返回非法 JSON | 沿用上次已提交画像，本次事件标记 `failed_retryable`、`retry_count += 1` 按退避重试（默认最多 3 次）；超过上限转 `dead_letter` 记录 `last_error`，**阻塞策略为跳过该死信继续处理后续不阻塞队列**，并记告警日志。 | `failed_retryable` / `dead_letter` |
| 画像写入与证据状态更新部分失败 | `boss_memories`、`evidence_candidates`、`memory_evidence_links`、`profile_versions` 与 `feedback_events.status` 全部包裹在**单个 SQLite 事务**内原子提交或整体回滚。 | 原子事务 |
| 撤销不存在或已非活跃的条目 / 回滚到不存在的版本 | 拒绝写库，保持当前版本不变。 | `ERR_MEMORY_NOT_ACTIVE` / `ERR_VERSION_NOT_FOUND` |
| Dream 条件写或回滚时目标 `row_version` 已被 Nanny 或人类修改（含 `inferred_ref` 升格为 `explicit_default`） | CAS 校验立即拒绝整批写入，零修改落盘并返回冲突明细供 Dream 跳过或交人类处理。 | `ERR_DREAM_MEMORY_CAS_CONFLICT` |

---

## 依赖

### 1. SQLite 完整 DDL（`boss_profile.db`，启动启用 `PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;`）

```sql
-- 1. 人类反馈事件与串行复盘队列（只允许 actor = 'human'；全部采用 STRICT + 显式 NOT NULL 主键）
CREATE TABLE IF NOT EXISTS feedback_events (
  event_seq           INTEGER PRIMARY KEY AUTOINCREMENT,
  event_id            TEXT    NOT NULL UNIQUE,
  actor               TEXT    NOT NULL CHECK (actor = 'human'),
  trigger_type        TEXT    NOT NULL CHECK (trigger_type IN (
                        'explicit_message',
                        'deliverable_adopt',
                        'message_thumbs_up',
                        'message_thumbs_down'
                      )),
  role_context        TEXT    NOT NULL CHECK (role_context IN ('leader', 'worker')),
  session_id          TEXT    NOT NULL,
  agent_id            TEXT    NOT NULL,
  domain              TEXT    NOT NULL DEFAULT 'global',
  task_type           TEXT,
  message_id          TEXT,
  deliverable_id      TEXT,
  deliverable_sha256  TEXT,
  deliverable_meta    TEXT,   -- JSON: { filename, mimeType, excerpt }
  raw_text            TEXT,
  has_explicit_note   INTEGER NOT NULL DEFAULT 0 CHECK (has_explicit_note IN (0, 1)),
  status              TEXT    NOT NULL DEFAULT 'pending' CHECK (status IN (
                        'pending', 'processing', 'done', 'ignored', 'failed_retryable', 'dead_letter'
                      )),
  retry_count         INTEGER NOT NULL DEFAULT 0 CHECK (retry_count >= 0),
  last_error          TEXT,
  occurred_at         TEXT    NOT NULL,
  processed_at        TEXT
) STRICT;

CREATE INDEX IF NOT EXISTS idx_feedback_events_queue
  ON feedback_events (status, event_seq);

CREATE INDEX IF NOT EXISTS idx_feedback_events_deliverable
  ON feedback_events (deliverable_id, deliverable_sha256)
  WHERE deliverable_id IS NOT NULL;

-- 2. 隐式证据候选池（支持“先存证据、多次共性再升格”；row_version + last_hit_at 支撑 API-007 Dream CAS 与 30 天陈旧判定）
CREATE TABLE IF NOT EXISTS evidence_candidates (
  candidate_id        TEXT    PRIMARY KEY NOT NULL,
  memory_type         TEXT    NOT NULL DEFAULT 'episodic_preference' CHECK (memory_type IN (
                        'episodic_preference', 'skill_sop'
                      )),
  domain              TEXT    NOT NULL DEFAULT 'global',
  task_type           TEXT    NOT NULL DEFAULT '*',
  condition_key       TEXT    NOT NULL DEFAULT '*',
  dimension           TEXT    NOT NULL,
  trait_signature     TEXT    NOT NULL,
  proposed_content    TEXT    NOT NULL,
  positive_count      INTEGER NOT NULL DEFAULT 0 CHECK (positive_count >= 0),
  negative_count      INTEGER NOT NULL DEFAULT 0 CHECK (negative_count >= 0),
  status              TEXT    NOT NULL DEFAULT 'collecting' CHECK (status IN (
                        'collecting', 'promoted', 'suppressed', 'rejected'
                      )),
  promoted_memory_id  TEXT,
  row_version         INTEGER NOT NULL DEFAULT 1 CHECK (row_version >= 1),
  last_hit_at         TEXT    NOT NULL,
  updated_at          TEXT    NOT NULL,
  UNIQUE (memory_type, domain, task_type, condition_key, dimension, trait_signature)
) STRICT;

CREATE TABLE IF NOT EXISTS candidate_evidence_links (
  candidate_id        TEXT    NOT NULL REFERENCES evidence_candidates(candidate_id),
  event_seq           INTEGER NOT NULL REFERENCES feedback_events(event_seq),
  polarity            TEXT    NOT NULL CHECK (polarity IN ('positive', 'negative')),
  created_at          TEXT    NOT NULL,
  PRIMARY KEY (candidate_id, event_seq)
) STRICT;

-- 3. Boss 画像权威表（内容不可原地篡改；UNIQUE (memory_id, memory_type) 支撑 API-003 技能指针复合外键锁定 skill_sop）
CREATE TABLE IF NOT EXISTS boss_memories (
  memory_id           TEXT    PRIMARY KEY NOT NULL,
  memory_type         TEXT    NOT NULL DEFAULT 'episodic_preference' CHECK (memory_type IN (
                        'episodic_preference', 'skill_sop'
                      )),
  domain              TEXT    NOT NULL DEFAULT 'global',
  task_type           TEXT    NOT NULL DEFAULT '*',
  condition_key       TEXT    NOT NULL DEFAULT '*',
  dimension           TEXT    NOT NULL,
  content             TEXT    NOT NULL,
  strength            TEXT    NOT NULL CHECK (strength IN ('explicit_default', 'inferred_ref')),
  status              TEXT    NOT NULL DEFAULT 'active' CHECK (status IN (
                        'active', 'superseded', 'revoked', 'demoted', 'rolled_back'
                      )),
  superseded_by       TEXT    REFERENCES boss_memories(memory_id),
  created_version     INTEGER NOT NULL CHECK (created_version >= 1),
  updated_version     INTEGER NOT NULL CHECK (updated_version >= 1),
  row_version         INTEGER NOT NULL DEFAULT 1 CHECK (row_version >= 1),
  last_hit_at         TEXT,
  created_at          TEXT    NOT NULL,
  updated_at          TEXT    NOT NULL,
  UNIQUE (memory_id, memory_type)
) STRICT;

-- 槽位唯一约束：同记忆类型、同领域、同任务、同条件、同维度下最多 1 条 active 规则
CREATE UNIQUE INDEX IF NOT EXISTS idx_boss_memories_active_slot
  ON boss_memories (memory_type, domain, task_type, condition_key, dimension)
  WHERE status = 'active';

CREATE INDEX IF NOT EXISTS idx_boss_memories_lookup
  ON boss_memories (status, memory_type, domain, task_type);

-- 4. 画像与证据溯源关联
CREATE TABLE IF NOT EXISTS memory_evidence_links (
  memory_id           TEXT    NOT NULL REFERENCES boss_memories(memory_id),
  event_seq           INTEGER NOT NULL REFERENCES feedback_events(event_seq),
  relation            TEXT    NOT NULL CHECK (relation IN (
                        'created_by', 'promoted_from', 'reinforced_by', 'superseded_by'
                      )),
  created_at          TEXT    NOT NULL,
  PRIMARY KEY (memory_id, event_seq, relation)
) STRICT;

-- 5. 偏好画像版本快照表（严格仅覆盖 memory_type = 'episodic_preference'，支持单调版本号与原子回滚）
CREATE TABLE IF NOT EXISTS profile_versions (
  version                INTEGER PRIMARY KEY AUTOINCREMENT,
  trigger_event_seq      INTEGER REFERENCES feedback_events(event_seq),
  change_type            TEXT    NOT NULL CHECK (change_type IN (
                           'upsert', 'promote', 'demote', 'revoke', 'rollback',
                           'dream_consolidate', 'dream_rollback'
                         )),
  change_summary         TEXT    NOT NULL,
  active_memory_ids_json TEXT    NOT NULL, -- 提交后的全量 active episodic_preference memory_id 数组
  diff_json              TEXT    NOT NULL, -- 变更明细 JSON（仅限 episodic_preference）
  created_at             TEXT    NOT NULL
) STRICT;

-- 6. 每次模型请求的画像版本追踪表（允许 leader / worker / 巡检 boss；已有库升级需重建表迁移 CHECK）
CREATE TABLE IF NOT EXISTS llm_request_traces (
  trace_id                 TEXT    PRIMARY KEY NOT NULL,
  session_id               TEXT    NOT NULL,
  turn_id                  TEXT    NOT NULL,
  step_index               INTEGER NOT NULL CHECK (step_index >= 0),
  agent_id                 TEXT    NOT NULL,
  role_context             TEXT    NOT NULL CHECK (role_context IN ('boss', 'leader', 'worker')),
  resolved_domain          TEXT    NOT NULL,
  profile_version          INTEGER NOT NULL CHECK (profile_version >= 0),
  injected_memory_ids_json TEXT    NOT NULL,
  injection_mode           TEXT    NOT NULL CHECK (injection_mode IN (
                             'prompt_context_delta', 'prompt_context_unchanged', 'none'
                           )),
  created_at               TEXT    NOT NULL
) STRICT;

CREATE INDEX IF NOT EXISTS idx_llm_traces_session_turn
  ON llm_request_traces (session_id, turn_id, step_index);
```

### 2. DSH 与 Hermes 复用边界

- **DSH 底座复用**：常驻 Daemon 运行时、默认 Agent 循环、Electron/Web 会话、Deliverables 文件卡片 Slot、消息赞/踩 UI、`ctx.systemPrompt.context` 作用域动态上下文（[DSH 系统提示词](https://deepseek-harness.github.io/deepseek-harness/reference/subsystems/system-prompt) · [DSH 交付物卡片操作槽](https://github.com/deepseek-ai/deepseek-harness/blob/master/packages/client/ui-deliverables/README.md#explicit-deliveries) · [DSH Feedback](https://github.com/deepseek-ai/deepseek-harness/blob/master/docs/subsystems/feedback.md)）。
- 复用 **Hermes 的后台复盘规则**，在提取候选时把用户持续偏好的结果或工作方式与可复用的操作步骤分开，跳过临时故障和一次性任务细节。规则写入项目提示词，通过 DSH 调用模型。[Hermes 复盘规则](https://github.com/NousResearch/hermes-agent/blob/main/agent/background_review.py) · [Hermes 持久记忆](https://hermesagent.com/docs/user-guide/features/memory)
- **本项目的实现**分为两层。`dsh-plugin-boss-nanny` 采集、校验人类事件来源并桥接 UI。`@agent/boss-nanny-core` 负责事件去重与回放、证据升格、按领域合并、撤销和版本回滚，以 `boss_profile.db` 为唯一画像权威源。适配层按会话领域在下一轮起点注入已提交的偏好。

---

## 验收

1. **多附件精准采用 + 人类门控隔离**
   - 财务 Leader 一次回复交付文件 A、B，用户仅在 A 卡片点击「采用此版」。
   - 验证：`feedback_events` 仅记录 A 的 `(deliverable_id, deliverable_sha256)`，B 无记录；随后 Leader 委派 Worker 并转述用户要求时，因 `actor !== 'human'` 被拦截，不产生新反馈事件；用户在对话中发送“好的，继续下一步”这类普通回复不触发任何隐式采纳。

2. **先存证据、多次共性升格 + 赞/踩双路径 + 领域隔离**
   - 财务核对中，Worker 产出“先列差异”报告，用户**首次**点击「采用此版」：验证仅写入 `feedback_events` 与 `evidence_candidates`（`positive_count = 1`），`boss_memories` 无新增、版本不递增、不弹已记住提示。
   - 用户**第二次**对同类先列差异输出点击「采用此版」（或点纯「赞」）：达到 `PROMOTION_THRESHOLD = 2`，升格写入 `boss_memories`（`strength = 'inferred_ref'`），会话弹出「已归纳参考偏好：先列差异 [撤销]」。
   - 用户随后对另一条消息点「踩」并附文字备注“以后给客户的版本要附明细”：作为显式纠正直接写入 `explicit_default`（`condition_key = 'audience:client'`），与“先列差异”叠加共存；无关领域（如法务 Leader）调用 `resolveTurnContext` 不返回任何财务偏好或来源会话内容。

3. **Next Turn 增量热更新 + Prefix Cache 安全 + 中途不撕裂**
   - 保持财务 Worker A 正在执行第 1 轮中途步骤（Step 1），另一个财务 Worker B 窗口空闲。
   - 用户在财务 Leader 会话新增“对客要附明细”并提交至 `vN`。
   - 验证：Worker A 第 1 轮剩余步骤（Step 2）仍复用该轮冻结的旧版快照（`llm_request_traces` 记录旧版本，未撕裂当前草稿）；当 Worker A 收到下一条新消息（第 2 轮）以及空闲的 Worker B 收到新任务时，均通过 `PromptContext` 增量注入 `vN`（`injection_mode = 'prompt_context_delta'`）并产出含差异摘要与明细的对客报告；随后若画像未再变更，Worker B 的下一轮 `llm_request_traces` 记录 `injection_mode = 'prompt_context_unchanged'`，不重复写入动态上下文节点。

4. **串行单队列保序 + 幂等与崩溃自恢复**
   - 在同一槽位连续产生人类事件 E1（`event_seq = 10`，“以后用表格”）和 E2（`event_seq = 11`，“改用列表”）。
   - 验证：Nanny 严格按 `event_seq` 升序逐条串行处理，E1 完成后再处理 E2，最终唯一 `active` 条目为“使用列表”，E1 对应条目置 `superseded`；重放相同 `event_id` 返回 `deduplicated = true` 且不产生重复版本；模拟处理 E2 中途进程崩溃重启，重启后 `processing` 自动恢复为 `pending` 并正确收敛到“使用列表”。

5. **用户查看、一键撤销与版本回滚闭环（隔离技能指针 + 巡检 Boss 读取）**
   - 在「Boss 画像」侧栏查询当前 `active` 列表，点击刚写入的“使用列表”条目上的「撤销」（或点击 Toast 上的 `[撤销]`）。
   - 验证：该条状态变为 `revoked`，被其取代的“使用表格”恢复为 `active`，`profile_versions` 新增单调版本号，且对 `inferred_ref` 撤销后对应 `evidence_candidates.status = 'rejected'` 不再误升格；随后验证调用 `rollbackVersion` 可原子恢复到指定历史偏好版本，且**无论是「技能发布后回滚旧偏好」还是「技能归档后回滚旧偏好」，均不误停用或误复活 `API-003` 的 `skill_sop` 指针**。
   - 验证隔离巡检 `Boss`（`roleContext = 'boss'`）可合法调用 `resolveTurnContext` 读取适用偏好并写入 `llm_request_traces`，但任何 `roleContext = 'boss'` 或非人类反馈均无法写入 `feedback_events`；同时验证首次点击「采用此版」虽未触发画像升版，但可通过 `feedback:ingested` / `listFeedbackEventsSince` 被 `API-003` 捕获。
   - 验证 `API-007` Dream 在 `Gather` 后若人类把目标 `inferred_ref` 升格为 `explicit_default`（递增 `row_version`），调用 `applyDreamMemoryMutation` 被 CAS 拒绝（`ERR_DREAM_MEMORY_CAS_CONFLICT`），不覆写人类显式偏好；且 `resolveTurnContext` 命中偏好时正确更新 `last_hit_at`。

6. **在仅运行 DSH 的桌面端区分偏好与操作步骤**
   - 财务 Worker 在复杂核账任务中遇到一次临时超时，重试后交付报告。用户第一次点击「采用此版」，随后明确要求“以后给客户的报告附上明细”。
   - 首次采用可由 `API-003` 消费，同一点击在画像侧只形成证据。显式要求将对客明细写为财务领域的 `explicit_default`；重试步骤和临时故障均不产生画像条目。下一轮相关会话取得该偏好，撤销后下轮不再取得它。整个场景在未安装 Hermes 的环境中完成。
