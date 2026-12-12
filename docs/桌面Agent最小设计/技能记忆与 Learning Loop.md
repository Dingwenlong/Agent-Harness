# 技能记忆与 Learning Loop

规格编号：API-003
规格类型：接口
版本：7
主规格：[主规格文件](主规格文件.md)

---

## 用途

本规格实现 [主规格所引的 Design_v2.txt](主规格文件.md#设计依据与配图) 的第三层技能记忆（`skill_sop`）。技能学习只在 DSH Daemon 内运行。`SkillLearningWorker` 将 Hermes 的技能编写与复盘规则用于项目自己的提炼提示，经项目模型路由生成草稿。DSH 提供命令、审批界面和按需加载入口，`@agent/skill-learning-core` 管理学习队列、版本和发布。

1. **开源生态兼容的文件系统三区权威存储**：技能正文、辅助参考（`references/`）与脚本（`scripts/`）以标准 `agentskills.io` 目录格式存于本地三区（`skills/drafts/`、`skills/active/`、`skills/archive/`），支持在编辑器或 Git 中维护。符合本规格清单和章节要求的社区包可直接导入；含 Hermes 专用工具的步骤须映射到当前领域获准的 DSH 工具，脚本依赖按目标执行环境核对。
2. **SQLite 治理与检索引擎**：在共用的 `boss_profile.db` 中管理草稿审批状态机、版本 Diff、执行成功率与衰退告警、FTS5 检索索引，并向 [API-001](Nanny%20学习与%20Boss%20画像.md) 的 `boss_memories (memory_type = 'skill_sop')` 同步轻量激活指针，统一三层记忆视图。
3. **双通道提炼 + 草稿先行审批**：高价值复杂任务获正向确认后后台自动提炼/补坑（Patch-Before-Create），同时支持用户显式 `/learn` 即时抽取；所有自动生成或修订先落 `drafts/`，经用户预览步骤与 Diff 一键批准后才原子发布至 `active/`。
4. **按领域三层渐进式揭露 + 安全不越权**：严禁全量塞入 System Prompt，通过自定义 DSH `ctx.skills` Provider 向 Leader / Worker 做 `Level 0 清单 -> Level 1 正文 -> Level 2 附件/脚本` 渐进式加载；任何技能脚本执行仍严格受 [API-002](角色编排与领域隔离.md) `PolicyGuardEngine` 与权限预设约束，绝不借技能提权。

---

## 调用定义

### 1. 文件三区与洋葱分层（共用统一 DSH Daemon）

```text
<workspace_data>/skills/                         <-- 技能正文与附件权威源 (agentskills.io 标准)
├── drafts/<domain>/<slug>/SKILL.md              <-- 待审批草案（绝不对模型可见）
├── active/<domain>/<slug>/                      <-- 已批准 或 手动拷入的生效技能包
│   ├── SKILL.md                                 <-- YAML Frontmatter + When to Use / Procedure / Pitfalls / Verification
│   ├── references/                              <-- Level 2 按需读取参考资料
│   └── scripts/                                 <-- Level 2 辅助脚本（执行受 API-002 PolicyGuardEngine 拦截）
└── archive/<domain>/<slug>/v<N>/                <-- 覆盖/归档前的整包不可变快照（一键回滚依据）

+---------------------------------------------------------------------------+
| Persistent DSH Server / Daemon (Unified Background Gateway)               |
|                                                                           |
|  +---------------------------------------------------------------------+  |
|  | dsh-plugin-skill-learning (Cordis Adapter - API-003)                |  |
|  | - 注册自定义 ctx.skills Provider（按 domain 过滤 + 防重复加载）     |  |
|  | - 注册 /learn 与 /<slug> 命令、审批卡片 Slot、技能管理侧栏 Slot     |  |
|  | - 订阅 API-001 正负反馈与 API-002 任务终态，投递学习队列            |  |
|  +----------------------------------+----------------------------------+  |
|                                     | 纯 TypeScript 接口（零 Cordis 依赖） |
|  +----------------------------------v----------------------------------+  |
|  | @agent/skill-learning-core                                          |  |
|  | - SkillRegistryService  (三区文件原子迁徙 + sha256 对账 + 渐进式读取)|  |
|  | - SkillLearningWorker   (串行 Reflect/Crystallize/Refine 草案引擎)  |  |
|  | - SkillExecutionTracker (复用统计 + 连续失败衰退告警 + 坑点回流)    |  |
|  +----------------+-------------------------+--------------------------+  |
|                   |                         |                             |
|       三区磁盘目录读写             SQLite WAL (boss_profile.db)           |
|       skills/{drafts,active,archive}   skills / skill_versions / fts5     |
+---------------------------------------------------------------------------+
```

### 2. 核心时序分工（Learning Loop 五阶段映射）

| Learning Loop 阶段 | 发起方 | 调用接口 | 具体动作 |
| --- | --- | --- | --- |
| **Observe（观察）** | 适配层监听 `API-001` 与 `API-002` | `SkillLearningWorker.enqueueJob` | 通过 `API-001` 的 `feedback:ingested` 事件与 `listFeedbackEventsSince` 游标订阅已落盘的人类反馈（不依赖画像是否升版）：高价值任务首次获人类正向确认（`deliverable_adopt` / `message_thumbs_up`），或复用技能踩坑修复/失败时，幂等投递 `skill_learning_jobs`；用户发 `/learn` 时立即投递 `explicit_learn` 作业。 |
| **Reflect & Crystallize（反思与沉淀）** | `SkillLearningWorker`（串行单队列） | `processNextLearningJob` | 以 `skill_fts` 检索同领域相似技能，把来源材料与命中技能交给 [API-006](多模型路由与凭据治理.md) 的 `skill_learning` 模型槽。按下文编写规则形成新 `SKILL.md` 草稿，或针对原技能的修订草稿及 Unified Diff。`SkillLearningWorker` 将草稿写入 `skills/drafts/<domain>/<slug>/`，计算 `bundle_sha256` 后推送审批卡片。 |
| **Approve / Sync（审批与外部同步）** | 用户点击审批卡片 / Daemon 启动恢复 | `approveDraft` / `reconcilePendingPublishAndDrafts` / `syncFromFilesystem` | 批准时先冻结原草案整包，在冻结副本上校验 `expectedBundleSha256` 后执行**落盘新版不可变归档快照 `archive/.../v<N>/` → 原子切换 `active/` → SQLite 事务提交 + 调用 `API-001` `syncSkillMemoryPointer`**；启动时先运行 `reconcilePendingPublishAndDrafts()` 恢复中断发布，再运行 `syncFromFilesystem()` 同步外部编辑器改动与社区拷入技能。 |
| **Reuse（渐进式复用）** | Leader / Worker / 巡检 Boss（DSH `ctx.skills`） | `listCatalog` -> `readSkillBody` -> `readSkillAsset` | 三个入口均经 `sessionId` 在服务端核验真实 `(role, domain, permissionPreset)`：Level 0 仅注入 `domain IN ('global', 当前领域)` 的 `active` 短目录（巡检 Boss 强制锁定 `active + read_only` 且不可绕过）；命中后 Level 1 读正文并记 `skill_executions`；需要时 Level 2 读 `references/` 或经 `API-002` + `API-005` 策略检查后执行 `scripts/`。 |
| **Execute & Refine（执行反馈与进化）** | 会话结束 / 连续失败监控 | `SkillExecutionTracker.recordOutcome` | 更新成功/失败计数；若 `consecutive_failures >= 2` 自动标 `degraded` 告警；若本次修复了新坑，自动回流 `Reflect` 生成追加 `## Pitfalls` 的修订草案。 |

### 3. TypeScript 服务接口契约（`@agent/skill-learning-core`）

```ts
export type SkillStatus = 'draft' | 'active' | 'degraded' | 'archived' | 'missing_on_disk';
export type SkillRiskLevel = 'read_only' | 'workspace_write' | 'external_action';
export type SkillSource = 'auto_crystallize' | 'explicit_learn' | 'manual_import';

export interface SkillRegistryService {
  /** Daemon 启动第 1 步：依据发布事务标记恢复中断的目录切换与草案状态（先于 syncFromFilesystem 执行，幂等不重复升版） */
  reconcilePendingPublishAndDrafts(): Promise<SkillReconcileReport>;
  /** Daemon 启动第 2 步（或外部变更触发）：扫描 active/ 目录与 SQLite 对账，为新导入/手改版本立即落盘不可变 archive 快照 */
  syncFromFilesystem(): Promise<SkillSyncReport>;
  /** Level 0 渐进式目录：服务端核验 sessionId 真实角色与领域，巡检 Boss 强制锁定 active + maxRiskLevel */
  listCatalog(query: SkillCatalogQuery): Promise<SkillCatalogItem[]>;
  /** Level 1 正文加载：服务端复核 sessionId 领域与风险边界，读取 SKILL.md 并开启一次执行追踪 */
  readSkillBody(input: ReadSkillBodyInput): Promise<SkillBodyResponse>;
  /** Level 2 附件加载：服务端复核 sessionId 授权与防路径穿越，读取技能包内 references/ 或 scripts/ */
  readSkillAsset(input: ReadSkillAssetInput): Promise<SkillAssetResponse>;
  /** 审批通过草案：校验 expectedBundleSha256 防覆盖掉包 -> 落盘不可变 archive/v<N>/ -> 原子切换 active/ -> 提交 SQLite 与 syncSkillMemoryPointer */
  approveDraft(input: ApproveSkillDraftInput): Promise<SkillMutationResult>;
  /** 驳回草案：清理 drafts/ 目录并将该版本标记 rejected */
  rejectDraft(input: RejectSkillDraftInput): Promise<SkillMutationResult>;
  /** 软归档生效技能：核验 archive/ 快照存在后移除 active/ 目录并停用 skill_sop 指针，不物理硬删 */
  archiveSkill(input: ArchiveSkillInput): Promise<SkillMutationResult>;
  /** 从 archive/.../v<targetVersion>/ 不可变整包快照原子回滚（覆盖正文、references 与 scripts） */
  rollbackSkillVersion(input: RollbackSkillInput): Promise<SkillMutationResult>;
  /** 技能管理面板查询（含草稿、已衰退、归档及成功率指标） */
  listSkillsForManagement(filter?: SkillManageFilter): Promise<SkillManagementListResponse>;
}

export interface SkillLearningWorker {
  /** 投递后台反思作业（高价值任务正向信号、技能失败修订或显式 /learn） */
  enqueueJob(input: EnqueueLearningJobInput): Promise<EnqueueJobResult>;
  /** Daemon 启动恢复残留 processing 作业并按 job_seq 串行消费 */
  start(): Promise<void>;
  stop(): Promise<void>;
  /** 单步消费最小未完成 job_seq（便于集成测试与确定性验收） */
  processNextLearningJob(): Promise<ProcessLearningJobResult | null>;
}

export interface SkillExecutionTracker {
  /** 更新一次技能复用的终态结果与坑点记录；触发连续失败衰退告警或自动补坑作业 */
  recordOutcome(input: RecordSkillOutcomeInput): Promise<SkillOutcomeResult>;
}
```

### 4. DSH Cordis 插件挂载点清单（`dsh-plugin-skill-learning`）

| 能力 | DSH 挂载方式 / 位置 | 行为约束 |
| --- | --- | --- |
| 渐进式技能注册表 | 自定义 `ctx.skills` Provider（基于 `@deepseek-ai/dsh-skill` + `@deepseek-ai/dsh-tool-skill`） | Level 0 `<available_skills>` 仅含 `domain IN ('global', session.domain)` 且 `status = 'active'` 技能（`Jobber` 默认不注入技能目录）；用户通过 `/<slug>` 显式调用时遵循 DSH 防重复加载规则。 |
| 显式学习命令 | 注册 `/learn` Slash Command | 支持 `/learn`（提炼当前会话近期成功流程）与 `/learn <local_path>`（从本地操作手册/资料目录提炼 SOP 草案）。 |
| 草稿审批卡片 | DSH Web Client Card / Modal Slot | 展示目标领域、风险等级（高亮是否含 `scripts/`）、完整 `SKILL.md` 预览及（修订时）Unified Diff，提供 `[批准生效]`、`[编辑后批准]`、`[驳回]` 按钮。 |
| 技能管理与衰退提示 | DSH Web Client Sidebar / Toast Slot | 按领域展示技能清单、成功/失败统计、衰退警告横幅、以及 `[回滚版本]` / `[归档]` 快捷入口。 |
| 脚本执行安全门控 | 复用 `API-002` `PolicyGuardEngine` + `DelegationOrchestrator` | 技能引用的 `scripts/*` 执行时与普通命令同等过 `PolicyGuardEngine`；高风险或批处理脚本强制路由至 `Jobber executor`。 |

---

## 请求

### 1. 标准 `SKILL.md` 规范（对齐 `agentskills.io` / Hermes / DSH）

```markdown
---
name: finance-invoice-crossborder-audit
description: 跨境发票月度核对标准流程，适用于多币种票据查重与税率核验
version: 1
domain: finance
task_types: [reconciliation, invoice_audit]
risk_level: read_only
user-invocable: true
---

# 跨境发票月度核对流程

## When to Use
当需要核对多币种跨境报销发票、校验重复报销或核验汇率口径时使用。

## Procedure
1. 读取原票目录清单（只读），按票号与金额建立索引。
2. 派发 consultant Jobber 核对当月官方中间价汇率。
3. 标记重复票号与汇率偏差超过 1% 的条目并生成核对报告。

## Pitfalls
- PDF 扫描件中发票代码常含前导零，比对前需统一转字符串避免数值截断。

## Verification
确认每条可疑项均附原票文件名与页码，且总金额与财务汇总表一致。
```

### 2. 核心请求 DTO

```ts
export interface SkillCatalogQuery {
  /** 可信会话 ID：服务端通过 API-002 RoleSessionService 复核真实 role/domain，不盲信调用方自报 */
  sessionId: string;
  role: 'boss' | 'leader' | 'worker' | 'jobber';
  domain: string;                   // Leader 领域、Worker 继承/预设领域、巡检 Boss 领域或 'global'
  /** 可选最大风险上限（服务端按显式序 rank: read_only=1 < workspace_write=2 < external_action=3 映射 IN 集合过滤，严禁字符串 <= 比较）；巡检 Boss 根会话强制锁定 'read_only' */
  maxRiskLevel?: SkillRiskLevel;
  /** 默认 false；仅人工交互会话显式 /<slug> 调用允许带警告加载 degraded，巡检 Boss 永远禁止 */
  includeDegradedForSlash?: boolean;
}

export interface ReadSkillBodyInput {
  sessionId: string;
  turnId: string;
  domain: string;
  slug: string;
  loadTrigger: 'model_progressive' | 'slash_command';
}

export interface ReadSkillAssetInput {
  /** 必填可信会话 ID：服务端复核该会话有权访问目标技能（领域、状态与风险上限），禁止凭 skillId 越权读取 */
  sessionId: string;
  skillId: string;
  /** 仅允许 'references/' 或 'scripts/' 下的相对路径，禁止 '..' 与绝对路径 */
  relativePath: string;
}

export interface EnqueueLearningJobInput {
  jobId: string;                    // 幂等键，如 `learn:${sessionId}:${turnId}`
  triggerMode: 'auto_reflect' | 'explicit_learn' | 'failure_refine';
  sourceSessionId: string;
  sourceEventSeq?: number;          // 关联 API-001 feedback_events.event_seq
  domain: string;                   // 'global' 或已注册领域
  targetSkillId?: string;           // failure_refine 时指定待修补的技能
  /** 观察到的执行步骤、工具/Jobber 摘要、报错修复轨迹，或 /learn 指定的本地参考路径 */
  observedTrace: {
    taskSummary: string;
    stepCount: number;
    hadErrorRecovery: boolean;
    stepsSummary: string[];
    referencePaths?: string[];
    userHint?: string;
  };
}

export interface ApproveSkillDraftInput {
  skillId: string;
  draftVersion: number;
  /** 必填：用户审批卡片预览时的整包内容摘要（覆盖 SKILL.md + references/* + scripts/*），防止审批瞬间草案被新合并覆盖 */
  expectedBundleSha256: string;
  approvedByActor: 'human';
  /** 若用户在审批卡片中微调了 Markdown 正文，批准前先验证未编辑原草案的 expectedBundleSha256，再将编辑结果落入不可变暂存包重算最终摘要后发布 */
  editedMarkdown?: string;
}

export interface RejectSkillDraftInput {
  skillId: string;
  draftVersion: number;
  reason?: string;
}

export interface ArchiveSkillInput {
  skillId: string;
  reason?: string;
}

export interface RollbackSkillInput {
  skillId: string;
  targetVersion: number;
  reason?: string;
}

export interface RecordSkillOutcomeInput {
  executionId: string;
  outcome: 'succeeded' | 'failed' | 'abandoned';
  feedbackEventSeq?: number;
  pitfallNote?: string;
}
```

---

## 响应

```ts
export interface SkillCatalogItem {
  skillId: string;
  slug: string;
  domain: string;
  name: string;
  description: string;
  activeVersion: number;
  riskLevel: SkillRiskLevel;
  hasScripts: boolean;
  status: 'active' | 'degraded';
}

export interface SkillBodyResponse {
  executionId: string;              // 本次复用追踪 ID，供结束后上报 outcome
  skillId: string;
  slug: string;
  version: number;
  status: 'active' | 'degraded';
  degradedWarning?: string;         // 若为 degraded，提示模型谨慎验证并建议修订
  markdownBody: string;             // 完整 SKILL.md 内容
  availableAssets: string[];        // Level 2 可按需读取的 references/* 与 scripts/* 列表
}

export interface SkillAssetResponse {
  skillId: string;
  relativePath: string;
  content: string;
  truncated: boolean;
}

export interface SkillDraftReadyEvent {
  skillId: string;
  slug: string;
  domain: string;
  draftVersion: number;
  /** 整包摘要（覆盖 SKILL.md + references/* + scripts/*），前端点击批准时必须回传 expectedBundleSha256 */
  bundleSha256: string;
  mode: 'new_skill' | 'refine_existing';
  baseVersion: number | null;
  riskLevel: SkillRiskLevel;
  hasScripts: boolean;
  changeSummary: string;
  markdownPreview: string;
  diffPatchText: string | null;     // 修订已有技能时附 Unified Diff
}

export interface SkillMutationResult {
  committed: boolean;
  skillId: string;
  slug: string;
  domain: string;
  previousStatus: SkillStatus | null;
  newStatus: SkillStatus;
  activeVersion: number;
  archiveRelativeDir?: string;
  bossMemoryId?: string;
}

export interface SkillSyncReport {
  scannedActiveCount: number;
  importedNewSlugs: string[];       // 社区/手动直接拷入的新技能
  updatedEditedSlugs: string[];     // 外部编辑器手改并已自动重算 sha256 与 FTS5 的技能
  markedMissingSlugs: string[];     // 磁盘上被删除、已标 missing_on_disk 的技能
  invalidSkipped: Array<{ path: string; reason: string }>;
}

export interface SkillOutcomeResult {
  executionId: string;
  skillId: string;
  successCount: number;
  failureCount: number;
  consecutiveFailures: number;
  transitionedToDegraded: boolean;
  queuedRefineJobId?: string;
}
```

---

## 业务规则

### 1. 双通道提炼与防垃圾技能准入门槛

**提炼提示复用 Hermes 的编写规则**，从已验证的操作中写出适用条件、可重复的步骤、坑点和验证方法。先检查同领域是否已有同类技能，优先修订原步骤。单次任务的叙述、临时缺少依赖或偶发超时不写成长期规则；若修复过程验证了可重复的方法，可将该方法写入草稿。

**项目决定何时学习**，自动提炼、显式 `/learn` 和复用补坑均按下表取材。模型输出只作为新建或修订草稿，审批、发布和加载由本地服务执行。

| 触发通道 | 准入条件 | 动作结果 |
| --- | --- | --- |
| **自动提炼（`auto_reflect`）** | 同时满足：① 来源为 `leader` 或 `worker` 会话（不直接从 `jobber` 触发）；② 通过 `API-001` 的 `feedback:ingested` / `listFeedbackEventsSince` 游标捕获人类正向确认（`deliverable_adopt` / `message_thumbs_up`，**即使首次采用尚未触发 `API-001` 画像升版亦可进入**），并在**同一 SQLite 事务**内按 `(source_event_seq, trigger_mode, COALESCE(target_skill_id, ''))` 唯一去重入队与推进 `skill_learning_cursors` 游标；③ 达复杂度门槛（默认 `stepCount >= 3` **或** `hadErrorRecovery === true` **或** 同类流程成功 `>= 2` 次）。 | 先查同领域 `skill_fts`：命中相似技能则生成**修订草案**（补 `## Pitfalls` / 精炼 `## Procedure`）；未命中则生成新技能草案至 `drafts/`，计算 `bundle_sha256` 推送审批卡片。未达门槛或材料仅含一次性情况且没有可复用步骤时，记 `skipped_low_value`。 |
| **显式学习（`explicit_learn` / `/learn`）** | 人类主动调用 `/learn`（可附本地文件路径或目录）。 | 跳过复杂度门槛，立即抽取结构化 `SKILL.md` 草案至 `drafts/` 并推送审批卡片（仍须人工确认后才激活）。 |
| **复用补坑（`failure_refine`）** | 执行某条 `active` 技能时发生报错后修复成功，或用户点踩并留备注说明步骤缺陷。 | 锁定 `target_skill_id`，基于当前 `active` 正文生成针对性修补草案与 Unified Diff，避免同类坑点重复发生。 |

### 2. 草稿先行与两阶段原子发布（文件系统 + SQLite 零双写漂移）

- **草稿不可见与预览防掉包原则**：所有处于 `drafts/` 目录、状态为 `draft` 的技能**绝不进入** `ctx.skills` Level 0 目录；同一技能允许**当前 `active` 版继续服务 + 最多 1 份 `draft` 修订版等待审批**。当新反思覆盖更新现有待审草案时，重新计算覆盖正文、附件与脚本的整包 `bundle_sha256`；调用 `approveDraft` 时强制核对 `expectedBundleSha256`，不一致直接返回 `ERR_DRAFT_STALE_CONFLICT` 并刷新最新 Diff 卡片，防止批准瞬间内容被静默替换。
- **激活即保留不可变整包快照（彻底解决外部编辑覆盖回滚源的问题）**：
  - 任何版本 `vN` 成为 `active` 时（无论是经 `approveDraft` 发布、`manual_import` 导入，还是 `external_fs_edit` 外部手改），都**立即在 `skills/archive/<domain>/<slug>/v<N>/` 落盘一份不可变整包快照**（完整复制 `SKILL.md`、`references/`、`scripts/` 并记录 `bundle_sha256` 与 `archive_relative_dir`）。
  - 因此，即使用户随后在外部编辑器直接覆写甚至删除了 `active/` 目录，历史任意版本 `v<N>` 的原始正文与全部附件始终完整保留在 `archive/` 中，回滚 100% 可还原且可核对摘要。
- **批准发布顺序与两阶段恢复（Crash-Safe，先冻结原草案整包、在冻结副本上验摘要，零 TOCTOU 窗口）**：
  1. **先冻结整包再验摘要**：将当前 `drafts/<domain>/<slug>/`（含 `SKILL.md`、`references/*`、`scripts/*`）整体复制到独立的不可变暂存目录，并在该**已冻结的暂存副本**上重算整包摘要校验 `expectedBundleSha256`（彻底消除先查 `drafts/` 后拷贝之间的附件变动 TOCTOU 窗口）；校验通过后若传入 `editedMarkdown`，仅在该独立暂存副本内写入编辑后正文并重算最终 `publishedBundleSha256`；后续归档、迁入 `active/` 与 SQLite 落库全部基于这一份冻结暂存包；
  2. 校验 YAML Frontmatter、必填四段（`When to Use / Procedure / Pitfalls / Verification`）及无路径穿越，在 SQLite 写入 `skill_versions.state = 'publishing'` 中间态标记，确保崩溃后能区分“正在发布”与“用户手动拷入”；
  3. 先把该不可变暂存包完整落盘至 `archive/<domain>/<slug>/v<newVersion>/`（**绝不覆写任何已存在的 `v<N>` 历史归档目录**），再通过同盘原子目录切换将其迁入 `active/<domain>/<slug>/` 并清理对应 `drafts/`；
  4. 在**单个 SQLite 事务**内：旧版本行置 `superseded`、新版本行置 `active`、更新 `skills` 与 `skill_fts`（写入共享 CJK 2-gram + 1-gram `search_tokens`），并调用 `API-001` 的 `BossProfileService.syncSkillMemoryPointer` 更新 `skill_sop` 指针（数据库复合外键与显式 `IS NOT NULL` 强制 `boss_memory_type = 'skill_sop'`，绝不触碰偏好 `profile_versions`）。
  5. Daemon 启动恢复固定先执行 `reconcilePendingPublishAndDrafts()`（完成或回滚中断的 `publishing` 记录，幂等不重复升版、不误记 `manual_import`），再执行 `syncFromFilesystem()` 扫描外部编辑与社区拷入技能。

### 3. 三层渐进式揭露与领域隔离（与 `API-001` / `API-002` 无缝边界）

- **与 `API-001` 防重复注入边界**：`API-001` 的 `resolveTurnContext` **仅**读取 `boss_memories.memory_type = 'episodic_preference'` 注入 `PromptContext`；`memory_type = 'skill_sop'` 仅作 Boss 三层记忆统一索引指针，由 `syncSkillMemoryPointer` 独立维护，**绝不**参与 `API-001` 偏好回滚，也**绝不**把技能正文塞入 `PromptContext`，统一走 DSH `ctx.skills` 三层渐进式揭露：
  - **全入口服务端鉴权**：`listCatalog`、`readSkillBody`、`readSkillAsset` 均必须通过 `sessionId` 查询 `API-002` `RoleSessionService.getSession(sessionId)` 获取真实 `(role, domain, permissionPreset)` 并在服务端强校验，不采信调用方自报。
  - **Level 0**：向 `Leader`、`Worker` 及隔离巡检 `Boss` 暴露 `domain IN ('global', session.domain)` 且 `status = 'active'` 的 `(slug, name, description)` 清单（`Jobber` 仅短期工作记忆，不暴露技能目录）；风险过滤**严格按显式序映射**（`read_only: 1, workspace_write: 2, external_action: 3` -> SQL 显式 `risk_level IN (...)`，**严禁**用 SQL 字符串 `risk_level <= ?` 字典序比较导致 `'external_action' <= 'read_only'` 误放行！）；对巡检 `Boss` 根会话在目录、正文、附件三入口**始终强制 `status = 'active' AND risk_level = 'read_only'`** 且**严禁继承人工 `/<slug>` 加载 `degraded` 技能的例外**；已获人类批准的 `workspace_write` 技能仅由 `API-004` Runner 创建的受限执行会话按冻结 `(frozen_skill_id, frozen_skill_version, frozen_skill_bundle_sha256)` 校验加载。
  - **Level 1**：模型触发 `skill` 工具或用户输入 `/<slug>` 时按需加载正文，遵循 DSH `@deepseek-ai/dsh-tool-skill` 防重复加载规则。
  - **Level 2**：任务需要参考模板或脚本时按需读取 `references/*` 或定位 `scripts/*`。
- **中文与英文共享 FTS5 规范化分词**：`skill_fts`（与 `API-007` `knowledge_chunks_fts` 共享同一纯 TS 函数 `cjkNormalizeForFts`）使用 SQLite 内建 `tokenize = 'unicode61'`，索引时将中文字段按连续 CJK 片段展开为**空格分隔的 2-gram + 1-gram** 写入 `search_tokens`（英文/数字保留原词）；查询时连续 `>= 2` 字中文词组按 2-gram `AND` 检索，单字按 1-gram 检索，确保零 C 扩展依赖即可精准命中如“报销”“发票核对”等双字短词与长词组。
- **安全不越权硬规则**：技能属于操作指导而非权限凭证。技能引用的任何工具或 `scripts/*` 执行，均须通过 [API-002](角色编排与领域隔离.md) `PolicyGuardEngine.evaluateToolCall` 校验并路由至 [API-005](运行环境与沙箱路由.md) 隔离沙箱（含受保护子目录拒绝落实）；若当前领域包禁止某路径写入或禁止终端命令，即便 `SKILL.md` 写了该步骤也必须 `deny` 或 `ask`。

### 4. 复用反馈、衰退告警与软归档回滚

- **连续失败衰退阈值**：某条 `active` 技能若 `consecutive_failures >= 2`（可配置），自动转为 `status = 'degraded'`：不再向模型静默推荐，仅在用户显式 `/<slug>` 调用时附带 `degradedWarning` 提示，并在前端提示用户修订或回滚；只要修订发布新版或回滚到健康旧版，`consecutive_failures` 清零并恢复 `active`。
- **软归档与一键回滚（写一次不可变快照原则）**：已有 `archive/<domain>/<slug>/v<N>/` 快照**永久只读、绝不覆写**。调用 `archiveSkill` 时先核对 `active/` 摘要是否等于当前 `v<active_version>` 的 `bundle_sha256`（若检测到尚未同步的外部手改，则先生成新版本 `v<active_version + 1>` 并落盘不可变快照至 `archive/.../v<N+1>/`），随后移除 `active/` 目录、置 `status = 'archived'` 并停用对应的 `boss_memories` 指针；调用 `rollbackSkillVersion(skillId, targetVersion)` 时同样先对未登记改动升版留底，再**复制**（不移动、不破坏原快照）`archive/.../v<targetVersion>/` 到新版 `archive/.../v<newVersion>/` 并原子切换进 `active/`，刷新索引。

---

## 异常

| 异常场景 | 处理策略 | 错误码 / 状态 |
| --- | --- | --- |
| `SKILL.md` 缺少合法 YAML Frontmatter、必填章节缺失或 `slug` 非法 | 草案生成/外部同步阶段拒绝入库，在 `SkillSyncReport.invalidSkipped` 记录具体原因，不污染 `active` 技能目录。 | `ERR_INVALID_SKILL_MANIFEST` |
| `readSkillAsset` 或技能包内引用包含 `..`、符号链接逃逸或绝对路径 | 路径规范化后校验严格位于对应技能根目录内，越界立即拒绝。 | `ERR_PATH_TRAVERSAL` |
| 非人类来源尝试调用 `approveDraft` | 强制 `approvedByActor === 'human'` 门控，杜绝 Agent 自批自用未审核 SOP。 | `ERR_HUMAN_APPROVAL_REQUIRED` |
| 同一技能同时尝试创建第二份待审草案，或用户批准旧卡片时草案已被新反思覆盖 | 由 `idx_skill_versions_single_draft` 约束保护：新提炼合并覆盖现有未审草案并更新 `bundle_sha256`；旧卡片点击批准因 `expectedBundleSha256` 不匹配被拒绝并强制展示新 Diff。 | `ERR_DRAFT_STALE_CONFLICT` |
| 文件移入 `active/` 成功但 SQLite 事务失败（或中途断电连续重启） | Daemon 启动先运行 `reconcilePendingPublishAndDrafts()` 依据 `publishing` 中间态完成幂等提交或安全回退，再执行 `syncFromFilesystem()`，确保连续重启不重复升版、不误判为 `manual_import`；`skill_learning_jobs` 残留 `processing` 自动复位为 `pending` 续跑。 | 两阶段确定性恢复 |
| 外部编辑器手动删除了某个 `active/` 技能目录 | 对账标为 `missing_on_disk` 并从 Level 0 目录移除，保留 `archive/` 历史允许用户一键恢复，不触发运行时崩溃。 | `status = 'missing_on_disk'` |
| 技能正文指示执行越权脚本或写入受保护路径 | `API-002` `PolicyGuardEngine` 按 Deny-Wins 拦截，执行记为 `failed` 并记录 `policy_audit_logs`。 | `ERR_ROLE_PERMISSION_DENIED` |

---

## 依赖

### 1. SQLite 增量 DDL（与 `API-001`、`API-002` 共用 `boss_profile.db`，WAL 模式，零表名冲突）

```sql
-- 1. 技能主注册与治理状态表（STRICT + 显式 NOT NULL 主键 + 复合外键锁定 boss_memory_type = 'skill_sop'）
CREATE TABLE IF NOT EXISTS skills (
  skill_id               TEXT    PRIMARY KEY NOT NULL,
  slug                   TEXT    NOT NULL,
  domain                 TEXT    NOT NULL DEFAULT 'global',
  name                   TEXT    NOT NULL,
  description            TEXT    NOT NULL,
  risk_level             TEXT    NOT NULL DEFAULT 'read_only' CHECK (risk_level IN (
                           'read_only', 'workspace_write', 'external_action'
                         )),
  has_scripts            INTEGER NOT NULL DEFAULT 0 CHECK (has_scripts IN (0, 1)),
  status                 TEXT    NOT NULL CHECK (status IN (
                           'draft', 'active', 'degraded', 'archived', 'missing_on_disk'
                         )),
  active_version         INTEGER NOT NULL DEFAULT 0 CHECK (active_version >= 0),
  pending_draft_version  INTEGER CHECK (pending_draft_version IS NULL OR pending_draft_version >= 1),
  relative_dir           TEXT    NOT NULL,
  content_sha256         TEXT    NOT NULL,
  bundle_sha256          TEXT    NOT NULL, -- 覆盖 SKILL.md + references/* + scripts/* 的规范化整包摘要
  source                 TEXT    NOT NULL CHECK (source IN (
                           'auto_crystallize', 'explicit_learn', 'manual_import'
                         )),
  success_count          INTEGER NOT NULL DEFAULT 0 CHECK (success_count >= 0),
  failure_count          INTEGER NOT NULL DEFAULT 0 CHECK (failure_count >= 0),
  consecutive_failures   INTEGER NOT NULL DEFAULT 0 CHECK (consecutive_failures >= 0),
  boss_memory_id         TEXT,
  boss_memory_type       TEXT    CHECK (
                           (boss_memory_id IS NULL AND boss_memory_type IS NULL)
                           OR (boss_memory_id IS NOT NULL AND boss_memory_type IS NOT NULL AND boss_memory_type = 'skill_sop')
                         ),
  created_at             TEXT    NOT NULL,
  updated_at             TEXT    NOT NULL,
  UNIQUE (domain, slug),
  FOREIGN KEY (boss_memory_id, boss_memory_type)
    REFERENCES boss_memories(memory_id, memory_type)
) STRICT;

CREATE INDEX IF NOT EXISTS idx_skills_catalog_lookup
  ON skills (status, domain);

-- 2. 技能版本历史、草稿 Diff 与不可变归档快照路径表（UNIQUE 三元组支撑 API-004 冻结技能复合外键）
CREATE TABLE IF NOT EXISTS skill_versions (
  skill_id               TEXT    NOT NULL REFERENCES skills(skill_id),
  version                INTEGER NOT NULL CHECK (version >= 1),
  state                  TEXT    NOT NULL CHECK (state IN (
                           'draft', 'publishing', 'active', 'superseded', 'rejected', 'archived', 'rolled_back'
                         )),
  change_source          TEXT    NOT NULL CHECK (change_source IN (
                           'auto_crystallize', 'auto_refine', 'explicit_learn',
                           'manual_import', 'external_fs_edit', 'rollback'
                         )),
  change_summary         TEXT    NOT NULL,
  diff_from_version      INTEGER CHECK (diff_from_version IS NULL OR diff_from_version >= 1),
  diff_patch_text        TEXT,
  content_sha256         TEXT    NOT NULL,
  bundle_sha256          TEXT    NOT NULL,
  archive_relative_dir   TEXT, -- 成为 active 时必须同步落盘不可变整包快照并填此路径
  approved_by_actor      TEXT    CHECK (approved_by_actor IS NULL OR approved_by_actor IN ('human', 'system')),
  created_at             TEXT    NOT NULL,
  approved_at            TEXT,
  PRIMARY KEY (skill_id, version),
  UNIQUE (skill_id, version, bundle_sha256),
  CHECK (
    (state = 'active' AND archive_relative_dir IS NOT NULL)
    OR (state != 'active')
  )
) STRICT;

-- 同一技能最多 1 个 active 版本，且允许同时并行存在最多 1 个待审 draft 版本
CREATE UNIQUE INDEX IF NOT EXISTS idx_skill_versions_single_active
  ON skill_versions (skill_id)
  WHERE state = 'active';

CREATE UNIQUE INDEX IF NOT EXISTS idx_skill_versions_single_draft
  ON skill_versions (skill_id)
  WHERE state = 'draft';

-- 3. Learning Loop 串行提炼与补坑作业队列（含按来源事件去重索引）
CREATE TABLE IF NOT EXISTS skill_learning_jobs (
  job_seq                INTEGER PRIMARY KEY AUTOINCREMENT,
  job_id                 TEXT    NOT NULL UNIQUE,
  trigger_mode           TEXT    NOT NULL CHECK (trigger_mode IN (
                           'auto_reflect', 'explicit_learn', 'failure_refine'
                         )),
  source_session_id      TEXT    NOT NULL REFERENCES role_sessions(session_id),
  source_event_seq       INTEGER REFERENCES feedback_events(event_seq),
  domain                 TEXT    NOT NULL DEFAULT 'global',
  target_skill_id        TEXT    REFERENCES skills(skill_id),
  payload_json           TEXT    NOT NULL,
  status                 TEXT    NOT NULL DEFAULT 'pending' CHECK (status IN (
                           'pending', 'processing', 'draft_created',
                           'skipped_low_value', 'failed_retryable', 'dead_letter'
                         )),
  retry_count            INTEGER NOT NULL DEFAULT 0 CHECK (retry_count >= 0),
  last_error             TEXT,
  created_at             TEXT    NOT NULL,
  processed_at           TEXT
) STRICT;

CREATE INDEX IF NOT EXISTS idx_skill_jobs_queue
  ON skill_learning_jobs (status, job_seq);

-- 防同一人类反馈事件换 job_id 重复入队
CREATE UNIQUE INDEX IF NOT EXISTS idx_skill_jobs_feedback_dedup
  ON skill_learning_jobs (source_event_seq, trigger_mode, COALESCE(target_skill_id, ''))
  WHERE source_event_seq IS NOT NULL;

-- 3b. Learning Loop 反馈游标表（与 skill_learning_jobs 入队同事务推进）
CREATE TABLE IF NOT EXISTS skill_learning_cursors (
  consumer_id            TEXT    PRIMARY KEY NOT NULL,
  last_event_seq         INTEGER NOT NULL DEFAULT 0 CHECK (last_event_seq >= 0),
  updated_at             TEXT    NOT NULL
) STRICT;

-- 4. 技能复用执行追踪表（复合外键锁定 skill_version 真实存在）
CREATE TABLE IF NOT EXISTS skill_executions (
  execution_id           TEXT    PRIMARY KEY NOT NULL,
  skill_id               TEXT    NOT NULL,
  skill_version          INTEGER NOT NULL CHECK (skill_version >= 1),
  session_id             TEXT    NOT NULL REFERENCES role_sessions(session_id),
  turn_id                TEXT    NOT NULL,
  load_trigger           TEXT    NOT NULL CHECK (load_trigger IN ('model_progressive', 'slash_command')),
  outcome                TEXT    NOT NULL DEFAULT 'running' CHECK (outcome IN (
                           'running', 'succeeded', 'failed', 'abandoned'
                         )),
  feedback_event_seq     INTEGER REFERENCES feedback_events(event_seq),
  pitfall_note           TEXT,
  created_at             TEXT    NOT NULL,
  completed_at           TEXT,
  FOREIGN KEY (skill_id, skill_version) REFERENCES skill_versions(skill_id, version)
) STRICT;

CREATE INDEX IF NOT EXISTS idx_skill_executions_skill
  ON skill_executions (skill_id, created_at);

-- 5. 本地全文检索虚拟表（search_tokens 写入共享 CJK 2-gram + 1-gram 规范化词元，零外部扩展支持中文短词检索）
CREATE VIRTUAL TABLE IF NOT EXISTS skill_fts USING fts5(
  skill_id UNINDEXED,
  domain,
  slug,
  name,
  description,
  body_text,
  search_tokens,
  tokenize = 'unicode61'
);
```

### 2. 运行依赖与 Hermes 规则来源

- **DSH 渐进式技能体系**：复用 `@deepseek-ai/dsh-skill`、`@deepseek-ai/dsh-tool-skill` 与标准 `SKILL.md` 格式（[DSH 技能接口](https://deepseek-harness.github.io/deepseek-harness/en/reference/subsystems/skills) · [Agent Skills 格式规范](https://agentskills.io/specification)）。
- 项目把 `/learn` 的技能编写规则和后台复盘对既有技能、临时故障的判断编入项目提示，工具名称按 DSH 映射。DSH 通过项目模型路由执行提炼，草稿写入本地存储。[技能编写提示](https://github.com/NousResearch/hermes-agent/blob/main/agent/learn_prompt.py) · [后台复盘规则](https://github.com/NousResearch/hermes-agent/blob/main/agent/background_review.py) · [技能格式与使用方式](https://hermesagent.com/docs/user-guide/features/skills)
- **与 `API-001` / `API-002` 衔接**：消费 `API-001` 的人类正向/负向事件，同步轻量指针至 `boss_memories (memory_type = 'skill_sop')`；严格服从 `API-002` 的领域隔离与 `PolicyGuardEngine` 脚本执行门控。

---

## 验收

1. **草稿先行隔离 + 首次采用触发 + 审批防掉包 + 指针同步**
   - 财务 Leader 完成一项 4 步跨境发票核对任务（含 1 次报错修复），用户**首次**点击「采用此版」（此时 `API-001` 仅存证据、未触发画像升版）：验证 `API-003` 通过 `feedback:ingested` / `listFeedbackEventsSince` 游标可靠捕获该事件并自动生成草案 `skills/drafts/finance/crossborder-invoice-audit/SKILL.md` 与 `bundle_sha256`。
   - 验证：批准前调用 `listCatalog`（财务、法务及巡检 Boss）均不可见该草稿；非人类调用 `approveDraft` 被拒（`ERR_HUMAN_APPROVAL_REQUIRED`）；若审批前草案被覆盖更新导致 `expectedBundleSha256` 过期，批准被拒（`ERR_DRAFT_STALE_CONFLICT`）；使用最新摘要批准后，立即在 `archive/.../v1/` 落盘不可变整包快照、原子迁入 `active/`，`boss_memories` 同步存在 `skill_sop` 指针且不改变偏好 `profile_versions`；模拟发布中途连续重启两次，`reconcilePendingPublishAndDrafts()` 仅产生 1 个版本且来源不为 `manual_import`。

2. **三层渐进式揭露 + 全入口服务端鉴权 + 巡检 Boss 只读隔离**
   - 在已打开的财务 Worker 会话 Next Turn 中，验证 Level 0 目录仅注入轻量 `(slug, name, description)`；匹配任务后调用 `readSkillBody` 加载 Level 1 正文并生成 `skill_executions` 记录；带可信 `sessionId` 调用 `readSkillAsset` 读取 `references/tax-rules.md` 成功，跨领域 `sessionId` 或 `../secret.txt` 被拒（`ERR_ROLE_PERMISSION_DENIED` / `ERR_PATH_TRAVERSAL`）。
   - 验证：巡检 Boss 调用 `listCatalog` / `readSkillBody` / `readSkillAsset` 时由服务端强制锁定 `status = 'active' AND risk_level = 'read_only'`（验证 `external_action` 绝不会因字符串比较混入结果，且 `includeDegradedForSlash = true` 无效）；若技能 `scripts/` 试图写入 `API-002` 财务领域包禁止的 `D:/Finance/invoices/**`，被 `PolicyGuardEngine` 与 `API-005` 沙箱子路径拒绝规则双重拦截；验证 `skill_fts` 能精准检索双字中文短词（如“发票”“报销”）与多字词组（如“跨境发票”），且 `skills.boss_memory_id` 禁止指向普通偏好、`skill_executions` 禁止引用不存在的版本、同一 `source_event_seq` 换 `job_id` 无法重复入队。

3. **Patch-Before-Create 修订进化 + 归档快照一键回滚**
   - 仅运行 DSH Daemon。复用财务技能 v1 时，先遇到一次网络超时，随后发现并验证“票号需保留前导零”。用户确认采用后，核对模型调用使用 `API-006` 的 `skill_learning` 槽。只为原技能产生一份 v2 修订草案和 Unified Diff，其中记录票号处理方法，排除偶发超时；审批前财务会话仍加载 v1。
   - 用户批准 v2 后，验证 v1 整包快照已落盘至 `skills/archive/finance/crossborder-invoice-audit/v1/`，`active/` 更新为 v2；调用 `rollbackSkillVersion(..., targetVersion = 1)` 后，`active/` 原子还原为 v1 内容、版本号递增，已打开会话 Next Turn 立即读到回滚后内容。

4. **开源生态互通：社区技能直拷 + 外部编辑器手改后完整回滚原版**
   - 将一个符合 `agentskills.io` 规范的外部技能文件夹直接拷入 `skills/active/global/markdown-polish/`，再在外部编辑器直接覆写已激活财务技能 v1 的 `SKILL.md` 与 `references/tax-rules.md` 并保存，调用 `syncFromFilesystem()`。
   - 验证：`markdown-polish` 自动入库为 `source = 'manual_import', status = 'active'` 并立即留存 `archive/.../v1/` 快照；手改的财务技能检测到 `bundle_sha256` 变更，生成 v2 并落盘 `archive/.../v2/`（`change_source = 'external_fs_edit'`）；此时调用 `rollbackSkillVersion(..., targetVersion = 1)`，验证磁盘上的 `SKILL.md` 与 `references/tax-rules.md` 均 100% 还原为手改前的 v1 内容且摘要一致；若手动删除某 `active` 目录，状态平稳切为 `missing_on_disk` 且可从 `archive/` 恢复。

5. **连续失败衰退告警 + `/learn` 显式通道**
   - 对某条 `active` 技能连续两次记录 `recordOutcome(outcome = 'failed')`，验证 `consecutive_failures = 2` 时状态自动转为 `degraded`，不再出现在默认自动推荐目录中，显式 `/<slug>` 调用返回 `degradedWarning`。
   - 用户在普通 1 步对话后调用 `/learn <本地手册路径>`，验证跳过自动复杂度门槛直接产出 `draft` 审批卡片并推送前端确认。
