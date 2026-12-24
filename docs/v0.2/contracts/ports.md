# Rust Port 与 DTO

> **[V0.2.0 适用范围](../README.md)**　本页保留本版依赖的基础约束。下文的离线用例与目标设计均不表示桌面已开放。

[contracts.rs](../../../crates/agent-kernel/tests/phase1_contracts.rs) 通过 Cargo 目标 `phase1_contracts` 编译。身份、路由和推理用途取自 [agent-proto](../../../crates/agent-proto/src/lib.rs)，审查与预算类型取自 [review.rs](../../../crates/agent-proto/src/review.rs)。其余签名按下表描述各 crate 的目标归属。UI 只消费授权投影，不得导出进程内授权、查询结果、审计或存储记录。

**V0.1 Beta 实际归属**　任务 DTO 在 `agent-proto::local_tasks`，纯本机工具在 `agent-local-tools`。`agent-storage::local_tasks::store` 持有任务事务、会话记忆与技能发布。`agent-kernel` 通过 `orchestration` 推进项目计划，通过 `tool_calling` 校验有参工具调用。daemon 处理受信交互、凭据和厂商协议，通过 [`ModelPort::send(self, Dispatch)`](../../../crates/agent-kernel/src/model.rs) 消费单次发送许可。下表的通用异步接口是目标契约。

## 1. 边界与共同约束

- 进程内可信调用使用 `ExecutionContext`。daemon 从活动身份、会话和已冻结任务构造 `identity + TaskKey + session_id + role + grant_ref + task_revision + scope + deadline_ms`。身份、任务、来源及存储连接的 `owner_id` 必须相同。调用方不能代填身份、授权、角色、预算或来源。`grant_ref` 指向本地可收紧的权限上限。
- `DataScope` 绑定账户、来源空间集合、带版本引用、驻留等级与当前执行线的策略修订。来源集需非空、去重、覆盖所有输入。不同账户拒绝聚合。多源取最严驻留与授权交集，任何读、发送、重试、复用均需在使用时复核。新用户输入先持久化取得引用。正式 DTO 禁止缺失来源时套用默认同步。
- JSON 采用 UTF-8 和 `snake_case`。`Id` 为非空不透明字符串，`Revision` 为单调整数，未发生的修订可为 0，已冻结版本从 1 开始。`Millis` 为 UTC 毫秒，预算使用单调时间。跨端整数限 JavaScript 安全范围。`Digest` 为小写 64 位十六进制。`Option::None` 省略，数组必须出现，空集合用 `[]`。JSON 业务值的显式 `null` 与缺省字段分开处理。
- `Object` 是已验证的 JSON 对象。拒绝重复键、非有限数和未知授权字段。字段名以 `_json` 结尾的 Rust String 保存原始对象文本，先按注册 Schema 严格解析，再传入业务对象。SQLite 的 `*_json` 列按 [存储契约](storage.md) 独立约束。凭据只存在于装配层。
- 枚举按协议映射。`CriterionRule` 与同级 `kind + rule` 对应，例如 `Coverage` 为 `{"kind":"coverage","rule":{"manifest_ref":"manifest-1","manifest_sha256":"…","expected_count":40}}`。`ModelEvent` 使用 `type` 和同级载荷。`EventEnvelope.kind` 使用点分事件名，按 [执行契约](execution.md) 校验。`Fault` 只含稳定错误码及可重试标记，禁止传播内部上下文。
- `Op<'a,T>` 使用有界生命周期的异步返回，允许持有接口对象。禁止跨等待持有 SQLite 事务、VM 内存借用或会被回调再次请求的锁。取消 future 不能证明外部动作已取消，恢复以持久账本为准。

### 1.1 工作区与接入端口

以下是 [v2.2 身份契约](identity.md) 的进程内边界。它们支持个人和企业共用内核，不增加 crate。`agent-proto` 定义跨模块值类型，身份、凭据和平台投递均由 daemon 管理。原始凭据、授权许可及登录回调不生成 TypeScript 类型。

| 定义位置 | 方法 | 约束 |
|---|---|---|
| `agent-daemon::IdentityPort` | `list / current / transition` | 选择页无活动身份。以预期代次串行变更，返回 `ActiveIdentity` 或空。企业登录从受信连接引用发起，个人区不要求企业令牌。 |
| `agent-kernel::RouteResolver` | `resolve(&RouteIntent) → Reply<RouteBinding>` | 按可信配置和明确选择解析唯一绑定，禁止从服务商或凭据猜测付费方式。无路由不构造占位地址。完整来源集合及逐来源均需通过 `InferenceGrant` 校验。 |
| `agent-daemon::PlanAuthorizationPort` | `status / connect / reauthorize / cancel / disconnect` | 个人区专用。只提供遮盖后的状态、临时流程标识或撤销回执。系统浏览器回调由 daemon 单独处理，原始凭据不经 IPC。 |
| `agent-daemon::CredentialStore` | `prompt / authorize_once` | 仅 `api_key` 可用原生密钥输入。`CredentialTarget::Inference` 绑定完整路由和用途，`EnterpriseAudit` 独立绑定企业身份和接收端。无认证的本机后端不申请许可。适配器只能消费本次有效许可。 |
| `agent-daemon::AuditSink` | `deliver(AuditDelivery) → AuditAck` | 企业客户端仅允许发送 `projection`。原事件、身份与来源留在本机。`confirmed / retry_later / blocked / cancelled` 分别对应确认、退避、待核对、取消。个人区仅保留事务内本地审计，不装配发送器。 |

`ActiveIdentity` 包含 `mode, owner_id, session_epoch, config_revision`。`RouteBinding` 在这四项之上增加 `backend, endpoint_id, provider, auth_method, billing_source`。九字段全部必填。旧配置缺项时提示重新选择，不从已保存的密钥补齐。`RouteIntent` 仅描述本次需求，费用来源取自 daemon 已确认配置，禁止由模型或工具指定。

### 1.2 模型、认证与计费的独立维度

| Rust 类型 | 按声明顺序对应的协议值 | 责任 |
|---|---|---|
| `Provider` | `openai / google / anthropic / deepseek / openai_compatible / enterprise_managed / local` | 服务商或受管模型来源。兼容协议不能冒用官方服务身份。 |
| `AuthMethod` | `api_key / chatgpt_oauth / enterprise_sso / none` | 如何验证本次模型使用权限。`none` 只用于合规本机后端，企业身份校验仍执行。 |
| `BillingSource` | `chatgpt_plan / api_project / enterprise / local_compute` | 用量归属。费率、促销抵扣和可用余额以服务方账单为准。 |

显式映射 `OpenAi → openai`、`DeepSeek → deepseek`、`OpenAiCompatible → openai_compatible`、`ChatGptOAuth → chatgpt_oauth`、`ChatGptPlan → chatgpt_plan`，避免缩写被自动拆词。`RouteBinding::supported_combination` 只校验[类型允许的组合](../../../crates/agent-proto/src/lib.rs)，不会签发访问许可。应用还须验证配置中的服务商实际身份、模型映射、账户或项目、工作区、用途和来源限制。示例中两个 OpenAI 路径可以复用同一端点 ID，不能共享授权、凭据、缓存或账单。

`InferenceGrant` 绑定 `owner_id, source_spaces, purpose, backend, endpoint_id, provider, auth_method, billing_source, config_revision`。每次发送、复用、续办及提交结果时核对原始路由。常规 OAuth 续期仅更新受保护凭据代次，涉及授权或计费变化的操作必须推进配置修订。`ModelRequest.route` 不能原样发往服务商。

`PlanStatus` 的 `auth_state` 与 `quota_state` 分别描述连接权限和用量可用性。合法身份不能替代套餐使用授权，用量状态也不能替代对外发送数据的许可。详见[服务商授权](provider-auth.md)与[本机协议](execution.md)。

## 2. 六个核心端口

| 唯一定义位置 | 入口与返回 | 强制行为 |
|---|---|---|
| `agent-kernel::ModelPort` | `infer(ModelRequest) → ModelStream` | daemon 注入个人直连、受控本机或企业 Gateway 适配器。`next` 顺序读取帧，`cancel` 停止接收。未获得合法终态与正常结束前不得派发工具。见 [模型适配](gateway.md)。 |
| `agent-memory::MemoryPort` | `record_event / build_turn_context / search_memory / manage` | 记录事件按身份去重，构造同一快照，检索回查当前授权，写命令绑定期望版本。仅允许四个方法。 |
| `agent-kernel::ContextEngine` | `assemble(ctx, memory, budget) → ContextPlan` | 生成可见消息、有效来源、缓存键与 Token 计数。超过预算先分段压缩，仍超限返回 `ERR_MODEL_LIMIT`。不得丢弃限制、失败记录及必需验收条件。 |
| `agent-kernel::ToolEngine` | `search / execute / resume` | 披露与使用分别授权。根调用按 `CallKey::Root` 认领，宿主请求由桥派生 `Callback`。续办从策略与账本取冻结动作，外界无法传入新参数。 |
| `agent-policy::PolicyGuard` | `decide(&PolicyInput) → PolicyDecision` | 纯计算，按内置、父级、空间、任务、会话五层取最严。未知限制拒绝。决策不直接产生 I/O 或写审计。 |
| `agent-sandbox::SandboxPort` | `perform(FileOp) → ToolResult` | 复核 `authorization_ref`、执行 ID、目标最终身份和摘要。只允许枚举、读取、搜索、元数据及受控交付写入，PTC 禁写。无法强制时拒绝。 |

工具参数的一次转换路径为 `CanonicalToolCall.arguments_json → 校验后的 Object → ToolRequest`。保留冻结原文、规范化摘要与注册工具版本。PTC 内部的 `HostCallRequest.arguments` 直接接受同样的对象校验。工具拒绝、挂起与待核对使用 `ToolResult.status`，可执行结果不能只凭外层 HTTP 成功来判断。

### MemoryPort 的四项契约

| 方法 | 幂等或并发前提 | 结果 |
|---|---|---|
| `record_event` | 人类反馈或学习信号使用事件 ID，关闭会话按来源引用及版本去重。相同身份不同内容报冲突。 | 保存成功或已提交视为成功，异步结果按原始来源重新授权。 |
| `build_turn_context` | 固定账户、空间、画像修订及来源快照，重算质量和撤销投影。 | `MemorySlice` 仅含可见引用及摘要键，内容按当前权限读取。 |
| `search_memory` | `limit` 为 1 至 50，禁止跨账户或授权外工作线检索。 | 排除撤销、隔离和越权候选，按适用范围、显式优先、相关度、召回质量和稳定 ID 排序。 |
| `manage` | 设置、撤销、回滚和收紧驻留需要可信确认，按 `expected_profile_revision` 条件写入。自动路径只有 `ApplyInferred`，禁止改变显式偏好。 | 返回新的授权切片。历史查询只读。旧修订返回 `ERR_REVISION_CONFLICT`，不得覆盖后写内容。 |

## 3. 其余模块与新增能力

| 归属 | 依赖与调用方向 |
|---|---|
| `agent-proto` | 共享标识、DataScope、事件与 DTO。跨端只暴露经校验的消息形状和授权视图。 |
| `agent-ptc` | 定义 `HostCall`。Kernel 实现回调，持有执行上下文，逐次授权和认领。VM 无数据库和模型凭据。 |
| `agent-skills` | `SkillProvider.lookup / propose / publish`。草案从不可变内容引用生成，发布需核对发布意图与专用批准。Memory 与 Skills 仅消费各自事件。 |
| `agent-bus` | `Transport.wake` 按账户、空间、事件和受众唤醒本地消费者。通道只负责通知，持久记录来自 `destination=local` 的 outbox。 |
| `agent-storage` | 提供短事务、审计、去重、版本快照与回放水位。基线 DDL 见 [schema.sql](../../../crates/agent-storage/migrations/001-base.sql)，桌面迁移见[存储契约](storage.md)。 |
| `agent-kernel` | 负责模型编排和 `Validator`。`TaskAcceptance` 为冻结输入，`ExecutionEvidence` 为可复核依据，`OutcomeEvaluation` 是带版本的独立结论。v2.3 的 [ReviewLoop](review-runtime.md) 独立发起只读审查，Validator 仍不访问模型。 |
| `agent-daemon` | 装配上述端口、受信请求上下文和可用端点。注册确定性检查器、处理超时、订阅、恢复及待投事件。 |

`Validator.verify` 接收任务及已按来源重新鉴权的 `VerifiedFacts`。Kernel 解析具体事实，检查证据集合与冻结输入、修订和摘要一致。注册校验器只接收纯数据，不暴露文件或工具句柄。`aggregate` 仅归并已验证的必需项。证据校验、条件完整性、人工确认和 CAS 提交依照 [任务验收](task.md) 执行。`LearningSignal` 的处理另见 [经验治理](learning.md)。

## 4. 契约拒绝与重试

| 情形 | 错误与动作 |
|---|---|
| 条件为空、未知检查器或条件重复 | `ERR_ACCEPTANCE_INVALID`，拒绝创建或冻结，不能默认为通过。 |
| 证据缺失、失效或无法证明 | 已登记条件计算 `unknown`。伪造来源或主体请求返回 `ERR_SCOPE_INVALID`，不得附带不可见细节。 |
| 过期版本或决定 | `ERR_REVISION_CONFLICT` 或 `ERR_APPROVAL_STALE`。刷新状态并按需重新确认。 |
| 相同业务键且内容不同 | `ERR_IDEMPOTENCY_CONFLICT`，拒绝覆盖。跨账户请求先做权限检查。 |
| 工具副作用未知 | `ERR_NEEDS_REVIEW`，禁止自动重发及成功学习。 |
| 旧库未绑定或归属不符 | `ERR_PROFILE_UNBOUND` 或 `ERR_SCOPE_INVALID`，保持隔离，不猜测 owner。 |
| 企业会话失效 | `ERR_AUTH_REQUIRED`，锁定该企业区，不借用个人配置。 |
| 路由或会话代次过期 | `ERR_POLICY_CHANGED`，废弃旧计划并复核来源。 |
| 缺模型或个人 Key | `ERR_MODEL_NOT_CONFIGURED` 或 `ERR_CREDENTIAL_REQUIRED`，保留本地使用能力。 |
| 套餐未获用量授权或需重新连接 | `ERR_PLAN_CONSENT_REQUIRED / ERR_PLAN_REAUTH_REQUIRED`，保留本地身份，提示对应操作。 |
| 用量受限或暂不可用 | `ERR_PLAN_LIMIT / ERR_PLAN_UNAVAILABLE`，阻断当前请求，禁止自动更换计费来源。 |
| 必需能力无法满足 | `ERR_MODEL_CAPABILITY`，禁止削弱预算、审批或工具安全约束后自动再试。 |
| 本机推理不可用 | `ERR_LOCAL_MODEL_REQUIRED`，保留可恢复任务。不得从上下文静默删除敏感项再重发。 |

其他协议错误遵循对应的执行与 Gateway 契约。可重试只允许安全读取、重新查询既有结果或已明确具备幂等保证的动作。
