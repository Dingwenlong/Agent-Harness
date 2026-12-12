# Boss Heart Beat 与消息网关

规格编号：API-004
规格类型：接口
版本：7
主规格：[主规格文件](主规格文件.md)

---

## 用途

让 [主规格所引的 Design_v2.txt](主规格文件.md#设计依据与配图) 中的 **Boss（蒸馏人）** 从“被动的画像持有者”升级为 **24/7 常驻但不空烧 Token 的主动后台管家**，并通过统一的 **Notify Gateway（消息网关）** 打通移动端触达与审批回执：

1. **两阶段低成本唤醒（网关常驻、模型按需唤醒）**：由常驻 DSH Daemon 驱动周期心跳（`heartbeat_patrol`）与定点排程（`cron_task`）。Stage 1 先执行零 Token 确定性预检（目录变化、衰退技能、待审草稿等），无异动直接静默 `skipped_noop`；命中条件才在独立隔离会话唤醒 Boss，绝不污染桌面主聊天窗口。
2. **默认只读自主 + 写/外部动作挂起审批**：无人值守巡检默认锁定只读边界（可自由调度 `API-002` `consultant` Jobber 或 `API-003` 只读活跃技能）；一旦涉及写文件、改数据或外部动作，自动暂停为 `waiting_approval` 并推交互审批卡片等人类放行；单条成熟任务仅可由人类显式授权放权，且永不突破 `API-002` 声明式 `deny`。
3. **企业微信优先（WebSocket 长连接免公网 IP）+ 多通道抽象**：首版优先落地企业微信智能机器人 WebSocket 长连接（`wss://openws.work.weixin.qq.com`，支持发送 `template_card` 审批卡片并在 5 秒内响应点击回调刷新卡片状态），同步提供桌面端 Approval Inbox 双向同步，并按统一 `NotifyChannelAdapter` 预留飞书（后续版本接入）、SMTP 邮件与短信 P0 兜底通道。
4. **SQLite 权威风控 + 单向导出 `HEARTBEAT.md`**：排程规则、防重入租约锁、每日 Token 预算熔断、静默免打扰时段、告警去重冷却与审批状态全部由 `boss_profile.db` 事务管控，并自动单向导出可读 `HEARTBEAT.md` 供人类随时检视。

---

## 调用定义

### 1. 运行拓扑与洋葱分层（复用统一 DSH Daemon）

```text
+-----------------------------------------------------------------------------+
| External Channels (v1 优先企微长连接，无需公网 IP)                           |
|  - 企业微信智能机器人 (wss://openws.work.weixin.qq.com: 卡片推送 + 审批回调) |
|  - 预留/轻通道: 飞书(后续) / 邮件(SMTP) / 短信(P0 兜底) / 桌面 Approval Inbox |
+-------------------------------------^---------------------------------------+
                                      | WebSocket 长连接 / HTTPS / RPC
+-------------------------------------v---------------------------------------+
| Persistent DSH Server / Daemon (Unified Background Gateway)                 |
|                                                                             |
|  +-----------------------------------------------------------------------+  |
|  | dsh-plugin-boss-heartbeat (Cordis Adapter - API-004)                  |  |
|  | - 桥接 DSH schedule 子系统（关窗 Headless 常驻触发）                   |  |
|  | - 托管 WeComWsAdapter (30s ping 保活 / 断线重连 / 5s 内卡片状态回刷)   |  |
|  | - 注册桌面侧栏: Heart Beat 巡检管理 Slot + Approval Inbox 双向同步     |  |
|  +----------------------------------+------------------------------------+  |
|                                     | 纯 TypeScript 接口（零 Cordis 依赖）   |
|  +----------------------------------v------------------------------------+  |
|  | @agent/boss-heartbeat-core                                            |  |
|  | - ScheduleRegistryService (规则 CRUD + 租约锁 + 单向导出 HEARTBEAT.md) |  |
|  | - HeartBeatRunner         (零 Token 预检 + 日预算熔断 + 审批挂起恢复)  |  |
|  | - NotifyGatewayService    (静默时段延期 + 冷却去重 + 通道路由与降级)   |  |
|  +----------+-----------------------+------------------------+-----------+  |
|             |                       |                        |              |
|  读写只读视图导出         调用 API-001/002/003        SQLite WAL (boss_profile.db)
|  HEARTBEAT.md        (Boss画像/角色派工/只读技能)     heartbeat_* / approval_* / notify_*
+-----------------------------------------------------------------------------+
```

### 2. 核心时序分工

| 时点 | 发起方 | 调用接口 | 具体动作 |
| --- | --- | --- | --- |
| 人类新增/启停巡检或定点任务 | 桌面 UI -> 适配层 | `ScheduleRegistryService.upsertJob` | 校验 Cron/间隔、按 `targetDomain` 领域目录校验 `watchDirs`、解析并锁定 `allowed_skill_id`、校验授权主体（`explicit_auto_write` 必为已认证人类且改动范围自动撤权），写库后单向刷新导出 `HEARTBEAT.md`。 |
| DSH `schedule` 到点触发 | `dsh-plugin-boss-heartbeat` | `HeartBeatRunner.executeTick` | ① 检查未完成运行占位与租约锁（占锁直返 `HeartBeatLockedSkipResult` 不写 `heartbeat_runs`）；② 执行按 `targetDomain` 隔离的 Stage 1 零 Token 预检（无异动直返 `skipped_noop`）；③ 校验日 Token 预算熔断；④ 创建隔离 Boss 会话执行任务（长任务定期 `renewLease`）。 |
| 后台任务遇到写文件/外部变更动作 | `HeartBeatRunner` / `API-002` | `HeartBeatRunner.pauseForApproval` | 冻结拟执行动作快照、当前 `job_revision`、`action_payload_sha256`（及关联技能 `(skill_id, version, bundle_sha256)`），落盘 `approval_requests(status='pending', execution_status='not_started')`，将原 `run` 置 `waiting_approval`、**释放短期租约 `locked_until` 但保留 `active_run_id` 占位**，推送企微模板卡片 + 桌面端 Inbox。 |
| 人类在企微卡片或桌面端点击批准/拒绝 | 企微回调 `aibot_event_callback` / 桌面 RPC / `agents_anywhere` | `HeartBeatRunner.resolveApproval` | 适配层校验操作人身份与通道授权并派生规范主体后，SQLite 单事务条件更新（`WHERE status='pending'` 防双点重入）：**批准分支**同事务提交 `status='approved', execution_status='queued'`；**拒绝分支**提交 `status='rejected', execution_status='not_started'`，同步将原 `run` 置 `rejected` 并立即释放 `active_run_id` 占位；5 秒内回刷企微卡片置灰并同步桌面端。随后恢复器在单个 `BEGIN IMMEDIATE` 事务内**先预建执行根会话、再条件原子认领 `queued -> executing`**（推进 `lease_generation` 并校验 `job_revision` 未漂移；认领影响 0 行则整体回滚），`COMMIT` 后启动执行，终态按 `(job_id, active_run_id, lease_generation)` 校验后置 `executed` 并释放 `active_run_id`。 |
| 巡检产出简报或告警需推送 | `HeartBeatRunner` | `NotifyGatewayService.dispatch` | 按 `dedup_key + cooldown_sec` 去重；按 `priority` 与静默时段（如 `23:00-08:00`）决定立即推送还是置 `deferred_quiet_hours` 延期发送；企微断连时自动降级桌面 Inbox / 邮件。 |
| 静默时段结束 / 待重发队列扫描 | Daemon 定时器 | `NotifyGatewayService.flushDeferredAndRetries` | 批量投递到期的延期简报与可重试通知，并清理超时未批的 `approval_requests`（置 `expired`）。 |

### 3. TypeScript 服务接口契约（`@agent/boss-heartbeat-core`）

```ts
export type HeartBeatJobKind = 'heartbeat_patrol' | 'cron_task' | 'one_shot';
export type AutonomyMode = 'readonly_with_approval' | 'explicit_auto_write';
export type NotifyPriority = 'P0' | 'P1' | 'P2';
export type NotifyChannel = 'wecom' | 'feishu' | 'email' | 'sms' | 'desktop_inbox';

export interface ScheduleRegistryService {
  /** 新增或更新心跳/定点任务（explicit_auto_write 强制要求 human 显式授权） */
  upsertJob(input: UpsertHeartBeatJobInput): Promise<HeartBeatJobRecord>;
  /** 启停任务 */
  setJobEnabled(jobId: string, enabled: boolean): Promise<void>;
  /** 查询全部或启用的调度任务 */
  listJobs(filter?: { enabledOnly?: boolean; targetDomain?: string }): Promise<HeartBeatJobRecord[]>;
  /** 配置全局静默时段与每日 Token/运行次数熔断预算 */
  updateGlobalGuardrails(input: GlobalGuardrailsInput): Promise<void>;
  /** 单向渲染导出可读的 HEARTBEAT.md 视图文本（不反向解析回写） */
  renderHeartbeatMarkdown(): Promise<string>;
}

export interface HeartBeatRunner {
  /** 执行一次到期检查或手动试跑（占锁直接返回 HeartBeatLockedSkipResult，不写入 heartbeat_runs） */
  executeTick(input: ExecuteTickInput): Promise<HeartBeatTickResponse>;
  /** 长耗时巡检任务按租约代次 CAS 续租（WHERE job_id=? AND active_run_id=? AND lease_generation=?），失租的旧代次执行者严禁继续续租或提交结果 */
  renewLease(jobId: string, runId: string, leaseGeneration: number, extendSec?: number): Promise<{ renewed: boolean; lockedUntil: string | null }>;
  /** 写/外部动作触发审批拦截时挂起原 run、释放短期租约但保留 active_run_id 占位，并冻结 job_revision 与动作摘要下发审批请求 */
  pauseForApproval(input: PauseForApprovalInput): Promise<ApprovalRequestRecord>;
  /** 人类通过已验权的企微账号、桌面 Inbox 或已配对 Agents Anywhere 做出审批决策（批准写 approved+queued，拒绝写 rejected+not_started 并立即释放占位） */
  resolveApproval(input: ResolveApprovalInput): Promise<ResolveApprovalResult>;
  /** 后台恢复器：原子认领单笔 approved+queued -> executing（递增 lease_generation 并绑定 executor_session_id），校验 job_revision 与技能冻结版本后执行 */
  processQueuedApprovalResumes(): Promise<number>;
  /** 扫描并关闭已过期审批单及超时孤儿租约锁，释放对应占位 */
  reconcileExpiredAndOrphans(): Promise<HeartBeatReconcileReport>;
}

export interface NotifyGatewayService {
  /** 注册通道适配器（v1 注册 wecom / desktop_inbox，可选 email / sms；后续热插拔 feishu） */
  registerAdapter(adapter: NotifyChannelAdapter): void;
  /** 统一出站投递（内置冷却去重、静默时段延期、失败退避与通道降级） */
  dispatch(input: NotifyDispatchInput): Promise<NotifyDispatchResult>;
  /** 刷新到期的静默延期队列与失败重试队列 */
  flushDeferredAndRetries(): Promise<FlushNotifyReport>;
}

export interface NotifyChannelAdapter {
  readonly channel: NotifyChannel;
  readonly supportsInteractiveCallback: boolean;
  /** 发送普通通知或交互式审批卡片，返回平台消息引用 ID */
  send(message: ChannelOutboundMessage): Promise<ChannelSendReceipt>;
  /** 可选：收到回调或跨端审批后刷新原卡片状态（企微须 5s 内调用 aibot_respond_update_msg） */
  updateCardState?(ref: string, state: CardUpdatePayload): Promise<void>;
  /** 可选：启动/停止长连接（如企微 WebSocket 订阅 + 30s ping 保活） */
  connect?(onCallback: (evt: ChannelApprovalCallbackEvent) => Promise<void>): Promise<void>;
  disconnect?(): Promise<void>;
}
```

### 4. DSH Cordis 插件挂载点清单（`dsh-plugin-boss-heartbeat`）

| 能力 | DSH 挂载方式 / 位置 | 行为约束 |
| --- | --- | --- |
| 常驻定时触发 | 桥接 DSH 原生 `schedule` 子系统（`at / every / daily / cron`） | 独立于桌面 Electron 窗口存活；Daemon 无界面模式照常按时回调 `HeartBeatRunner.executeTick`。 |
| 企微长连接网关 | Cordis 后台 Service 托管 `WeComWsAdapter`（`@wecom/aibot-node-sdk`） | 主动连接 `wss://openws.work.weixin.qq.com`、`aibot_subscribe`（`BotID + Secret`）、30s `ping` 保活、指数退避重连；收到 `aibot_event_callback` 立即调用 `resolveApproval` 并在 5 秒内 `aibot_respond_update_msg` 置灰卡片。 |
| 隔离 Boss 会话执行 | 通过 `API-002` `RoleSessionService` 创建隔离会话（`role = 'boss', depth = 0, createdByActor = 'system'`） | 每次唤醒独立会话、不污染桌面主对话；执行中所有内部消息标 `actor = 'agent'`，不误触 `API-001` 人类偏好采集。 |
| 桌面端巡检与审批面板 | DSH Web Client Sidebar Slots（Heart Beat 管理 + Approval Inbox） | 实时展示待审批工单、日 Token 预算进度条、`HEARTBEAT.md` 预览及「立即试跑」；桌面端审批与企微卡片状态双向同步。 |

---

## 请求

### 1. `UpsertHeartBeatJobInput` 与 `PreCheckSpec`（零 Token 预检配置）

```ts
export type PreCheckSpec =
  | { kind: 'always_run' } // 定点简报类 Cron，到点必唤醒
  | { kind: 'fs_changes'; watchDirs: string[]; glob?: string } // 目标目录有新增或修改文件才唤醒
  | { kind: 'degraded_skills_or_drafts' } // API-003 存在衰退技能或超期未审草案才唤醒
  | { kind: 'dead_letter_backlog' } // API-001/003 队列存在死信才唤醒
  | { kind: 'composite_any'; checks: PreCheckSpec[] };

export interface UpsertHeartBeatJobInput {
  jobId?: string;
  name: string;
  jobKind: HeartBeatJobKind;
  /** 支持 'every:30m' | 'cron:0 9 * * *' | 'at:2026-12-09T09:00:00+08:00' */
  scheduleExpr: string;
  timezone?: string;                // 默认 'Asia/Shanghai'
  /** 目标领域（须在 API-002 已注册，或为 'global'） */
  targetDomain: string;
  precheckSpec: PreCheckSpec;
  promptInstruction: string;
  /** 可选：配置时按 (targetDomain, slug) 优先、其次 ('global', slug) 解析并锁定保存为 allowed_skill_id */
  allowedSkillSlug?: string;
  autonomyMode: AutonomyMode;       // 默认 'readonly_with_approval'
  /** 仅当 autonomyMode === 'explicit_auto_write' 时必填 'human' 及经认证的操作人身份与授权范围 */
  autoWriteGrantedBy?: 'human';
  autoWriteGrantedByIdentity?: string; // 如 'desktop:local_user'
  autoWriteScope?: {
    allowedWriteDirs: string[];     // 必须为 targetDomain 领域包 allowedDirs 的子集
    allowedActionKinds: Array<'workspace_write' | 'skill_script'>;
  };
  priority: NotifyPriority;         // 'P0' | 'P1' | 'P2'
  notifyChannels: NotifyChannel[];  // v1 默认 ['wecom', 'desktop_inbox']
  cooldownSec?: number;             // 默认 3600
  enabled?: boolean;                // 默认 true
}
```

### 2. `ExecuteTickInput`、`PauseForApprovalInput`、`ResolveApprovalInput`

```ts
export interface ExecuteTickInput {
  jobId: string;
  triggerSource: 'scheduler' | 'manual_test' | 'approval_resume';
  /** 审批通过后恢复执行时传入对应 approvalId */
  resumeApprovalId?: string;
  /** 租约时长（秒），默认 300s，防止异常退出后死锁 */
  leaseDurationSec?: number;
}

export interface PauseForApprovalInput {
  runId: string;
  jobId: string;
  actionSummary: string;            // 展示在企微模板卡片上的可读描述
  /** 冻结后的拟执行工具/派工参数快照，批准后按原样执行不可篡改 */
  actionPayload: Record<string, unknown>;
  /** 规范化参数摘要（SHA-256），恢复执行过 API-002 PolicyGuardEngine 时严格比对防掉包 */
  actionPayloadSha256: string;
  /** 若该动作调用了 API-003 技能，一并冻结当时的版本与整包摘要 */
  frozenSkillRef?: { skillId: string; version: number; bundleSha256: string };
  /** 标识外部动作是否支持幂等重放（false 时若执行中崩溃不自动重放，转 uncertain_needs_review） */
  idempotentAction: boolean;
  riskLevel: 'workspace_write' | 'external_action';
  ttlSec?: number;                  // 默认 86400（24小时自动过期）
}

export interface ResolveApprovalInput {
  approvalId: string;
  decision: 'approved' | 'rejected';
  resolvedByActor: 'human';
  /** 由适配层校验白名单后填充的可信操作人主体，如 'wecom:zhangsan' 或 'desktop:local_user' */
  resolvedByIdentity: string;
  resolvedViaChannel: 'wecom' | 'feishu' | 'desktop_inbox' | 'agents_anywhere';
  resolutionNote?: string;
}
```

### 3. `NotifyDispatchInput` 与 `GlobalGuardrailsInput`

```ts
export interface NotifyDispatchInput {
  runId?: string;
  approvalId?: string;
  channels: NotifyChannel[];
  priority: NotifyPriority;
  /** 冷却去重键，如 `job:${jobId}:duplicate_invoice` */
  dedupKey: string;
  cooldownSec: number;
  title: string;
  markdownBody: string;
  /** 附带审批卡片按钮时填充 */
  approvalCard?: {
    approvalId: string;
    riskLevel: 'workspace_write' | 'external_action';
    expiresAt: string;
    approveLabel?: string;          // 默认 '批准执行'
    rejectLabel?: string;           // 默认 '拒绝'
  };
}

export interface GlobalGuardrailsInput {
  timezone?: string;                // 默认 'Asia/Shanghai'
  quietHoursEnabled: boolean;
  quietStartLocal: string;          // 如 '23:00'
  quietEndLocal: string;            // 如 '08:00'
  /** 可选：允许在静默时段穿透发送 P1 审批/异常通知的通道列表（默认空数组） */
  p1BypassChannels?: NotifyChannel[];
  /** 修改后立即同步更新当日 boss_budget_ledger 限额，并作为后续新日期的默认值 */
  dailyTokenLimit: number;          // 默认 200000
  maxRunsPerDay: number;            // 默认 100
  wecomConfig?: {
    mode: 'websocket_aibot' | 'group_webhook_fallback';
    botId?: string;
    /** 仅传 API-006 secret_references 中 category='wecom_secret' 的有类型引用键，严禁明文落入 SQLite 普通表 */
    secretRef: string;
    targetChatId?: string;
    /** 允许点击企微审批卡片的企微 UserID 白名单（未在白名单的点击直接拒绝） */
    allowedUserIds: string[];
  };
}
```

---

## 响应

```ts
export interface HeartBeatLockedSkipResult {
  skipped: true;
  reason: 'locked_or_pending_approval';
  jobId: string;
  /** 当前持有运行占位或等待审批的原 runId，本次尝试不写入 heartbeat_runs */
  holdingRunId: string;
}

export interface HeartBeatRunResult {
  skipped?: false;
  runId: string;
  jobId: string;
  bossSessionId: string | null;     // Stage 1 跳过时为 null（零 Token 消耗）
  status:
    | 'skipped_noop'
    | 'skipped_budget_exceeded'
    | 'waiting_approval'
    | 'completed'
    | 'rejected'
    | 'expired'
    | 'failed';
  tokensUsed: number;
  approvalId?: string;              // waiting_approval 时返回审批单 ID
  summary: string;
}

export type HeartBeatTickResponse = HeartBeatRunResult | HeartBeatLockedSkipResult;

export interface ResolveApprovalResult {
  applied: boolean;
  alreadyResolved: boolean;         // 双端重复点击时为 true，幂等返回最终状态
  approvalId: string;
  finalStatus: 'approved' | 'rejected' | 'expired' | 'cancelled';
  executionStatus: 'not_started' | 'queued' | 'executing' | 'executed' | 'uncertain_needs_review' | 'failed';
  resumedRunId?: string;            // 批准后恢复执行的同一原 runId
  cardStatusText: string;           // 供回刷企微卡片展示，如 '已通过（企微:zhangsan）'
}

export interface NotifyDispatchResult {
  deliveries: Array<{
    deliveryId: string;
    channel: NotifyChannel;
    status: 'sent' | 'deferred_quiet_hours' | 'suppressed_dedup' | 'failed_retryable';
    deferredUntil?: string;
    externalMsgId?: string;
  }>;
}
```

---

## 业务规则

### 1. 两阶段唤醒与防空烧保护（Always-on Harness, Not Always-running Model）

- **防重入占位与带代次（`lease_generation`）的短期执行租约分离**：
  - `heartbeat_jobs.active_run_id`（复合外键 `(active_run_id, job_id) REFERENCES heartbeat_runs(run_id, job_id)`）表示“当前任务存在未终结运行（含 `running`、`waiting_approval` 及已批准待恢复窗口）”，`locked_until + lease_generation` 表示“当前唯一活跃执行器的短期租约及单调代次（默认 300s；长任务必须按 `lease_generation` CAS 调用 `renewLease`，**任何实际动作下发、终态写回与 `active_run_id` 占位释放均须条件校验 `WHERE job_id = ? AND active_run_id = ? AND lease_generation = ? AND (locked_until IS NULL OR locked_until > now)`**，确保失租旧执行者绝不能清掉新执行者的租约或占位）”。
  - 若任务已有 `active_run_id`（无论是正在运行还是等待审批/待恢复），新心跳触发直接返回 `HeartBeatLockedSkipResult`（携带 `holdingRunId`，不写入 `heartbeat_runs`），杜绝并发叠跑与重复推送审批卡片；仅当原运行到达终态（`completed / rejected / expired / failed`）时才清空 `active_run_id = NULL`。
- **Stage 1 零 Token 预检与领域前置隔离（含 `deniedReadSubpaths` 排除）**：
  - 保存配置（`upsertJob`）和实际递归遍历前，均须从 `targetDomain` 有效领域策略（`global` 走内建基线）计算最终可读目录树（`allowedDirs` 剔除全部 `deniedReadSubpaths`）：`fs_changes.watchDirs` 越出 `allowedDirs` 或命中 `deniedReadSubpaths` 时直接拒绝（`ERR_WATCH_DIR_OUT_OF_DOMAIN`），遍历父目录时亦强制跳过其下受保护的拒读子目录；
  - `degraded_skills_or_drafts` 与 `dead_letter_backlog` 预检严格限定 `WHERE domain IN ('global', job.target_domain)`，严禁跨域数据触发本次巡检。
  - 预检未命中直接记录 `skipped_noop`（`tokens_used = 0`、`boss_session_id = null`）并释放占位与租约，**不调任何 LLM、不发任何通知**。
- **每日预算熔断与跨规格统一记账**：通过 `heartbeat_global_config` 持久化跨日默认上限；调用 `updateGlobalGuardrails` 调整预算后立即同步更新当日 `boss_budget_ledger` 限额并对后续新日期生效。后台自主调用（覆盖 `boss_patrol`、其派生的 Jobber、失败 Fallback 尝试以及 `API-007` `dream_consolidate`）统一由 `API-006` 执行调用前原子预留（`tokens_reserved`）与逐次尝试幂等结算；进入 Stage 2 前若 `tokens_used + tokens_reserved >= daily_token_limit` 或 `runs_count >= max_runs_per_day`，除 `P0` 级任务外全部熔断返回 `skipped_budget_exceeded`，并发送 24h 去重的 `P0` 熔断告警。

### 2. 默认只读自主 + 审批挂起与权限红线

- **默认只读自主（`readonly_with_approval`）**：
  - Boss 隔离会话默认持有 `read-only` 边界：可自由读取 `API-001` 偏好、加载 `API-003` 中 `status = 'active' AND risk_level = 'read_only'` 的技能（配置时解析锁定的 `allowed_skill_id` 运行前须复核状态与风险级别）、派发 `API-002` `consultant` Jobber 查证与汇总简报。
  - 一旦 Boss 尝试派发写文件任务、调用 `executor`/`housekeeper` 写动作、或触发 `risk_level !== 'read_only'` 技能，自动拦截并调用 `pauseForApproval`：冻结原始参数快照与 `action_payload_sha256`（若调用技能则同步冻结 `skill_version + bundle_sha256`），挂起原 `run` 为 `waiting_approval`、释放 `locked_until` 但保留 `active_run_id` 占位，向企微与桌面 Inbox 推送审批卡片。
- **显式单任务放权、修订冻结与修改自动撤权（`explicit_auto_write`）**：
  - 仅允许经身份认证的人类用户在配置任务时显式开启（数据库约束 `auto_write_granted_by = 'human'`，并绑定 `auto_write_granted_by_identity`、`auto_write_grant_version = job_revision` 与 `auto_write_scope_json`；退回 `readonly_with_approval` 时数据库层同步强制清空全部残留 `auto_write_*` 字段）；
  - **修订冻结与修改自动撤权**：每次启动运行与创建审批单均将当时的 `job_revision` 冻结落盘至 `heartbeat_runs.job_revision` 与 `approval_requests.job_revision`。任何 `upsertJob` 修改了 `target_domain`、`prompt_instruction`、`allowed_skill_id` 或扩大了 `auto_write_scope` 时，`job_revision` 递增且自动撤权退回 `readonly_with_approval`；**在每次实际写入或恢复执行前必须复核当前 `heartbeat_jobs.job_revision` 与授权范围，若修订已变（旧 run 或旧待恢复动作失配）则立即中止并报 `ERR_JOB_REVISION_STALE`**；
  - **绝对红线与自动放行边界**：即使开启 `explicit_auto_write`，该任务下所有工具与子 Agent 调用仍受 `API-002` 目标领域 `PolicyGuardEngine` 的声明式 `deny` 约束，且严禁加载 `API-003` 中 `draft / degraded / archived` 技能。**哪些动作沿用任务授权 vs 仍须逐笔审批**：仅 `auto_write_scope` 允许目录与动作类（`workspace_write / skill_script`）内因默认写保护触发的 `ask` 可凭 `RunnerApprovedGrant(grantKind = 'explicit_auto_write')` 自动放行；凡涉及 `external_action`、`computer_use:*` 桌面控制或命中领域包显式声明的 `toolRules(action = 'ask')` 检查点，**仍一律挂起进入 `approval_requests` 逐笔人工审批**。
- **人类身份校验、同事务原子认领顺序与崩溃重新认领规则**：
  - 企微卡片回调必须核验操作人属于 `heartbeat_global_config` 中的 `allowedUserIds` 白名单（未在白名单直接拒绝 `ERR_UNAUTHORIZED_APPROVER`）；`agents_anywhere` 通道校验 `API-008` 钉扎设备已绑定的本机人类主体与 `host_equivalent` 权限；适配层派生规范主体标识（拒绝空串、制表符、换行或全角空格等纯空白串）；
  - **决议与执行状态严格分离**：`resolveApproval` 在单个 SQLite 事务内条件更新 `WHERE status = 'pending'`——批准分支写入 `status = 'approved', execution_status = 'queued'`；拒绝分支写入 `status = 'rejected', execution_status = 'not_started'` 并立即将原 `run` 置 `rejected`、释放 `active_run_id`；
  - **可执行单事务原子认领顺序（先预建会话 → 再条件转 `executing` → 提交后启动执行）**：`processQueuedApprovalResumes` 开启单个 `BEGIN IMMEDIATE` 事务：① 核验 `approval` 为 `status = 'approved' AND execution_status = 'queued'`、`heartbeat_jobs.job_revision = approval.job_revision` 且冻结技能版本未漂移；② 在同一事务内调用 `API-002` `RoleSessionService.createApprovedActionSession(grantKind = 'single_approval')` 预插入独立单次受限执行根会话（取得 `executor_session_id`）；③ 紧接着同事务执行 `UPDATE approval_requests SET execution_status = 'executing', executor_session_id = ?, claimed_lease_generation = ? WHERE approval_id = ? AND status = 'approved' AND execution_status = 'queued'` 并同步递增 `heartbeat_jobs.lease_generation`、刷新 `locked_until`；④ 若条件更新影响 0 行则**整事务回滚**（预建会话自动撤销），仅在 `COMMIT` 成功后才启动实际动作执行；执行完成且校验 `(active_run_id, lease_generation)` 未失效后置 `execution_status = 'executed'`、归档执行会话并释放 `active_run_id`；
  - **任务级 `explicit_auto_write` 执行与 `executing` 崩溃恢复**：`explicit_auto_write` 写动作同样通过 `API-002 createApprovedActionSession(grantKind = 'explicit_auto_write')` 启动独立单次受限执行根会话（保持巡检 Boss 根会话始终只读）。若 Daemon 在 `execution_status = 'executing'` 期间崩溃、租约过期后重启执行 `reconcileExpiredAndOrphans()`：
    - `idempotent_action = 0`（不可幂等外部动作）：立即置 `execution_status = 'uncertain_needs_review'` 并通知人类人工核对，绝不自动重放；
    - `idempotent_action = 1`（显式声明可幂等动作）：归档已崩溃的旧 `executor_session_id`，在确认 `job_revision` 未变且未过 `expires_at` 后，将审批单重置为 `execution_status = 'queued', executor_session_id = NULL, claimed_lease_generation = NULL`，交由恢复器按新 `lease_generation` 重新单事务原子认领执行；
  - 超过 `expires_at`（默认 24 小时）未批的审批单自动置 `expired` 并释放 `active_run_id` 占位。

### 3. 企业微信优先与多通道通知规则（静默时段 + 去重 + 降级）

- **v1 主力通道（企业微信 `wecom`）**：
  - 优先采用 **WebSocket 长连接模式（`wss://openws.work.weixin.qq.com`）**，通过 `BotID + Secret`（`wecom_secret_ref` 由 `API-006` `secret_references(category='wecom_secret')` 强类型外键托管，**绝不明文存 SQLite**）发起 `aibot_subscribe` 与 30s `ping` 保活，免公网 IP 实现双向卡片审批；若该 `wecom_secret` 在 `API-006` 被吊销，立即主动断开企微 WebSocket、使内存密钥缓存失效并将待发通知与审批全部平稳切入 `desktop_inbox`；
  - 发送 `template_card` 审批卡片，收到 `aibot_event_callback` 后必须在 **5 秒内**调用 `aibot_respond_update_msg` 置灰按钮防连点；
  - 无智能机器人凭证时可降级为企微群 Webhook 单向推送（此时审批操作回落至桌面端 Approval Inbox）。
- **后续与辅助通道**：统一遵守 `NotifyChannelAdapter` 契约——`feishu`（后续迭代接入飞书 WebSocket 长连接）、`email`（SMTP 单向推送长简报/附件摘要）、`sms`（仅限 `P0` 告警短消息）、`desktop_inbox`（本机始终可用的兜底通道）。
- **静默免打扰与防骚扰去重**：
  - 落在静默时段（如 `23:00–08:00`）的通知：`P2` 日常简报强制置 `deferred_quiet_hours` 延期至 `08:00` 发送；`P1` 审批/异常默认延期（支持用户按通道配置是否穿透）；`P0` 紧急告警直接穿透发送。
  - 在 `cooldown_sec` 窗口内，相同 `(channel, dedup_key)` 已有 `sent` 记录时直接记 `suppressed_dedup`，杜绝周期心跳造成手机连环轰炸。

### 4. SQLite SSOT 与单向导出 `HEARTBEAT.md`

- `heartbeat_jobs` 表为全部排程与巡检规则的唯一权威源；任何 `upsertJob` / `setJobEnabled` 事务提交后自动单向覆写 `<workspace_data>/HEARTBEAT.md`（列出启用中任务、排程、自主级别、目标领域、最近运行状态与当日预算余量），供人类直观查阅。

---

## 异常

| 异常场景 | 处理策略 | 错误码 / 状态 |
| --- | --- | --- |
| 非人类来源或未在企微白名单中的主体尝试放权或审批 | 接口层身份白名单校验 + SQLite `CHECK` 双重拒绝，写审计日志。 | `ERR_HUMAN_GRANT_REQUIRED` / `ERR_UNAUTHORIZED_APPROVER` |
| 预检 `watchDirs` 超出目标领域允许目录 | 配置保存与预检扫描前双重拦截拒绝。 | `ERR_WATCH_DIR_OUT_OF_DOMAIN` |
| 任务已有未终结运行（正在运行、等待审批或已批待恢复）时再次触发心跳 | `active_run_id` 占位拦截，直返 `HeartBeatLockedSkipResult`（携带 `holdingRunId`，不写 `heartbeat_runs`）。 | `reason = 'locked_or_pending_approval'` |
| 不可幂等外部写动作在发出后、回执落库前 Daemon 崩溃 | 重启检测到 `execution_status = 'executing'` 且 `idempotent_action = 0`，转为 `uncertain_needs_review` 并推 `P1` 告警请人类核对，绝不自动重放。 | `execution_status = 'uncertain_needs_review'` |
| 当日后台 Token 或运行次数达熔断上限 | 阻止非 P0 后台唤醒，发送 24h 去重的 `P0` 熔断告警，待次日自然零点重置或人类手动提额恢复。 | `status = 'skipped_budget_exceeded'` |
| 企微 WebSocket 长连接闪断或网络离线 | 指数退避自动重连（1s -> 2s -> ... -> 60s）；离线期间通知先入 `failed_retryable` 队列并**同步降级写入 `desktop_inbox`**，连上后自动补发未过期通知。 | 自动重连 + 降级兜底 |
| 手机企微与桌面 Inbox 几乎同时点击审批，或用户在企微连点两次按钮 | SQLite `UPDATE approval_requests ... WHERE status = 'pending'` 保证仅首次胜出，后续返回 `alreadyResolved = true` 且仍回刷企微卡片最终态，**绝不二次执行写动作**。 | `alreadyResolved = true` |
| 审批单超过 `expires_at` 后才收到旧卡片点击 | 拦截恢复，置状态为 `expired`，回刷卡片提示“审批已过期失效”。 | `ERR_APPROVAL_EXPIRED` |
| 运行中途或审批等待期间任务配置被修改导致 `job_revision` 递增，或旧代次执行器失租后尝试续租/提交 | 立即拦截写入与恢复，旧动作中止不执行并释放占位，提示人类基于新版配置重跑。 | `ERR_JOB_REVISION_STALE` / `ERR_LEASE_GENERATION_MISMATCH` |
| Daemon 在执行巡检中途崩溃重启 | 启动调用 `reconcileExpiredAndOrphans()`：释放已过期或孤儿运行锁、将异常中断的 `running` 标记 `failed` 并补发失败告警，不遗留永久死锁。 | 启动自愈解锁 |

---

## 依赖

### 1. SQLite 增量 DDL（与 `API-001`~`API-003` 共用 `boss_profile.db`，WAL 模式，表名零冲突）

```sql
-- 0. 全局风控与通知网关单例配置表（STRICT + 有类型 wecom_secret_ref 复合外键接入 API-006 secret_references）
CREATE TABLE IF NOT EXISTS heartbeat_global_config (
  config_id               INTEGER PRIMARY KEY CHECK (config_id = 1),
  timezone                TEXT    NOT NULL DEFAULT 'Asia/Shanghai',
  quiet_hours_enabled     INTEGER NOT NULL DEFAULT 1 CHECK (quiet_hours_enabled IN (0, 1)),
  quiet_start_local       TEXT    NOT NULL DEFAULT '23:00',
  quiet_end_local         TEXT    NOT NULL DEFAULT '08:00',
  p1_bypass_channels_json TEXT    NOT NULL DEFAULT '[]',
  daily_token_limit       INTEGER NOT NULL DEFAULT 200000 CHECK (daily_token_limit > 0),
  max_runs_per_day        INTEGER NOT NULL DEFAULT 100 CHECK (max_runs_per_day > 0),
  wecom_secret_ref        TEXT,   -- 强类型引用 API-006 secret_references(category='wecom_secret')
  wecom_secret_category   TEXT    CHECK (
                            (wecom_secret_ref IS NULL AND wecom_secret_category IS NULL)
                            OR (wecom_secret_ref IS NOT NULL AND wecom_secret_category IS NOT NULL AND wecom_secret_category = 'wecom_secret')
                          ),
  wecom_config_json       TEXT,   -- 仅存 mode/botId/targetChatId/allowedUserIds，不含密钥引用或明文
  updated_at              TEXT    NOT NULL,
  FOREIGN KEY (wecom_secret_ref, wecom_secret_category)
    REFERENCES secret_references(secret_ref, category)
) STRICT;

-- 1. Heart Beat 与定时排程权威表（单向导出 HEARTBEAT.md；复合外键保证 active_run_id 归属本 job；带 lease_generation 代次）
CREATE TABLE IF NOT EXISTS heartbeat_jobs (
  job_id                         TEXT    PRIMARY KEY NOT NULL,
  name                           TEXT    NOT NULL UNIQUE,
  job_kind                       TEXT    NOT NULL CHECK (job_kind IN (
                                   'heartbeat_patrol', 'cron_task', 'one_shot'
                                 )),
  schedule_expr                  TEXT    NOT NULL,
  timezone                       TEXT    NOT NULL DEFAULT 'Asia/Shanghai',
  target_domain                  TEXT    NOT NULL DEFAULT 'global',
  precheck_spec_json             TEXT    NOT NULL,
  prompt_instruction             TEXT    NOT NULL,
  allowed_skill_id               TEXT    REFERENCES skills(skill_id), -- 配置时按 (target_domain, slug) -> ('global', slug) 解析锁定
  job_revision                   INTEGER NOT NULL DEFAULT 1 CHECK (job_revision >= 1),
  autonomy_mode                  TEXT    NOT NULL DEFAULT 'readonly_with_approval' CHECK (autonomy_mode IN (
                                   'readonly_with_approval', 'explicit_auto_write'
                                 )),
  auto_write_granted_by          TEXT    CHECK (auto_write_granted_by IS NULL OR auto_write_granted_by = 'human'),
  auto_write_granted_by_identity TEXT,
  auto_write_grant_version       INTEGER CHECK (auto_write_grant_version IS NULL OR auto_write_grant_version >= 1),
  auto_write_scope_json          TEXT,
  priority                       TEXT    NOT NULL DEFAULT 'P2' CHECK (priority IN ('P0', 'P1', 'P2')),
  notify_channels_json           TEXT    NOT NULL,
  cooldown_sec                   INTEGER NOT NULL DEFAULT 3600 CHECK (cooldown_sec >= 0),
  enabled                        INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
  active_run_id                  TEXT,
  lease_generation               INTEGER NOT NULL DEFAULT 0 CHECK (lease_generation >= 0),
  locked_until                   TEXT,   -- 短期执行租约（waiting_approval 时释放为 NULL，running 时按代次续租）
  next_run_at                    TEXT,
  last_run_at                    TEXT,
  created_at                     TEXT    NOT NULL,
  updated_at                     TEXT    NOT NULL,
  FOREIGN KEY (active_run_id, job_id) REFERENCES heartbeat_runs(run_id, job_id),
  CHECK (
    (autonomy_mode = 'explicit_auto_write'
      AND auto_write_granted_by IS NOT NULL AND auto_write_granted_by = 'human'
      AND auto_write_granted_by_identity IS NOT NULL AND length(trim(auto_write_granted_by_identity, ' ' || char(9, 10, 13, 12288))) > 0
      AND auto_write_grant_version IS NOT NULL AND auto_write_grant_version = job_revision
      AND auto_write_scope_json IS NOT NULL)
    OR (autonomy_mode = 'readonly_with_approval'
      AND auto_write_granted_by IS NULL
      AND auto_write_granted_by_identity IS NULL
      AND auto_write_grant_version IS NULL
      AND auto_write_scope_json IS NULL)
  )
) STRICT;

CREATE INDEX IF NOT EXISTS idx_heartbeat_jobs_due
  ON heartbeat_jobs (enabled, next_run_at);

-- 2. 巡检与定时任务执行轨迹表（冻结 job_revision 与租约代次；锁跳过直返内存态不入此表）
CREATE TABLE IF NOT EXISTS heartbeat_runs (
  run_id                 TEXT    PRIMARY KEY NOT NULL,
  job_id                 TEXT    NOT NULL REFERENCES heartbeat_jobs(job_id),
  job_revision           INTEGER NOT NULL DEFAULT 1 CHECK (job_revision >= 1),
  lease_generation       INTEGER NOT NULL DEFAULT 0 CHECK (lease_generation >= 0),
  boss_session_id        TEXT    REFERENCES role_sessions(session_id),
  trigger_source         TEXT    NOT NULL CHECK (trigger_source IN (
                           'scheduler', 'manual_test', 'approval_resume'
                         )),
  precheck_hit           INTEGER NOT NULL CHECK (precheck_hit IN (0, 1)),
  status                 TEXT    NOT NULL CHECK (status IN (
                           'running', 'skipped_noop', 'skipped_budget_exceeded',
                           'waiting_approval', 'completed', 'rejected', 'expired', 'failed'
                         )),
  tokens_used            INTEGER NOT NULL DEFAULT 0 CHECK (tokens_used >= 0),
  summary                TEXT,
  error_message          TEXT,
  started_at             TEXT    NOT NULL,
  finished_at            TEXT,
  UNIQUE (run_id, job_id)
) STRICT;

CREATE INDEX IF NOT EXISTS idx_heartbeat_runs_job
  ON heartbeat_runs (job_id, started_at);

-- 3. 无人值守写/外部动作审批挂起表（双向状态对约束 + 非空身份/通道/时间 + 冻结技能复合外键 + 唯一执行者认领）
CREATE TABLE IF NOT EXISTS approval_requests (
  approval_id                TEXT    PRIMARY KEY NOT NULL,
  run_id                     TEXT    NOT NULL,
  job_id                     TEXT    NOT NULL,
  job_revision               INTEGER NOT NULL DEFAULT 1 CHECK (job_revision >= 1),
  action_summary             TEXT    NOT NULL,
  action_payload_json        TEXT    NOT NULL,
  action_payload_sha256      TEXT    NOT NULL,
  frozen_skill_id            TEXT,
  frozen_skill_version       INTEGER CHECK (frozen_skill_version IS NULL OR frozen_skill_version >= 1),
  frozen_skill_bundle_sha256 TEXT,
  idempotent_action          INTEGER NOT NULL DEFAULT 0 CHECK (idempotent_action IN (0, 1)),
  risk_level                 TEXT    NOT NULL CHECK (risk_level IN ('workspace_write', 'external_action')),
  status                     TEXT    NOT NULL DEFAULT 'pending' CHECK (status IN (
                               'pending', 'approved', 'rejected', 'expired', 'cancelled'
                             )),
  execution_status           TEXT    NOT NULL DEFAULT 'not_started' CHECK (execution_status IN (
                               'not_started', 'queued', 'executing', 'executed', 'uncertain_needs_review', 'failed'
                             )),
  executor_session_id        TEXT    REFERENCES role_sessions(session_id),
  claimed_lease_generation   INTEGER CHECK (claimed_lease_generation IS NULL OR claimed_lease_generation >= 1),
  channel_message_ref        TEXT,
  resolved_by_actor          TEXT    CHECK (resolved_by_actor IS NULL OR resolved_by_actor = 'human'),
  resolved_by_identity       TEXT,
  resolved_via_channel       TEXT    CHECK (resolved_via_channel IS NULL OR resolved_via_channel IN (
                               'wecom', 'feishu', 'desktop_inbox', 'agents_anywhere'
                             )),
  resolution_note            TEXT,
  expires_at                 TEXT    NOT NULL,
  created_at                 TEXT    NOT NULL,
  resolved_at                TEXT,
  executed_at                TEXT,
  FOREIGN KEY (run_id, job_id) REFERENCES heartbeat_runs(run_id, job_id),
  FOREIGN KEY (frozen_skill_id, frozen_skill_version, frozen_skill_bundle_sha256)
    REFERENCES skill_versions(skill_id, version, bundle_sha256),
  CHECK (
    (frozen_skill_id IS NULL AND frozen_skill_version IS NULL AND frozen_skill_bundle_sha256 IS NULL)
    OR (frozen_skill_id IS NOT NULL AND frozen_skill_version IS NOT NULL AND frozen_skill_bundle_sha256 IS NOT NULL)
  ),
  CHECK (
    (status IN ('approved', 'rejected')
      AND resolved_by_actor IS NOT NULL AND resolved_by_actor = 'human'
      AND resolved_by_identity IS NOT NULL AND length(trim(resolved_by_identity, ' ' || char(9, 10, 13, 12288))) > 0
      AND resolved_via_channel IS NOT NULL
      AND resolved_at IS NOT NULL)
    OR (status IN ('pending', 'expired', 'cancelled')
      AND resolved_by_actor IS NULL
      AND resolved_by_identity IS NULL
      AND resolved_via_channel IS NULL)
  ),
  CHECK (
    (status = 'approved' AND execution_status IN ('queued', 'executing', 'executed', 'uncertain_needs_review', 'failed'))
    OR (status IN ('pending', 'rejected', 'expired', 'cancelled') AND execution_status = 'not_started')
  ),
  CHECK (
    (execution_status IN ('executing', 'executed', 'uncertain_needs_review')
      AND executor_session_id IS NOT NULL AND claimed_lease_generation IS NOT NULL)
    OR (execution_status IN ('not_started', 'queued', 'failed'))
  ),
  CHECK (
    (execution_status = 'executed' AND executed_at IS NOT NULL)
    OR (execution_status != 'executed')
  )
) STRICT;

CREATE INDEX IF NOT EXISTS idx_approval_requests_status_exp
  ON approval_requests (status, expires_at);

-- 同一 run 的同一冻结动作最多存在 1 张未终结（待审或已批待/正在执行）审批单
CREATE UNIQUE INDEX IF NOT EXISTS idx_approval_single_open_action
  ON approval_requests (run_id, action_payload_sha256)
  WHERE status = 'pending' OR execution_status IN ('queued', 'executing');

-- 4. 多通道通知投递、静默延期与去重审计表
CREATE TABLE IF NOT EXISTS notify_deliveries (
  delivery_id            TEXT    PRIMARY KEY NOT NULL,
  run_id                 TEXT    REFERENCES heartbeat_runs(run_id),
  approval_id            TEXT    REFERENCES approval_requests(approval_id),
  channel                TEXT    NOT NULL CHECK (channel IN (
                           'wecom', 'feishu', 'email', 'sms', 'desktop_inbox'
                         )),
  priority               TEXT    NOT NULL CHECK (priority IN ('P0', 'P1', 'P2')),
  dedup_key              TEXT    NOT NULL,
  title                  TEXT    NOT NULL,
  payload_json           TEXT    NOT NULL,
  status                 TEXT    NOT NULL DEFAULT 'pending' CHECK (status IN (
                           'pending', 'deferred_quiet_hours', 'sent',
                           'suppressed_dedup', 'failed_retryable', 'dead_letter'
                         )),
  deferred_until         TEXT,
  external_msg_id        TEXT,
  retry_count            INTEGER NOT NULL DEFAULT 0 CHECK (retry_count >= 0),
  last_error             TEXT,
  created_at             TEXT    NOT NULL,
  sent_at                TEXT
) STRICT;

CREATE INDEX IF NOT EXISTS idx_notify_dedup_lookup
  ON notify_deliveries (channel, dedup_key, status, sent_at);

CREATE INDEX IF NOT EXISTS idx_notify_deferred_queue
  ON notify_deliveries (status, deferred_until);

-- 5. 后台自主运行每日 Token 与次数熔断账本（STRICT 强类型 + tokens_reserved 支撑 API-006 并发调用前预留与幂等结算）
CREATE TABLE IF NOT EXISTS boss_budget_ledger (
  budget_date            TEXT    PRIMARY KEY NOT NULL, -- YYYY-MM-DD (本地时区)
  tokens_used            INTEGER NOT NULL DEFAULT 0 CHECK (tokens_used >= 0),
  tokens_reserved        INTEGER NOT NULL DEFAULT 0 CHECK (tokens_reserved >= 0),
  runs_count             INTEGER NOT NULL DEFAULT 0 CHECK (runs_count >= 0),
  daily_token_limit      INTEGER NOT NULL DEFAULT 200000 CHECK (daily_token_limit > 0),
  max_runs_per_day       INTEGER NOT NULL DEFAULT 100 CHECK (max_runs_per_day > 0),
  circuit_tripped        INTEGER NOT NULL DEFAULT 0 CHECK (circuit_tripped IN (0, 1)),
  updated_at             TEXT    NOT NULL
) STRICT;
```

### 2. 外部依赖与已有子规格衔接

- **DSH 常驻排程与无界面守护**：复用 DSH Daemon 与原生 `schedule` 子系统，确保关闭桌面窗口后心跳与定点任务仍按时触发。
- **企业微信官方长连接 SDK**：首版接入 `@wecom/aibot-node-sdk`（`wss://openws.work.weixin.qq.com`、`aibot_subscribe`、`template_card`、`aibot_event_callback`、`aibot_respond_update_msg`），凭证密钥由本机系统凭据库托管。
- **跨子规格协同**：读取 [API-001](Nanny%20学习与%20Boss%20画像.md) Boss 偏好（同时隔离内部消息防误学习）、通过 [API-002](角色编排与领域隔离.md) 派生隔离会话与受控 Jobber（绝对服从声明式 `deny`）、仅调用 [API-003](技能记忆与%20Learning%20Loop.md) 中 `status = 'active'` 技能并可将衰退技能/待审草案纳入预检。

---

## 验收

1. **两阶段零 Token 预检 + 领域目录及拒读子路径校验 + 占位防叠跑 + 单向导出 `HEARTBEAT.md`**
   - 尝试为财务巡检配置越界目录 `D:/Legal/docs` 或财务领域 `deniedReadSubpaths` 下的受保护子目录均被拒（`ERR_WATCH_DIR_OUT_OF_DOMAIN`），递归遍历允许父目录时自动跳过拒读子目录；合法注册巡检 `D:/Finance/incoming` 后验证 `<workspace_data>/HEARTBEAT.md` 自动生成且 `heartbeat_global_config`（含强类型 `wecom_secret_ref` 外键）重启后仍持久化静默时段与企微白名单。
   - 目录无新文件时触发 `executeTick`：验证返回 `skipped_noop`、`tokens_used = 0`、`boss_session_id = null`、零通知发送；持有 `active_run_id` 占位时并发触发第二次 tick，验证直返 `HeartBeatLockedSkipResult`（`holdingRunId` 指向原运行，不往 `heartbeat_runs` 写脏记录），且数据库层拒绝 `active_run_id` 指向不存在或不属于本 `job` 的运行。

2. **默认只读自主 + 唯一执行者原子认领 + 租约代次保护 + 拒绝分支与防崩溃重放**
   - 往 `D:/Finance/incoming` 放入两张重复发票并触发巡检：验证 Boss 自主完成只读查重；拟移入异常目录（写操作）时挂起原 `run` 为 `waiting_approval`（释放 `locked_until` 但保留 `active_run_id` 占位，期间新心跳不会重复发第二张审批卡，且数据库唯一索引拒绝同 run 同动作插第二张 `pending` 审批），写入 `approval_requests(status='pending', execution_status='not_started', job_revision=..., action_payload_sha256=...)` 并推企微卡片与桌面 Inbox。
   - 非白名单企微用户点击审批被拒（`ERR_UNAUTHORIZED_APPROVER`）；验证拒绝分支落库 `status='rejected', execution_status='not_started'` 并立即释放 `active_run_id`；白名单用户在企微点击「批准执行」，同事务提交 `status='approved', execution_status='queued'`（数据库拒绝 `approved + not_started` 及空白身份/空渠道）并在 5 秒内回刷卡片置灰；恢复器原子认领唯一 `queued -> executing`（递增 `lease_generation` 并通过 `API-002 createApprovedActionSession` 绑定 `executor_session_id`）完成执行（`execution_status='executed'`，不二次挂起，旧代次 `renewLease` 被拒，终态释放 `active_run_id`）；紧接着桌面端重复点击返回 `alreadyResolved = true` 绝不二次执行；另模拟 `idempotent_action = 0` 的动作在 `executing` 态崩溃重启，验证转为 `uncertain_needs_review` 告警而不自动重放。

3. **显式放权版本冻结、改动自动撤权（含在途运行中止）+ 绝不绕过 `API-002` 硬拒绝**
   - 非人类或无操作人身份注册 `explicit_auto_write` 被数据库约束拦截；人类授权 `job_revision = 1` 后，若修改该任务的 `target_domain`、`prompt_instruction` 或扩大写入目录，`job_revision` 升至 `2` 并自动退回 `readonly_with_approval`（同步清空残留 `auto_write_*` 字段），且任何冻结在 `job_revision = 1` 的在途运行或待恢复审批单在执行写入前因修订失配被立即中止（`ERR_JOB_REVISION_STALE`）；即便已获权，尝试写入 `D:/Finance/invoices/**` 仍被 `PolicyGuardEngine` 直接拦截。

4. **每日 Token 预算熔断 + 静默免打扰 + 冷却去重防轰炸**
   - 将当日 `boss_budget_ledger.tokens_used` 推进至达标 `daily_token_limit`，触发普通 `P2` 巡检：验证直接熔断返回 `skipped_budget_exceeded`，并仅发送 1 条 `P0` 熔断告警（冷却期内重复触发记 `suppressed_dedup`）。
   - 在静默时段（`23:00–08:00`）投递一条 `P2` 日报与一条 `P0` 紧急告警：验证 `P2` 记 `deferred_quiet_hours`（`deferred_until = 次日 08:00`）并在到期调用 `flushDeferredAndRetries()` 时送达；`P0` 立即穿透推送。

5. **企微断连降级与 Daemon 崩溃自愈**
   - 模拟企微 WebSocket 断网时产生审批通知：验证 `wecom` 通道入 `failed_retryable` 队列等待重连补发，同时 `desktop_inbox` 立即送达不阻塞人工审批；模拟巡检中途 Daemon 崩溃重启，`reconcileExpiredAndOrphans()` 自动清理超时租约锁并将残留 `running` 标记 `failed`。
