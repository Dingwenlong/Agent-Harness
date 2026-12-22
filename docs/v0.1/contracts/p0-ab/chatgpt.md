# P0-B · ChatGPT 套餐授权适配器

[本机控制面](README.md) · [Rust Port](contracts.rs) · [验证记录](verification.md) · [Phase 1 服务商边界](../../../v2/phase-1/provider-auth.md)

2026-12-17 核对。下列固定端点和授权字段依据 [OpenAI 注册与登录](https://developers.openai.com/siwc/token-sharing-open-source/sign-in)、[账户与会话](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions)和[发现文档](https://auth.openai.com/.well-known/openid-configuration)。时限、大小、默认关闭和确认次数是 Centaurus 的首版约束。上游变更先复核适配器，再启用对应操作。

## 1. 用户可见的四个决定

| 用户动作 | 受信界面最少展示 | 允许产生的效果 |
|---|---|---|
| Continue with ChatGPT | Centaurus 名称、接收方、将请求的身份与套餐用量权限、隐私说明、本机保存与断开方式 | 启动一次系统浏览器流程。用户可拒绝，不能要求提供密码、Cookie 或粘贴令牌 |
| 确认保存 | 已核验账号的遮盖别名、新建或替换、实际套餐权限、是否需重新选模 | 仅激活本机绑定。缺权限显示“已登录，未授予套餐用量权限”。有权限显示“已授权，尚未发送内容” |
| 选择模型 | 先说明将读取此注册的可用模型，再显示有序目录、目标工作线、用途、计费来源和精确模型 | 点选即保存当前账号的套餐模型，无二次确认。取消读取不改原配置。选模不试发提示词 |
| 断开 | 将失效的账号与选择、已创建的本地资料保留、远端撤销可能延迟 | 先阻断本机，再尽力撤销远端。结果分列，不宣称取消订阅 |

发行准入记录包含发行形式、受信构建摘要、审核时间、适用地区与工作区约束、隐私告知版本、复核责任人、失效条件、支持的操作及紧急关闭状态。按[支持范围](https://developers.openai.com/siwc/token-sharing-open-source)和[接入条款](https://openai.com/policies/sign-in-with-chatgpt-terms/)核验。缺证据、渠道不匹配或过期时，在打开浏览器及请求发现文档前拒绝。实际用户资格以后续服务方结果为准。个人本机用户单独使用，禁止共用账号池、代其他用户发起、转售、付费解锁该入口或自行提供代理。云能力停用时仍可断开本机。

## 2. 允许联网的操作

生产适配器仅接受内部一次性类型。`lease_id` 用 128 位以上系统随机值。绑定操作、精确方法和目标、受信上下文、注册与凭据代次（首登绑定流程）、允许的字段集和截止时间。消费时在同一临界区核验并置为已用，失败也作废，最后一步再注入所需凭据。禁止自动重试、跳转、任意目标、携带其他浏览会话、环境注入认证、降级 TLS 或在重定向后转发头。系统浏览器只负责官方起始页和用户的交互。下面的网络限制适用于 daemon 发出的请求。

| 用途 | 方法和唯一目标 | 允许的输入 |
|---|---|---|
| 发现 | `GET https://auth.openai.com/.well-known/openid-configuration` | 无凭据。只验证下表固定值，不接受动态改址 |
| 验签密钥 | `GET https://auth.openai.com/.well-known/jwks.json` | 无凭据。只取受信发行者密钥 |
| 系统浏览器起点 | `GET https://auth.openai.com/api/accounts/authorize` | 第 3 节限定查询参数 |
| 换码、刷新 | `POST https://auth.openai.com/api/accounts/oauth/token` | 两个独立的表单类型，不能混用 |
| 目录 | `GET https://api.openai.com/v1/models` | 对应注册的 `Authorization: Bearer`，无查询、正文、任务、设备资料或自定义身份头 |
| 断开 | `POST https://auth.openai.com/api/accounts/oauth/revoke` | 只带待撤销会话的表单 |

表单为 `application/x-www-form-urlencoded`。TLS 校验证书和主机名，禁 SDK 默认重试与跟随 3xx。单次连接最多 5 秒，总时限 15 秒，受外层剩余租期限制。对解压后数据计数，发现及令牌响应各限 64 KiB，JWKS 和模型目录各限 1 MiB。严格 JSON，拒绝重复键、类型混淆、非有限数、无效编码。错误体仅解析已知枚举，不记录原文。无论是否成功配置，P0-A/B 的发送白名单均无 `/v1/responses`。不回退到网页后端、其他工具或 API 项目。

## 3. 首登、重登与回调

**开始。** 按 `plan.connect` 或 `plan.reauthorize` 的预期修订，锁定个人区。一次只允许一个 `Flow`。同一 owner 的第二个请求返回 `ERR_PLAN_BUSY`。用户明确选择替换待决流程时先取消旧流程，确认清理后再新建。`flow_id` 与 OAuth `state` 各自独立。候选单独保存，不覆盖旧活动指针。正在换号时暂停当前套餐操作。

**监听。** 先独占绑定 `127.0.0.1:0`，不复用端口，不启用 IPv6 或远程监听。实际 `redirect_uri=http://127.0.0.1:<port>/auth/callback`。同一流程逐字复用，下一次只允许端口变化。绑定失败不得启动浏览器。总时限 300 秒，始于创建流程。每次新建三份独立 32 字节安全随机数，分别为 `state`、`nonce`、`code_verifier`，均用无填充 Base64URL，挑战为 `BASE64URL(SHA256(ASCII(code_verifier)))`。依 [RFC 8252](https://www.rfc-editor.org/rfc/rfc8252.html) 和 [RFC 9700](https://www.rfc-editor.org/rfc/rfc9700.html) 使用外部浏览器与 PKCE。通过受限系统 API 打开由适配器构造的起始页，不拼接 Shell 命令、不从 IPC 接收 URL。

| 授权参数 | 确定值 |
|---|---|
| `response_type, resource` | `code` 与 `https://api.openai.com/v1`，无末尾斜线 |
| `scope` | `openid profile email offline_access resource.invoke chatgpt.tokens.use.direct`，以空格分隔 |
| `redirect_uri, state, nonce, code_challenge, code_challenge_method` | 本次监听地址、一次性值与 `S256` |
| `ext_agent_host_id` | 首次连接前在受保护索引持久化 `urn:uuid:` 加 UUIDv4。同一安装重用，断开不变。不得取硬件序列号、owner 或用户名 |
| 新注册 | `client_id=dynamic_agent_client`，`agent_name_hint=Centaurus`。仅此处允许占位 ID |
| 已有注册 | 使用已保存的 `issued_client_id`，不再传 `agent_name_hint`。首版省略 `login_hint` 与 `id_token_hint`，由用户在系统浏览器选择账号。服务方可复用已有同意 |
| 明确补授权 | 用户主动选择启用用量时，复用注册与完整 scope，按[官方恢复指引](https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery)使用 `prompt=consent`。只有服务方确认对应集成已部署新机制后才可改用 `force_reconsent=true`。普通重登二者都不带 |

**回调判定顺序。** 首版最多同时处理 4 个连接，每个 3 秒，头部上限 16 KiB，查询部分上限 8192 字节，最多 8 个字段。仅接收来自 `127.0.0.1` 的 `GET /auth/callback`，Host 唯一且为本轮 `127.0.0.1:<port>`，无正文、分块传输、绝对目标、片段或转发头。严格百分号解码一次，拒绝控制字符、同名字段及未知键。只准 `code, state, client_id, scope, iss, error, error_description, error_uri`。不打开错误链接。

1. 检查原上下文、未取消、未超时，`iss` 如有必须等于 `https://auth.openai.com`。常量时间比对 `state`。非法请求不消耗有效挑战，不换码。
2. `code` 与 `error` 恰有一个且非空。有效错误分支原子结束该流程。`access_denied` 表示拒绝，不换码、不循环授权。成功分支不接受错误详情。首登必须收到实际签发的 `client_id`。已有注册可省略，若返回必须等于预期。占位值一律拒绝。
3. 原子地由 `waiting` 变为 `exchanging`，先关闭监听再换码。只有胜者能换码一次。浏览器结果页只提示“请返回 Centaurus 查看结果”，失败返回固定通用文字，禁止回显。响应含 `Cache-Control: no-store`、`Referrer-Policy: no-referrer` 与 `Content-Security-Policy: default-src 'none'`。无脚本、外链、Cookie 和访问日志。
4. 换码表单只有 `grant_type=authorization_code, client_id, code, code_verifier, redirect_uri, resource`。用实际签发 ID，无客户端秘密。`invalid_grant` 时作废授权码，用户主动重启才可按[登录协议](https://developers.openai.com/siwc/token-sharing-open-source/sign-in)在当前受信流程内沿用签发 ID 发起新挑战。尚未核验的 ID 不能成为已保存注册。超时或响应不明也不得重复换码。

## 4. 验证与激活

遵循 [OIDC ID Token 验证](https://openid.net/specs/openid-connect-core-1_0.html#IDTokenValidation)及 [OpenAI 令牌参考](https://developers.openai.com/siwc/token-sharing-open-source/token-reference)。正式代码采用维护中的 OIDC/JOSE 库。离线脚本只验证选定的拒绝条件。

- 精确匹配发现文档的 `issuer`、`authorization_endpoint`、`token_endpoint`、`revocation_endpoint`、`jwks_uri` 及签名算法列表。只允许 `RS256`，用唯一 `kid` 选 RSA 公钥，至少 2048 位，密钥用途和算法必须兼容。拒绝动态密钥地址、内嵌密钥、未知关键头和歧义。未知 `kid` 在本次流程最多刷新一次固定 JWKS，仍未知则拒绝。
- 换码仅接收 200，核对 Bearer 类型、非空访问令牌、正整数 `expires_in`、显式 `scope` 字符串、`id_token`，以及获准 `offline_access` 时的 `refresh_token`。原始访问令牌按不透明值处理。令牌内的非公开扩展不用于判权。ID 令牌至多 32 KiB，验证签名后检查 `iss`、非空 `sub`、`aud` 为实际客户端或仅含该客户端的数组、若有 `azp` 必须等于该客户端、`nonce` 完全一致。校验整数秒 `iat < exp`、`now < exp`，`iat` 与可选 `nbf` 最多快 60 秒。若有 `at_hash` 则按 OIDC 核对。时间不可信时拒绝。
- 受保护注册键为 `(owner_id, issuer, verified_sub, issued_client_id)`，另关联本安装 host ID。同邮箱或同主体的不同注册互不通用。`plan.reauthorize` 和从已有注册进入的 `plan.connect` 必须逐项匹配。换新账号只允许明确选择新注册。失败不覆盖原绑定。
- 只检查换码结果按空格分割后的完整 scope。无 `chatgpt.tokens.use.direct` 只能是 `identity_only`，即便回调宣称获准。具备用量权限为 `authorized`，尚需可用资源权限、有效凭据、用户选择和独立操作许可。缺少可续期材料时不承诺可续期，访问到期后必须重登。不得用模型名、账户套餐名或剩余额度猜测能力。
- 先 `stage → verify_slot`，再进入 `confirming`。原生确认须在 120 秒内且不超过总时限。挑战绑定实收权限、已核验注册、原活动指针和候选槽。`bind` 再检查原上下文、流程、候选回读、渠道和配置修订，同一条件更新激活新指针并作废旧许可。用户拒绝、窗口关闭、超时、时钟回退或撤权均清理候选。提交前取消获胜，提交后只能显式断开。不能用旧账号自动补偿新账号的失败。

## 5. 模型目录与选模

仅用户进入 `model.configure` 并在受信界面同意读取时允许 `claim_catalog`。身份未授予用量、资源权限不足、过期或渠道停用时请求数为 0。需要续期则先完成第 6 节，重新核验后才签发目录许可。`catalog.read` 只准本次 GET，单次消费。选模会话从许可签发起最长 120 秒。刷新、换号、断网、撤权、关窗或代次变化均废弃在途结果与候选列表。

按[模型目录协议](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference)取 200 响应 `models` 数组，长度 1–256。仅保留 `visibility=list`，保持服务端顺序。`display_name` 为非空可打印文本，最多 256 个 UTF-8 字节，仅按纯文本渲染。`slug` 匹配 `[A-Za-z0-9._:-]{1,128}`，区分大小写。同名不同 slug 须展示可区分标识，可见 slug 重复、无可见项或字段异常时整次失败，不猜默认值。

选项由受信侧绑定目录快照和注册。点选时消费对应行的一次性票据，无需原生确认。`select` 重新核验凭据代次、注册、配置修订及所选 slug 的成员关系，固化 `personal / direct_api / openai / chatgpt_oauth / chatgpt_plan`、目标、模型、工作线和 `space_reasoning` 用途，推进配置修订。选择不产生任何资料许可或模型尝试。需发送时由后续 P0-C 另行认领。

## 6. 续期、断开与故障恢复

[受保护索引操作与恢复表](vault.md)规定跨进程锁、读回和断电处理。仅在用户主动操作需要有效令牌时检查期限，状态轮询、启动和定时器不发请求。按返回的 `expires_in` 计算到期，剩余至多 120 秒才尝试刷新，且不得早于服务方 `earliest_refresh_at`。提供该字段时只按已核实的格式解析，格式或单位不明不得猜测。未到许可时间时等候用户稍后再试。过期且无法安全续期则提示重登。

- **续期。** 用 `claim_refresh` 取得唯一租约和回执。只发 `grant_type=refresh_token, client_id=<issued>, refresh_token, resource=https://api.openai.com/v1`，省略 scope。成功必须同时取得有效的新访问令牌、替换刷新令牌和有效期。显式返回的 scope 重新判权，协议允许省略时仅继承原集合，禁止扩大。若返回 ID 令牌按 OIDC 刷新规则复核签名、发行者、受众、时限、原主体及适用的 nonce。无新 ID 令牌不能推断身份改变。候选回读后按原回执 `rotate`。确证失效或身份错配时封锁并重登，用量权限丢失进入 `identity_only`，清空套餐选择。
- **断开。** `disable` 先提交本地禁用，停止新操作并取消在途。只向固定撤销端点发 `token=<refresh_token>, token_type_hint=refresh_token, client_id=<issued>`。按[会话撤销协议](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions)仅空体 HTTP 200 确认远端撤销。首版在本次退出期间至多一次请求，失败直接结束本机退出，清除令牌，不为重试保留凭据。远端未确认显示“本机已断开，远端撤销未确认”，引导至 ChatGPT 设置。成功也只代表对应会话，不能承诺撤销所有历史会话。保留本机身份、注册映射、限制和本地资产。
- **分类。** 按[服务商错误说明](https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery)处理可信结构化错误。`subscription_sharing_usage_limit_exceeded` 持久限制对应注册，`subscription_sharing_user_not_eligible` 停用该渠道资格，`subscription_sharing_usage_unavailable` 保留原配置并显示暂不可用。裸 401、403、429、错误文本或模型返回值不得触发重登、解除限额或切 Key。刷新请求可能已到服务方却无法确认结果时，按轮换不明处理，不套用普通网络重试。
