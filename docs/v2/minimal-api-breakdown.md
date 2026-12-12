# 帕累托最小化 API 拆分设计（按核心价值升序）

> **基线依据**：[主规格文件 v20](../桌面Agent最小设计/主规格文件.md) · [系统架构设计](../v1/architecture.md)
>
> **文档目标**：在**不破坏冻结 v20 契约与 50 表基线**的前提下，按「**帕累托最优拐点**」逐一拆解 `API-001 ~ API-008` 的最小实现边界——明确每个模块**必须保留的不变量与方法**、**可以零返工延后的边缘实现**，并按**核心价值由低到高（严格升序：`#1 -> #8`）**排序，直观呈现「哪些重资产应该后置、哪些灵魂能力必须首发」。
>
> **宿主前提**：本机暂未接入真实 DeepSeek Harness（DSH）源码，因此落地时先在 `apps/desktop-daemon` 内置一套与 DSH Cordis / Slots 同构的**轻量本地宿主接口层**（自带 CLI + 轻量 Web 调试台）；全部 8 个 `@agent/*-core` 保持零 Cordis 依赖，后续接入真实 DSH 仅替换薄适配插件。

---

## 1. 拆分总原则与全局视图

### 1.1 帕累托裁剪四条铁律（确保后续零返工）

1. **Schema 一步到位，逻辑按波次开启**：`M0` 一次性基于 Node 24 内置 `node:sqlite` 迁移全部 **48 张 `STRICT` 表 + 2 张 CJK FTS5 虚表 + 20 个触发器**，消除跨表触发器缺表问题与后期迁移阵痛。
2. **安全不变量永不阉割**：`STRICT` 约束、领域 `dataResidency` / `allowedModelProviders` 门控、父子权限单调收缩、OS 原生凭据存储（Windows DPAPI）、激活即归档只读快照、以及宿主工具执行日志（`dispatched / completed`）在最小版即严格落地。
3. **重状态机与多通道适配器留口不写实现**：OAuth 分代三态刷新、多 Key 轮换与跨厂自动 Fallback、AutoDream OS 排他回滚、`explicit_auto_write`、E2B / SSH、飞书/邮件/短信、`sqlite-vec`、Agents Anywhere 与 Computer Use 在首版只保留 TypeScript 接口或直接关闭入口，避免陷入边缘状态机。
4. **阅读顺序 vs 研发顺序**：
   - 本文按 **核心价值升序（`#1` 最低 → `#8` 最高）** 排列，自上而下先剥离高成本低首版紧迫度的外围模块，最终收束到最核心的 **Top 4（`#5 ~ #8`，即 Wave 1 MVP）**；
   - 实际编码时先做 Top 4，并按 [architecture.md §3.1 依赖 DAG](../v1/architecture.md#31-核心包依赖有向无环图package-dependency-dag) 顺序交付：`M0 基座 -> API-006 -> API-002 -> API-001 -> API-003 -> 轻量宿主闭环`。

### 1.2 八大模块帕累托裁剪总览表（核心价值升序）

| 升序位次 | 规格模块 | 核心价值定位 | v20 全量方法数 | 最小设计保留方法数 | 建议落地波次 | 核心瘦身刀法（省掉的最大复杂度） |
| --- | --- | --- | :---: | :---: | :---: | --- |
| **#1 / 8**（最低） | §2.1 [API-008 远程与桌面视觉](../桌面Agent最小设计/远程控制与桌面视觉控制.md) | 物理接管与移动远控（外围扩展） | 18 | 拆为 `3A` 10 + `3B` 8 | **Wave 3** | 整体独立后置；内部先落 LAN TLS / Tailscale 远控，再落 CUA 桌控与急停钩子 |
| **#2 / 8** | §2.2 [API-007 Dream 与知识库](../桌面Agent最小设计/Dream%20Memory%20与知识库.md) | 长文档检索与夜间记忆整理 | 18 | 拆为 `2B-1` 10 + `2B-2` 8 | **Wave 2B** | 先做纯本地 Markdown + CJK FTS5；延后 AutoDream 4 阶段、OS 排他回滚、`sqlite-vec` 与外部桥接 |
| **#3 / 8** | §2.3 [API-004 Heart Beat 与企微](../桌面Agent最小设计/Boss%20Heart%20Beat%20与消息网关.md) | 24h 主动巡检与移动端审批 | 18 | 17（单管线瘦分支） | **Wave 2A** | 只做 `readonly_with_approval`、`always_run/fs_changes`、`desktop_inbox + wecom`；延后 `explicit_auto_write` 与多通道 |
| **#4 / 8** | §2.4 [API-005 运行环境与沙箱](../桌面Agent最小设计/运行环境与沙箱路由.md) | 隔离执行双手与敏感域锁死 | 17 | 16（双后端） | **Wave 2A 首发** | 只实现 `Local` + `Docker`；延后 `E2B`、`SSH` 适配器与 `registerSshTarget` |
| **#5 / 8** | §2.5 [API-006 多模型与凭据治理](../桌面Agent最小设计/多模型路由与凭据治理.md) | 生命线底座与零外发闸门 | 19 | **10**（降幅最大） | **Wave 1 底座** | 砍掉整套 `OAuthSessionManager`（6 方法 + 2 刷新槽）、首版 `invokeEmbedding`、多 Key 429 池与跨厂自动 Fallback |
| **#6 / 8** | §2.6 [API-002 角色编排与隔离](../桌面Agent最小设计/角色编排与领域隔离.md) | 组织骨架与安全护城河 | 15 | **11** | **Wave 1 骨架** | 延后 `DomainCodeHook` 代码插件、`housekeeper` 杂役与 `createApprovedActionSession`（2A 启用） |
| **#7 / 8** | §2.7 [API-003 技能记忆与学习](../桌面Agent最小设计/技能记忆与%20Learning%20Loop.md) | 个人生产力复利引擎 | 15 | **15**（关闭脚本执行） | **Wave 1 核心** | 阶段一隐藏 `scripts/` 并直返 `ERR_SANDBOX_UNAVAILABLE`；延后衰退自动告警巡检 |
| **#8 / 8**（最高） | §2.8 [API-001 Nanny 与 Boss 画像](../桌面Agent最小设计/Nanny%20学习与%20Boss%20画像.md) | 不可替代的灵魂差异化 | 15 | **12** | **Wave 1 核心** | 本身极轻，几乎全量首发；仅延后 Dream 专用双写接口与 `Soul.md` 导出 |
| **合计** | **8 个核心模块** | — | **135** | **Wave 1 仅 48 方法（35.6%）** | **3 波演进** | **用约 35% 代码量拿到 80% 核心产品价值，零返工演进至全量 v20** |

```mermaid
flowchart LR
    subgraph W3["Wave 3 · 外围物理接管 (核心价值 #1)"]
        A8["#1 API-008 远控与 CUA"]
    end
    subgraph W2["Wave 2 · 主动助理与知识库 (核心价值 #2 ~ #4)"]
        A7["#2 API-007 知识库 -> AutoDream"]
        A4["#3 API-004 HeartBeat + 企微"]
        A5["#4 API-005 Local + Docker 沙箱"]
    end
    subgraph W1["Wave 1 · 最小闭环 MVP (核心价值 #5 ~ #8，仅 48/135 方法)"]
        A6["#5 API-006 API Key + DPAPI"]
        A2["#6 API-002 领域隔离 + 角色编排"]
        A3["#7 API-003 三区技能 + /learn"]
        A1["#8 API-001 Nanny 画像灵魂"]
    end

    W1 --> W2 --> W3
```

---

## 2. 逐模块最小设计拆解（按核心价值升序 `#1 -> #8`）

---

### 2.1 `#1` · `API-008` 远程控制与桌面视觉控制（v6）

- **核心价值评级**：★☆☆☆☆（1 / 8，最低首版紧迫度）｜**归属波次**：`Wave 3`
- **为什么排在升序第 1**：手机远控电脑与视觉键鼠操作属于锦上添花的物理接管能力；同时涉及 TLS/Tailscale 组网、Ed25519 防重放、OS 低级键鼠钩子（`WH_KEYBOARD_LL` / `WH_MOUSE_LL`）、密码框涂黑与多触发器联锁，工程与实机测试成本最高。没有它完全不影响桌面端全部智能体与记忆核心价值。
- **最小化拆分策略**：在 `Wave 3` 内再一刀切为 **`3A`（远控对话与审批）** 与 **`3B`（桌面视觉控制 CUA）**，不捆绑上线：

| 切片 | 纳入的精确接口方法 | 绝不妥协的最小不变量 | 延后项（留口不写） |
| --- | --- | --- | --- |
| **3A · Agents Anywhere 最小远控**（10 方法） | `RemoteTransportAdapter`: `start`, `stop`, `disconnectDevice`, `pushEvent`<br>`RemotePairingService`: `registerTransport`, `createPairingToken`, `completePairing`, `authenticateRequest`, `revokeDevice`, `listDevices` | ① 配对时固定 `target_access_level`（`read_only_monitor` / `host_equivalent`）与 Ed25519 公钥；<br>② 服务端重算规范签名 + `remote_request_nonces`（覆盖时钟领先 ±60s）；<br>③ 严禁暴露公网端口，`SecretVault` 只写不读明文；<br>④ 吊销设备 `<1s` 断开连接。 | `E2eeCloudRelayAdapter`（云中继）；首版仅实现 `LanTlsTransportAdapter` 或 `TailscaleTransportAdapter` 其一。 |
| **3B · Computer Use 最小桌控**（8 方法） | `ComputerUseController`: `updatePolicy`, `acquireExclusiveLease`, `renewLease`, `requestHighRiskConfirmation`, `resolveHighRiskConfirmation`, `executeAction`, `releaseLease`, `emergencyInterrupt` | ① 全机单时刻至多 1 个活跃租约 + 6 个触发器全生效（含 `trg_approval_end_revoke_cua_leases`）；<br>② 独立 `screenCaptureEgress`（`local_only`/`global` 恒 `forbidden`）；<br>③ `local_only_mandatory` 强制本机确认 + `<100ms` 硬件急停与红框浮层。 | 后台无人值守自动发起 CUA（可先仅开放前台人类发起的 `desktop_local` / `remote_human` CUA，再开 `approved_background`）。 |

---

### 2.2 `#2` · `API-007` Dream Memory 与知识库（v8）

- **核心价值评级**：★★☆☆☆（2 / 8）｜**归属波次**：`Wave 2B`
- **为什么排在升序第 2**：知识库与夜间 AutoDream 整理属于“数据积累到一定规模后才放大价值”的复利模块；前期对话和偏好样本较少时，先跑通日常对话、偏好与技能闭环收益更大。而且 AutoDream 的 OS 强制排他回滚（Windows `dwShareMode=0` + `write_progress.log` 崩溃注入 / POSIX 降级）是全系统最精密的磁盘一致性逻辑，极适合与纯知识库拆分上线。
- **最小化拆分策略**：切成 **`2B-1`（本地 Markdown 知识库 + CJK FTS5）** 与 **`2B-2`（AutoDream + 向量/外部源增强）**：

| 切片 | 纳入的精确接口方法 | 绝不妥协的最小不变量 | 延后项（留口不写） |
| --- | --- | --- | --- |
| **2B-1 · 最小本地知识库**（10 方法） | `KnowledgeLibraryService`: `upsertDocument`, `summarizeIntoKnowledge`, `bindSupplement`, `archiveDocument`, `rollbackDocumentVersion`, `reconcilePendingIntents`, `syncFromFilesystem`, `rebuildSearchIndex`<br>`HybridSearchEngine`: `search`, `readDocument` | ① 首笔触盘前原子预认领 `knowledge_operations(status = 'in_progress')` + 单守护进程 `(domain, slug)` 写锁；<br>② 激活即落只读 `archive/v<N>/` 快照；<br>③ 共享 CJK 2+1-gram FTS5（3 个同步触发器）+ `supplementContext` 版本外键漂移检测；<br>④ 检索返回硬标 `usableAsAuthority: false` 与领域硬隔离。 | `rebuildSearchIndex` 首版仅做 `includeVectors: false`（纯 FTS5，零云端 Embedding 风险）。 |
| **2B-2 · AutoDream 与混合向量增强**（8 方法） | `DreamConsolidator`: `runDreamCycle`, `listPendingProposals`, `resolveDreamProposal`, `rollbackDreamRun`<br>`HybridSearchEngine`: `registerExternalProvider`, `registerEmbeddingProvider`<br>`ExternalKnowledgeProvider`: `healthCheck`, `search` | ① `*` 与单域触发器互斥 + `API-001` `row_version` CAS 条件写（绝不自动改 `explicit_default`）；<br>② `local_only` 全路径禁云端 Embedding；<br>③ `rollbackDreamRun` 写前 OS 排他门控与 Windows D2 保守转 `conflict_needs_review`。 | `sqlite-vec` 扩展、`knowledge-hub` 外部桥接与夜间自动 Dream 均可按开关逐一启用。 |

---

### 2.3 `#3` · `API-004` Boss Heart Beat 与消息网关（v7）

- **核心价值评级**：★★★☆☆（3 / 8）｜**归属波次**：`Wave 2A`
- **为什么排在升序第 3**：把 Agent 从“被动问答”升级为“24 小时替你盯着目录、在企业微信发审批卡片”的主动助手，体验跃升非常明显；但它是顶层编排消费者，必须等底层模型、领域隔离、技能和沙箱就绪后才能真正干活。
- **最小设计切线**（18 方法中保留 17 方法，但大幅收窄分支复杂度）：

| 维度 | 最小设计（Wave 2A 必留） | 延后增强（留口暂不实现） |
| --- | --- | --- |
| **保留接口方法（17/18）** | `ScheduleRegistryService`: `upsertJob`, `setJobEnabled`, `listJobs`, `updateGlobalGuardrails`<br>`HeartBeatRunner`: `executeTick`, `renewLease`, `pauseForApproval`, `resolveApproval`, `processQueuedApprovalResumes`, `reconcileExpiredAndOrphans`<br>`NotifyGatewayService`: `registerAdapter`, `dispatch`, `flushDeferredAndRetries`<br>`NotifyChannelAdapter`: `send`, `updateCardState?`, `connect?`, `disconnect?` | `ScheduleRegistryService.renderHeartbeatMarkdown`（单向只读导出视图，随时 20 行补齐）。 |
| **逻辑与分支瘦身** | ① **单条统一管线**吃掉 `heartbeat_patrol`、`cron_task`、`one_shot`（仅 `one_shot` 终态自动 `enabled=0`）；<br>② **仅开放 `autonomyMode = 'readonly_with_approval'`**；<br>③ `PreCheckSpec` 首批仅落 `always_run` + `fs_changes`；<br>④ 通道首批仅落 `DesktopNotifyAdapter` + `WeComWsAdapter`（`@wecom/aibot-node-sdk`）。 | ❌ `explicit_auto_write` 任务级自动放权分支与 UI；<br>❌ `degraded_skills_or_drafts` / `dead_letter_backlog` 预检；<br>❌ 飞书、邮件、短信通道适配器。 |
| **绝不妥协的不变量** | `active_run_id` 占位与 300s 租约分离、冻结 `job_revision` 与技能三元组、`BEGIN IMMEDIATE` 同事务先预建 `depth=0` 执行根再认领 `queued -> executing`、日预算熔断与 `boss_budget_reservations` 逐笔预留、企微 `allowedUserIds` 白名单校验。 | — |

---

### 2.4 `#4` · `API-005` 运行环境与沙箱路由（v6）

- **核心价值评级**：★★★☆（4 / 8）｜**归属波次**：`Wave 2A 首发`
- **为什么排在升序第 4**：它是把 Agent 从“纯文本大脑”变成“带安全护具的动手执行者”的关键一步，也是放开 `API-003` 技能 `scripts/` 执行和 `API-004` 后台写任务的前置依赖。在 Wave 1 期间技能脚本入口保持关闭（硬返 `ERR_SANDBOX_UNAVAILABLE`），一进 Wave 2A 最先交付它即可全线解封安全执行能力。
- **最小设计切线**（17 方法中保留 16 方法，仅实现 2 个后端适配器）：

| 维度 | 最小设计（Wave 2A 首发必留） | 延后增强（留口暂不实现） |
| --- | --- | --- |
| **保留接口方法（16/17）** | `RuntimeRouterService`: `upsertProfile`, `listProfiles`, `resolveBackend`, `checkBackendHealth`<br>`SandboxLifecycleManager`: `registerAdapter`, `acquireForSession`, `executeCommand`, `destroyBySession`, `reconcileOrphans`<br>`ExecutionBackendAdapter`: `healthCheck`, `provision`, `execute`, `readFile`, `writeFile`, `destroy`, `listManagedExternalRefs?` | `RuntimeRouterService.registerSshTarget`（随 SSH 后端一并开启）。 |
| **后端与路由瘦身** | 仅实现 **`LocalBackendAdapter`**（Windows OS 沙箱 / ACL）与 **`DockerBackendAdapter`**（本地 Docker Engine API）。 | ❌ `E2bBackendAdapter`（云微虚拟机）；<br>❌ `SshBackendAdapter`（远程主机执行）。 |
| **绝不妥协的不变量** | ① `ctx.shell + ctx.fs` 同会话成组替换；<br>② 严格 **Fail-Closed**：`local_only` 的 `skill_script` / `untrusted_code` 强制无网 Docker，Docker 不可用硬返 `ERR_SANDBOX_UNAVAILABLE` 绝不退回宿主机；<br>③ `deniedWriteSubpaths / deniedReadSubpaths` 下沉至 Windows ACL / Docker `:ro` 与排除挂载，不可表达即抛 `ERR_POLICY_NOT_ENFORCEABLE_IN_SANDBOX`；<br>④ 整单截止线不反向拉长 + `spill/` 输出限流 + 会话归档即销毁容器。 | — |

---

### 2.5 `#5` · `API-006` 多模型路由与凭据治理（v9）

- **核心价值评级**：★★★★☆（5 / 8 · 生命线底座）｜**归属波次**：`Wave 1 底座（M1）`
- **为什么排在升序第 5 且是 Wave 1 第一大刀**：没有它整个系统连第一轮对话都跑不起来；同时它的全量 v9 规格也是全系统**最适合做帕累托瘦身**的模块——砍掉整套 OAuth 分代三态刷新和复杂多 Key 轮换池后，代码量直接减少 **60%+**，却 100% 保留了三家官方 API Key 推理、Windows DPAPI 安全托管、厂商/端点零外发门控与幂等记账！
- **最小设计切线**（19 方法精简为 **10 方法**）：

| 维度 | 最小设计（Wave 1 必留 · 10 方法） | 延后增强（留口暂不实现 · 9 方法） |
| --- | --- | --- |
| **保留接口方法** | `SecretVaultService`（5/7）: `storeSecret`, `registerEnvFallback`, `readSecretInternal`, `revokeSecret`, `listSecretReferences`<br>`ModelRouterService`（5/6）: `registerApiKeyCredential`, `upsertRoutingProfile`, `invokeChat`, `validateModelOverride`, `getUsageSummary` | `OAuthSessionManager` 全部 6 方法（`getProviderAuthCapabilities`, `startPkceLogin`, `completePkceCallback`, `ensureFreshAccessToken`, `reconcilePendingRefreshes`, `logoutCredential`）；<br>`SecretVaultService` 2 个 OAuth 内部槽方法（`reserveRefreshSecretSlotInternal`, `commitRefreshSecretInternal`）；<br>`ModelRouterService.invokeEmbedding`（留给 Wave 2B-2）。 |
| **逻辑与容错瘦身** | ① 三家官方 API Key（OpenAI / Anthropic / Google Gemini `v1beta`）+ `local_loopback`（`secretRef: null`），每槽先配单把主 Key 稳定跑通流式回复与 `CanonicalToolCall` / `CanonicalToolResult` 归一化；<br>② 凭据库先落 Windows DPAPI（`CurrentUser` + ACL）与纯内存测试驱动。 | ❌ 多 Key 池 429 冷却轮换；<br>❌ 自动跨厂商 `fallbackChain` 切换（首版显式报错即可，待需要高可用时再打开）；<br>❌ macOS Keychain / Linux `libsecret` 适配（本机 Windows 先落 DPAPI）。 |
| **绝不妥协的不变量** | ① 客户端只写不读明文、Vault 内部生成脱敏预览、9 个凭据吊销/激活拦截触发器从 `M0` 即生效；<br>② 强制核验领域 `allowedModelProviders`（省略 / `[]` / `['local_loopback']`）与 `allowedModelBaseUrls`（禁未授权跨主机 3xx 重定向）；<br>③ `(session_id, route_slot)` 粘性绑定 + `(logical_call_id, attempt_id)` 幂等用量落库；<br>④ 断流后禁止静默续拼，记录 `stream_interrupted`。 | — |

---

### 2.6 `#6` · `API-002` 角色编排与领域隔离（v7）

- **核心价值评级**：★★★★☆（6 / 8 · 组织骨架与护城河）｜**归属波次**：`Wave 1 骨架（M2）`
- **为什么排在升序第 6**：这是系统区别于“普通单窗口 ChatBot”的根本结构——把财务、法务、研发、日常彻底隔开，按 `Leader -> Worker -> Jobber` 明确权限层级与单跳跨领域协作。一旦首版省略它，后续再补领域隔离会导致会话、记忆、技能和路径权限全部推倒重来。
- **最小设计切线**（15 方法精简为 **11 方法**）：

| 维度 | 最小设计（Wave 1 必留 · 11 方法） | 延后增强（留口暂不实现 · 4 方法） |
| --- | --- | --- |
| **保留接口方法** | `DomainPackRegistry`（3/4）: `registerPack`, `getPack`, `listActivePacks`<br>`RoleSessionService`（3/4）: `createSession`, `getSession`, `reconcileOrphans`<br>`DelegationOrchestrator`（3/3）: `delegateToWorker`, `dispatchJobber`, `requestLeaderConsultation`<br>`PolicyGuardEngine`（2/2）: `evaluateToolCall`, `validateDelegation` | `DomainPackRegistry.registerCodeHook`、`DomainCodeHook.beforeTurnStart?` / `beforeToolCall?`（声明式 JSON 规则已覆盖 95% 场景，代码 Hook 后置）；<br>`RoleSessionService.createApprovedActionSession`（随 Wave 2A `API-004` 启用，接口签名先保留）。 |
| **角色与杂役瘦身** | ① 首版支持 `Leader (depth=0)`、直连/委派 `Worker (depth=0/1)` 与 `Jobber (executor / consultant)`；<br>② 领域包以静态 JSON 清单加载 + `global` 内建只读基线。 | ❌ `housekeeper` 细分杂役；<br>❌ `Boss` 巡检会话创建分支（随 Wave 2A 启用）；<br>❌ 领域包运行期热重载 UI。 |
| **绝不妥协的不变量** | ① 会话创建即锁定 `effective_policy_json`；<br>② 严格 5 层 Deny-Wins 求值与 `policy_audit_logs` 落库，严禁改写模型已提交参数；<br>③ 父子权限单调收缩（无例外）与 `subagent.maxDepth = 2`；<br>④ `consult_leader` 强制 `hop = 1` 单跳只读并裁剪委派与写工具；<br>⑤ Jobber 终态回写后自动归档 + 启动 `reconcileOrphans()` 兜底。 | — |

---

### 2.7 `#7` · `API-003` 技能记忆与 Learning Loop（v7）

- **核心价值评级**：★★★★★（7 / 8 · 生产力复利引擎）｜**归属波次**：`Wave 1 核心（M4）`
- **为什么排在升序第 7**：如果说对话只能解决眼前问题，那么「把复杂任务沉淀为可跨会话复用的标准化技能包」就是让 Agent **越用越能干**的核心复利引擎。其三区文件系统（`drafts / active / archive`）和 `agentskills.io` 兼容设计非常干净，实现成本适中、用户获得感极强。
- **最小设计切线**（保留全部 15 个轻量方法签名，但阶段一收紧 2 处执行与巡检分支）：

| 维度 | 最小设计（Wave 1 必留 · 15 方法核心版） | 延后增强（随 Wave 2 自然解封） |
| --- | --- | --- |
| **保留接口方法** | `SkillRegistryService`（10/10）: `reconcilePendingPublishAndDrafts`, `syncFromFilesystem`, `listCatalog`, `readSkillBody`, `readSkillAsset`, `approveDraft`, `rejectDraft`, `archiveSkill`, `rollbackSkillVersion`, `listSkillsForManagement`<br>`SkillLearningWorker`（4/4）: `enqueueJob`, `start`, `stop`, `processNextLearningJob`<br>`SkillExecutionTracker`（1/1）: `recordOutcome` | 无需删接口（单方法都很薄），但以下 2 处运行时行为后置。 |
| **逻辑与入口瘦身** | ① **阶段一关闭技能 `scripts/` 执行**：工具目录隐藏脚本执行入口，服务端直调一律返回 `ERR_SANDBOX_UNAVAILABLE`（等 Wave 2A `API-005` Docker 沙箱到位即解封）；<br>② `recordOutcome` 首版仅记录复用与成败计数，不触发衰退告警推送。 | ❌ 连续失败自动标 `degraded` 与衰退告警巡检（等 Wave 2A 接通 `API-004` 通知网关）；<br>❌ 技能内可执行脚本运行（等 Wave 2A 接通 `API-005` Docker）。 |
| **绝不妥协的不变量** | ① `drafts/` 绝不对模型可见；<br>② 批准发布先冻结完整原草案副本校验 `expectedBundleSha256`，再一次性写入只读 `archive/v<N>/`、原子切 `active/` 并同事务更新 SQLite、`skill_fts` 与 `API-001.syncSkillMemoryPointer`；<br>③ 启动先 `reconcilePendingPublishAndDrafts()` 再 `syncFromFilesystem()`；<br>④ 目录/正文/附件三入口均由服务端按真实 `(role, domain)` 鉴权 + 共享 CJK 2+1-gram FTS5 检索。 | — |

---

### 2.8 `#8` · `API-001` Nanny 学习与 Boss 画像（v6）

- **核心价值评级**：★★★★★（8 / 8 · 最高核心价值 · 压轴灵魂）｜**归属波次**：`Wave 1 核心（M3）`
- **为什么排在升序最高位**：这是整套产品**最不可替代的灵魂价值**——你在与财务/研发/日常对话中随口立规矩、点击交付物「采用此版」、或随手点个赞/踩，后台 Nanny 就悄悄沉淀证据、提炼长期偏好并在下一轮无感生效，既不破坏缓存又能随时一键撤销。同时它只有 7 张表、0 个复杂触发器、1 个串行 Worker，**实现成本最低而产品差异化最高**，是整个系统性价比的绝对制高点。
- **最小设计切线**（15 方法保留 **12 方法**，基本全量首发）：

| 维度 | 最小设计（Wave 1 必留 · 12 方法） | 延后增强（留口暂不实现 · 3 方法） |
| --- | --- | --- |
| **保留接口方法** | `FeedbackIngestService`（2/2）: `ingest`, `listFeedbackEventsSince`<br>`NannyQueueWorker`（4/4）: `start`, `stop`, `notify`, `processNextPendingEvent`<br>`BossProfileService`（6/9）: `resolveTurnContext`, `recordRequestTrace`, `listMemories`, `revokeMemory`, `rollbackVersion`, `syncSkillMemoryPointer` | `BossProfileService.applyDreamMemoryMutation`、`rollbackDreamMemoryDelta`（随 Wave 2B-2 AutoDream 启用）；<br>`BossProfileService.renderSoulMarkdown`（单向导出视图，随时 15 行补齐）。 |
| **绝不妥协的不变量** | ① 严格 `actor === 'human'` 门控，原生消息赞/踩绝不直接进入模型上下文；<br>② 串行证据聚合与共性升格防画像漂移；<br>③ `resolveTurnContext` 按真实 `domain + taskType + conditions` 筛选并计算 `contextHash`，哈希未变跳过注入保 Prefix Cache，轮内冻结快照；<br>④ 偏好快照、撤销与整版回滚严格限定 `memory_type = 'episodic_preference'`，绝不误伤 `API-003` 的 `skill_sop` 指针；<br>⑤ 通过可回放 `listFeedbackEventsSince` 游标无缝驱动 `API-003`。 | — |

---

## 3. 轻量本地宿主适配层约定（替代未就位的 DSH 宿主）

因本机暂未拉取 DeepSeek Harness（DSH）源码，`Wave 1` 在 `apps/desktop-daemon` 内提供极薄的 **Local Harness Host**，用同一套接口语义承接 4 个 `dsh-plugin-*` 插件：

| DSH 原生能力 | 轻量本地宿主接口（`apps/desktop-daemon`） | 未来切入真实 DSH 成本 |
| --- | --- | --- |
| `Cordis` 生命周期与插件注册 | 顺序装配容器 + `onStart / onStop` 钩子 | 仅改插件入口文件，核心包零改动 |
| `ctx.systemPrompt.section / context` | Turn 编排器按 Layer 0~3 拼装冻结消息数组 | 直接映射回 DSH `agent.ctx` 作用域 |
| `ctx.skills` / Tool Pre-Exec Hook | 本地 `ToolRegistry` + 调用前强制过 `PolicyGuardEngine` + 写入 `runtime/tool-journal.jsonl` | 直接映射回 DSH `@deepseek-ai/dsh-skill` 与 Tool Hook |
| Electron / Web UI Slots | 轻量本地 HTTP/SSE 服务 + 极简 CLI / 单页调试台（支持建域对话、点采用/赞踩、Toast 撤销、`/learn` 审批卡） | 替换为真实 DSH Client Slots |
