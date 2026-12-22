# P0-A / P0-B 精确契约 · 原 v2.9 离线基线

> 此处保留旧库校验和套餐协议的原始样例。V0.1 Beta 使用 CTSK 6，参考[个人模型现行范围](../personal-models.md)和[实施矩阵](../../implementation-matrix.md#当前运行时)。

2026-12-17 · 候选协议 `plan_connect_v1` · [个人模型目标](../personal-models.md) · [安全评审](../security-review.md) · [验收与复验](verification.md)

**适用范围**　本目录保留 P0-A/B 候选协议、替身和历史验收。以下命名管道与 HTTPS、本机 RPC、独立建库和本机模型枚举仅描述原阶段。V0.1 Beta 经单一 daemon 访问统一任务库 CTSK 6，开发环境使用私有 stdio，Windows 个人包使用本机命名管道，按项目与会话授权。实际入口与出站边界见[当前个人模型](../personal-models.md)。

**第一个可以交给用户试的动作是「只连接 ChatGPT」。** 连接后显示经验证的账号别名和套餐授权状态，用户可就此退出。只有主动打开选模界面才请求目录。两步均不发送任务内容，不试跑模型。[Windows 个人试用包](../../../archive/v2/v2.9/p0-ab/preview.md)已接入授权和选模，实际差异、测试证据和待验项另列。

| 边界 | 开发依据 | 本阶段的终点 |
|---|---|---|
| P0-A 个人区 | [初始化和提交事务](storage.md) · [候选 DDL](core.sql) | 无企业账号、无模型也能建立个人区。任务留在 `blocked + pending`，没有可消费的推理队列 |
| P0-A 控制面 | [Rust 类型和 Port](contracts.rs) · [RPC Schema](rpc.schema.json) · [状态测试](transitions.rs) | 本机身份、连接代次和权限可核验。受保护索引决定哪个注册生效 |
| P0-B 首选渠道 | [ChatGPT 端点、字段和生命周期](chatgpt.md) · [离线签名与传输检查](check_oauth.py) | 注册、只授权、主动列模与选模、续期和断开可分开验收 |
| P0-C 后续 | [首次请求契约](../personal-models.md) · [根预算](../workspace-contracts.md#7-预留派发与恢复) | P0-A/B 不启用 `personal_text_v1`。后续试用见 [P0-C](../../../archive/v2/v2.9/p0-c/preview.md)。目录不提供 `ModelPort`、推理许可、工具、后台任务或自动改用 Key 的入口 |

## 1. 调用者与能力协商

继承 [Phase 1 控制面](../../../v2/phase-1/execution.md)、[独立身份](../../../v2/phase-1/identity.md)与[路由](../../../v2/phase-1/gateway.md)。仅在同版桌面与 daemon 已核验的发布清单均声明 `plan_connect_v1` 时启用这组规则。主进程在原命名管道认证时核实对端二进制与清单，取双方能力交集。保持 `protocol_version=1` 和原握手字段。缺失、旧版、摘要不符或停用均禁止打开新流程。没有运行时字符串探测、试调用或自动降级。停止新增连接不能屏蔽本地断开。旧端不得打开新库，原有离线入口保留。

1. 渲染器只表达操作意图。主进程核对允许的应用源、顶层帧、窗口、文档代次与本次用户交互。只有经命名管道认证并固定 TLS 公钥的主进程可使用本机 RPC。OAuth 回环端口与本机 RPC 端口完全独立。
2. `PersonalControl` 的 `Bootstrap` 来自未激活的本机频道或获准的切换入口。其余方法的 `Context` 由受信侧解析，固定 `owner_id, instance_epoch, session_epoch, connection, window, document_epoch, policy_revision, config_revision`。主进程对每个活动窗口文档使用独立连接，重载时作废。daemon 按认证连接绑定窗口生命周期，不接受请求体自报。每次跨异步边界后重读权限。非个人区、错误主体或会话在查找注册之前拒绝。
3. 需要人类授权时，由 daemon 通过受信原生界面确认。显示值从受保护索引和本次已验证结果重新取，绑定上述上下文、动作、目标、预期修订、随机挑战、截止时间及规范化参数摘要。只接受一次，默认取消。浏览器返回、渲染器布尔值、模型输出和任务审批均不能替代。主进程只协调受信窗口和失焦、关闭通知。
4. Rust 的 `PersonalIndex` 只在 daemon 内部实现。`Fence` 表示已复核的上下文与预期活动指针，`Readback` 只能来自成功的独立回读，`Confirmation` 只能经原生确认产生。授权适配器的所有关联类型均私有构造、单用途、受时限约束。含敏感材料的类型不允许 `Debug`、复制或通用序列化，退出作用域清理。`Context` 不是对外 DTO。用 Rust 所有权限制许可转交，跨线程和重启仍靠持久条件更新裁决。

## 2. 本机 RPC

`POST /v1/rpc`。请求 `{request_id,method,params}`，成功 `{request_id,result}`，失败 `{request_id,error:{code,retryable}}`。请求先验 Schema 根，按原方法从 `#/$defs/replies/$defs/<method>` 校验响应，再核对相同 `request_id` 和[语义规则](check_wire.py)。传输 ID 不具备授权或业务去重能力。

- 请求和回包各至多 1 MiB。严格 UTF-8，无 BOM，拒绝重复键（含解码后同名）、未定义字段、控制字符、孤立代理项、浮点与非有限数。标识符匹配 `[A-Za-z0-9_-]{1,96}`。修订与时间为 `1..9007199254740991` 的整数，时间用 Unix 毫秒，内部租期另取单调时钟。修订不回绕，耗尽时停止新增，仍可封锁本机访问。
- 下表 `expected` 代指唯一参数 `{"expected_config_revision":n}`，`n` 取上一次状态快照。所有条件写入都在提交前重读。不得上传端点、账户、回调参数、授权链接、密钥、模型名、文件路径、确认结果或数据根。

| 方法 | params | 成功结果与副作用 |
|---|---|---|
| `profile.personal.open` | `{}` | `{}`。按[个人库协议](storage.md)创建或复用唯一归属。提交后退役原连接，重新握手后查询。回执丢失先查当前工作区 |
| `plan.status` | `{}` | `{auth_state,quota_state,config_revision,account_label?}`。仅读本机，绝不刷新、探测或发起登录 |
| `plan.connect` | expected | `{flow_id,auth_state:"authorizing",expires_at_ms}`。受信界面选择新注册或已有注册，打开系统浏览器。只表示流程已受理 |
| `plan.reauthorize` | expected | 同上。限定原活动注册。用户明确选择重新授予套餐权限时才请求重新同意 |
| `plan.cancel` | `{flow_id}` | `{}`。只取消原频道同一未提交流程，已结束、旧 ID 或重复取消不影响新流程。连接本身失效时拒绝 |
| `plan.disconnect` | expected | `{config_revision,local_disconnected:true,remote_revocation_confirmed}`。本机禁用失败不能返回成功。远端未确认单独呈现 |
| `model.status` | `{}` | 下述模型投影。只读已提交选择及当前租约内仍有效的目录，不联网 |
| `model.configure` | expected | 原生确认后仅读取当前账号的套餐目录，返回临时候选。不能传入网址或模型名，不改已保存选择 |
| `model.select` | `{expected_config_revision,ticket}` | 点选后按本次候选的随机标识定位并保存套餐模型，无二次确认。不发起推理。过期和冲突保留原选择 |

**状态投影**　`auth_state` 取 `disconnected / authorizing / identity_only / authorized / reauth_required`。有待决流程时展示 `authorizing`，隐藏候选，原配置保留但暂停套餐操作。原生界面显示具体进度及最终失败类别。发起方法已经应答时不发送第二个响应，主进程按需读取 `plan.status`，结束即停。`account_label` 只允许已核验映射的 `ChatGPT ` 加 2–6 位本地随机数字，同一 owner 内去重。`disconnected` 不带别名，额度为 `unknown`。`quota_state` 另取 `unknown / available / limit_reached / unavailable`。身份成功或目录成功不能推定额度可用，`identity_only` 不显示 `available`。注册的限制在本机重启、重登和断开后保留。

**模型投影**　无选择时返回 `{configured:false,config_revision}`。已选时带 `selected:{display_name,slug}` 和 `configured:true, backend, provider, auth_method, billing_source, credential_ready, endpoint_id` 及相同修订。只允许 `direct_api / openai / chatgpt_oauth / chatgpt_plan` 或 `local_model / local / none / local_compute` 两组。`endpoint_id` 为本机非秘密路由号，不能换取凭据。`credential_ready` 仅报告该路由认证前置条件，不能代表额度、数据许可或发送能力。具体模型、账户和计费归属在受信界面展示，详细路由和 `slug` 不交给渲染器控制。P0-C 的逐次发送确认要重新展示实际目标。

**套餐候选**　私有通道握手声明 `plan_catalog_v1`。获准读取后，模型投影可附带 `catalog:{expires_at,models:[{display_name,slug,ticket}]}`。时间为 Unix 毫秒。只有名称和标识用于展示，选择请求只接受当前修订和单行的 32 位小写十六进制随机票据。通过当前租约与配置校验后，在写入本机偏好前轮换该行票据，旧票据不可重放。选择成功只更新配置修订，不延长目录期限。换号、续期、重新读取、关闭租约或最长 120 秒后均须重新获取。目录不写入会话、磁盘或日志。

**只连接示例**　初始修订 1，浏览器授权及原生确认完成后读本机状态。以下为合成消息，最后一条仍无选定模型。

```json
[
  {"request_id":"r1","method":"plan.connect","params":{"expected_config_revision":1}},
  {"request_id":"r1","result":{"flow_id":"example_flow","auth_state":"authorizing","expires_at_ms":1800000300000}},
  {"request_id":"r2","method":"plan.status","params":{}},
  {"request_id":"r2","result":{"auth_state":"authorized","quota_state":"unknown","config_revision":2,"account_label":"ChatGPT 27"}},
  {"request_id":"r3","method":"model.status","params":{}},
  {"request_id":"r3","result":{"configured":false,"config_revision":2}}
]
```

## 3. 状态所有权和提交

| 位置 | 权威事实 | 恢复时的裁决 |
|---|---|---|
| 受保护 `profiles.index` | `format_version=1`、`index_revision`、安装 host ID、个人 owner、根身份、初始化意图、`config_revision`、策略引用、注册映射、活动指针、模型选择与限制信号 | daemon 排他持有。未知版本、根身份不符、指针歧义或未完成核对时，封锁对应能力，不重建空索引覆盖 |
| 系统保护槽 | 绑定 owner、提供方、认证方式、计费来源、资源、注册及 `credential_generation`。存令牌集和过期信息 | 只有当前指针匹配的槽可用。候选先回读，孤立槽隔离清理，不按时间戳挑最新 |
| daemon 临时状态 | 流程、监听器、一次性许可、目录、挑战、连接和窗口代次 | 重启全部丢弃。刷新已认领、断开已禁用这两类记录必须先持久化，依[故障表](chatgpt.md)恢复 |
| 个人核心 SQLite | 归属、任务、预算、输入版本、授权修订、回执、投影与本地审计 | 不含账号声明、凭据、槽引用或可执行云许可。不得从业务库反向重建授权 |

安装级排他锁内按 `index_revision` 作条件写入。任一持久变化递增索引修订。每次确认绑定、替换、选模、授权收紧、需重登或有效断开时，工作区 `config_revision` 递增一次。无变化的断开不增。连接被取消不增。相同注册、同权限、同路由的正常续期只增加槽的 `credential_generation` 及索引内部修订。每次新绑定从代次 1 开始，必须连同新配置修订与随机槽 ID 比较。旧任务、挑战或许可不得自动改绑。换账号清除旧套餐选择，保留独立的本机模型配置。

`index_revision` 条件失败时重新读取权威状态，仅允许无副作用的核对。任何跨 Vault、索引与核心库的操作都不得假设分布式原子提交。先持久写禁止访问的意图或不可用候选，再回读并验证，最后提交唯一生效指针。先封锁后清理，晚到事件不能逆转封锁。根激活和凭据轮换的具体断点分别见[存储](storage.md)与[授权](chatgpt.md)。

## 4. 失败与重试

下表省略固定前缀 `ERR_`。外部自由文本和 URL 不进入错误包。无法安全解析请求 ID 的输入直接拒绝并关闭请求，不回显原文。

| HTTP | 错误 | 处置 |
|---|---|---|
| 400 | `INVALID_REQUEST` | 修正信封，禁止宽松解码 |
| 401 / 403 | `UNAUTHORIZED` 为本机通道失效，`AUTH_REQUIRED` 为缺活动身份，`POLICY_DENIED` 为拒绝 | 分别重新握手、激活本人工作区或停止。不得据此清空 OAuth |
| 409 | `VERSION_MISMATCH / PROFILE_UNBOUND / POLICY_CHANGED / IDEMPOTENCY_CONFLICT` | 检查能力、归属、修订和原业务回执。`Fault::Stale` 统一映射 `POLICY_CHANGED` |
| 409 | `PLAN_BUSY / PLAN_EXPIRED / PLAN_CANCELLED / PLAN_CALLBACK / PLAN_IDENTITY` | 在原生界面定位中断点。结束旧流程后由用户重新发起，不重放换码 |
| 409 | `CREDENTIAL_REQUIRED / PLAN_CONSENT_REQUIRED / PLAN_REAUTH_REQUIRED / PLAN_LIMIT / PLAN_UNAVAILABLE / PLAN_CATALOG / MODEL_CONFIG / MODEL_CAPABILITY` | 保留本地访问，提示对应连接、同意、重登、管理用量或重新选模动作。`Fault::Unbound` 在个人区缺绑定时为 `PROFILE_UNBOUND`，在注册缺失时为 `CREDENTIAL_REQUIRED` |
| 503 | `STORAGE_UNAVAILABLE / PLAN_VAULT / PLAN_TEMPORARY` | 持久状态不明先核对，系统保护失败禁止降级 |

仅两项 `*.status` 读取遇到 `STORAGE_UNAVAILABLE` 或 `PLAN_TEMPORARY` 可带 `retryable=true`。所有变更均为 `false`。丢回执先查状态和修订，不能重开浏览器、重复轮换、自动断开或补发请求。原窗口消失、凭据更新导致连接更换时取消未提交挑战。若断开回执丢失，单看 `disconnected` 只能证明本机断开。
