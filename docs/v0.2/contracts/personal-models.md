# 个人模型、授权与计费

> **[V0.2.0 适用范围](../README.md)**　ChatGPT 套餐在[新对话](../../ui/v0.2/desktop-shell.md#新对话中的-chatgpt-套餐)中按本次输入识别文本、规划或协作。发送时核验当前项目与会话，协作仅在本任务内接续。工具授权、计划执行和成果验收分别确认。下文 V0.1 的独立输入页仅作历史对照。

[架构总稿](../architecture-v0.2.md) · [任务与项目契约](task-space.md) · [AD28](../architecture-decisions.md) · [安全评审](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/security-review.md) · [验收用例](../../regression/sources/tasks.md)

**首批验收目标**　用户可在桌面连接自己的 ChatGPT，选择该注册可用的模型，核对并主动发送一条文本请求，查看完整答案和用量状态，重启后能安全续期、切换和断开。仅完成浏览器登录不能通过这项验收。

[P0-A/B 精确契约](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/p0-ab/README.md)、[授权与选模试用](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/v2.9/p0-ab/preview.md)及 [P0-C 文本试用](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/v2.9/p0-c/preview.md)保留各阶段边界。[离线记录](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/p0-ab/verification.md)与真实渠道验收分列。当前个人版可跳过模型配置，云端能力按下表单独开通。身份、出站和持久化约束见 [Phase 1 身份](identity.md)、[服务商授权](provider-auth.md)、[Gateway](gateway.md)、[执行](execution.md)与[存储](storage.md)。

## V0.1 Beta 个人版可用范围

以下是 Windows 个人版（`0.1.0-beta.1`）的实现范围。[设置 → 模型与授权](../../../apps/desktop/web/features/settings/settings.tsx)提供四家厂商、五条独立计费路径。开发版可离线启动，真实凭据操作使用合资格的 Windows 包。§1 记录原始分阶段验收目标，§2–4 的 OAuth 与 Responses 约束仅适用于 ChatGPT 套餐。实际账号资格、供应商端能力及计费仍须独立验证。

| 设置入口 | 认证与计费 | 调用范围 |
| --- | --- | --- |
| OpenAI → Token Plan 授权 | ChatGPT 授权和套餐额度 | 普通文本和项目规划可从当前账号的全部可见模型中选择。新建协作任务单独核验同一注册目录，按步骤使用 Astra 和 Sol |
| OpenAI → 配置 API Key | 独立 API Key | [Chat Completions](../../../core/agent-daemon/src/personal/provider_wire.rs)，文本与受控函数调用。与 ChatGPT 套餐分开授权、记账和断开 |
| Claude → 配置 API Key | 独立 API Key | [Messages](https://platform.claude.com/docs/en/api/messages/create)，文本与受控函数调用 |
| Gemini → 配置 API Key | 独立 API Key | [Google 兼容接口](https://ai.google.dev/gemini-api/docs/openai)，文本与受控函数调用 |
| DeepSeek → 配置 API Key | 独立 API Key | [Chat Completions](https://api-docs.deepseek.com/)，文本与受控函数调用 |

- **关联与选模**　套餐目录最多 256 项，可多选关联并切换默认模型。四家 Key 共用[自定义模型视图](../../../apps/desktop/web/features/models/customModels.tsx)，在视图内确认厂商。每家一个 Key 关联 1–32 个不重复的模型 ID，增减模型无需重录密钥。更新时核对配置修订，手动录入 ID 不证明账号能调用该模型。
- **新对话**　[模型菜单](../../../apps/desktop/web/features/chat/conversation.tsx)区分 OpenAI 的 Token Plan 和 API Key。思考深度只保存在本机，调用使用厂商默认深度。选择云端模型后，首页仅提示打开相应任务视图。普通文本须在视图内重填并核对模型，首页正文、画布和本机附件不自动带入。发送前再核对当前项目、会话、禁止联网规则和实际计费来源。
- **共用出站边界**　Rust 按当前项目、会话和策略修订复核授权，经 `ModelPort` 发送并在统一任务库记账。普通文本请求可附加本会话单独授权的偏好及另写的脱敏技能提示，作为系统指令与正文分开核对。项目规划与协作不附加这些提示。会话摘要、自动推断、旧记录及 `local_only` 来源留在本机。禁止自动重试、换厂商、套餐转 API 或恢复本机模型包。
- **独立 API Key**　每个厂商单独配置。daemon 用 Windows 原生窗口接收或删除密钥，以用户级 DPAPI 保护。Electron 只传厂商、模型、修订与操作意图，不能读取 Key 或直接请求模型。旧版 Electron 密钥文件不作为凭据源。发送只走对应[固定端点](../../../core/agent-daemon/src/personal/provider_wire.rs)，拒绝重定向。
- **有参数的函数调用**　输入与提示合计最多 16 KiB，限时 120 秒，最多 6 次请求。前 5 轮每轮最多一次调用，末轮只收答复。`calculate`、`text_stats`、`group_items` 和 `tool_search` 默认逐次确认，可在本次任务中授权自动运行，或关闭全部工具。任何拒绝优先，审批与结果逐项记账。
- **选择资料**　通过[原生选择器](../../../apps/desktop/electron/native/toolSelection.ts)指定本次范围。最多 8 个 UTF-8 文本文件（TXT、MD、Markdown、CSV、TSV），一个只列首层的目录（最多 32 项），8 条当前项目已生效且来源有效的知识。每条正文不超过 4 KiB，整个选择序列化后不超过 16 KiB。禁止路径参数、递归、链接、私有数据目录、网络盘与脚本。
- **外发复核**　`file_excerpt`、`list_directory`、`knowledge_search` 一律逐次核对。模型首次只接收工具定义。授权后的文件片段或目录名称可进入同一任务后续请求。知识检索的命中、数量和正文只在本机展示，外发固定回执。范围、项目、会话或许可变化时停止，不自动重试。见[执行契约](execution.md)。
- **ChatGPT 协作**　Rust 核验同一注册可用的 Astra 与 Sol。Astra 规划与复核，Sol 执行与返工。15 分钟内最多 4 轮、9 次请求，每次另行确认。视图失焦后暂缓下一次确认，关闭视图或权限失效则停止。最终候选通过本机与逐项复核后仍须用户采纳。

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
        U->>T: 确认读取当前账号的套餐模型目录
        T->>D: model.configure
        D->>O: 只读获取当前注册模型目录
        D-->>T: 可选套餐模型和短期票据
        U->>T: 点选模型
        T->>D: model.select 提交修订与票据，直接保存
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

- **渲染器**只能表达意图，显示遮盖别名、来源范围、实际模型、用量来源和阻断原因。设置页的“Continue with ChatGPT”、重新授权、管理用量、断开各有独立入口。模型、认证方式和计费来源分别核对。
- **项目规划授权**由主进程按当前项目与会话读取 `plan.permission`。daemon 核对同一 owner、项目提交开关、会话状态和项目规则。用户确认后及写入发送记录时再验授权快照，规则版本或开关代次变化则拒绝。该快照只在本机核对。多步执行另行授权并逐轮复核。
- **主窗口内的任务视图**从 preview.14 起统一使用隔离的 `WebContentsView`。普通入口只请求 `work`、`history`、`project` 或 `custom`，不能传入正文、文件或授权决定。另有 `reflect` 用于手动输入脱敏案例的 AI 复盘。每次打开使用新的内存会话，返回时销毁视图并恢复焦点。未配置模型或断开账号时仍可查看本人本机记录。发送核对由主进程单独创建受信对话框，默认取消。[视图实现](../../../apps/desktop/electron/window/textHost.ts) · [设置入口测试](../../../apps/desktop/test/personalSurface.mjs)
- **主进程**核验发起窗口、主帧、文档代次和频道。受信确认从 daemon 重新取值，取消为默认。首发界面逐项显示所属项目、目标任务、分支、实际提供方、账户别名、模型、正文与引用、用途、预算和是否可能消耗点数。项目名和标识只作本机核对，不自动拼入提示。状态查询只读本地。用量管理仅显式打开[官方设置](https://developers.openai.com/siwc/ui-ux-guidelines)所指入口，不接受来自模型的链接。
- **daemon** 独占回调监听、选定账户和受保护凭据。通过受限平台接口调用默认系统浏览器，目标仅为内建授权端点，不走 Shell 字符串、不向渲染器返回授权地址。OAuth 与应用 IPC、右栏网页、插件及本机模型进程隔离。首版不传可选身份提示，保留重新选账号流程。临时监听器只处理回调，禁止承担应用 API、状态查询或任意跳转。
- **Kernel** 只操作用途、路由、任务和账本。`ModelPort` 只能执行已冻结的请求。联网适配器在最后一步注入短期凭据。Vault 用受支持的系统用户级保护机制和专用访问控制，拒绝明文降级、云漫游、通用导出和插件读取。防护边界不含已完全控制本机账户或操作系统的攻击者。

## 3 登录与账户生命周期

沿用 `plan.status / connect / reauthorize / cancel / disconnect` 和 `model.configure`。`auth_state`、`quota_state`、用户选择的模型、每次资料外发许可分别判断。流程状态与当前有效注册分开，连接新账户未提交时不覆盖旧账户。

1. **连接前**。当前 owner、数据根、会话、实例、配置修订及发起窗口必须有效。独立的本机 owner 不随 OpenAI 账户改变。为同一安装持久化稳定随机 `ext_agent_host_id`。每次流程仅允许一个活动挑战，明确取消、超时、窗口重载和更换身份时关闭监听并废弃材料。
2. **系统浏览器**。按[官方注册协议](https://developers.openai.com/siwc/token-sharing-open-source/sign-in)和 [RFC 8252](https://www.rfc-editor.org/rfc/rfc8252.html)使用授权码、PKCE S256、新的随机 state 和 OIDC nonce。先独占绑定 `127.0.0.1` 随机端口，限定 `GET /auth/callback`、精确 Host、回环对端、单次响应、请求大小与时限。同轮授权与换码的回调 URI 完全一致。首登使用动态注册和应用真名 Centaurus，换码只使用回调实际签发的 client ID。重登复用原注册，不用占位 ID 或其他工具的客户端。
3. **回调处理**。重复字段、混合成功与错误、无效 state、错误宿主或已过期均不可换码。验证 state 后处理拒绝。先原子认领再换码，严禁重放。返回固定无脚本、无外链、禁止缓存和来源传递的结果页，不回显参数。仅信任固定发行者及核准的发现、JWKS、换码和撤销地址，拒绝任意跳转和令牌自带密钥地址。按 [OAuth 安全最佳实践](https://www.rfc-editor.org/rfc/rfc9700.html)校验签名算法白名单、签名、issuer、audience、有效期、nonce 和适用的授权方。
4. **登记**。受保护记录用 `owner + issuer + verified_sub + issued_client_id` 区分注册。相同邮箱、同一用户的不同工作区也不可混用。换码响应的实际 scope 决定权限，回调 scope 仅供协议处理。缺 `chatgpt.tokens.use.direct` 时为 `identity_only`。查询目录与推理还须具备 `resource.invoke`。重登返回不同账户或注册则拒绝覆盖。明确要求再次同意时按[官方恢复指引](https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery)处理，普通登录不强制重复同意。
5. **原子切换**。先在受保护区写候选槽并独立回读验证，再经受信窗口确认。锁定当前 owner 注册，按流程、实例、会话、配置修订和有效期条件切换受保护索引指针。只允许核实过的活动槽取得许可。提交前崩溃保留原绑定并清理孤立槽，提交后崩溃以持久指针为准。对账完成前停派，不能用旧槽自动修复。跨库不假设原子提交，核心记录只存非秘密配置修订、请求键和结果类别。
6. **续期**。同注册跨窗口和进程串行，遵守返回的有效期和可刷新时间。按[令牌参考](https://developers.openai.com/siwc/token-sharing-open-source/token-reference)保存新令牌集，核对当前槽、权限、登记与凭据代次，废弃旧许可。正常轮换只推进凭据代次。若轮换已到服务端但本机提交不明，禁止重试旧刷新令牌，要求原注册重登。权限收紧或身份改变推进配置修订并阻断受影响请求。
7. **断开**。在受保护索引持久禁用后停止新派发和续期，关闭相关流。按[账户与会话](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions)尝试撤销可续期会话，清除本地令牌。迟到刷新不能复活授权。远端失败显示“本机已断开，远端撤销未确认”，引导用户在 ChatGPT 设置中处理。断开不代表取消订阅或撤回已送达的数据。远端撤销未必实时通知客户端，收到确证后立即停用。保留本人本地任务与其他独立配置。

## 4 从模型目录到一次前台请求

| 对象或阶段 | 约束 |
|---|---|
| 路由 | 只接受 `personal / direct_api / openai / chatgpt_oauth / chatgpt_plan`。沿用九字段 `RouteBinding`，实际账户、槽位及代次只由受保护索引解析。新账户、新项目、新用途或新来源均需要重新授权 |
| 目录 | 用户主动点击「读取全部模型」后，直接向 `GET https://api.openai.com/v1/models` 发送相应账户认证，无任务内容、不弹额外确认框。按返回顺序展示 `visibility=list` 的 `display_name`，提交时按 `slug` 校验。模型名作为不可信显示文本处理。支持多选关联多个套餐模型（以及全选/清空/单个移除）并持久保存在本机加密索引中；切换注册、权限或断开后清空，列表不可用时不猜模型。所有已关联模型常驻「新对话」与「ChatGPT 文本任务」模型选择器，点选直接切换默认模型、不弹窗、不发起推理，实际发送前仍由独立受信窗口逐次核对。独立的 OpenAI API Key 支持单 Key 关联多个模型，但不参与套餐目录读取或套餐回退 |
| 推理 | `inference.send` 许可只接受 `POST https://api.openai.com/v1/responses`。固定 TLS 目标和路径，不转发到网页后端、通用代理、兼容接口或 API 项目。禁止隐式 SDK 重试、自动跟随跳转、自动调用工具。目录、推理、刷新和撤销分别锁定方法、目标和凭据用途 |
| 输入 | 按[模型与推理协议](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference)使用 `store=false`、`stream=true`、显式 `input` 数组和必要的 `instructions`。真实请求的完整上下文经受信界面列明，固定模板也绑定版本与内容摘要。仅发送已列明的文本及固定模板，拒绝上传文件、工具声明、隐式对话历史和不支持的字段。本地 `max_output_tokens` 不能透传。`store=false` 不构成本机驻留保证 |
| 收到部分结果 | 只在原视图显示“生成中，尚未核验”。不得作为可信事实、可回传建议、记忆或工具输入。仅唯一合法 `response.completed`、正常收尾、非空有效文本、完整顺序且再次核权后提交。出现工具项、失败、不完整、缺帧、重复终态、流中超额或断线时无成功交付 |
| 计量 | 请求次数、Token、实际金额和服务端套餐状态分列。未提供金额不记作免费，供应商已返回 Token 可单独核销。套餐可能使用用户另行允许的点数，提示以[官方用量设置](https://help.openai.com/en/articles/20001542-using-your-chatgpt-plan-in-other-apps-and-sites)为准。禁止自动切 Key、借账户或探测额度 |

**首发实例**　新建个人 Work 文本任务，仅输入“将周五例会改为线上，写一条简短通知”。模型用途选 `space_reasoning`，一个前台尝试，不触发额外 Chief 规划或审查调用。输入引用限定该条新文本。确认前显示准确请求内容和用量归属，取消后推理次数为 0。成功后保存待验候选，供用户独立验收。若夹入一条 `local_only` 资料，即使改写成一句摘要也必须拒绝远程派发。Coding 仅当同样满足纯文本约束时才适用，不授权读取工程。

### 4.1 项目与本机计划接续

**当前项目与会话。** `personal_home` 仅定位默认项目与初始会话。用户可以从本人任一已授权项目及会话发起请求。授权绑定当前 `owner_id + space_id + session_id` 和策略版本，新会话须独立确认。主进程打开个人通道时绑定项目和会话，切换后不能沿用旧通道发送、读取或保存计划。连接、选模和查看历史均不创建任务或画布。

**统一任务后的渠道约束。** [V29-D08 与 D10](../architecture-decisions.md#ad30-统一任务架构) 要求相同身份、输入、权限和环境执行相同检查。文本与规划请求不能读取画布、项目资料或会话历史。取消画布关联不能解除输入限制。授权不足时保留本地内容并说明原因，不自动改用付费 API。已发请求按原记录结算。编辑前台多步计划须遵守其停止和不可重放规则，使用新目标必须重新规划、确认并授权。

**默认单步流程。** 项目入口按 [T12](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/acceptance.md#项目与任务) 独立验收。[preview.10](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/v2.9/chatgpt-project-preview.md) 已支持在默认个人项目采纳、保存和执行一份单工具计划。首批选材限本机文件快照。旧画布规划仍按[原协议](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/v2.9/p0-c/preview.md)处理。

1. **规划任务。** 用户只发送本次文字及可核对的固定规划说明，不注入普通文本偏好。模型提出的目标和步骤不包含本机权限。项目资料、知识、目录、画布和工具结果均不随请求外发。
2. **保存计划。** 用户采纳并确认保存后，受信端回读原任务及回答，从同一项目与会话保存计划。旧画布规划保留资料副本流程。保存、搜索与打开均不启动推理或工具。
3. **准备执行。** 从本机计划预览建立同会话任务草稿，按工具要求另选输入。清单无需附件。受信界面核对项目、版本、工具、写入范围和目标，单独授权一次。单步执行不追加云请求。
4. **交付与查重。** 以原规划任务的完整键标识唯一交付意图，绑定采纳回答的版本及摘要。经核验的同计划副本复用原意图。确认前可修改选择并重新预览，首次确认后固定本机任务键和操作参数。换入口、换画布、改选材料或重复保存均不重置许可与交付次数。回执丢失先核对，结果不明禁止重发。交付进入原项目任务中心独立验收，画布回填可省略。

### 4.2 多步执行与后台接管

[T13](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/acceptance.md#项目与任务) 沿用[首次多步试用](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/v2.9/chatgpt-loop-preview.md)的专用授权，运行边界以当前实现为准。用户从已采纳且未执行的计划另行选择多步模式，核对账号、模型、任务类型、输入顺序与摘要、允许回传的统计、时限、请求上限和关窗行为。

1. 主进程提交一次 `text.loop_run`。Rust [编排器](../../../core/agent-kernel/src/orchestration.rs)从同一任务库回读原规划和答复，校验采纳证据、会话、模型、精确的 v1 前缀及项目权限。内部 `text.loop_open / loop_step / loop_result` 不向渲染器开放。
2. 确认后冻结选材并消费与单步流程共享的交付意图。每轮仅发送原目标、任务类型、固定指令、可选动作和获准的数值统计。Rust 复核可选动作、追加记录和权限，每次推理先记账，每步工具进入 `tool_journal`。可用 `measure:N` 选取本次清单中的单份输入，按序号统计行数和字数。不得提交路径或正文参数。只有 `finish` 可交付待验成果。
3. 最多追加 6 次推理，总时限 10 分钟。Windows 试用包仅延续本次获准的项目循环。选择「继续任务并退出」时，[主进程](../../../apps/desktop/electron/tasks/projectLoop.ts)要先核对原任务的 `agent.progress`。若 Rust 仍在验证授权，最多等待 2 秒，只查询进度。进入规划、执行、暂停或保存阶段才允许交接。已暂停的任务保持暂停。选择「停止任务并退出」时需确认停止或任务已结束。
4. 窗口关闭与应用退出共用一次选择。超时、回复异常或任务被替换时保留窗口，提示用户核对。已重连的任务在弹窗期间结束，守护进程明确返回 `null` 时允许退出。重启同一应用后在任务中心接管，暂停不延长时限。前端断线不扩权，daemon 崩溃或用量未知时不重发。文件名、路径、正文和成果原文留在本机。
5. 首次运行和重连后均可在执行页暂停或继续。暂停期间不派发下一步，已发出的请求仍可能结算。手动暂停后先继续才能编辑目标。编辑目标触发的临时暂停只能通过编辑流程解除，避免在修改期间恢复执行。[桌面回归](../../../apps/desktop/test/projectPlanFlow.mjs)覆盖暂停、关闭后唤回、继续和编辑互斥。

### 4.3 Windows 试用包验收

下表为既有试用记录，真实渠道结果限原包和当次任务。V0.1 Beta 的账号、计量和运行中重连仍需分别验证。

| 场景 | 实测结果 | 判定 |
|---|---|---|
| 两个合成目标分别生成清单 | ChatGPT 套餐完成两次规划与九次决策。成果按原顺序覆盖 5/5、6/6 项。第二个任务另执行了文字统计。两份成果在重开后逐项核对并验收，工具账本未见重复调用 | 通过 |
| 多显示器核对 | [发送预览](../../../apps/desktop/electron/window/textHost.ts)随主窗口定位到左侧副屏，滚至末尾后才可确认。[离线回归](../../../apps/desktop/test/text.mjs)检查所属窗口与显示器 | 通过 |
| 运行中退出与重连 | 第二个任务打开退出弹窗时仍在运行，前端进程实际退出前已完成。两次均验证了完成后冷启动读取 | 真实后台续跑待验 |

后台续跑的验收要求同时记录前端进程、守护进程、推理回执和工具账本。确认前端进程数已归零、原守护进程仍存活，并在无前端时观察到新步骤。若要验证运行中重连，先在执行页暂停，选择「继续任务并退出」，重开后应连接同一守护进程、保持暂停且没有新请求。继续后再核对每一步只执行一次。

## 5 预算、终止与恢复

- 新增协议能力 `personal_text_v1`。旧 `ModelTarget.limit` 和 `Usage.cost_micros` 仍按原约束解释。新尝试明确区分 `local_guard` 与 `provider_enforced`，各维度采用 `known(value) / unknown / not_applicable`，不允许旧实现以零填补。按[预览限制](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations)，要求服务端强制输出或金额上限而渠道无法保证时，发送前返回 `ERR_MODEL_CAPABILITY`。只有用户明确接受本地限制语义时才可使用本地预算。禁止把既有任务的硬上限改软。
- 共用[分支与根任务派发协议](workspace-contracts.md#7-预留派发与恢复)。以根任务原预算为总上限，另按受保护的实际注册实施渠道限额，切号不重置总预算。计费域的业务投影只存不可逆映射的本地非秘密分区号，不能用于查找凭据。未知维度保留对应预留，实际超限记全额并停派。不可核对时保留“用量待核对”，用户可终止后续工作，不得伪造结清或无限重试。
- 仅依赖可信结构化错误或受信服务端状态更新额度。`subscription_sharing_usage_limit_exceeded` 阻断同注册新请求，提示管理用量。临时不可用保留配置。资格不符、错误目标、授权上下文异常分别处理。裸 401、403、429 和自由文本都不足以判定失效原因。确认会话撤销、终止性刷新错误或本机断开时废弃对应令牌。原渠道恢复与更换来源遵循[现有执行约束](provider-auth.md#34-额度错误与继续执行)，均无自动重发。
- 运营开关按发行渠道、协议版本和操作独立关闭。紧急停用先封新连接、目录和推理，保留断开、核账和本地访问。审计仅保存时间、内部尝试 ID、授权版本、用途、计量状态、结果和错误类别。禁止回调 URL、认证头、账户原文、槽引用、原始提示、响应、工具参数进入普通日志、剪贴板、崩溃包及遥测。

## 6 验收门槛

先通过 [V29-M01 至 M16](../../regression/sources/tasks.md) 相应的替身和故障用例，再用真实受支持渠道、明确授权的专用账户和无敏感内容的合成任务复验。分别记录授权、模型目录、推理、续期、断开、服务器用量证据与本地核账。不得为触发超额主动耗尽套餐。无真实证据时标待验。模型接入与分支、网页、工程执行各自放行。B01–B07 中尚未覆盖的真实渠道与越权用例仍须复验。
