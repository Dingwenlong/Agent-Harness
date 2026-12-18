# Centaurus 个人模型正式接入 · P0

2026-12-17 · [架构总稿](../architecture-v2.9.md) · [AD28](../architecture-decisions.md) · [安全评审](security-review.md) · [验收用例](acceptance.md)

**第一项可交付结果**　个人用户在桌面连接自己的 ChatGPT，选择该注册可用的模型，主动发送一条获准的前台纯文本请求，看到完整答案和用量状态，重启后能安全续期、切换和断开。仅完成浏览器登录不能通过这项验收。

[P0-A/B 精确契约](p0-ab/README.md)已覆盖个人库、受保护索引、[ChatGPT 套餐授权](p0-ab/chatgpt.md)和选模。[离线记录](p0-ab/verification.md)与真实渠道验收分列。[Windows 个人试用包](p0-ab/preview.md)已接入授权与选模。[P0-C 试用包](p0-c/preview.md)已接入逐次确认的 Work 文本推理，真实账号和用量仍待验。本页记录完整候选设计，沿用 [Phase 1 身份](../phase-1/identity.md)、[服务商授权](../phase-1/provider-auth.md)、[Gateway](../phase-1/gateway.md)、[控制面](../phase-1/execution.md)和[存储](../phase-1/storage.md)。既有个人离线入口保持独立。ChatGPT 先行，OpenAI 项目 Key、Google Gemini Key 和兼容服务按各自契约后续接入。用户可以一直不配置云模型。

## 1 产品范围与放行顺序

| 阶段 | 必须做到 | 仍禁止 |
|---|---|---|
| P0-A 本机边界 | 建立可信个人 owner、正式根任务、独立配置和系统保护凭据库。新旧数据库可识别，假供应商可注入故障 | 读取旧工具登录态、把旧资料改为可外发、访问真实服务 |
| P0-B 套餐授权 | 核对发行渠道，真实系统浏览器授权、登记、列模型、选择、刷新、断开和本机恢复。单独测试只授权路径 | 自动发测试提示、自动切换模型、把账号绑定当作资料授权 |
| P0-C 首次使用 | 一条新建个人任务，用户明确输入、核对来源并主动发送。完成一次文本流、用量核对、取消和失联试验。先做主任务，独立于右栏 | 后台任务、自动续问、工具、自主返工、附件、跨空间、整段画布或仓库上传 |
| 分支复用 | 在主任务已通过的发送器上，另验分支咨询、审查用途和预算。主任务与分支可单独关闭云调用 | 默认继承同一计费授权、越权回传、代用户发起其他请求 |

正式发行前，按 [OpenAI 支持范围](https://developers.openai.com/siwc/token-sharing-open-source)、[接入指南](https://developers.openai.com/siwc/quickstart)和[接入条款](https://openai.com/policies/sign-in-with-chatgpt-terms/)核对发行形式、账户与工作区、地区、隐私告知及使用限制。记录审核日期、版本、适用渠道、复核人和到期条件。开源或个人本机形态需符合对应资格，付费发行、远程托管或其他受限渠道须单独确认。缺证据、变更渠道或资格不明时禁用连接。不能根据仓库可见性或套餐名称宣布可用。

限定为本人控制的本机客户端、本人主动使用 Centaurus 的请求。套餐使用入口不能设为本应用的付费升级权益。禁止跨人代跑、池化、共享凭据、转售、轮换账号规避限制或提供通用代理。隐藏的后台摘要、记忆提炼、自动化与定时请求在首版一律关闭。未来需独立评审和明示同意。

## 2 谁能授权、谁能发送

```mermaid
sequenceDiagram
    actor U as 用户
    participant T as 受信主进程
    participant D as daemon 与 Kernel
    participant V as 受保护注册与凭据库
    participant B as 系统浏览器
    participant O as OpenAI 官方服务
    U->>T: 主动连接 ChatGPT
    T->>D: plan.connect 与预期配置修订
    D->>D: 核验个人身份与渠道，先监听临时回调
    D->>B: 只打开固定授权入口
    B->>O: 选择账户、工作区与权限
    B-->>D: 单次回环响应
    D->>O: 换码与验证签发信息
    D->>V: 暂存已验证注册
    D-->>T: 遮盖别名、授权范围、连接确认
    U->>T: 确认保存
    T->>D: 按原流程条件提交
    alt 已授予套餐用量且用户主动选模
        D->>O: 只读获取当前注册模型目录
        U->>T: 选择并确认模型和计费来源
        T->>D: model.configure
        U->>T: 核对本次目的、内容和接收方，确认发送
        T->>D: 一次性确认
        D->>D: 预留、认领、发送前核权
        D->>O: 一次文本 Responses 请求
        O-->>D: 事件、终态和可得用量
        D->>D: 核权、结算、提交可见结果
    else 未获授权或取消
        D-->>T: 仅显示身份状态或保留原设置
    end
```

- **渲染器**只能表达意图，显示遮盖别名、来源范围、实际模型、用量来源和阻断原因。设置页的“Continue with ChatGPT”、重新授权、管理用量、断开各有独立入口。不可把接入选项塞进本机模型包的 `Bundled / Installed / Off` 枚举。
- **主进程**核验发起窗口、主帧、文档代次和频道。受信确认从 daemon 重新取值，取消为默认。首发界面逐项显示目标任务、分支、实际提供方、账户别名、模型、正文与引用、用途、预算和是否可能消耗点数。状态查询只读本地。用量管理仅显式打开[官方设置](https://developers.openai.com/siwc/ui-ux-guidelines)所指入口，不接受来自模型的链接。
- **daemon** 独占回调监听、选定账户和受保护凭据。通过受限平台接口调用默认系统浏览器，目标仅为内建授权端点，不走 Shell 字符串、不向渲染器返回授权地址。OAuth 与应用 IPC、右栏网页、插件及本机模型进程隔离。首版不传可选身份提示，保留重新选账号流程。临时监听器只处理回调，禁止承担应用 API、状态查询或任意跳转。
- **Kernel** 只操作用途、路由、任务和账本。`ModelPort` 只能执行已冻结的请求。联网适配器在最后一步注入短期凭据。Vault 用受支持的系统用户级保护机制和专用访问控制，拒绝明文降级、云漫游、通用导出和插件读取。防护边界不含已完全控制本机账户或操作系统的攻击者。

## 3 登录与账户生命周期

沿用 `plan.status / connect / reauthorize / cancel / disconnect` 和 `model.configure`。`auth_state`、`quota_state`、用户选择的模型、每次资料外发许可分别判断。流程状态与当前有效注册分开，连接新账户未提交时不覆盖旧账户。

1. **连接前**。当前 owner、数据根、会话、实例、配置修订及发起窗口必须有效。独立的本机 owner 不随 OpenAI 账户改变。为同一安装持久化稳定随机 `ext_agent_host_id`。每次流程仅允许一个活动挑战，明确取消、超时、窗口重载和更换身份时关闭监听并废弃材料。
2. **系统浏览器**。按[官方注册协议](https://developers.openai.com/siwc/token-sharing-open-source/sign-in)和 [RFC 8252](https://www.rfc-editor.org/rfc/rfc8252.html)使用授权码、PKCE S256、新的随机 state 和 OIDC nonce。先独占绑定 `127.0.0.1` 随机端口，限定 `GET /auth/callback`、精确 Host、回环对端、单次响应、请求大小与时限。同轮授权与换码的回调 URI 完全一致。首登使用动态注册和应用真名 Centaurus，换码只使用回调实际签发的 client ID。重登复用原注册，不用占位 ID 或其他工具的客户端。
3. **回调处理**。重复字段、混合成功与错误、无效 state、错误宿主或已过期均不可换码。验证 state 后处理拒绝。先原子认领再换码，严禁重放。返回固定无脚本、无外链、禁止缓存和来源传递的结果页，不回显参数。仅信任固定发行者及核准的发现、JWKS、换码和撤销地址，拒绝任意跳转和令牌自带密钥地址。按 [OAuth 安全最佳实践](https://www.rfc-editor.org/rfc/rfc9700.html)校验签名算法白名单、签名、issuer、audience、有效期、nonce 和适用的授权方。
4. **登记**。受保护记录用 `owner + issuer + verified_sub + issued_client_id` 区分注册。相同邮箱、同一用户的不同工作区也不可混用。换码响应的实际 scope 决定权限，回调 scope 仅供协议处理。缺 `chatgpt.tokens.use.direct` 时为 `identity_only`，不查模型或推理。重登返回不同账户或注册则拒绝覆盖。明确要求再次同意时按[官方恢复指引](https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery)处理，普通登录不强制重复同意。
5. **原子切换**。先在受保护区写候选槽并独立回读验证，再经受信窗口确认。锁定当前 owner 注册，按流程、实例、会话、配置修订和有效期条件切换受保护索引指针。只允许核实过的活动槽取得许可。提交前崩溃保留原绑定并清理孤立槽，提交后崩溃以持久指针为准。对账完成前停派，不能用旧槽自动修复。跨库不假设原子提交，核心记录只存非秘密配置修订、请求键和结果类别。
6. **续期**。同注册跨窗口和进程串行，遵守返回的有效期和可刷新时间。按[令牌参考](https://developers.openai.com/siwc/token-sharing-open-source/token-reference)保存新令牌集，核对当前槽、权限、登记与凭据代次，废弃旧许可。正常轮换只推进凭据代次。若轮换已到服务端但本机提交不明，禁止重试旧刷新令牌，要求原注册重登。权限收紧或身份改变推进配置修订并阻断受影响请求。
7. **断开**。在受保护索引持久禁用后停止新派发和续期，关闭相关流。按[账户与会话](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions)尝试撤销可续期会话，清除本地令牌。迟到刷新不能复活授权。远端失败显示“本机已断开，远端撤销未确认”，引导用户在 ChatGPT 设置中处理。断开不代表取消订阅或撤回已送达的数据。远端撤销未必实时通知客户端，收到确证后立即停用。保留本人本地任务与其他独立配置。

## 4 从模型目录到一次前台请求

| 对象或阶段 | 约束 |
|---|---|
| 路由 | 只接受 `personal / direct_api / openai / chatgpt_oauth / chatgpt_plan`。沿用九字段 `RouteBinding`，实际账户、槽位及代次只由受保护索引解析。新账户、新项目、新用途或新来源均需要重新授权 |
| 目录 | 用户主动进入选模后，签发独立的 `catalog.read` 许可。仅向 `GET https://api.openai.com/v1/models` 发送相应账户认证，无任务内容。按返回顺序展示 `visibility=list` 的 `display_name`，提交时按 `slug` 校验。模型名作为不可信显示文本处理。切换注册、权限或目录失效后清空，列表不可用时不猜模型 |
| 推理 | `inference.send` 许可只接受 `POST https://api.openai.com/v1/responses`。固定 TLS 目标和路径，不转发到网页后端、通用代理、兼容接口或 API 项目。禁止隐式 SDK 重试、自动跟随跳转、自动调用工具。目录、推理、刷新和撤销分别锁定方法、目标和凭据用途 |
| 输入 | 按[模型与推理协议](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference)使用 `store=false`、`stream=true`、显式 `input` 数组和必要的 `instructions`。真实请求的完整上下文经受信界面列明，固定模板也绑定版本与内容摘要。仅发送已列明的文本及固定模板，拒绝上传文件、工具声明、隐式对话历史和不支持的字段。本地 `max_output_tokens` 不能透传。`store=false` 不构成本机驻留保证 |
| 收到部分结果 | 只在原视图显示“生成中，尚未核验”。不得作为可信事实、可回传建议、记忆或工具输入。仅唯一合法 `response.completed`、正常收尾、非空有效文本、完整顺序且再次核权后提交。出现工具项、失败、不完整、缺帧、重复终态、流中超额或断线时无成功交付 |
| 计量 | 请求次数、Token、实际金额和服务端套餐状态分列。未提供金额不记作免费，供应商已返回 Token 可单独核销。套餐可能使用用户另行允许的点数，提示以[官方用量设置](https://help.openai.com/en/articles/20001542-using-your-chatgpt-plan-in-other-apps-and-sites)为准。禁止自动切 Key、借账户或探测额度 |

**首发实例**　新建个人 Work 文本任务，仅输入“将周五例会改为线上，写一条简短通知”。模型用途选 `space_reasoning`，一个前台尝试，不触发额外 Chief 规划或审查调用。输入引用限定该条新文本。确认前显示准确请求内容和用量归属，取消后推理次数为 0。成功后保存待验候选，供用户独立验收。若夹入一条 `local_only` 资料，即使改写成一句摘要也必须拒绝远程派发。Coding 仅当同样满足纯文本约束时才适用，不授权读取工程。

## 5 预算、终止与恢复

- 新增协议能力 `personal_text_v1`。旧 `ModelTarget.limit` 和 `Usage.cost_micros` 仍按原约束解释。新尝试明确区分 `local_guard` 与 `provider_enforced`，各维度采用 `known(value) / unknown / not_applicable`，不允许旧实现以零填补。按[预览限制](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations)，要求服务端强制输出或金额上限而渠道无法保证时，发送前返回 `ERR_MODEL_CAPABILITY`。只有用户明确接受本地限制语义时才可使用本地预算。禁止把既有任务的硬上限改软。
- 共用[分支与根任务派发协议](workspace-contracts.md#7-预留派发与恢复)。以根任务原预算为总上限，另按受保护的实际注册实施渠道限额，切号不重置总预算。计费域的业务投影只存不可逆映射的本地非秘密分区号，不能用于查找凭据。未知维度保留对应预留，实际超限记全额并停派。不可核对时保留“用量待核对”，用户可终止后续工作，不得伪造结清或无限重试。
- 仅依赖可信结构化错误或受信服务端状态更新额度。`subscription_sharing_usage_limit_exceeded` 阻断同注册新请求，提示管理用量。临时不可用保留配置。资格不符、错误目标、授权上下文异常分别处理。裸 401、403、429 和自由文本都不足以判定失效原因。确认会话撤销、终止性刷新错误或本机断开时废弃对应令牌。原渠道恢复与更换来源遵循[现有执行约束](../phase-1/provider-auth.md#34-额度错误与继续执行)，均无自动重发。
- 运营开关按发行渠道、协议版本和操作独立关闭。紧急停用先封新连接、目录和推理，保留断开、核账和本地访问。审计仅保存时间、内部尝试 ID、授权版本、用途、计量状态、结果和错误类别。禁止回调 URL、认证头、账户原文、槽引用、原始提示、响应、工具参数进入普通日志、剪贴板、崩溃包及遥测。

## 6 验收门槛

先通过 [V29-M01 至 M16](acceptance.md) 相应的替身和故障用例，再用真实受支持渠道、明确授权的专用账户和无敏感内容的合成任务复验。分别记录授权、模型目录、推理、续期、断开、服务器用量证据与本地核账。不得为触发超额主动耗尽套餐。无真实证据时标待验。模型接入与分支、网页、工程执行各自放行。B01–B07 中涉及 Key、工具和后台的未实现正例继续保留。
