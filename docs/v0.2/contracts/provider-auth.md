# 个人模型授权和计费契约

> **[V0.2.0 适用范围](../README.md)**　本页保留本版依赖的基础约束。下文的离线用例与目标设计均不表示桌面已开放。

V0.1 Beta 的[个人模型接入](personal-models.md)覆盖 ChatGPT 套餐和 OpenAI、Claude、Gemini、DeepSeek 四家 API Key。各家使用[固定端点](../../../crates/agent-daemon/src/personal/provider_wire.rs)，套餐与 OpenAI API Key 独立管理。以下保留 Phase 1 的接入目标和验收条件。

本页细化 [v2.2 §2.5](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.2.md) 的 ChatGPT 套餐和 Google Gemini API Key 路径。适配器只对已通过[工作区身份](identity.md)与[路由准入](gateway.md)的请求生效。OAuth 协议以 2026-12-15 核对的官方公开文档为依据。接口仍在预览，发布前须复核实际发行渠道、账户、地区与模型资格。

## 1. 用户选择和费用提示

| 个人入口 | 界面应显示 | 凭据与用量边界 |
|---|---|---|
| 连接 ChatGPT 套餐 | 首次使用显示套餐用量说明。模型选择器标识当前正在使用 ChatGPT 套餐，提供「管理用量」入口。 | 用户在系统浏览器选择账户并授予本应用用量权限。使用适用的套餐额度，可能包括用户在 ChatGPT 中另行允许的点数。 |
| OpenAI API Key | OpenAI、已选模型、API 项目标识或本机遮盖别名 | 用该项目的 API Key 和账单。即使服务地址与套餐路由相同，也需独立授权。 |
| Google Gemini API Key | Google Gemini、已选模型、API 项目标识或本机遮盖别名 | 仅调用 Gemini API。免费层、促销赠金、付费余额和实际费用由项目账单决定。 |
| 兼容接口 | 实际服务商、目标、模型与 API 项目 | 禁止将 OpenAI 套餐委托给兼容网关。 |

按 [OpenAI 接入范围](https://developers.openai.com/siwc/token-sharing-open-source) 与 [Quickstart](https://developers.openai.com/siwc/quickstart) 评估本地应用能否使用此流程。公开仓库本身不能证明已取得接入资格。付费发行、远程托管或不满足公开客户端条件时，须走官方适用渠道，资格未确认时禁用套餐连接。本地工作区及其他合规路径保持可用。个人区无需 Harness 账号。

套餐登录与用量同意是独立授权。不得宣称共享全部聊天额度、自动获得 API 赠金或保证零付费。应用不得替用户开启额外点数、自动充值或其他付费来源。参见 [ChatGPT 的应用用量与点数设置](https://help.openai.com/en/articles/20001542-using-your-chatgpt-plan-in-other-apps-and-sites) 和 [OpenAI 界面指南](https://developers.openai.com/siwc/ui-ux-guidelines)。

## 2. ChatGPT 套餐连接

### 2.1 首次注册和再次授权

1. **本机准入**。仅活动个人区允许 `plan.connect` 或 `plan.reauthorize`。可信入口显示「Continue with ChatGPT」。daemon 保存临时 `flow_id`、真实调用者、`owner_id`、`instance_epoch`、`session_epoch`、`config_revision`、到期时间及预期注册。一个工作区只允许一个未完成流程。新流程取消旧流程，取消、切换或过期均使迟到回调失效。后台不得自行拉起授权。
2. **启动回调**。先监听独立的 `http://127.0.0.1:<临时端口>/auth/callback`，再打开系统浏览器。仅接受本次目标路径和回环连接。此监听器不复用 daemon 的 RPC 或 SSE 端口，不向页面暴露连接凭据。每次使用新 `state`、`nonce`、PKCE verifier 与 S256 challenge。首次授权到再次授权保持回调协议、地址和路径不变，同一轮换码的 URI 必须逐字一致。
3. **授权请求**。使用官方 `https://auth.openai.com/api/accounts/authorize`，请求 `response_type=code`、`resource=https://api.openai.com/v1`。身份范围为 `openid profile email`，另请求 `offline_access resource.invoke chatgpt.tokens.use.direct`。首次动态注册才使用 `client_id=dynamic_agent_client` 和固定产品名 `agent_name_hint`。为同一安装持久保存随机且不含用户资料的 `ext_agent_host_id`，可用 `urn:uuid:` 加 UUIDv4。重登沿用已签发的客户端 ID 及本机 host ID，不重复注册。
4. **处理回调**。先验证状态、绑定和时限，再一次性消费该流程。拒绝同名重复参数、混合成功与错误、缺少授权码或不匹配的回调。用户拒绝时不换码。首登必须收到实际签发的 `client_id`，不能保留动态注册占位值。重登未返回 ID 时沿用预期值，返回其他 ID 时拒绝替换。
5. **换码和验证**。由 daemon 向 `https://auth.openai.com/api/accounts/oauth/token` 提交表单，按 `authorization_code` 方式使用签发的 ID、授权码、verifier、相同的回调 URI 和 resource。公共客户端不嵌入 client secret。按官方发现信息与 JWKS 验证签名、签发方、受众、过期时间与 nonce。以已验证的 `sub` 和签发的 `client_id` 区分注册，禁止以邮箱或昵称匹配工作区。重新授权时主体不符须拒绝结果。用户要换账号时另开连接流程并重新确认，禁止覆盖既有绑定。
6. **提交**。仅以换码响应实际授予的 scope 判断套餐使用权。ID token 有效但缺少 `chatgpt.tokens.use.direct` 时标为 `identity_only`，不发送推理。回调的一次性换码和授权绑定提交是两个不同阶段。凭据暂存至原生界面确认。最终条件提交同时验证当前 flow_id、实例、owner、会话、配置修订、有效期和用户决定，要求未取消且没有更新流程取代它。任一条件不符即销毁暂存，原绑定不变。首次连接不自动更改当前模型、账单或外发权限。用户以 `model.configure` 选定后才创建对应授权。若权限已被拒绝，仅在用户主动启用时再次请求同意。

遵循 [OpenAI 注册与登录](https://developers.openai.com/siwc/token-sharing-open-source/sign-in)。临时回调不得进入访问日志或网页历史分析。不得导入 ChatGPT 网页 Cookie、其他工具的登录缓存或用户粘贴的访问令牌。授权码、PKCE 材料、原始注册凭据及声明不得出现在 IPC、业务表、错误详情、模型输入和遥测中。

### 2.2 续期、切换与断开

- **续期**。同一注册只允许一个刷新操作。按签发的客户端 ID、refresh token 和原 resource 换取新令牌，常规续期不追加 scope。校验原绑定与 `credential_generation` 后原子更新令牌集、有效期、权限和新一代凭据。短期续期且账户、注册、有效权限、模型和计费配置均未变时不改 `config_revision`，仅废弃未使用的旧发送许可。刷新不重发已外发的推理。
- **失效**。确认撤销、终止性刷新错误或权限收回时停用对应许可，推进配置修订。无法再使用的会话进入 `reauth_required`。合法身份仍在但用量范围丢失则进入 `identity_only`。临时网络失败保留凭据，禁止把所有 401、403、429 一律处理成重新登录。
- **切换**。新登录尝试与原绑定隔离。取消、超时或验证失败不改动已确认的旧配置。用户确认替换时先阻断原路由、撤销旧挑战和未使用许可，再提交新绑定。授权变化后旧流不能派发动作。审计只记录事件类别、修订和结果，不记录原始回调。
- **断开**。立即封锁本地模型许可、未完成授权和续期。只在受信注销路径用原注册向官方发现文档中的撤销端点撤销可续期会话。临时失败允许有限退避。完成本地断开时清除令牌并分别报告本地状态和远端确认结果。远端未确认时引导用户在 ChatGPT 设置中断开，不能恢复本地使用。断开连接不会取消订阅或清除个人资产。

参考 [OpenAI 账号与会话](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions)。厂商可能不会实时通知撤权，发送前、刷新时和处理服务端拒绝时均须检查。应用无法保证撤回已经送达的数据。

## 3. 适配请求与执行约束

### 3.1 OpenAI 套餐路径

| 环节 | 协议 |
|---|---|
| 模型目录 | 用已授权账户访问 `GET https://api.openai.com/v1/models`。按顺序展示可见条目，使用选择的 `slug`。切换账户或注册后丢弃旧目录，禁止硬编码套餐名称到模型清单的映射。 |
| 推理 | 只向 `POST https://api.openai.com/v1/responses` 发送，认证由发送器通过 Bearer 注入。仅此授权的官方请求可使用该许可。不得访问网页后端、兼容代理或任意用户提供的 base URL。 |
| HTTP 载荷 | 必须 `store=false`、`stream=true`，`input` 为已授权的上下文数组。内部系统指令通过 `instructions` 或 developer 消息表达。不能保持指令优先级或语义时拒绝请求。禁止依赖远端会话状态，HTTP 不传 `previous_response_id`。 |
| 工具及预算 | 首版只把已批准披露的函数放入 `namespace` 组。不得发送 Responses 原生 `tool_search`、顶层 `programmatic_tool_calling`、托管 MCP、Code Interpreter 或原生 Computer Use。不得透传 `background`、`max_output_tokens`、`metadata`、`temperature` 等预览不支持的字段。 |
| 响应 | 完整流收到唯一合法 `response.completed` 并正常结束才提交。`response.failed`、`response.incomplete`、错误、断流、重复终态和身份变化均丢弃未提交批次。用量未知保留未知，不能猜成零。 |

内核的工具发现由本机注册表完成。需要动态发现时，仅暴露一个获准的普通查询函数，例如 `harness.list_available_tools`，其返回值限名称和 Schema。下一步仍按实际权限筛选并重新披露。`run_code` 同样通过普通函数声明对接已注册的本地受控工具。适配器保存可逆的名称、版本、调用标识与参数映射，严禁混淆宿主回调与平台托管工具。模型不支持该函数形式或业务要求远端强制预算上限时，发送前返回 `ERR_MODEL_CAPABILITY`。本地预算只能限制本机处理和后续调用，不能等价承诺远端扣费上限。

参考 [OpenAI 模型及推理](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference)、[预览限制](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations)与 [Responses 工具声明](https://developers.openai.com/api/reference/resources/responses/methods/create)。

### 3.2 Google Gemini API Key

首版选用 [Gemini 流式生成接口](https://aistudio.google.com/api-reference/generate-content/stream-generate-content)。模型名来自已确认的服务配置，按单一路径段编码。使用 `POST https://generativelanguage.googleapis.com/v1beta/models/{model}:streamGenerateContent?alt=sse`。最后一步通过 `x-goog-api-key` 请求头注入用户选定的 Gemini 项目凭据。禁止把 Key 写入 URL、配置导出或日志。使用 [Google 官方支持的 Key 类型](https://aistudio.google.com/docs/api-key)，不根据前缀推断权益。

- 采用 `contents`、`systemInstruction`、`generationConfig` 和 `tools.functionDeclarations` 的受控投影。用户和模型消息按顺序映射，函数调用及结果保持配对，按模型要求保留原始受控协议字段。无法无损表示时拒绝，禁止通用 SDK 自动执行工具。
- 仅请求一个候选，按 SSE 顺序处理文本和函数片段。有完整成功候选且流正常结束后，按有无合法函数调用归一为 `tool_calls` 或 `stop`。安全阻断、达到输出上限、参数不完整或中断均不得触发工具。
- Key 缺失或确认失效提示修复该项目凭据。配额耗尽按 API 项目错误处理，不改走 ChatGPT 套餐、Google 网页登录或其他工作区。项目额度和赠金遵循 [Google AI Studio 说明](https://aistudio.google.com/docs/google-ai-plans)，本机不领取、不计算或承诺抵扣金额。

### 3.3 同一服务商的 API 项目与兼容接口

OpenAI 项目 Key 路径由独立适配器按已确认的 [Responses API](https://developers.openai.com/api/reference/resources/responses/methods/create) 能力生成请求。MVP 默认也使用 HTTP 流、`store=false` 和本机上下文管理。项目与套餐可以有同一个 `endpoint_id`，但认证、计费、授予范围、模型目录、单次发送许可和本机缓存必须分开。两条路径均可能使用 Bearer 头，严禁根据头名、模型或主机选择凭据。

第三方兼容服务只使用已确认的 Chat Completions 子集。按注册目标映射 `messages`、函数声明和必要参数，以 `stream=true` 调用。仅在收齐文本或完整工具调用、成功结束原因及已确认的协议结束标记后生成成功终态。不能证明兼容或无法保留必需语义时，返回 `ERR_MODEL_CAPABILITY`。禁止发送 ChatGPT 套餐授权，禁止尝试用其他厂商的 Key 验证地址。

### 3.4 额度、错误与继续执行

套餐连接状态 `auth_state` 与可用信号 `quota_state` 相互独立。状态枚举及控制入口见[身份契约](identity.md)和[执行契约](execution.md)。仅 `authorized` 且其余条件全部满足时可发起套餐请求。`unknown` 允许用户已授权的正常用途，不允许为了探测剩余额度而产生调用。用量受限状态不能通过重启、刷新令牌或改模型名绕过。

| 官方错误或可核实状态 | Harness 错误 | 恢复动作 |
|---|---|---|
| 未同意套餐用量、缺必要 scope | `ERR_PLAN_CONSENT_REQUIRED` | 提示用户主动授权。仅身份登录无执行权。 |
| 确认会话已撤销或终止性刷新错误 | `ERR_PLAN_REAUTH_REQUIRED` | 停止该授权，原注册重新登录。 |
| `subscription_sharing_usage_limit_exceeded` | `ERR_PLAN_LIMIT` | 记为 `limit_reached`，暂停套餐请求，提供「管理用量」。不推断是整体限额或应用限额，不猜测重置时间。 |
| `subscription_sharing_usage_unavailable` 或 `subscription_sharing_user_unavailable` | `ERR_PLAN_UNAVAILABLE` | 记为 `unavailable`，保留授权，停止当前请求。 |
| `subscription_sharing_user_not_eligible` | `ERR_PLAN_UNAVAILABLE` | 提示该用户、工作区或渠道当前不具备资格。禁止循环重登。 |
| `subscription_sharing_unsupported_capability` | `ERR_MODEL_CAPABILITY` | 按报错参数校验具体能力，禁止重发相同无效请求。 |
| `subscription_sharing_route_not_supported` | `ERR_MODEL_CONFIG` | 核实端点与方法，禁止自动改用 API 项目。 |

按 [OpenAI 错误与恢复](https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery) 优先处理结构化错误。只有 HTTP 状态或自由文本时，保留受限的本地诊断信息，不能仅凭 429 推断套餐耗尽。推理失败和额度阻断不得归因为技能失效。

**恢复原渠道**。可信恢复信号可解除相应阻断。若没有独立查询，先让用户查看官方用量设置。仅限上次明确为额度限制或临时用量不可用的前台任务，可通过 `task.resume` 主动确认一次原套餐请求。账号不合资格、权限缺失、来源变更、撤权或有未知副作用时禁止签发。

该许可只在本机绑定当前注册、任务键、任务修订、完整路由、来源、用途、`operation_id` 与新请求 ID，按一次性业务键条件认领。发送前原子标记已消费并保存尝试。重复确认、并发点击、退出重启或网络失败都不得重复使用。放行仅限此次尝试，其他任务和后台仍受阻。额度状态由服务商实际结果更新，失败或结果未知时保留阻断，禁止探测性调用和自动改走其他来源。

**更换来源**。选择新配置时展示原计费来源、目标计费来源、服务商、目标模型、来源范围以及旧请求可能已计费的提示。仅在用户明确确认、取得新凭据和外发授权后递增修订。配置完成不发请求。继续原任务须通过 `task.resume` 确认，以新的请求和尝试 ID 重新装配。旧请求如有未知工具副作用，先核对再继续，禁止重做。适用于前台、摘要、推演、技能提炼、纠错及任何后台重试。

## 4. 验证范围

[离线检查](check_provider_auth.py) 用模拟回调和已验证声明检查绑定、同意、撤权、续期并发与请求投影。它不提供 OAuth 服务器、真实 JWT 校验、实际模型请求或支付能力。正式上线前须分别验证本应用注册资格、系统浏览器回环、服务商的真实用量归属、超限与断开行为、Gemini 项目账单及工具流的完整性。
