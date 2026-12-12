# Dream Memory 与知识库

规格编号：API-007
规格类型：接口
版本：8
主规格：[主规格文件](主规格文件.md)

---

## 用途

补齐 [主规格所引的 Design_v2.txt](主规格文件.md#设计依据与配图) 中的 **Knowledge Library（个人与领域知识库：总结与 CRUD）** 与 **Dream Memory（夜间记忆整理，融合 Hermes 记忆机制与 Claude AutoDream）**，同时吸收[Knowledge Hub 0.1.9](主规格文件.md#DEP-010) 的工程级数据治理精华，防止长期使用后的“记忆腐化（Memory Rot）”并构建可审计的本地双轨知识引擎：

1. **Markdown 正文权威 + SQLite 可重建混合索引**：知识笔记以标准 Markdown 存于 `knowledge/active/<domain>/<slug>.md`（兼容 Obsidian / VS Code / Git 直接读写），每次变更同步落盘不可变快照至 `knowledge/archive/<domain>/<slug>/v<N>/`；SQLite 仅作可重建的语义分块、治理与检索投影。
2. **`FTS5` 必开 + 可插拔 `sqlite-vec` 混合检索（RRF 融合）**：零外部服务开箱即用 BM25 精确关键词检索；配置本地或云端 Embedding 后自动开启 `sqlite-vec` 语义向量混合检索（RRF 融合），向量不可用时平稳退回纯 `FTS5`。
3. **吸收 `knowledge-hub` 实战精华 + 可选外部桥接**：内置**资料补充说明（`supplementContext`）**（绑定原件固定版本，命中原件即自动附带适用状态与说明全文）、**诚实覆盖报告（`complete + findings`）**（绝不把索引过期/损坏/超预算伪装为空结果）、**幂等写操作（`operationId`）**，并预留 `ExternalKnowledgeProvider` 只读桥接口直接挂载 `knowledge-hub-0.1.9` 的代码图谱与工程知识包。
4. **Dream Memory 四阶段分级治理（`Orient -> Gather -> Consolidate -> Prune`）**：借 [API-004](Boss%20Heart%20Beat%20与消息网关.md) 夜间定时（或人类 `/dream`）增量整理记忆——自动静默清理过期弱证据、合并冗余 `inferred_ref` 偏好、去重知识摘要、规范化相对日期并刷新 `Soul.md` 与索引；凡涉及删改人类显式偏好（`explicit_default`）或高影响知识冲突，一律写入「晨间审阅提案（`dream_proposals`）」等人类批准，且每次 Dream 支持整批一键回滚。

---

## 调用定义

### 1. 文件三区与洋葱分层（共用统一 DSH Daemon）

```text
<workspace_data>/knowledge/                       <-- 知识正文与原件权威源 (Local-First)
├── active/<domain>/<slug>.md                     <-- 当前生效知识笔记（兼容 Obsidian / VS Code / Git）
├── sources/<domain>/<source_id>/                 <-- 可选导入原件受控副本（md/txt/docx/xlsx/pdf）
└── archive/<domain>/<slug>/v<N>/                 <-- 每版激活即落盘的不可变快照（防外部编辑覆写回滚源）

+-------------------------------------------------------------------------------+
| Persistent DSH Server / Daemon (Unified Background Gateway)                   |
|                                                                               |
|  +-------------------------------------------------------------------------+  |
|  | dsh-plugin-dream-knowledge (Cordis Adapter - API-007)                   |  |
|  | - 注册知识检索/总结工具（按 sessionId 核验 API-002 领域隔离）           |  |
|  | - 注册 /dream 命令、知识库 CRUD 侧栏 Slot 与「晨间梦境审阅」卡片 Slot   |  |
|  | - 对接 API-004 夜间排程触发 Dream 与晨报推送；对接 API-006 独立模型槽位 |  |
|  +-----------------------------------+-------------------------------------+  |
|                                      | 纯 TypeScript 接口（零 Cordis 依赖）    |
|  +-----------------------------------v-------------------------------------+  |
|  | @agent/dream-knowledge-core                                             |  |
|  | - KnowledgeLibraryService (Markdown CRUD + 补充说明 + 不可变快照 + 对账)|  |
|  | - HybridSearchEngine      (FTS5 BM25 + 可插拔 sqlite-vec + RRF + 外部源)|  |
|  | - DreamConsolidator       (Orient -> Gather -> Consolidate -> Prune)    |  |
|  +---------------+--------------------------------------+------------------+  |
|                  |                                      |                     |
|      三区 Markdown 磁盘读写                   SQLite WAL (boss_profile.db)    |
|      knowledge/{active,sources,archive}       knowledge_* / chunks_fts / dream_*
+-------------------------------------------------------------------------------+
```

### 2. 核心时序分工

| 场景 / 时点 | 发起方 | 调用接口 | 具体动作 |
| --- | --- | --- | --- |
| 人类/Agent 创建、修订、AI 总结入库或绑定补充说明 | 桌面 UI / Leader / Worker | `KnowledgeLibraryService.upsertDocument` / `summarizeIntoKnowledge` / `bindSupplement` / `archiveDocument` / `rollbackDocumentVersion` | 先按 `sessionId` 或已认证人类主体核验目标领域、来源路径与 `sourceSessionIds[]` 边界；**在首笔磁盘副作用之前先在 SQLite 原子预认领 `knowledge_operations(status='in_progress', canonical_request_sha256, intent_id)`**（并发同号请求直接返回已提交回执或复用待决意图，异摘要直拒 `ERR_OPERATION_ID_CONFLICT`）；再落盘不可变 `archive/.../v<N>/` 快照 → 原子写 `active/<domain>/<slug>.md` → 单事务提交 `knowledge_docs`、`knowledge_doc_versions`、`knowledge_chunks`（触发器同步 `knowledge_chunks_fts`）并将 `knowledge_operations` 置 `committed` 与写入回执。 |
| Daemon 启动恢复 / 外部编辑器（Obsidian/VS Code）修改 `active/` | Daemon 启动 / 监听触发 | `reconcilePendingIntents` -> `syncFromFilesystem` | 固定顺序：**先执行 `reconcilePendingIntents()` 恢复或回滚崩溃中断的知识写入与 Dream 批次**（防止半成品被误认成外部手改），再执行 `syncFromFilesystem()` 比对 `content_sha256` 自动升版留档并重算分块与索引；发现缺失标 `missing_on_disk`。 |
| Leader / Worker / 巡检 Boss 检索或回读知识 | 知识检索工具 -> 适配层 | `HybridSearchEngine.search` -> `readDocument` | 通过 `sessionId` 查 `API-002` 获取真实 `(role, domain, dataResidency)`，强制过滤 `domain IN ('global', resolvedDomain)`；`local_only` 领域严禁把查询词发往云端 Embedding 或云端外部源；并发跑 `FTS5`（共享 CJK 2-gram + 1-gram 分词）+（若合规就绪）`sqlite-vec` + 合规外部 Provider，RRF 融合并附带命中文档的 `supplementContext`（核验磁盘漂移与可见域）与 `complete + findings` 覆盖报告；**结果永不授予执行权**。 |
| 夜间空闲定时（`API-004`）或人类 `/dream` 触发 | `dsh-plugin-dream-knowledge` | `DreamConsolidator.runDreamCycle` | 先抢占该域单一活动锁（`*` 与任意单域互斥）；① `Orient` 固定反馈、文档、技能执行高水位；② `Gather` 增量采集（无增量直返 `skipped_noop`，零 Token）；③ `Consolidate` **先写入每对象意图与前后值快照日志**，再经 `API-001 applyDreamMemoryMutation`（行版本 CAS）清理超 30 天未命中（`last_hit_at`）弱证据与合并 `inferred_ref`，触及 `explicit_default` 或多文档冲突冻结全部参与对象至 `dream_proposals`；④ `Prune` 刷新 `Soul.md` 与索引并推晨报。 |
| 人类在晨间审阅卡片批准/驳回提案，或整批回滚昨晚 Dream | 桌面 UI / 企微回调 | `resolveDreamProposal` / `rollbackDreamRun` | 批准提案时一次性复核 `expected_targets_json` 全部参与对象的版本与摘要；回滚 `dreamRunId` 前**逐项核验全部受影响偏好与文档（含磁盘未同步正文）当前仍等于 Dream 后值**——任一已被人类后改则整批零写入并返回冲突清单，全部匹配才按对象逐项执行逆操作生成新单调版本并作废旧提案。 |

### 3. TypeScript 服务接口契约（`@agent/dream-knowledge-core`）

```ts
export type KnowledgeDocKind = 'note' | 'summary' | 'source_supplement' | 'external_ref';
export type KnowledgeDocStatus = 'active' | 'deprecated' | 'archived' | 'missing_on_disk';
export type SupplementApplicability = 'exact_version' | 'different_version' | 'different_content';

export interface KnowledgeLibraryService {
  /** 幂等新增或修订知识文档：先落盘不可变 archive 快照 -> 原子写 active Markdown -> 刷新分块与索引 */
  upsertDocument(input: UpsertKnowledgeDocInput): Promise<KnowledgeDocMutationResult>;
  /** 对本地原件（md/txt/docx/xlsx/pdf）或近期会话执行 AI 总结并入库为固定引用知识 */
  summarizeIntoKnowledge(input: SummarizeKnowledgeInput): Promise<KnowledgeDocMutationResult>;
  /** 将一篇 source_supplement 说明绑定到目标文档的固定版本与摘要 */
  bindSupplement(input: BindSupplementInput): Promise<KnowledgeSupplementRecord>;
  /** 软归档、恢复或从 archive/v<N>/ 原子回滚到任意历史版本 */
  archiveDocument(input: ArchiveKnowledgeDocInput): Promise<KnowledgeDocMutationResult>;
  rollbackDocumentVersion(input: RollbackKnowledgeDocInput): Promise<KnowledgeDocMutationResult>;
  /** Daemon 启动第 1 步：依据预写意图恢复或回滚中断的知识发布与 Dream 批次（先于 syncFromFilesystem 执行） */
  reconcilePendingIntents(): Promise<KnowledgeReconcileReport>;
  /** Daemon 启动第 2 步：与磁盘 active/ 目录对账（兼容 Obsidian / VS Code 外部编辑）并支持全量重建 SQLite 索引投影 */
  syncFromFilesystem(): Promise<KnowledgeSyncReport>;
  rebuildSearchIndex(options?: { includeVectors?: boolean }): Promise<IndexRebuildReport>;
}

export interface HybridSearchEngine {
  /** 可选：挂载只读外部知识提供方（例如桥接本机 knowledge-hub-0.1.9 获取代码图谱与工程快照） */
  registerExternalProvider(provider: ExternalKnowledgeProvider): void;
  /** 可选：挂载 Embedding 提供方以启用 sqlite-vec 向量混合检索；未注册或离线时平稳退回纯 FTS5 */
  registerEmbeddingProvider(provider: EmbeddingProvider): void;
  /** 统一混合检索（强制服务端按 sessionId 校验领域隔离，附带 supplementContext 与 complete/findings） */
  search(query: KnowledgeSearchQuery): Promise<KnowledgeSearchResponse>;
  /** 按固定引用回读完整正文与关联补充说明（不授予任何执行权限） */
  readDocument(input: ReadKnowledgeDocInput): Promise<KnowledgeDocReadResponse>;
}

export interface DreamConsolidator {
  /** 执行一次 Orient -> Gather -> Consolidate -> Prune 梦境整理（无增量时零 Token 跳过） */
  runDreamCycle(input: RunDreamCycleInput): Promise<DreamRunResult>;
  /** 查询待人类晨间审阅的高影响提案列表 */
  listPendingProposals(filter?: { domain?: string }): Promise<DreamProposalRecord[]>;
  /** 人类批准或驳回单条 Dream 提案（校验 TOCTOU 目标版本与摘要） */
  resolveDreamProposal(input: ResolveDreamProposalInput): Promise<ResolveDreamProposalResult>;
  /** 整批原子回滚某次 Dream 的全部自动改动（偏好版本、证据状态与知识文档版本） */
  rollbackDreamRun(input: RollbackDreamRunInput): Promise<RollbackDreamRunResult>;
}

export interface ExternalKnowledgeProvider {
  readonly providerId: string;      // 如 'knowledge-hub-0.1.9'
  readonly readOnly: true;          // 外部源仅只读检索，绝不反向改写本地 active Markdown
  /** 明确声明外部源物理驻留位置：'local_only' 域检索绝不转发至 'cloud' 外部源 */
  readonly dataResidency: 'local_only' | 'cloud';
  healthCheck(): Promise<{ available: boolean; detail: string }>;
  search(input: { domain: string; query: string; limit: number }): Promise<{
    hits: ExternalKnowledgeHit[];
    complete: boolean;
    findings: SearchFinding[];
  }>;
}
```

### 4. DSH Cordis 插件挂载点清单（`dsh-plugin-dream-knowledge`）

| 能力 | DSH 挂载方式 / 位置 | 行为约束 |
| --- | --- | --- |
| 知识检索与回读工具 | 按角色注册 `knowledge_search`、`knowledge_read`、`knowledge_summarize` | 服务端通过 `sessionId` 查 `API-002` 真实 `(role, domain)` 强制隔离；返回头明确声明 `usableAsAuthority: false` / 不授予执行权；`Jobber consultant` 仅暴露只读 `knowledge_search / knowledge_read`。 |
| `/dream` 命令与夜间调度 | 注册 `/dream` Slash Command + 桥接 `API-004` 夜间低峰排程 | 默认走 `API-006` `dream_consolidate` 槽位并计入 `API-004` `boss_budget_ledger`；静默时段产出的整理简报延期至早 8 点经企微/桌面推晨报。 |
| 知识库与晨间审阅 UI | DSH Web Client Sidebar Slots（Knowledge Library CRUD + 晨间审阅列表） | 支持按领域浏览 Markdown 预览、绑定/查看资料补充说明、触发重索引、一键审批 `dream_proposals` 或一键回滚昨晚 Dream 批次。 |

---

## 请求

### 1. 知识库 CRUD 与补充说明请求 DTO

```ts
export interface UpsertKnowledgeDocInput {
  /** 稳定幂等操作号（覆盖全规范化请求摘要，落盘 knowledge_operations）：同号同请求回读原回执，同号异请求拒绝 */
  operationId: string;
  /** 可信来源会话 ID（Agent/工具写入必填，由服务端核验 domain 与 sourcePath 权限）；桌面面板直写须带已认证人类主体 */
  sessionId?: string;
  authenticatedHumanPrincipal?: string;
  docId?: string;                   // 省略为新建；传入为修订已有文档
  domain: string;                   // 'global' 或 API-002 已注册领域（服务端复核归属）
  slug: string;                     // kebab-case 文件名键
  title: string;
  docKind: KnowledgeDocKind;
  tags?: string[];
  markdownContent: string;
  /** 修订已有文档时必填当前内容摘要，防止并发覆盖外部编辑器刚保存的内容 */
  expectedContentSha256?: string;
  sourceOrigin?: {
    sourcePath?: string;            // 须通过 API-002 目标域 allowedDirs 且排除 deniedReadSubpaths 校验
    sourceSha256?: string;
    format?: 'md' | 'txt' | 'docx' | 'xlsx' | 'pdf' | 'session';
    /** 须逐一经 API-002 RoleSessionService.getSession 核验每个来源会话的领域属于 ('global', targetDomain)，防跨域泄密 */
    sourceSessionIds?: string[];
  };
  changeSummary: string;
  actor: 'human' | 'agent' | 'dream';
}

export interface ArchiveKnowledgeDocInput {
  /** 全写幂等操作号，落盘 knowledge_operations(operation_kind='archive_doc') */
  operationId: string;
  sessionId?: string;
  authenticatedHumanPrincipal?: string;
  docId: string;
  expectedContentSha256: string;
  reason?: string;
}

export interface RollbackKnowledgeDocInput {
  /** 全写幂等操作号，落盘 knowledge_operations(operation_kind='rollback_doc')，避免重试回滚再次升版 */
  operationId: string;
  sessionId?: string;
  authenticatedHumanPrincipal?: string;
  docId: string;
  targetVersion: number;
  expectedContentSha256: string;
  reason?: string;
}

export interface BindSupplementInput {
  operationId: string;              // 同样落盘 knowledge_operations 实现完整幂等回执
  sessionId?: string;
  authenticatedHumanPrincipal?: string;
  supplementDocId: string;          // 须为 doc_kind = 'source_supplement' 且与目标同域或 global
  targetDocId: string;
  pinnedTargetVersion: number;
  pinnedTargetSha256: string;
}
```

### 2. 混合检索与 Dream 整理请求 DTO

```ts
export interface KnowledgeSearchQuery {
  /** 可信会话 ID（或人类桌面面板显式传入 actor='human' + domainFilter）；服务端核验真实领域隔离 */
  sessionId?: string;
  humanDomainFilter?: string;
  query: string;
  tags?: string[];
  docKinds?: KnowledgeDocKind[];
  includeExternalProviders?: boolean; // 默认 true（若已注册外部只读 Provider）
  limit?: number;                     // 默认 10，上限 50
  /** 单次检索硬预算：默认 5000 候选分块、单结果片段 <= 800 字 */
  maxSnippetChars?: number;
}

export interface RunDreamCycleInput {
  triggerMode: 'scheduled_nightly' | 'manual_slash_dream';
  heartbeatRunId?: string;          // 定时触发时关联 API-004 heartbeat_runs.run_id
  /** '*' 表示逐领域隔离整理所有领域；或指定单一领域 */
  domainScope?: string;
  /** 跳过最小增量门槛强制运行（仅 manual_slash_dream 支持） */
  forceRun?: boolean;
}

export interface ProposalExpectedTarget {
  objectKind: 'boss_memory' | 'knowledge_doc';
  objectId: string;
  expectedVersion: number;
  expectedSha256: string;
}

export interface ResolveDreamProposalInput {
  proposalId: string;
  decision: 'approved' | 'rejected';
  /** 覆盖该提案全部参与对象（单目标或双文档冲突/合并），批准时须逐一匹配防 TOCTOU */
  expectedTargets: ProposalExpectedTarget[];
  resolvedByActor: 'human';
  resolvedByIdentity: string;
  note?: string;
}

export interface RollbackDreamRunInput {
  dreamRunId: string;
  requestedByActor: 'human';
  requestedByIdentity: string;
  reason?: string;
}
```

---

## 响应

```ts
export interface SearchFinding {
  code:
    | 'VECTOR_UNAVAILABLE_FTS_FALLBACK'
    | 'INDEX_STALE_RESYNC_NEEDED'
    | 'EXTERNAL_PROVIDER_OFFLINE'
    | 'DOCUMENT_MISSING_ON_DISK'
    | 'BUDGET_TRUNCATED';
  message: string;
  affectedRef?: string;
}

export interface AttachedSupplement {
  supplementId: string;
  supplementDocId: string;
  title: string;
  text: string;
  applicability: SupplementApplicability; // 'exact_version' | 'different_version' | 'different_content'
  pinnedTargetVersion: number;
  currentTargetVersion: number;
}

export interface KnowledgeSearchHit {
  origin: 'local_knowledge' | 'external_provider';
  providerId?: string;
  docId: string;
  domain: string;
  slug: string;
  title: string;
  version: number;
  contentSha256: string;
  headingPath: string | null;
  snippet: string;
  matchSources: Array<'fts5_bm25' | 'sqlite_vec' | 'external'>;
  rrfScore: number;
  /** 命中原件时自动附带的全部适用补充说明（无需查询词命中说明本身） */
  supplementContext: AttachedSupplement[];
  /** 显式标明只读参考属性，绝不授予工具执行权 */
  executionAuthorization: 'not_granted';
}

export interface KnowledgeSearchResponse {
  searchMode: 'hybrid_fts5_vec' | 'fts5_only_fallback';
  /** true 表示本次可见范围内无缺口；发生截断、损坏或外部源离线时必为 false */
  complete: boolean;
  findings: SearchFinding[];
  hits: KnowledgeSearchHit[];
}

export interface DreamRunResult {
  dreamRunId: string;
  status: 'completed' | 'skipped_noop' | 'failed';
  autoActionsSummary: string[];     // 如 ["清理 4 条超 30 天过期弱证据", "合并 2 篇重复报销笔记", "刷新 Soul.md"]
  pendingProposalsCount: number;    // 涉及 explicit_default 或高影响冲突，留待人类晨间审阅
  tokensUsed: number;
  rollbackSupported: boolean;
  briefMarkdown: string;
}

export interface DreamRollbackConflict {
  objectKind: 'boss_memory' | 'evidence_candidate' | 'knowledge_doc';
  objectId: string;
  domain: string;
  expectedPostVersion: number;
  expectedPostSha256?: string;
  actualVersion: number | null;
  actualSha256?: string | null;
  reason:
    | 'modified_after_dream'
    | 'unsynced_disk_edit'
    | 'deleted_or_archived'
    | 'unterminated_write_ambiguous'
    | 'mandatory_file_lock_unavailable';
}

export interface RollbackDreamRunResult {
  dreamRunId: string;
  rolledBack: boolean;
  /** 若非空，表示整批零写入已被拒绝，列出全部在 Dream 后发生变动或平台无法排他的冲突对象 */
  conflicts: DreamRollbackConflict[];
  /** 当非破坏降级（如 POSIX 涉及文档或崩溃遇未闭合写）时，返回输出完整恢复/对照副本的目录路径 */
  recoveryDir?: string;
  restoredDocsCount: number;
  restoredMemoriesCount: number;
  invalidatedProposalsCount: number;
}
```

---

## 业务规则

### 1. 知识库双轨权威与 `knowledge-hub` 治理原则

- **Markdown 正文权威 + 预写意图 + 激活即归档快照**：所有活跃知识文档落盘在 `knowledge/active/<domain>/<slug>.md`（带标准 YAML Frontmatter）；任何写入（含新建、修订、Dream 合并）必须**先落盘预写意图与回滚依据**，再把新版不可变副本落盘至 `knowledge/archive/<domain>/<slug>/v<N>/`，随后原子切换 `active/` 并在同一 SQLite 事务（`BEGIN ... COMMIT`，配合 `DEFERRABLE INITIALLY DEFERRED` 复合外键）提交 `knowledge_docs`、`knowledge_doc_versions`、`knowledge_chunks`（触发器同步更新 `knowledge_chunks_fts`）与 `knowledge_operations`。重启时先执行 `reconcilePendingIntents()` 再执行 `syncFromFilesystem()`，避免半完成发布被误判为外部手改。
- **全写操作首副作用前原子预认领幂等（`knowledge_operations`）与写鉴权**：`upsertDocument`、`bindSupplement`、`archiveDocument` 与 `rollbackDocumentVersion` 全部必须在**执行任何磁盘文件写入之前**，于 SQLite 事务内先原子写入 `knowledge_write_intents(status = 'pending')` 并预认领 `knowledge_operations(operation_id, operation_kind, canonical_request_sha256, status = 'in_progress', intent_id)`：
  - 若主键冲突且 `canonical_request_sha256` 不一致 → 立即拒绝 `ERR_OPERATION_ID_CONFLICT`；
  - 若一致且 `status = 'committed'` → 零副作用直接回读原 `receipt_json`（避免重试回滚再次升版）；
  - 若一致且 `status = 'in_progress'` → 拒绝并发重复写入（返回 `ERR_OPERATION_IN_PROGRESS` 并指向既有 `intent_id`，防止两个并发同号请求同时写盘）；
  - 仅在最终提交成功时同事务更新 `status = 'committed', receipt_json = ...`；写入前服务端强制核验可信 `sessionId`（或已认证人类主体）对目标 `domain`、`sourceOrigin.sourcePath` 以及 `sourceOrigin.sourceSessionIds[]` 每一个来源会话可见域的权限，不盲信 DTO 自报。
- **资料补充说明自动挂载（`supplementContext`）与版本外键锁**：`knowledge_supplements` 通过复合外键 `(target_doc_id, pinned_target_version, pinned_target_sha256) REFERENCES knowledge_doc_versions(doc_id, version, content_sha256)` 彻底禁止绑定不存在的版本或伪造摘要；回读时同步校验补充说明自身可见域、`doc_kind = 'source_supplement'`、以及目标文档的磁盘字节漂移，精准计算 `exact_version / different_version / different_content`。
- **绝不伪装空结果（`complete + findings`）**：向量索引未配置或 Embedding 离线时平稳退回纯 `FTS5` 并在 `findings` 标 `VECTOR_UNAVAILABLE_FTS_FALLBACK`；外部 Provider 离线、文件缺失、分块索引过期或超候选预算时置 `complete = false` 并逐项汇报缺口。
- **知识永不授予执行权 + 领域硬隔离**：任何 `search / readDocument` 均经服务端校验 `sessionId` 的真实领域，仅返回 `domain IN ('global', resolvedDomain)`；返回前复核权威 `knowledge_docs` 状态与活动版本；知识正文与补充说明均不扩大 `API-002` 工具白名单或目录边界。

### 2. 混合检索（共享 CJK 分词 `FTS5` + 可插拔 `sqlite-vec` + 全路径驻留门控）

- **零依赖中文/英文共享分词 `FTS5` 与全列同步触发器**：
  - `knowledge_chunks` 通过复合外键 `(doc_id, doc_version, domain) REFERENCES knowledge_doc_versions(doc_id, version, domain)` 保证分块与权威文档的域和版本完全一致（`chunk_id` 为不可变标识，任何写入或更新 `knowledge_chunks` 时必须同步由 `cjkNormalizeForFts` 重算 `search_tokens`），并通过 `AFTER INSERT / UPDATE / DELETE` 全列同步触发器与 `knowledge_chunks_fts` 同事务原子同步（不再清空相同词元，增加标点不会误丢中文词元；查询返回前仍按 `knowledge_docs.active_version` 过滤历史分块）；
  - 为解决 SQLite `unicode61` 对中文连续词返回 0 命中且 `trigram` 漏掉双字短词的问题，`knowledge_chunks.search_tokens` 与查询端共用纯 TS 确定性函数 **`cjkNormalizeForFts`**（与 `API-003` `skill_fts` 共用）：索引时将连续中文片段展开为空格分隔的 **2-gram + 1-gram**（英文/数字保留原词）；查询时连续 `>= 2` 字中文词组按 2-gram `AND` 匹配（如“市内交通”→ `"市内" "内交" "交通"`，“报销”→ `"报销"`），单字按 1-gram 匹配，零 C 扩展依赖即可稳定命中中文长词组与双字短词。
- **可插拔向量增强与全路径 `dataResidency` 门控**：
  - 全部向量化请求统一走 `API-006` `ModelRouterService.invokeEmbedding`，并在**所有入口**——前台 `search`、`upsertDocument`、`syncFromFilesystem`、后台 `rebuildSearchIndex`、`runDreamCycle(domainScope='*')` 以及外部源检索——均按**每篇文档的权威领域**与**本次查询所属领域**分别校验 `dataResidency`（未配置、旧领域包与 `global` 一律默认 `'local_only'`）：
    - `local_only` 领域文档分块与查询词**严禁发往任何云端 Embedding API 或 `dataResidency = 'cloud'` 外部源**，仅允许 `API-006` 的 `local_loopback` 本地模型或平稳降级为纯本机 `FTS5`；
    - 检索时两路各取 Top-K，使用倒数排名融合公式：
      $$\text{RRF}(d) = \frac{1}{k + r_{\text{fts}}(d)} + \frac{1}{k + r_{\text{vec}}(d)} \quad (k = 60)$$
      合并去重并附带时效衰减后返回。

### 3. Dream Memory 四阶段分级治理、并发互斥与无冲突回滚（借鉴 Claude AutoDream）

- **全域与单域原子互斥锁 + 崩溃到期释放 + 零 Token 增量门控**：数据库层同时通过 `idx_dream_single_active_scope` 与 `trg_dream_reject_overlapping_scope_ins / upd` 触发器强制原子互斥——当存在任意活跃 `dream_runs` 时，`domain_scope = '*'` 与任何具体单域不可并发启动，每笔运行须带短期租约 `lease_expires_at`（长运行定期续租，崩溃失租后由 `reconcilePendingIntents()` 自动置 `failed` 释放锁）；`Orient` 分别固定反馈游标（`gathered_feedback_until_seq`）、文档更新时间水位（`gathered_doc_updated_at`）与技能执行水位（`gathered_skill_exec_at`）；无实质增量（默认新增反馈 `>= 3` 条 **或** 文档变更 `>= 1` 篇 **或** 存在 `last_hit_at` 超 30 天未命中弱证据）直返 `skipped_noop`（0 Token）。
- **四阶段流水线（预写意图日志 + 经 `API-001` CAS 条件写，绝不与 Nanny 竞争覆写）**：
  1. **Orient（定向）**：锁定高水位并盘点当前领域活跃偏好、待定证据池、知识库目录与 `Soul.md` 水位。
  2. **Gather（采集）**：仅按高水位增量拉取反馈、归档摘要、文档变更与技能坑点。
  3. **Consolidate（整合）**：经 `API-006` `dream_consolidate` 槽位执行去重、相对日期绝对化与矛盾检测；**在执行首笔磁盘或 DB 副作用前，先落盘完整的每对象意图与前值快照**，随后**严格分级落盘**：
     - **允许自动静默执行（可冲突安全回滚）**：通过 `API-001` `applyDreamMemoryMutation`（与 Nanny 共享单写边界 + `row_version` CAS + 复核 `strength = 'inferred_ref'`）清理 `last_hit_at` 超 30 天的 `collecting` 弱证据、合并重复 `inferred_ref` 偏好；按同域隔离合并重复知识摘要笔记并记录每对象的 `(preVersion, preSha256, postVersion, postSha256)`。若期间人类已将某偏好升格为 `explicit_default`，CAS 自动拒绝跳过该对象绝不覆写。
     - **严禁自动改动，必须进 `dream_proposals` 晨间审阅**：任何建议删改 `explicit_default` 或两份正式知识文档直接矛盾的项，在 `expected_targets_json` 中**冻结全部参与对象的版本与摘要**生成提案，批准时须全部匹配才落盘。
  4. **Prune（修剪与重索引）**：剔除失效指针、刷新精简 `Soul.md`（控在 200 行内）、确认全部对象进入终态、推《晨间梦境整理简报》（纳入 `API-004` 预算与静默时段延期）。
- **冲突安全整批回滚提交协议（`rollbackDreamRun`，前置平台强制排他能力门控 + 崩溃后绝不凭字节猜测来源）**：
  1. **独占认领 + 预写意图 + 刷盘备份与暂存（先不碰 `active/`）**：获取该域 Dream/回滚互斥锁，落盘 `knowledge_write_intents(intent_kind = 'dream_rollback', status = 'pending')` 记录全部受影响对象的 `(expectedPostSha256, plannedPreSha256)`；将全部待还原历史快照复制到 `.staging/<intent_id>/`，同时将当前 `active/` 目标文件原样备份到 `.backup/<intent_id>/` 并对备份与暂存目录执行 `fsync / FlushFileBuffers`（**此阶段零修改 `active/` 与数据库**）。
  2. **修改第一篇 `active/` 之前的强制排他能力前置门控（按 OS 物理能力严格分流）**：
     - **纯 SQLite 批次（未涉及任何 Markdown 文档）**：全平台均在单个 SQLite `BEGIN IMMEDIATE` 事务内经 `API-001` `rollbackDreamMemoryDelta` 完成原子回滚，无文件竞争风险。
     - **POSIX 平台（macOS / Linux）且涉及至少 1 篇 Markdown 文档**：由于 `flock(2)` 为建议锁，外部编辑器可在检查通过后、实际替换前原地改写同 inode，**因此在修改第一篇 `active/` 文件之前直接触发非破坏降级**——**零触碰任何 `active/*.md` 文件**、不提交任何 SQLite 变更，直接将全部待回滚历史版本与当前 `.backup/` 副本输出至 `knowledge/recovery/<dream_run_id>/<domain>/<slug>.md`，将意图置 `conflict_needs_review` 并返回 `rolledBack = false, recoveryDir = 'knowledge/recovery/<dream_run_id>/', reason = 'mandatory_file_lock_unavailable'` 交由人类审阅或一键确认合并。
  3. **Windows 主平台（OS 内核强制排他句柄 `dwShareMode = 0` + 逐文件进度日志 + 崩溃绝不自动覆写未闭合文件）**：
     - **获取全部排他句柄**：按路径升序对全部待回滚 `active/*.md` 调用 Win32 `CreateFileW(..., GENERIC_READ | GENERIC_WRITE, dwShareMode = 0, OPEN_EXISTING)` 获取**无共享排他句柄**——内核层在句柄释放前拒绝一切外部编辑器的原地写与 `MoveFileExW / ReplaceFileW` 重命名；任一文件被外部占用即立即释放已获句柄、零写入中止并返回 `ERR_DREAM_ROLLBACK_CONFLICT`；
     - **持排他句柄 + SQLite `BEGIN IMMEDIATE` 锁内校验与受保护写入**：① 经已持有句柄逐篇重算实时 SHA-256 确认全部严格等于 `expectedPostSha256`（任一不符零写入回滚）；② 锁内调用 `API-001` `rollbackDreamMemoryDelta` 复核并逆转偏好/弱证据（任一 CAS 失败零文件修改回滚）；③ 逐篇写入前先向 `.staging/<intent_id>/write_progress.log` 追加 `BEGIN_WRITE <doc_id>\n` 并 `FlushFileBuffers`，再经已持有排他句柄截断覆写还原字节并 `FlushFileBuffers`，写完立即追加 `END_WRITE <doc_id>\n` 并 `FlushFileBuffers`；④ 全部文件 `END_WRITE` 后更新 `knowledge_doc_versions` / `knowledge_docs` / `dream_proposals('cancelled')` / `dream_runs('rolled_back')` / 意图 `'committed'`，一次性 `COMMIT` 后再释放全部排他句柄并清理 `.backup/` 与 `.staging/`；
     - **Windows 崩溃恢复绝对保守原则（`reconcilePendingIntents()`，进程终止后句柄已释放，绝不凭“空文件或前缀字节”猜测来源！）**：
       - 若进程在写盘中途退出且 SQLite 尚未提交（`dream_runs.status != 'rolled_back'`），进程终止瞬间 Windows 内核已释放排他句柄，**因此在崩溃后至重启前，用户可能已主动清空某文件或将其删减为仅剩标题（字节上与机器截断半写完全不可区分）**；
       - **先检查整批写入日志。** 任一文件有 `BEGIN_WRITE` 而没有对应的 `END_WRITE`，即将整批转为 `conflict_needs_review`，无论该文件当前哈希是否等于 `expectedPostSha256` 或 `plannedPreSha256`。发现未知摘要的第三版文件时也进入同一分支。保留全部 `active/` 文件的现存字节，文档与偏好业务变更不提交，将完整的 `.backup/<intent_id>/` 与 `.staging/<intent_id>/` 分别导出到 `knowledge/recovery/<dream_run_id>/` 下供人类选择，持久化冲突状态后结束本次自动恢复。
       - **自动还原的条件。** 仅当整批没有未闭合的 `BEGIN_WRITE`、全部已写文件都有对应的 `END_WRITE`，且重新取得全部 `dwShareMode = 0` 排他句柄后确认每篇文件的哈希均等于 `plannedPreSha256`，才可从 `.backup/` 将整批还原至回滚前的一致状态。

---

## 异常

| 异常场景 | 处理策略 | 错误码 / 状态 |
| --- | --- | --- |
| `local_only` 敏感领域尝试调用云端 Embedding API 做向量化 | 路由层硬拦截，自动降级为纯本机 `FTS5`（或本机离线 Embedding）并在 `findings` 记录，绝不将敏感文档外发云端。 | `ERR_EMBEDDING_RESIDENCY_BLOCKED` / `VECTOR_UNAVAILABLE_FTS_FALLBACK` |
| 重复 `operationId` 提交了不同正文内容，或修订时 `expectedContentSha256` 与磁盘不符 | 拒绝覆写，防止并发覆盖用户刚在 Obsidian/VS Code 保存的修改。 | `ERR_OPERATION_ID_CONFLICT` / `ERR_DOC_STALE_CONFLICT` |
| 批准 `dream_proposals` 时任一参与对象（含双文档冲突中的另一文档）已被人类先行修改 | 校验 `expected_targets_json` 任一项不匹配，自动将提案置 `stale` 拒绝应用。 | `ERR_PROPOSAL_STALE` |
| 调用 `rollbackDreamRun` 时任一受影响偏好或文档（含磁盘未同步编辑）在 Dream 后已被人类修改 | 前置冲突校验拦截，**整批零写入**并返回全部冲突明细，绝不覆写人类后改。 | `ERR_DREAM_ROLLBACK_CONFLICT` |
| 同一领域或全局范围并发触发第二个 Dream 整理 | `idx_dream_single_active_scope` 与运行锁直接拒绝并发重入。 | `ERR_DREAM_ALREADY_RUNNING` |
| 外部只读 Provider（如 `knowledge-hub-0.1.9`）不可用、超时或因 `local_only` 域被驻留门控跳过 | 不阻断本地知识检索，返回本地结果并置 `complete = false`、在 `findings` 附加对应缺口码。 | `complete = false` |
| `sqlite-vec` 扩展缺失、损坏或 Embedding 接口超时 | 自动平稳回退至 `FTS5` 关键词检索，返回 `searchMode = 'fts5_only_fallback'` 与明确 `finding`。 | `VECTOR_UNAVAILABLE_FTS_FALLBACK` |
| 知识写入或 Dream 整理中途超出 `API-004` 预算或 Daemon 崩溃 | 下次启动先执行 `reconcilePendingIntents()` 依据预写意图日志完成或撤销未决批次，再扫描外部手改与重算索引，绝不留下半套割裂索引。 | `status = 'failed'` / 启动自愈 |

---

## 依赖

### 1. SQLite 增量 DDL（与 `API-001`~`API-006` 共用 `boss_profile.db`，WAL + FTS5，表名零冲突）

```sql
-- 1. 知识文档权威治理索引表（STRICT + 显式 NOT NULL 主键 + DEFERRABLE 复合外键锁定 active_version 真实存在；新建须在单事务内同插 knowledge_doc_versions）
CREATE TABLE IF NOT EXISTS knowledge_docs (
  doc_id                TEXT    PRIMARY KEY NOT NULL,
  domain                TEXT    NOT NULL DEFAULT 'global',
  slug                  TEXT    NOT NULL,
  title                 TEXT    NOT NULL,
  doc_kind              TEXT    NOT NULL CHECK (doc_kind IN (
                          'note', 'summary', 'source_supplement', 'external_ref'
                        )),
  tags_json             TEXT    NOT NULL DEFAULT '[]',
  relative_path         TEXT    NOT NULL,
  active_version        INTEGER NOT NULL CHECK (active_version >= 1),
  content_sha256        TEXT    NOT NULL,
  archive_relative_path TEXT    NOT NULL, -- 每版激活即留存不可变归档快照，保障外部编辑后可完整回滚
  source_origin_json    TEXT,
  status                TEXT    NOT NULL DEFAULT 'active' CHECK (status IN (
                          'active', 'deprecated', 'archived', 'missing_on_disk'
                        )),
  created_by_actor      TEXT    NOT NULL CHECK (created_by_actor IN ('human', 'agent', 'dream')),
  created_at            TEXT    NOT NULL,
  updated_at            TEXT    NOT NULL,
  UNIQUE (domain, slug),
  UNIQUE (doc_id, domain),
  UNIQUE (doc_id, active_version, content_sha256),
  FOREIGN KEY (doc_id, active_version, content_sha256)
    REFERENCES knowledge_doc_versions(doc_id, version, content_sha256)
    DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE INDEX IF NOT EXISTS idx_knowledge_docs_domain_status
  ON knowledge_docs (domain, status, doc_kind);

-- 2. 知识文档不可变版本表（UNIQUE 三元组支撑 knowledge_docs / knowledge_supplements / knowledge_chunks 复合外键）
CREATE TABLE IF NOT EXISTS knowledge_doc_versions (
  doc_id                TEXT    NOT NULL,
  version               INTEGER NOT NULL CHECK (version >= 1),
  domain                TEXT    NOT NULL DEFAULT 'global',
  operation_id          TEXT    NOT NULL UNIQUE,
  change_source         TEXT    NOT NULL CHECK (change_source IN (
                          'human_crud', 'ai_summarize', 'dream_consolidate', 'external_fs_edit', 'rollback'
                        )),
  change_summary        TEXT    NOT NULL,
  content_sha256        TEXT    NOT NULL,
  archive_relative_path TEXT    NOT NULL,
  created_by_actor      TEXT    NOT NULL CHECK (created_by_actor IN ('human', 'agent', 'dream')),
  created_at            TEXT    NOT NULL,
  PRIMARY KEY (doc_id, version),
  UNIQUE (doc_id, version, content_sha256),
  UNIQUE (doc_id, version, domain),
  FOREIGN KEY (doc_id, domain) REFERENCES knowledge_docs(doc_id, domain)
) STRICT;

-- 2b. 知识与 Dream 预写意图日志表（首笔磁盘/DB 副作用前落盘，重启先恢复再扫外部手改，遇人工第三版绝不覆写）
CREATE TABLE IF NOT EXISTS knowledge_write_intents (
  intent_id             TEXT    PRIMARY KEY NOT NULL,
  intent_kind           TEXT    NOT NULL CHECK (intent_kind IN ('doc_publish', 'dream_batch', 'dream_rollback')),
  target_ref            TEXT    NOT NULL,
  pre_state_json        TEXT    NOT NULL,
  planned_state_json    TEXT    NOT NULL,
  status                TEXT    NOT NULL DEFAULT 'pending' CHECK (status IN (
                          'pending', 'committed', 'rolled_back', 'conflict_needs_review', 'failed'
                        )),
  created_at            TEXT    NOT NULL,
  updated_at            TEXT    NOT NULL
) STRICT;

-- 2c. 知识写操作首副作用前原子预认领与全请求幂等回执表（覆盖 upsert/bind/archive/rollback 全部写操作）
CREATE TABLE IF NOT EXISTS knowledge_operations (
  operation_id             TEXT    PRIMARY KEY NOT NULL,
  operation_kind           TEXT    NOT NULL CHECK (operation_kind IN (
                             'upsert_doc', 'bind_supplement', 'archive_doc', 'rollback_doc'
                           )),
  canonical_request_sha256 TEXT    NOT NULL,
  status                   TEXT    NOT NULL DEFAULT 'in_progress' CHECK (status IN (
                             'in_progress', 'committed', 'failed'
                           )),
  intent_id                TEXT    REFERENCES knowledge_write_intents(intent_id),
  receipt_json             TEXT,
  created_at               TEXT    NOT NULL,
  updated_at               TEXT    NOT NULL,
  CHECK (
    (status = 'committed' AND receipt_json IS NOT NULL)
    OR (status IN ('in_progress', 'failed'))
  )
) STRICT;

-- 3. 资料补充说明绑定表（复合外键锁定目标历史版本与摘要真实存在）
CREATE TABLE IF NOT EXISTS knowledge_supplements (
  supplement_id         TEXT    PRIMARY KEY NOT NULL,
  supplement_doc_id     TEXT    NOT NULL REFERENCES knowledge_docs(doc_id),
  target_doc_id         TEXT    NOT NULL,
  pinned_target_version INTEGER NOT NULL CHECK (pinned_target_version >= 1),
  pinned_target_sha256  TEXT    NOT NULL,
  operation_id          TEXT    NOT NULL REFERENCES knowledge_operations(operation_id),
  status                TEXT    NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'detached', 'archived')),
  created_at            TEXT    NOT NULL,
  updated_at            TEXT    NOT NULL,
  CHECK (supplement_doc_id != target_doc_id),
  UNIQUE (supplement_doc_id, target_doc_id),
  FOREIGN KEY (target_doc_id, pinned_target_version, pinned_target_sha256)
    REFERENCES knowledge_doc_versions(doc_id, version, content_sha256)
) STRICT;

CREATE INDEX IF NOT EXISTS idx_knowledge_supplements_target
  ON knowledge_supplements (target_doc_id, status);

-- 4. 可重建知识分块与可选向量缓存表（复合外键锁死 doc_id + doc_version + domain 与权威历史一致）
CREATE TABLE IF NOT EXISTS knowledge_chunks (
  chunk_id              TEXT    PRIMARY KEY NOT NULL,
  doc_id                TEXT    NOT NULL,
  doc_version           INTEGER NOT NULL CHECK (doc_version >= 1),
  domain                TEXT    NOT NULL DEFAULT 'global',
  title                 TEXT    NOT NULL,
  chunk_index           INTEGER NOT NULL CHECK (chunk_index >= 0),
  heading_path          TEXT,
  char_start            INTEGER NOT NULL CHECK (char_start >= 0),
  char_end              INTEGER NOT NULL CHECK (char_end >= char_start),
  chunk_text            TEXT    NOT NULL,
  search_tokens         TEXT    NOT NULL, -- 共享 cjkNormalizeForFts 生成的 CJK 2-gram + 1-gram 规范词元
  chunk_sha256          TEXT    NOT NULL,
  embedding_model       TEXT,
  embedding_blob        BLOB,
  updated_at            TEXT    NOT NULL,
  UNIQUE (doc_id, chunk_index),
  FOREIGN KEY (doc_id, doc_version, domain)
    REFERENCES knowledge_doc_versions(doc_id, version, domain)
) STRICT;

CREATE INDEX IF NOT EXISTS idx_knowledge_chunks_domain_doc
  ON knowledge_chunks (domain, doc_id);

-- 5. 必开零依赖 BM25 全文检索虚拟表（FTS5 unicode61 + search_tokens 支撑中英文词组与双字短词检索）
CREATE VIRTUAL TABLE IF NOT EXISTS knowledge_chunks_fts USING fts5(
  chunk_id UNINDEXED,
  doc_id UNINDEXED,
  domain,
  title,
  heading_path,
  chunk_text,
  search_tokens,
  tokenize = 'unicode61'
);

-- 同事务原子同步触发器：杜绝 knowledge_chunks 与 FTS5 状态分裂
CREATE TRIGGER IF NOT EXISTS trg_knowledge_chunks_fts_ai
AFTER INSERT ON knowledge_chunks
BEGIN
  INSERT INTO knowledge_chunks_fts (chunk_id, doc_id, domain, title, heading_path, chunk_text, search_tokens)
  VALUES (NEW.chunk_id, NEW.doc_id, NEW.domain, NEW.title, COALESCE(NEW.heading_path, ''), NEW.chunk_text, NEW.search_tokens);
END;

CREATE TRIGGER IF NOT EXISTS trg_knowledge_chunks_fts_ad
AFTER DELETE ON knowledge_chunks
BEGIN
  DELETE FROM knowledge_chunks_fts WHERE chunk_id = OLD.chunk_id;
END;

CREATE TRIGGER IF NOT EXISTS trg_knowledge_chunks_fts_au
AFTER UPDATE ON knowledge_chunks
BEGIN
  DELETE FROM knowledge_chunks_fts WHERE chunk_id = OLD.chunk_id;
  INSERT INTO knowledge_chunks_fts (chunk_id, doc_id, domain, title, heading_path, chunk_text, search_tokens)
  VALUES (NEW.chunk_id, NEW.doc_id, NEW.domain, NEW.title, COALESCE(NEW.heading_path, ''), NEW.chunk_text, NEW.search_tokens);
END;

-- 6. Dream Memory 四阶段整理轨迹、多源高水位与租约锁表（触发器强制 * 与单域原子互斥，崩溃超租约由恢复器释放）
CREATE TABLE IF NOT EXISTS dream_runs (
  dream_run_id                TEXT    PRIMARY KEY NOT NULL,
  trigger_mode                TEXT    NOT NULL CHECK (trigger_mode IN ('scheduled_nightly', 'manual_slash_dream')),
  heartbeat_run_id            TEXT    REFERENCES heartbeat_runs(run_id),
  domain_scope                TEXT    NOT NULL DEFAULT '*',
  gathered_feedback_until_seq INTEGER NOT NULL DEFAULT 0 CHECK (gathered_feedback_until_seq >= 0),
  gathered_doc_updated_at     TEXT,
  gathered_skill_exec_at      TEXT,
  gathered_docs_count         INTEGER NOT NULL DEFAULT 0 CHECK (gathered_docs_count >= 0),
  status                      TEXT    NOT NULL CHECK (status IN (
                                'orienting', 'gathering', 'consolidating', 'pruning',
                                'completed', 'skipped_noop', 'rolled_back', 'failed'
                              )),
  lease_expires_at            TEXT    NOT NULL,
  auto_actions_count          INTEGER NOT NULL DEFAULT 0 CHECK (auto_actions_count >= 0),
  proposals_created_count     INTEGER NOT NULL DEFAULT 0 CHECK (proposals_created_count >= 0),
  rollback_bundle_json        TEXT    NOT NULL, -- 逐对象保存 pre/post (version/row_version, sha256) 供无冲突回滚校验
  tokens_used                 INTEGER NOT NULL DEFAULT 0 CHECK (tokens_used >= 0),
  brief_summary               TEXT,
  started_at                  TEXT    NOT NULL,
  finished_at                 TEXT
) STRICT;

CREATE UNIQUE INDEX IF NOT EXISTS idx_dream_single_active_scope
  ON dream_runs (domain_scope)
  WHERE status IN ('orienting', 'gathering', 'consolidating', 'pruning');

CREATE TRIGGER IF NOT EXISTS trg_dream_reject_overlapping_scope_ins
BEFORE INSERT ON dream_runs
WHEN NEW.status IN ('orienting', 'gathering', 'consolidating', 'pruning')
  AND EXISTS (
    SELECT 1 FROM dream_runs
    WHERE status IN ('orienting', 'gathering', 'consolidating', 'pruning')
      AND (domain_scope = '*' OR NEW.domain_scope = '*' OR domain_scope = NEW.domain_scope)
  )
BEGIN
  SELECT RAISE(ABORT, 'ERR_DREAM_ALREADY_RUNNING');
END;

CREATE TRIGGER IF NOT EXISTS trg_dream_reject_overlapping_scope_upd
BEFORE UPDATE OF status, domain_scope ON dream_runs
WHEN NEW.status IN ('orienting', 'gathering', 'consolidating', 'pruning')
  AND EXISTS (
    SELECT 1 FROM dream_runs
    WHERE dream_run_id != NEW.dream_run_id
      AND status IN ('orienting', 'gathering', 'consolidating', 'pruning')
      AND (domain_scope = '*' OR NEW.domain_scope = '*' OR domain_scope = NEW.domain_scope)
  )
BEGIN
  SELECT RAISE(ABORT, 'ERR_DREAM_ALREADY_RUNNING');
END;

CREATE INDEX IF NOT EXISTS idx_dream_runs_started
  ON dream_runs (started_at DESC);

-- 7. Dream 晨间审阅提案表（expected_targets_json 冻结双文档/多目标全部版本与摘要）
CREATE TABLE IF NOT EXISTS dream_proposals (
  proposal_id             TEXT    PRIMARY KEY NOT NULL,
  dream_run_id            TEXT    NOT NULL REFERENCES dream_runs(dream_run_id),
  proposal_kind           TEXT    NOT NULL CHECK (proposal_kind IN (
                            'revise_explicit_preference', 'retire_explicit_preference',
                            'resolve_knowledge_conflict', 'merge_knowledge_docs'
                          )),
  domain                  TEXT    NOT NULL DEFAULT 'global',
  target_ref_json         TEXT    NOT NULL,
  expected_targets_json   TEXT    NOT NULL, -- JSON 数组：冻结全部参与对象 [{ objectKind, objectId, expectedVersion, expectedSha256 }]
  expected_target_version INTEGER NOT NULL CHECK (expected_target_version >= 1),
  expected_target_sha256  TEXT    NOT NULL,
  proposed_diff_text      TEXT    NOT NULL,
  rationale               TEXT    NOT NULL,
  status                  TEXT    NOT NULL DEFAULT 'pending' CHECK (status IN (
                            'pending', 'approved', 'rejected', 'stale', 'expired', 'cancelled'
                          )),
  resolved_by_actor       TEXT    CHECK (resolved_by_actor IS NULL OR resolved_by_actor = 'human'),
  resolved_by_identity    TEXT,
  created_at              TEXT    NOT NULL,
  resolved_at             TEXT,
  CHECK (
    (status IN ('approved', 'rejected')
      AND resolved_by_actor IS NOT NULL AND resolved_by_actor = 'human'
      AND resolved_by_identity IS NOT NULL AND length(trim(resolved_by_identity, ' ' || char(9, 10, 13, 12288))) > 0
      AND resolved_at IS NOT NULL)
    OR (status IN ('pending', 'stale', 'expired', 'cancelled')
      AND resolved_by_actor IS NULL
      AND resolved_by_identity IS NULL)
  )
) STRICT;

CREATE INDEX IF NOT EXISTS idx_dream_proposals_status
  ON dream_proposals (status, domain, created_at);
```

### 2. 跨规格与外部参考依赖

- **Claude AutoDream 四阶段模型与 Hermes/OpenClaw 混合检索**：借鉴 `Orient -> Gather -> Consolidate -> Prune` 夜间防记忆腐化闭环，以及本地 Markdown + SQLite `FTS5` + `sqlite-vec` + RRF 无外部服务混合检索范式。
- **借鉴并可桥接本机 `knowledge-hub-0.1.9`**：内置吸收 `source-supplements`、`complete + findings` 与 `operationId` 幂等回执，并通过 `ExternalKnowledgeProvider` 支持研发/设计领域按需只读桥接调用其代码图谱与工程快照。
- **跨子规格衔接**：通过 [API-001](Nanny%20学习与%20Boss%20画像.md) 接口合法演进弱偏好并刷新 `Soul.md`；遵循 [API-002](角色编排与领域隔离.md) 领域隔离与 `dataResidency` 红线；由 [API-004](Boss%20Heart%20Beat%20与消息网关.md) 驱动夜间排程与晨报推送；通过 [API-006](多模型路由与凭据治理.md) `dream_consolidate` 槽位执行低成本整理与预算记账。

---

## 验收

1. **Markdown 双轨 CRUD + 预写意图崩溃恢复 + 全操作幂等 + 完整回滚**
   - 通过 `upsertDocument(operationId = 'OP-1')` 在 `finance` 域创建《差旅报销口径》笔记 v1，`bindSupplement(operationId = 'OP-2')` 绑定补充说明：重放相同 `operationId` 与全请求返回原回执，仅改标签或目标再重放被拒（`ERR_OPERATION_ID_CONFLICT`）；数据库层拒绝绑定不存在的目标版本 v999、拒绝给财务文档写入 `global` 域分块或把 `active_version` 改为无历史行的版本。
   - 用外部编辑器直接覆写 `knowledge/active/finance/travel-policy.md` 后执行 `syncFromFilesystem()`：验证自动升版 v2 并通过触发器同事务同步更新 `knowledge_chunks_fts`（旧文本立即不再命中）；调用 `rollbackDocumentVersion(..., targetVersion = 1)` 验证磁盘文件 100% 还原为手改前的 v1 内容且摘要一致；模拟写入中途崩溃重启，先运行 `reconcilePendingIntents()` 再运行 `syncFromFilesystem()`，不会误判为外部手改。

2. **资料补充说明自动挂载（`supplementContext`）、版本漂移与中文 FTS5 短词检索**
   - 为《差旅报销口径》v1（正文含“市内交通费按实报销”）绑定补充说明“本口径不含海外差旅”。
   - 验证在关闭向量检索的纯 `FTS5` 模式下，财务 Leader 分别检索长词组“市内交通”和双字短词“报销”**均命中**该文档，返回 `supplementContext` 全文且标注 `applicability = 'exact_version'`；升版至 v2 后标注变为 `different_version`；法务 Leader 检索同一词完全不可见任何财务知识。

3. **FTS5 必开 + `sqlite-vec` 混合检索降级 + 诚实覆盖报告 + 全路径 `local_only` 红线**
   - 在无向量扩展/离线状态下检索：验证平稳走 `searchMode = 'fts5_only_fallback'` 且 `findings` 显式列出 `VECTOR_UNAVAILABLE_FTS_FALLBACK`；挂载模拟外部 Provider 并模拟其离线，验证返回本地命中同时 `complete = false` + `EXTERNAL_PROVIDER_OFFLINE`。
   - 对 `dataResidency = 'local_only'` 的财务领域，分别在 `search`、后台 `rebuildSearchIndex`、`syncFromFilesystem` 与 `runDreamCycle(domainScope='*')` 尝试调用云端 Embedding 或云端外部源，验证全部被硬拦截（`ERR_EMBEDDING_RESIDENCY_BLOCKED`），仅允许 `local_loopback` 本地模型或纯 `FTS5`。

4. **Dream Memory 四阶段分级治理 + 单域互斥 + Nanny CAS 保护 + 双文档提案 TOCTOU**
   - 验证同一 `domain_scope` 并发启动第二个活跃 `dream_runs` 被数据库唯一索引拒绝；Dream `Gather` 后若人类把某条 `inferred_ref` 升格为 `explicit_default`，`API-001` CAS 拒绝覆写。
   - 构造超 30 天未命中（`last_hit_at` 过期）弱证据、重复 `inferred_ref`、与近期知识矛盾的 `explicit_default` 以及双文档冲突：验证无增量二次触发直接 `skipped_noop`（0 Token）；有增量运行后，弱证据与重复 `inferred_ref` 被自动静默整理，**`explicit_default` 毫发无损**，双文档冲突在 `expected_targets_json` 冻结两篇文档；任一篇文档先被人类修改后再批提案返回 `ERR_PROPOSAL_STALE`。

5. **Dream 冲突安全整批回滚（含预检与最终提交间竞态注入的 4 类场景）**
   - **场景 A（同文档后改）**：Dream 合并知识文档后，人类手动修改了该合并文档（或仅修改了磁盘 `active/` 文件尚未同步），调用 `rollbackDreamRun` -> 验证整批**零写入**被拒（`ERR_DREAM_ROLLBACK_CONFLICT`）并返回冲突文档明细。
   - **场景 B（同偏好后改）**：Dream 整理某 `inferred_ref` 后，人类手动修改/撤销了该偏好，调用 `rollbackDreamRun` -> 验证整批**零写入**被拒并返回冲突偏好明细。
   - **场景 C（其他领域新增偏好保留）**：Dream 仅整理 `finance` 域后，人类在 `legal` 域新增了一条显式偏好，随后调用 `rollbackDreamRun` -> 验证无冲突，按对象逆操作恢复 `finance` 域文档/弱证据/偏好并生成新单调版本、作废该批旧提案（`status = 'cancelled'`），同时 **`legal` 域新增的人类偏好完好保留**。
   - **场景 D（Windows 排他与半写崩溃恢复 + POSIX 建议锁非破坏性降级 + 崩溃遇人工第三版）**：
     - **D1（Windows 排他句柄防外部并发保存）**：Windows 下验证持有 `dwShareMode = 0` 排他句柄期间外部编辑器尝试覆写/重命名返回共享冲突（错误 32），句柄内复核后写入保持整批原子性；若外部保存在获取排他句柄前抢先落盘，句柄内实时哈希校验立即中止且零写入；
     - **D2（Windows 未闭合写的整批恢复）**：第一篇已写完并记入 `END_WRITE`，第二篇仅有已刷盘的 `BEGIN_WRITE`，SQLite 业务事务尚未提交。分别在以下现场重启并运行 `reconcilePendingIntents()`：
       1. 第二篇在截断前退出，原文件完整，哈希仍等于 `expectedPostSha256`。
       2. 第二篇为空或仅剩标题前缀，分别覆盖机器半写、崩溃后人类主动清空或仅保留标题。
       3. 第二篇为人工保存的新正文。
       4. 第二篇已完整写入并刷盘，哈希等于 `plannedPreSha256`，但写入 `END_WRITE` 前退出。
       四组均须逐字节核对两篇 `active/` 文件与重启前一致，确认文档与偏好业务变更未提交，恢复目录同时包含整批完整备份与计划版，意图已持久化为 `conflict_needs_review`。另以两篇写入均有 `END_WRITE` 且排他句柄内哈希均匹配计划值作为对照，验证此时可以自动从备份整批还原。
     - **D3（POSIX 修改第一篇 `active/` 前直接门控降级）**：在 POSIX（无内核强制排他锁）环境下触发含 Markdown 文档的 `rollbackDreamRun` -> 验证控制器在**触碰第一篇 `active/` 之前**即触发非破坏降级：**所有 `active/*.md` 零写入（外部忽略 `flock` 编辑器的任意同 inode 保存绝对不受影响）**，SQLite 不提交文档变更，待回滚版本与备份完整输出至 `knowledge/recovery/<dream_run_id>/` 并置 `conflict_needs_review`（而仅触及 SQLite 偏好/弱证据的纯 DB 批次仍正常原子回滚）；同时验证 `domain_scope = '*'` 与 `'finance'` 无法并发激活，以及两个并发相同 `operationId` 写请求在首笔文件副作用前由 `knowledge_operations(status = 'in_progress')` 原子拦下其一。
