# 模型路由、计费授权与响应流

> **[V0.2.0 适用范围](../README.md)**　本页保留本版依赖的基础约束。下文的离线用例与目标设计均不表示桌面已开放。

**V0.1 Beta 适用范围。** 桌面使用[套餐 Responses](../../../crates/agent-daemon/src/personal/oauth/inference.rs)与[四家固定 API 端点](../../../crates/agent-daemon/src/personal/provider_wire.rs)。现行认证、计费与工具范围见[个人模型](personal-models.md)。下文为通用协议与离线基线，企业 Gateway、本机模型包和自选服务地址均未开放。

本文细化[架构 v2.2](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.2.md)与[工作区身份](identity.md)中的推理和审计边界。[Rust 类型](../../../crates/agent-kernel/tests/phase1_contracts.rs)定义内部对象，[服务商授权与适配](provider-auth.md)定义 OAuth、模型目录和厂商线协议。本文确定一个请求在何种授权下可以发送、如何归一响应及何时能执行工具。企业底座正式协议独立确认。

## 1. 身份、后端与七种准入组合

个人模式无需 Harness 账号或企业账号即可启动、管理工作线和浏览本地成果。选用 ChatGPT 套餐需要单独登录 ChatGPT 并授权套餐用量。选择 API 项目则使用相应服务商的 Key。两者都不能标识本机用户、解锁企业能力或代替人类批准操作。

Kernel 提交 `RouteIntent`，由 daemon 的 `RouteResolver::resolve` 解析为 `RouteBinding`。解析通过后，Kernel 才调用 `ModelPort::infer(ModelRequest) -> ModelStream`。daemon 管理受信配置、凭据与适配器。渲染器、Memory、Skills 和 PTC 都拿不到模型凭据。模型只能提出工具请求，动作授权、执行和验收由 Harness 控制。

### 1.1 组合白名单

工作区模式 `mode` 与后端 `backend` 决定适用边界。提供商 `provider`、认证方式 `auth_method` 和计费来源 `billing_source` 分开记录。五项联合校验，仅以下七行有效。字段缺失、额外权限字段或未知值均拒绝。禁止从厂商名称、模型别名、URL 或现有凭据反推用户同意的计费方式。

| mode | backend | provider | auth_method | billing_source | 约束 |
|---|---|---|---|---|---|
| `personal` | `direct_api` | `openai` | `chatgpt_oauth` | `chatgpt_plan` | 当前选定的 ChatGPT 账号与工作区已授权套餐用量，使用合规的 Responses 通道。 |
| `personal` | `direct_api` | `openai` | `api_key` | `api_project` | OpenAI API 项目 Key。与同厂商的套餐授权独立。 |
| `personal` | `direct_api` | `google` | `api_key` | `api_project` | Gemini API Key 所属项目。MVP 不允许 Google 订阅或 OAuth 通道。 |
| `personal` | `direct_api` | `openai_compatible` | `api_key` | `api_project` | 单独确认兼容服务商、地址、模型和 Key。禁止借用 OpenAI 套餐授权。 |
| `personal` | `local_model` | `local` | `none` | `local_compute` | 已验证内容不离机的本机进程。 |
| `enterprise` | `enterprise_gateway` | `enterprise_managed` | `enterprise_sso` | `enterprise` | 有效企业身份及组织授权的 Gateway。不得借用个人凭据。 |
| `enterprise` | `local_model` | `local` | `none` | `local_compute` | 企业登录有效，组织明确准入本机进程。推理不附企业凭据。 |

`billing_source` 说明用量归属，不承诺剩余额度、价格或扣款成功。每次请求只允许一个已选组合。加载旧配置时若缺少三项新字段，保持未配置并要求显式选择。禁止为使配置可用而默认填入 API 项目、复用已有 Key 或自动发起登录。

### 1.2 不依赖远程服务的启动路径

- **稍后配置**。允许暂不配置模型。普通推理在构造 `ModelRequest` 前返回 `ERR_MODEL_NOT_CONFIGURED`，敏感推理返回 `ERR_LOCAL_MODEL_REQUIRED`。不创建占位端点，不做登录、连通性探测、自动发现或跨后端回退。用户完成配置后重新预检。
- **两种模式互斥**。个人工作区不自动发起企业登录、配置拉取、模型、审计、遥测或同步请求，不唤醒企业待投队列。仅用户明确选择连接企业后才进入独立登录流程，不能借此转交个人数据。企业模式不得读取个人 Key、个人直连配置或隐式改用个人工作区。首版无企业离线授权，登录失效即锁定企业工作区并暂停推理和发送。
- **两种驻留标签**。`sync_to_platform` 在个人模式下不启用企业同步，也不授予厂商推理权限。`local_only` 在两种模式下均只允许受控本机推理，禁止外发审计。模式、模型后端、驻留等级是三个独立判断条件。

## 2. 内部 DTO 与输入检查

所有 ID 均为非空不透明字符串。字段采用 `snake_case`，时间为 UTC 毫秒。跨端整数上限为 `2^53−1`，序号从 1 递增，工具数组下标从 0 起。可选字段缺省时省略，必填数组即使为空也保留。标为 `*_json` 的 Rust String 必须是单个 UTF-8 JSON 对象文本，拒绝重复键、尾随内容和非有限数。只解析一次到经过校验的对象，保留原始文本供冻结比对，禁止将未经校验的字符串拼入线协议。

| 对象 | 必填字段与规则 |
|---|---|
| `ModelRequest` | `request_id, task_id, session_id, turn_id, step:u32, purpose, scope, route, model_alias, messages, tools, max_output_tokens:u32, deadline_ms:i64`。逻辑请求绑定一个冻结推理步。输入、用途或模型变化需新请求。步号和输出预算为正，截止时间为绝对时间。 |
| `RouteBinding` | `mode, owner_id, session_epoch:u64, config_revision:u64, backend, endpoint_id, provider, auth_method, billing_source`。九个字段在同一层级且全部必填，组合遵循 §1.1。代次与修订为正整数。`endpoint_id` 只引用受信配置，禁止携带地址、Key、Token 或凭据引用。绑定由 daemon 生成并冻结，首发、重试、接收终态均校验。 |
| `DataScope` | `owner_id, source_spaces[], source_refs[], privacy_mode, policy_revision`。顶层修订绑定当前执行线。每个来源含 `space_id, resource_ref, revision, policy_revision`，版本及策略修订为正整数。工作线集合须覆盖所有来源，且与权威来源记录一致。 |
| `ModelMessage` | `role, content, tool_calls[]`，仅 `role=tool` 时必须带 `tool_call_id`。角色仅 `system / user / assistant / tool`。只有 assistant 可以携带非空调用列表。每个工具结果须对应同一上下文中唯一尚未结清的先前调用。历史残缺时禁止把结果当普通用户消息发送。 |
| `ToolSpec` | `name, version, description, input_schema_json`。名称在单次请求中唯一，绑定经策略筛选的注册版本。 |
| `CanonicalToolCall` | `tool_call_id, name, arguments_json`。同一推理步调用 ID 唯一，参数符合当前披露的工具 Schema。不得默认填参或忽略多余字段。 |

`purpose` 基础值为 `chief_plan / space_reasoning / sub_execution / compression / summary / dialectic / skill_draft / correction_analysis`。Chief 只接收可见目标和允许的任务概况。领域判断交给 Space。压缩、摘要、辩证推演、技能提炼和纠错分析均不披露工具，收到工具请求即失败。纠错分析只能提出带证据的候选解释，禁止直接降权、覆盖显式偏好或宣布验收通过。

v2.3 增加 `task_testing / task_repair / task_review / critical_decision`。后两种用途禁止工具。按[阶段选模策略](review-runtime.md)在同一配置修订内选择单独授权的精确映射，每次推理只用一条路由。切换阶段创建新请求，模型、工具与审查意见都不能添加目标或更改计费来源。单个映射的实际目的地发生变化仍按 §3.1 重新授权。

## 3. 授权、路由和实际出站

### 3.1 解析与发送顺序

1. **身份与来源**。检查取消、截止时间、输入结构与预算。会话、任务、`scope.owner_id`、`route.owner_id` 和活动所有者必须一致。逐项核对消息、记忆、工具、结果、摘要和缓存的来源版本。缺失、归属混合、身份模式不匹配或无法证明独立来源时返回 `ERR_SCOPE_INVALID`。
2. **登录与修订**。企业模式先确认会话及租户，失效返回 `ERR_AUTH_REQUIRED`。复核 `session_epoch`、`config_revision` 和全部策略及来源修订。过期绑定返回 `ERR_POLICY_CHANGED`。切换身份或所有者须更新会话代次，更改端点、凭据绑定、服务商、认证方式、计费来源或授权时递增配置修订。常规 OAuth 续期仅在账号、工作区、注册、授权和路由均不变时单独递增凭据区的 `credential_generation`，作废未消费许可，不推进 `config_revision`。
3. **驻留**。取冻结等级与所有输入的最严驻留。任一来源为 `local_only`，首次解析仅选择该模式已授权的 `local_model`。本机能力无法证明、未配置或只提供远程后端时前台受阻、后台保留受阻任务。混合原文的拆分结果仍受原始驻留限制，禁止先发远程分类。普通任务没有可用配置按 §1 处理。
4. **端点与授权**。只使用用户或组织已选择的后端。组合违规、伪造端点或未授予权限均返回 `ERR_POLICY_DENIED`。个人直连须对去重排序后的完整来源空间集合取得显式确认，并逐一校验 `(owner_id, space_id, purpose, endpoint_id, backend, provider, auth_method, billing_source, config_revision)`。只对各单独空间授权不能拼出合并授权。来源集合变化须重新确认，前台授权不能覆盖摘要、复盘、提炼或纠错。企业模式另核对组织许可。本机也须满足当前空间和任务的权限上限。
5. **认证与交付**。端点或模型映射配置无效时返回 `ERR_MODEL_CONFIG`。已知通道无法兑现请求所需能力时返回 `ERR_MODEL_CAPABILITY`。API 项目只取对应所有者及精确目标的 Key，缺失返回 `ERR_CREDENTIAL_REQUIRED`。套餐绑定独立检查授权与额度，见 §3.3。企业凭据仅用于确认过的企业接收方。第一字节发送前复核绑定，任何限制收紧或配置轮换均停止后续发送、取消在途流、拒绝迟到结果，不得把旧尝试交给其他端点。已经外发的内容记录已知范围，不能保证撤回。

`InferenceGrant` 必须匹配当前所有者、完整来源集合、用途、后端、精确端点、提供商、认证方式、计费来源和配置修订。逐来源核验在这份授权范围内执行。daemon 同时校验受保护配置中的实际账户、工作区或项目绑定。切换账号、项目或授权注册必须重新确认并递增配置修订，禁止将账户标识或凭据装入路由 DTO。

远程发送时由适配器向 `CredentialStore::authorize_once` 申请绑定活动身份、路由、用途与接收方的单次许可。个人 API 项目、ChatGPT 套餐、企业推理和企业审计的许可不能互用。许可仅限本次发送，不得写入请求 DTO、日志、错误、普通数据库或重试队列。

`endpoint_id` 是受信配置中的不可变引用。远程端点绑定提供商、规范化的 HTTPS 主机、有效端口、操作路径、服务身份和已解析的模型映射。每次尝试都比较当前解析结果与已确认的绑定，不能只比较 `model_alias` 字符串。更换提供商、操作目标或实际模型必须创建新端点引用、推进配置修订并重新取得授权。即使使用同一 OpenAI 服务、相同操作路径和模型，切换套餐与项目付费也须经用户确认，递增配置修订后以新请求执行。若别名不变而解析结果已变，旧请求返回 `ERR_POLICY_CHANGED`。端点被请求直接替换则拒绝授权。

禁止通配授权、静默跨路径、重定向和未经授权的转发。凭据绑定具体目的地，不随地址编辑转移。模型、工具参数、工作线文件和渲染器请求不得自带目标地址、附加请求头或证书例外。本机目标固定到受控进程，单凭回环地址不足以证明无转发、无遥测或内容不离机。

### 3.2 出站内容白名单

| 个人直连及企业 Gateway 共用的业务投影 | 允许内容 |
|---|---|
| 模型及预算 | 经映射的目标模型及流式开关。输出上限仅对明确支持的通道传输，套餐通道禁止发送 `max_output_tokens`。 |
| 对话 | 经逐段准入的角色和必要内容。历史调用只含已准入的工具名、参数、结果与对话内关联标识。内部调用 ID 使用单次请求内的临时别名对应。 |
| 工具 | 本次已授权工具的名称、经审核的描述及输入 Schema。不得添加其他注册项、执行路径或宿主实现细节。 |

传输层额外只允许经确认的认证及必要协议字段。不得序列化完整的 `ModelRequest`、`RouteBinding`、`DataScope`、任务树、来源引用、证据清单、本机绝对路径、账本、审计、策略或追踪信息。文本、工具参数和嵌套对象也需通过出站检查。若投影会改变冻结工具语义，立即拒绝。首版不复用远端会话和缓存句柄。本机缓存键包含完整九字段路由绑定、实际模型、用途、输入摘要和来源策略修订。缓存命中前复核当前授权及驻留。禁止跨计费来源复用，终态绑定失效时不得命中。

### 3.3 首批个人直连适配

**ChatGPT 套餐**。先检查用户对工作线、用途和目标的本地许可，再检查服务商授权。只有身份登录、没有 `chatgpt.tokens.use.direct` 用量许可时，不得发送推理。该能力仍处预览期，适用客户端、所选工作区和模型需符合服务商要求。参见 [OpenAI 套餐使用范围](https://developers.openai.com/siwc/token-sharing-open-source)及[错误与恢复](https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery)。

| 套餐状态 | 推理前的处理 |
|---|---|
| `auth_state=disconnected / authorizing / identity_only` | 缺少有效用量授权，阻断并返回 `ERR_PLAN_CONSENT_REQUIRED`。不得循环发起 OAuth。 |
| `auth_state=reauth_required` | 授权被撤销或常规续期无法恢复时返回 `ERR_PLAN_REAUTH_REQUIRED`。 |
| `auth_state=authorized` 且 `quota_state=unknown / available` | 其他校验均通过后，仅向已选套餐提交。未知额度不代表还有余额，也不预扣 API 项目费用。 |
| `quota_state=limit_reached / unavailable` | 对已授权请求分别返回 `ERR_PLAN_LIMIT` 或 `ERR_PLAN_UNAVAILABLE`。停止本通道，不以 API Key、其他账号或企业连接补发。 |

上述表格约束普通调度。因限额或暂时性用量故障暂停、又无法查询恢复状态时，只有用户在 `task.resume` 明确确认的同渠道单次请求可按[单次恢复规则](provider-auth.md)重新判定。不得绕过账户资格、工作区限制、数据驻留或任一授权。该请求不参与透明重试、缓存复用或后台调度。

套餐使用公开 Responses API，HTTP 发送 `store=false`、`stream=true` 和本次所需的数组输入。内部 `max_output_tokens` 仅用于本机预算与中止，无法承诺服务端费用上限。要求远端强制限额时发送前返回 `ERR_MODEL_CAPABILITY`。顶层禁用不受支持的工具及参数。工具筛选和 PTC 仍由本地 Harness 负责，只允许依照通道支持的函数形式声明已授权工具。若必要工具无法安全表达则拒绝，禁止原样投递 Responses 原生 `tool_search` 或顶层 `programmatic_tool_calling`。详见 [OpenAI 预览限制](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations)。

**API 项目**。OpenAI Key、Google Gemini Key 和第三方兼容服务各用独立凭据槽、端点与已确认的能力清单。Google Key 归属 Google Cloud 项目，按项目可用资源与实际计费规则处理，不推断个人订阅权益。参见 [Gemini API 密钥](https://aistudio.google.com/docs/api-key)与[计费说明](https://aistudio.google.com/docs/billing)。兼容服务只投影已确认的 Chat Completions 流式子集。禁用 SDK 默认凭据发现、跨通道回退与正文日志。各通道具体映射以[服务商授权与适配](provider-auth.md)为准，企业 Gateway 单独确认协议。

## 4. 归一化流与可执行边界

`ModelStream` 的每条记录均为 `{request_id, attempt_id, seq, event}`。一次尝试一个新 `attempt_id`，`seq` 严格连续。每个 `event` 由 `type` 区分。模型流序号与 UI 的 SSE 回放水位独立。

| 事件 | 载荷与约束 |
|---|---|
| `started` | 首条且仅一次，无额外载荷。发送前失败可以直接产生唯一的 `failed`。 |
| `text_delta` | `text` 为非空增量，仅作临时展示。 |
| `tool_call_delta` | `index, fragment`，按调用下标追加参数的 UTF-8 文本片段，可交错。片段不可执行。 |
| `tool_call_ready` | `index, call`。若有片段，`arguments_json` 必须与该下标全部片段逐字一致。无片段时允许一次完整调用。下标只能关闭一次，关闭后禁止追加。 |
| `usage` | 最多一次，`input_tokens, output_tokens` 为非负整数。厂商增量按已确认口径汇总后再输出。无法确认则省略，不得将未知计为零。 |
| `finished` | 唯一成功终态，`finish_reason=stop` 要求非空文本且无工具调用。`tool_calls` 要求至少一个完整调用、下标从 0 连续且无挂起片段。按下标顺序冻结计划。 |
| `failed` | 唯一失败终态，只有稳定的 `code`，不附原始响应、敏感错误文本或服务端堆栈。 |

适配器确认供应方流结束边界后才可产生成功终态。Kernel 仅在收到合法终态且流正常闭合、任务仍有效且复核路由绑定、当前权限和驻留后，一次性持久化最终答复或整组冻结计划。任意未知类型、序号缺口、错误绑定、重复终态、终态后追加、重复调用 ID、参数非法或截断均不得派发任何调用。收到完整调用但未结束即断流时，整批失败。合法计划仍逐次经过 PolicyGuard、审批及 `tool_journal`，包括 PTC 的每次宿主回调。

ChatGPT 套餐只有收到合法 `response.completed` 才可转为 `finished`。若工具片段已齐甚至已触发 `tool_call_ready`，随后收到 `response.failed`、`response.incomplete`、错误帧或断流，仍须丢弃整批调用，不得写入可执行计划。套餐用量耗尽和不可用的流内错误沿用 §5 分类。参考 [OpenAI 模型与推理](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference)。

`finished` 只表示一次推理已结束。模型回复不直接改变 `TaskAcceptance` 或 `OutcomeEvaluation`。需要验证的事实由 Harness 根据 `ExecutionEvidence` 校验，主观结论由用户确认。

## 5. 预算、错误与恢复

本地首版建议值采用连接 5 秒、首个有效内容 30 秒、有效内容间隔 30 秒、每请求总计 120 秒。取配置值、剩余任务预算与 `deadline_ms` 中的最早截止点，用单调时钟计时，重试不延长总预算。心跳不刷新内容超时。单次流累计解码数据上限 4 MiB，最多 32 个工具调用，每次参数上限 128 KiB。更严的模型、任务及 PTC 配额优先。这些是桌面端默认限制，不能据此假设服务端 SLA。

| 错误码 | 处理 |
|---|---|
| `ERR_SCOPE_INVALID / ERR_POLICY_DENIED / ERR_POLICY_CHANGED` | 拒绝受影响请求，确认来源和权限后重新构建。 |
| `ERR_MODEL_NOT_CONFIGURED / ERR_LOCAL_MODEL_REQUIRED` | 普通推理缺配置或没有满足驻留条件的本机模型。保留本地任务，用户补齐能力后重新预检。 |
| `ERR_CREDENTIAL_REQUIRED / ERR_AUTH_REQUIRED` | 分别提示恢复本端点的个人模型凭据或企业会话。禁止跨模式重试、自动借用其他凭据或随登录迁移历史请求。 |
| `ERR_MODEL_CONFIG / ERR_MODEL_CAPABILITY` | 分别表示配置或映射无效、当前渠道无法满足请求。禁止静默删除必要工具、验收条件和硬预算要求。 |
| `ERR_PLAN_CONSENT_REQUIRED / ERR_PLAN_REAUTH_REQUIRED` | 提示补充套餐用量授权或重新登录对应 ChatGPT 账号。本机工作区及其他服务凭据保持独立。 |
| `ERR_PLAN_LIMIT` | 确认套餐使用受限，例如 `subscription_sharing_usage_limit_exceeded`。不据此断言整个套餐已耗尽或推断重置时间。 |
| `ERR_PLAN_UNAVAILABLE` | 套餐不具资格或用量服务不可用，例如 `subscription_sharing_user_not_eligible`、`subscription_sharing_usage_unavailable`。不得改用 API 项目付费或循环重登。 |
| `ERR_MODEL_LIMIT` | 输入、输出、调用数量超限或已确认配额拒绝。禁止静默裁掉任务验收条件、来源和关键上下文。 |
| `ERR_MODEL_TIMEOUT / ERR_MODEL_UNAVAILABLE` | 只有能证明尚未发送任何请求字节的暂时性连接失败，可在剩余预算内退避 250 毫秒重试一次。首个对外可见流事件发出后不再透明重试。 |
| `ERR_MODEL_PROTOCOL` | 请求或响应结构、事件顺序、Schema、完成原因错误。拒绝整组结果。 |
| `ERR_MODEL_INTERRUPTED` | 已开始但缺少终态、传输中断或无法确认请求结果。记录用量未知，禁止自动重发。 |
| `ERR_CANCELLED` | 取消请求、停止接收结果，已派发的宿主操作按各自账本结算。 |

仅 §5 表中允许的发送前瞬态连接失败可透明重试。保留 `request_id` 与完整九字段绑定，更换 `attempt_id`，重走 §3 并取得新的一次性许可。提供商、认证方式、计费来源、端点、实际模型或配置修订任一变化都终止本次尝试。对 Kernel 只暴露最终尝试的流。无明确服务端幂等能力时，已经送出请求的超时或连接失败不自动补发。重启优先恢复已提交计划和结果，未提交的增量不得当作完成证据。已有工具操作处于未知结果时，先按[架构 v2.2](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.2.md)核对，禁止重新生成调用以绕开账本。

## 6. 本地审计与可选企业上报

本地审计、业务提交和允许投递的 `event_outbox` 在同一事务中写入。平台投影从干净字段重建，禁止将原始本地事件直接序列化。只有事件原始所有者与当前企业身份一致、有效范围为 `sync_to_platform` 且企业策略允许上报的事件可以产生平台审计待投记录。个人事件始终只写本地审计，不因稍后登录企业或修改标签而补传。收紧到 `local_only` 后，旧待投项立即禁止发送。敏感工作线的计数、路径和异常也不得通过遥测外发。

| `PlatformAuditEvent` 字段 | 允许值 |
|---|---|
| `event_id` | 平台投递专用随机 ID，同一事件重试保持不变，不复用内部追踪、会话或资源 ID |
| `tool_category` | `model / file / ptc / dispatch / consult / skill / other` |
| `decision` | `allow / ask / deny` |
| `duration_bucket` | `lt_100ms / ms_100_999 / s_1_9 / ge_10s`，分别表示小于 100 毫秒、100 至 999 毫秒、1 至不足 10 秒、10 秒及以上 |
| `error_code` | 可选，仅限企业适用的稳定错误码，套餐专用及未知错误省略 |

在 [SQLite 契约](../../../crates/agent-storage/migrations/001-base.sql) 中使用 `destination=platform_audit`、`seq=NULL`。本地投递键由 `owner_id, space_id, event_id, destination, audience` 组成。投影专用随机 ID 保存在 `payload_json.event_id`，与本地投递键分开。出队时重新校验白名单和枚举，禁止透传整行。

发送前重新检查原始来源、模式、企业所有者、当前登录、上报授权及受信接收方。切换到个人模式或其他企业所有者时，不启动旧队列的发送流程。原所有者恢复企业登录后逐项复核。来源变为敏感或授权撤销时置 `cancelled`。仅在确认平台支持以同一投影 ID 幂等接收并确定 ACK 语义后启用自动重试。首版建议延迟 1、5、30、120、600 秒，最多追加五次尝试。超限、登录失效或 ACK 语义不明时置 `blocked`，恢复前须重新检查。有效回执按完整投递键条件更新为 `acked`，同一事务写 `acknowledged_at_ms`。重复回执幂等，迟到回执不得恢复已取消项。回执不能删除 UI 事件或代表任务已验收。

## 7. 离线验证与真实接入条件

在本目录运行 `python -B check_gateway.py`。服务商授权状态与协议投影另见[服务商离线检查](check_provider_auth.py)。脚本只使用 Python 标准库，在内存中校验路由、流事件和审计投影。输入 Schema 校验覆盖样本所用的整数字段子集。替身用标识符模拟提供商、目标和实际模型，不能证明真实端点身份、网络隔离或无转发。真实收发次数、撤权竞态、超时和计费仍需在适配器集成测试中验证。

[测试向量](gateway-fixtures.json) 的格式版本为 3，独立于 RPC 版本。`request` 是无密钥的个人直连样本。`route_profiles` 提供七条受信配置样本。检查器穷举身份模式、模型后端、提供商、认证方式、计费来源的 480 种枚举组合，校验仅七种通行。路由用例在配置样本上模拟不同来源、授权和会话变化。`binding` 覆盖待校验请求，`active` 覆盖当前权威状态，`resolved` 模拟别名解析变更。未配置时模拟请求构造前的解析。`confirmed_spaces` 表示本次已确认的完整来源集合，`grants` 是按 §3.1 顺序列出的逐来源授权元组。`gateway_sends` 与 `direct_sends` 分别统计企业模型与个人模型的替身发送次数。

`reuse_cases` 固定其他输入与预算，改变历史路由或当前授权。缓存命中假设存在有效的已提交结果，重试资格另按首个瞬态连接失败检查，两种判断不在一次请求中同时执行。流用例从空状态逐一接收，数组末尾即流关闭。`terminal_check` 模拟完整响应提交前的授权变化。期望 `tool_call_ids` 仅为可进入执行认领的调用集合。审计用例分别检查事件归属、入队与发送时的模式、驻留及授权。期望中的 `null` 仅用于测试无错误或无发送，不用于 DTO 可选字段。

个人直连集成须验证具体提供方的能力、用量和终止信号。本机集成须验证进程身份与无转发约束。企业接入单独确认以下资料，缺失时只阻断相应企业能力，个人模式独立可用。

1. 环境与身份。确认地址及允许的服务身份、登录态取得和失效通知、用途范围、组织与用户映射、认证注入位置。
2. 模型及工具。确认模型别名、上下文限制、分词与计费、消息角色和工具格式、并行调用标识与增量边界。
3. 传输与恢复。确认流帧、终止标识、错误和限流语义、取消、重试、幂等及用量查询能力。
4. 治理与留存。确认审计字段映射、ACK 与幂等、数据留存和删除能力。平台要求超出白名单时保持阻断，待治理契约明确后再开放。
