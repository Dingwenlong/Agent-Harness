# 执行、本机通信与恢复

> **[V0.2.0 适用范围](../README.md)**　套餐文本、规划和协作共用[新对话](../../ui/v0.2/desktop-shell.md#新对话中的-chatgpt-套餐)入口。生成计划不授予执行权限，协作须由用户最终验收。派发开关和重连见[控制台契约](../agent-console-contract.md)。

本文细化[蓝图 v2.2](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.2.md) 的本机执行与通信边界。[身份与凭据](identity.md) 定义工作区归属和授权，[服务商认证](provider-auth.md) 定义套餐渠道能力及对外投影，[模型流](gateway.md) 提供规范化请求，[SQLite DDL](../../../core/agent-storage/migrations/001-base.sql) 定义单个工作区的数据约束，[任务契约](task.md) 负责证据与验收。协议版本为整数 1，JSON 字段采用 `snake_case`。ID 为不透明非空字符串，跨端整数必须在 JavaScript 安全整数范围内。时间点用 UTC 毫秒，存活时间与预算另用单调时钟。可选字段缺省时省略。拒绝重复键、非有限数、非法 UTF-8、未知命令及未知权限字段。所有错误返回稳定代码，模型密钥、登录凭据、参数、路径和调用栈不得进入错误载荷。

v2.3 的[进程内审查循环](review-runtime.md)以独立的 `task_review` 用途提交模型意见。下文 `task.review` 仍专指可信用户的主观裁决。离线命令未开放 RPC，内核函数不能作为跳过身份校验、挑战或工具审批的客户端入口。

**V0.1 Beta 桌面运行边界**

- [桌面进程](../../../core/agent-daemon/src/desktop.rs)在开发环境通过私有 stdio、在 Windows 个人包通过本机命名管道连接一个持锁的 `agent-daemon desktop`，按 `tasks / personal / studio` 分派。主进程核验配套程序、传递意图和展示受信确认。OAuth 临时回环监听仅接收登录回调。下文通用 HTTP RPC 和 SSE 为目标协议。
- Rust 推进 ChatGPT 项目计划和协作轮次，前者仅在 Windows 试用包明确授权后可在 Electron 退出后继续，后者逐次确认。独立 API Key 渠道经 [`tool_calling`](../../../core/agent-kernel/src/tool_calling.rs) 校验函数与参数，`PolicyGuard` 拒绝优先，按本次策略或单次审批执行，每次调用独立记入 `tool_journal`，`api_rounds` 记录模型轮次。中断后不重放。[计算、统计、分组与工具发现](personal-models.md)可按任务允许。文件片段、目录和本机知识逐次审批，仅使用已选快照。知识匹配禁止回传。未开放任意路径、任意脚本或通用 PTC。

## 1. 从模型输出到可执行计划

daemon 将 `ExecutionContext.identity` 固定为当前 `ActiveIdentity {mode, owner_id, session_epoch, config_revision}`。选择模型后生成 `ModelRequest.route: RouteBinding = {mode, owner_id, session_epoch, config_revision, backend, endpoint_id, provider, auth_method, billing_source}`。按[允许组合](identity.md)验证全部九项，后端类型或模型名称不能代替提供方、认证方式与用量来源。任务、来源与身份的 `owner_id` 必须一致。入队、每次发送或重试、接受流事件、冻结计划、派发工具及提交结果前核对当前身份和配置。来源与授权按每次实际请求重算。凭据仅由对应适配器在获准发送时按绑定解析，不能放入模型请求对象、历史消息或工具参数。未选择模型时不构造虚假路由，按 §4.1.2 返回受阻原因。

1. Kernel 仅在完整模型流以 `tool_calls` 成功结束后接受整批工具请求。`stop` 仅生成答复。截断、冲突、批内重复 `tool_call_id`、工具参数不完整或终态不匹配均拒绝整批。`CanonicalToolCall.arguments_json` 先按严格 JSON 对象解析，再按固定版本 Schema 校验，禁止隐式类型转换、替换路径或填补缺失授权。
2. 将完整计划、调用顺序和原始调用 ID 写入 `messages`，同事务创建各根行 `planned`。逐项按顺序执行。前项待批或待核对时暂停同批后项。取消时关闭剩余未发动作。收到 `partial`、拒绝或失败后，未执行的依赖项标为取消，按原调用 ID 回传结果，再由 Kernel 判断能否继续。 对模型产生的动作，在[存储事务](storage.md)中用 `model.attempt` 和 `tool.route` 本地记录关联模型尝试、执行 ID 与冻结的九字段路由。重启恢复、审批续办和 PTC 回调须复核来源与路由，缺失或失效时禁止自动执行。纯本地手工动作不伪造模型调用。
3. daemon 依据账户、父级授权、工作线、任务和会话生成执行上下文。将输入及引用资源版本与父级 `DataScope` 合并。请求摘要按 [RFC 8785](https://www.rfc-editor.org/rfc/rfc8785.html) 规范化 `{tool_name,tool_version,arguments,target_refs}` 后取 SHA-256 小写十六进制。`target_refs` 是按空间、引用、版本及策略修订排序的去重 `SourceRef` 列表。`run_code` 另冻结原始 JS 字节的 `script_hash`、工具集及 VM 构件版本。所有比较都在同账户、同执行空间内进行。
4. 同一根身份 `(session_id,turn_id,step,tool_call_id)` 或子身份 `(parent_execution_id,call_ordinal)` 只能认领一次。首次认领生成 `execution_id` 和稳定 `idempotency_key`。再次请求时比对原摘要、版本及来源，冲突返回 `ERR_IDEMPOTENCY_CONFLICT`。同参数的不同序号仍是不同动作。请求 ID 和追踪 ID 不作为动作唯一键。

## 2. PTC v1

### 2.1 JS 与宿主交换格式

`run_code` 的参数为 `RunCodeArgs {source: string, input: object}`。`source` 是同步函数体，固定形参 `input` 和 `host`。只接收可序列化的单个 JSON 返回值。拒绝 Promise、循环引用及不可表示的数值。脚本只能经 `host.call(request)` 串行请求已披露的内置只读工具。下面的参数展示一次受控元数据读取，`file.stat` 是契约测试工具名。

```json
{
  "source": "const r = host.call({tool_name:'file.stat',tool_version:'1',arguments:{ref:input.ref}}); return {bytes:r.result.bytes};",
  "input": {"ref":"resource:file/f1"}
}
```

- `HostCallRequest {tool_name: string, tool_version: string, arguments: object}`。空间、序号、权限、审批、宿主文件路径和凭据都由可信执行层管理。脚本只能提交工具 Schema 允许的业务字段。
- `ToolResult {execution_id, status, result?, result_ref?, error_code?}`。`status` 映射账本 `state`。完成时 `result` 与 `result_ref` 二选一。部分完成返回有序子结果引用、停止序号和原因，缺失结果不能填成成功。读取引用时检查原授权及版本。`pending_approval`、`suspended`、`needs_review` 由 Kernel 处理，不向脚本返回可绕过暂停的普通错误。
- 禁止并发、重入、嵌套 `run_code`、网络、任意模块、shell、写工具、技能脚本、咨询或派单。`tool_search` 只在外层使用。无匹配能力时拒绝，不能回落到宿主默认权限。每次读取都校验根目录、对象句柄、目标版本、驻留和当前授权，结果不得扩大来源范围。

### 2.2 Wasm 边界

单个受信任的 QuickJS wasm32 Guest 使用独立 Store、实例和非共享线性内存。下列签名是本项目要求实现的适配层。构建校验固定模块摘要和导入导出清单，禁止加载用户提供的模块及通用 WASI。任一条件不满足时返回 `ERR_SANDBOX_UNAVAILABLE`。

```text
export memory
export alloc(len:i32) -> ptr:i32
export run(req_ptr:i32, req_len:i32, out_ptr:i32, out_cap:i32) -> out_len:i32
import agent_ptc_v1.host_call(req_ptr:i32, req_len:i32, out_ptr:i32, out_cap:i32) -> out_len:i32
```

所有长度按 UTF-8 字节计。`alloc` 返回 0 表示分配失败。请求、输出缓冲区须非空、互不重叠、加法无溢出且落在当前内存内。`run` 读取 `RunCodeArgs` 并写入 JSON 返回值。`host_call` 读取 `HostCallRequest` 并写入 `ToolResult`。成功返回实际正长度，宿主只读取该范围。非法长度、越界、无效 JSON 和输出缓冲区不合规触发 `ERR_PTC_ABI`，禁止让 Guest 以增大缓冲区为由重复执行。

Rust 异步桥在等待前复制请求到有界的宿主缓冲区，不跨等待保存内存借用、数据库事务或 VM 相关互斥锁。返回时复核执行代次及内存边界，再复制结果。审批、取消、拒绝或超限时由宿主停止后续派发并退出实例，JS 的 `catch` 无权恢复。实例销毁后禁止处理其迟到回调。

### 2.3 可重复测试的初始预算

以下是每次调用的首轮压测参数，后续按 Windows 实测调整。生产值按策略与任务剩余上限取最小值，模型不可上调。计时包含编译脚本与宿主等待，人工等待期间 VM 已释放。

| 项目 | 初始上限 | 处理 |
|---|---|---|
| JS 源码、输入、单次宿主请求 | 各 64 KiB | 在分配和解码之前检查 |
| Guest 线性内存、Wasm 栈、表 | 64 MiB、1 MiB、1 张且最多 4096 项 | 每次仅一实例、一块内存，超限停止 |
| Fuel、墙钟、单次宿主等待 | 5000 万单位、10 秒、2 秒 | 独立时钟推进 Epoch，宿主 I/O 另设剩余期限 |
| 回调次数、并发数 | 每次 64 次且仅 1 个在途，daemon 同时运行 2 个 VM | 先占配额再认领，排队取消后禁止启动 |
| 单次回调返回、累计返回、最终 JSON | 256 KiB、2 MiB、256 KiB | 将符合策略的超大工具结果转受控引用，引用本身仍受限 |
| 读取原始字节、受控溢出写入 | 每次各 16 MiB | 逐块计费并复核剩余额度，未完成内容不得成为有效交付物 |

[Fuel 与 Epoch](https://docs.rs/wasmtime/latest/wasmtime/struct.Config.html) 约束 Wasm 执行，宿主请求另受时限、次数及字节预算约束。[Store 资源上限](https://docs.rs/wasmtime/latest/wasmtime/trait.ResourceLimiter.html) 之外的 Rust 分配也必须受限。超限返回 `ERR_BUDGET_EXCEEDED`，超时返回 `ERR_TIMEOUT`。同一任务重规划不能重置已消耗的任务总预算。

## 3. 执行、审批与恢复

**V0.1 Beta 运行控制。** [Turn、Run 与 Step](task-space.md#交互与执行记录) 提供追踪关系，不取代原请求、PTC 父子调用或工具账本的唯一键。所有新入口共用同一任务服务。规划、执行、审查和返工均受根预算与各自用途许可限制。回填失败只重投视图操作。旧任务按[迁移绑定](storage.md)在核验过的目标库结算，保留原始身份，不能从另一入口重放。

**编辑暂停。** 在展示可编辑状态前，核心按任务、修订与执行代次登记暂停并阻止相关新派发。等待期间不持数据库事务。已发请求继续核账，恢复时先读暂停记录和终态。取消编辑仅释放本次编辑所持的暂停，不解除其他阻断或触发 `task.resume`。提交遵循下文 `task.amend.inspect / task.amend`，不得将既有渠道的停止操作解释为可恢复暂停。此处定义语义，不注册新 RPC。

### 3.1 原子边界

| 触发点 | 事务内动作 | 提交后动作 |
|---|---|---|
| PTC 宿主请求到达 | 验证父行 `dispatched` 且账户、会话代次、配置修订及实例均有效，分配从 1 开始的序号，写 `planned` 子行，拒绝另一在途请求 | 五层策略求值，读取当前对象版本 |
| `deny` | 动作置 `denied`，写本地审计，PTC 父行归并已有进度 | 返回 `ERR_POLICY_DENIED`，不执行 |
| `ask` | 动作置 `pending_approval`，子调用同时将父行置 `suspended`，任务置 `waiting_approval`，创建 `pending` 审批与 UI 待投项 | 释放 VM，展示冻结详情 |
| 人类确认 | 核对当前 `owner_id`、`session_epoch`、可信主体、挑战、请求摘要、策略与配置修订、原模型路由及用途授权、资源和期限，条件更新 `pending → approved` | 唤醒该动作的执行器，尚未派发 |
| 直接允许或续办 | 重验活动身份、任务、取消标记、权限及目标版本。直接允许要求 `planned`，续办要求 `pending_approval` 并同事务 `approved → consumed`。动作置 `dispatched`，写审计、任务修订及必要待投项 | 仅提交成功的一方可执行冻结动作。在实际 I/O 前再次核对派发资格与目标句柄 |
| 收到结果 | 复核派发时绑定的活动身份及修订后，写 `completed`、结果或不可变引用及摘要，归并父行、证据与后续事件 | 按原调用身份交回授权结果。旧代次只按 §4.1.3 处理原工作区的结算，不投递业务结果 |

所有条件更新必须各命中一行，任一失败整笔回滚。短事务中仅检查已取得的版本、修订和本地授权状态，不等待外部 I/O。账本不可持久化返回 `ERR_STORAGE_UNAVAILABLE`。人工确认后任务并发取消或权限收紧时不得继续消费。旧确认失效，关联审批置 `invalidated`，未派发动作置 `denied`。

### 3.2 故障决策表

恢复按原 `owner_id` 分库，先处理子行再归并父行。每项恢复使用状态与修订做条件更新，重启扫描本身不触发外部动作。未激活或企业登录失效时只允许本机账本去重、过期管理和在途结算。所有重新求值、续办、展示及异步投递均需原工作区已激活并符合 §4.1.3。

| 断点 | 恢复行为 |
|---|---|
| 根 `planned` 且证明确未派发 | 就绪后重新求值。已销毁 VM 内尚未派发的普通子行随父调用中断，禁止脱离原脚本自行启动 |
| 第 n 次回调待批 | 恢复待批卡片。在当前会话取得有效批准后只续办第 n 次冻结动作，禁止重建 VM 和记账前缀。完成后父行置 `partial`，上报前 n 次可见结果。若根本身在启动前待批，经当前会话批准后可首次启动 |
| 拒绝或过期 | 审批与动作分别置 `denied` 或 `expired`，未启动后缀不再派发，父行以 `partial` 保存中止原因 |
| 取消、超限或超时 | 先阻止新派发并核对在途项。未派发且被取消的动作置 `cancelled`，已确认安全中断的在途项置 `interrupted`。保留既有结果，未确认的外部副作用走待核对 |
| 外部已收到动作，本地未记录结果 | 有可靠回执可按原键查证。缺乏证明时动作、相关父行与任务均置 `needs_review`，返回 `ERR_NEEDS_REVIEW`。禁止新调用 ID、换模型或重规划绕过。核对结论写 `review_json` |
| 所有子行完成但父结果尚未保存 | 不伪造脚本聚合值。父行置 `interrupted` 并保留子结果，禁止重跑。若已批准单次续办只差父行归并，可按已提交子结果完成 `partial` |
| 已完成结果被删除或失去权限 | 校验失败返回 `ERR_RESULT_UNAVAILABLE` 或 `ERR_POLICY_DENIED`。不能通过重做动作补齐结果 |

取消与派发以事务提交顺序裁决。取消先提交时派发条件必须失败。取消请求返回 `ERR_CANCELLED` 作为被取消动作的错误码。已派发后只可请求停止，确认在途动作及回执后才可宣布取消。已产生的外部结果不得擦除。工具 `completed` 只说明该次动作完成，任务 `outcome` 由任务验收契约判定。

## 4. Electron 与 daemon 的本机协议

### 4.1 启动、发现与鉴权

1. 每个 OS 用户只有一个 daemon。进程在打开 profile 索引前锁定该 OS 用户和真实应用根，持锁至进程退出，不能以不同工作区路径另起实例。未获得锁者不得开库、迁移或恢复。Electron 主进程优先附着，否则启动并等待就绪。10 秒仍未就绪则显示启动中及重试入口，不绕过锁。
2. 获锁者先校验本机 profile 索引，按稳定 `owner_id` 定位独立数据根。激活前核验并独占根目录的真实对象身份，核对索引与库的 owner 绑定并安装[连接守卫](storage.md)。身份未知的旧库或别名指向其他工作区时拒绝挂载，仍可独立新建个人区。界面不能指定数据目录。会话控制面先就绪，允许在没有活动工作区时握手并显示选择页。首次使用个人工作区无需公司账号、公司网络或已配置模型。
3. 创建限定登录会话、拒绝远程连接的[本机命名管道](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights)。双方根据管道对端实际进程、所属登录会话、安装来源与受信签名验证对方，不采信对方自报的 PID 或可执行路径。身份验证失败即断开。
4. daemon 持有 `127.0.0.1:0` 分配的套接字。主进程经管道发送 `{protocol_version,client_nonce}`，返回 `{protocol_version,client_nonce,instance_epoch,session_epoch,port,server_spki_sha256,access_token,expires_at_ms}`。版本不匹配返回 `ERR_VERSION_MISMATCH`。`instance_epoch` 区分进程启动，`session_epoch` 区分工作区授权代次。每次启动生成临时 TLS 密钥，每次握手签发独立的 256 位本机连接凭据，初始寿命 5 分钟。无活动工作区时凭据仅允许访问工作区选择和登录入口。
5. 主进程固定本次管道返回的服务端公钥摘要，仅向该回环端口发送 HTTPS 请求，禁止重定向和系统代理。信任限定于本次连接，不修改系统证书或网络配置。请求头为 `Authorization: Bearer <access_token>`、`X-Instance-Epoch`、`X-Session-Epoch`、`X-Protocol-Version: 1`。此处仅使用本机连接凭据。daemon 校验目标 Host、进程与会话代次、绑定主体和权限，拒绝浏览器 Origin 和跨源请求。
6. 本机凭据过期返回 `ERR_UNAUTHORIZED`。主进程关闭旧连接并重新握手，不能据此登出企业或清除个人 Key。单纯续期不切换工作区。失去响应的变更请求先查业务状态，禁止自动重发。连接凭据只保留在主进程和 daemon 内存中。

#### 4.1.1 首启与工作区控制面

首屏默认提供无需公司账号的个人入口，允许跳过模型设置。企业接入始终是可选入口。个人和企业数据可在同一设备共存，首版仅一个工作区处于活动状态。下面的方法共用 §4.2 的本机 RPC 信封。主进程根据 daemon 返回的受限列表打开原生选择界面。`profile_ref` 是 daemon 签发的本机选择句柄，不能作为访问凭证。所有改变身份的操作要求可信人类确认，按当前 `session_epoch` 串行提交。

| 方法 | `params` | 返回与约束 |
|---|---|---|
| `profile.list` | `{}` | 只返回可选项 `{profile_ref,mode,label,locked,active}`。未登录企业只显示本机选择所需的遮盖标识，不返回任务、提供商详情、账户声明或数据路径 |
| `profile.personal.open` | `{}` | 创建或复用本机个人 `owner_id`，模式 `personal`。重复打开复用同一数据根。不触发企业认证、发现、配置拉取或审计请求 |
| `profile.enterprise.sign_in` | `{connection_ref}` | 仅在用户显式选择连接企业时从受信配置解析连接并发起独立 SSO 流程。daemon 验证回调与当次挑战，再按已验证的 `(issuer,tenant_id,subject)` 创建或定位企业 `owner_id`，模式 `enterprise`。不得凭邮箱、昵称、客户端声明或自填 URL 合并身份 |
| `profile.activate` | `{profile_ref}` | 进入同一设备已登记的工作区。目标企业态无效时返回 `ERR_AUTH_REQUIRED`，不读取业务数据，不改变原活动工作区 |
| `profile.sign_out` | `{}` | 注销当前企业会话，撤销本地登录授权，退出至工作区选择页。保留企业身份映射及数据，不自动启用个人模型 |

登录回调和企业 Token 由受信登录适配器处理，不通过渲染进程或普通 RPC 交换。取消或失败时保持原工作区。登录成功若匹配另一组身份，只能作为不同工作区另行确认，不能为原企业账户解锁。切换提交成功后仅回送变更完成信号，原连接立即退出。若回执丢失，重新握手并查询 `profile.list`，不得重复创建账户。

#### 4.1.2 模型选择、套餐与密钥

目标协议允许个人工作区选择 ChatGPT 套餐（`openai / chatgpt_oauth / chatgpt_plan`）、API 项目（`api_key / api_project`）、本机模型或稍后设置。当前桌面版不分发本机模型包。企业区按组织允许的路由单独显示。下表为 Phase 1 目标协议。V0.1 Beta 选模和读取目录无需推理确认，实际接口见下文。以下 RPC 不接受 URL、Cookie、授权码、密钥、凭据引用或令牌。涉及凭据和套餐的操作只对当前个人工作区开放。

| 方法 | `params` | 结果与约束 |
|---|---|---|
| `model.status` | `{}` | 返回 `configured, config_revision`，已配置时附 `backend, endpoint_id, provider, auth_method, billing_source, credential_ready`。凭据就绪不代表允许本次推理 |
| `model.configure` | `{expected_config_revision}` | 原生界面选择允许的服务商、认证方式、用量来源、实际目标、模型、来源空间和用途。按预期修订提交已确认的组合，返回最新配置状态。取消不改原值，不发起推理 |
| `credential.prompt` | `{operation,endpoint_id,expected_config_revision}` | 仅用于 `api_key`。`operation` 为 `set / replace / remove`。daemon 打开原生输入或删除确认，只返回新配置修订与可用状态 |
| `plan.status` | `{}` | 仅返回 `PlanStatus {auth_state, quota_state, config_revision, account_label?}`。已验证绑定时，`account_label` 仅为遮盖的账户或工作区别名，不返回原始标识。禁止付费探测 |
| `plan.connect` | `{expected_config_revision}` | 用户主动连接正式支持的套餐渠道。返回 `PendingAuthorization {flow_id, auth_state, expires_at_ms}`，随后通过 `plan.status` 读回本地状态 |
| `plan.reauthorize` | `{expected_config_revision}` | 经用户确认后发起新的受信授权流程，返回字段同连接。旧流程与前一次授权决定不可复用 |
| `plan.cancel` | `{flow_id}` | 只取消本机当前未提交的同一授权事务，重复取消不影响后来流程。仅返回 `Ack`（空对象）。已提交绑定须通过断开解除 |
| `plan.disconnect` | `{expected_config_revision}` | 原生展示影响并确认后取消未完成的连接，停用套餐授权及对应待办。返回 `DisconnectReceipt {config_revision, local_disconnected, remote_revocation_confirmed}`。不删除个人资产、不改其他 API 项目、不取消用户在服务商处的订阅 |

**套餐连接与回调**。daemon 先核验本应用的授权渠道及能力。仅当用户确认发起时，按[服务商认证契约](provider-auth.md)在受信系统浏览器打开授权页。`flow_id` 只是本机进度标识，不能用于交换授权。每个工作区最多一项待决流程，取消与回调按同一流程状态串行裁决。取消先提交则拒绝后续回调，绑定先提交则只能显式断开。浏览器回调直接交给 daemon 的专用接收器，禁止经业务 RPC、渲染器、通用 URL 转发或手动粘贴凭据完成。回调仅可由原工作区、原 `session_epoch`、原配置修订及同一未到期事务消费一次。验明实际账户、用量授权和服务目标后，在可信原生窗口展示遮盖后的账户、套餐能力与用量来源，由用户确认绑定。拒绝、取消、超时、换代或迟到回调只清理暂存材料，不修改当前配置。

身份成功但未取得模型授权时只显示 `identity_only`。套餐连接本身不选择新的付费来源，不自动启动模型请求。`plan.reauthorize` 若返回不同主体或注册，拒绝该结果，原绑定和权限保持不变。换账号必须另行发起 `plan.connect`，在原生界面确认后原子替换并重新授权。回调仅可换码一次，换码返回后还须在同一次条件提交中验证当前 `flow_id`、实例、owner、会话、配置修订、有效期、未取消及原生确认。被取消或替代的流程不得写回。套餐断开优先使本地授权失效，本机断开后 `plan.status` 显示 `disconnected`。远端撤销结果单独显示。若远端超时或无法确认，回执为 `local_disconnected=true, remote_revocation_confirmed=false`，界面显示「本机已断开，远端撤销未确认」，禁止继续使用或自动恢复本地授权。正常短期续期仅在[身份契约](identity.md)规定的同账户、注册、有效权限及路由未变时更新 vault 内 `credential_generation`。

**V0.1 Beta 套餐模型。** [个人通道](../../../core/agent-daemon/src/personal/mod.rs)通过 `model.configure` 读取可见目录，`model.select`、`model.toggle`、`model.set_models` 按目录票据选择、切换关联或批量设置。已关联模型用 `model.activate` 切换默认值，`model.remove` 解除关联。配置变化按修订核对，选模不发送正文。

**V0.1 Beta API Key。** OpenAI、Claude、Gemini、DeepSeek 各用独立凭据，Windows 侧以 DPAPI 保护。[实际接口](../../../apps/desktop/electron/models/customModels.ts) `credential.prompt` 的参数为 `{operation,endpoint_id,model,expected_config_revision,models?}`，`save` 用于新增或更换，`remove` 用于移除。`provider.models` 更新同一 Key 关联的 1–32 个模型 ID。旧 Electron 密钥文件不自动导入，自选兼容端点未开放。只有 daemon 可信原生输入框可以接收 Key，直接存入该工作区的 `CredentialStore`。禁止经 Electron 主进程、渲染器、preload、RPC、CLI 参数、环境变量、日志、诊断快照、profile 索引或业务表传递明文。提交前重验工作区、会话代次、目标、认证方式及配置修订。失败或取消时销毁输入和暂存材料，保留先前有效配置。

**发送授权**。原生界面展示实际目标、模型及用量来源，明确 ChatGPT 套餐可能按账户设置使用 ChatGPT credits，API 项目独立计量。按完整来源空间集合、用途、账户或项目、目标和选定路由逐项授权。后台摘要、复盘、推演、纠错和技能提炼均须单独的用途授权。不得把设置 Key、连接套餐、模型能力或额度信号当作外发许可。`local_only` 只允许合规本机推理。企业 Gateway 只接受当前企业授权，登录有效且企业允许时也可使用受控本机模型。个人工作区不装配企业发送器，不创建企业审计待发项。

**变更与受阻**。用户更改路由、用量来源、Key、账户或授权，或执行断开时，暂停受影响的新派发，递增 `config_revision`，撤销旧挑战和未消费的旧许可、取消旧流、冻结待办并失效旧缓存。不得自动换端点或重发，在途副作用按 §4.1.3 核对。

| 需要处理的状态 | 拒绝或受阻原因 |
|---|---|
| 企业未登录，或冻结的身份、配置已过期 | 分别为 `ERR_AUTH_REQUIRED`、`ERR_POLICY_CHANGED` |
| 必须本机推理但无合规本机模型，或普通请求未配置模型 | 分别为 `ERR_LOCAL_MODEL_REQUIRED`、`ERR_MODEL_NOT_CONFIGURED` |
| 选定 API 项目但缺有效 Key | `ERR_CREDENTIAL_REQUIRED` |
| 当前渠道或模型能力不受支持 | `ERR_MODEL_CAPABILITY`，不得改投相似接口 |
| 套餐未连接、授权进行中但未获用量授权、仅验证身份 | `ERR_PLAN_CONSENT_REQUIRED` |
| 套餐原授权失效、已过期且无法正常续期 | `ERR_PLAN_REAUTH_REQUIRED`，提示重新授权 |
| 套餐额度已耗尽或渠道明确告知套餐用量不可用 | 分别为 `ERR_PLAN_LIMIT`、`ERR_PLAN_UNAVAILABLE`，停止受影响的请求和后台重试 |

**更换用量来源**。额度未知不表示可免费使用，不能为探测额度自动发出模型请求。已确认额度耗尽或套餐不可用后，保持任务受阻。用户可等原渠道恢复，也可通过 `model.configure` 选择独立的 API 项目或合规本机模型。新来源必须重新核验授权和凭据。完成配置不自动续跑，须通过 §4.2 的 `task.resume` 明确确认创建新请求。

**原渠道重试**。仅当套餐限额或暂时用量不可用、且无法通过可信查询确认恢复时，用户可在 `task.resume` 中明确确认原套餐的一次正常请求。按[服务商授权契约 §3.4](provider-auth.md)独立记录和消费单次许可，禁止自动探测、跨任务复用或后台续跑。资格不符、撤销或其他授权失败时不得重试。

#### 4.1.3 切换、登出与凭据失效

1. 先验证目标及用户决定，再关闭原工作区的新派发入口，取消该工作区未完成的套餐授权和凭据输入，逐项停止 RPC 变更、模型发送、宿主回调、派单、审批消费、后台进化和审计发送。企业登录失效时立即关闭该企业入口，禁止等待重新认证期间继续请求。
2. 停止未发计划和旧模型流，登记仍需用户处理的受阻任务，保留原审批记录。已派发动作仅在原数据根中按原 `execution_id` 与幂等键核对回执。超出结算期限且副作用不明时置 `needs_review`，不得因切换而重发。无法持久化必要记录时保持派发关闭，报告 `ERR_STORAGE_UNAVAILABLE`。
3. 停止原 SSE、撤销本机连接凭据和所有未提交挑战，轮换 `session_epoch`。清空主进程、渲染器、模型缓存和后台执行器中原工作区的视图、上下文、游标及授权句柄。旧代次返回的模型内容、工具结果、事件和学习信号不得进入当前会话。仅原工作区的独立恢复流程可核对已发生的副作用。
4. 新工作区通过数据根检查和本机恢复后才开放业务入口。企业主动登出或登录失效均锁定原企业工作区，保留其数据和去重记录。重新认证须匹配原身份。个人工作区仍可独立打开，企业会话失效不能清除个人模型设置。非活动企业的凭据失效只锁定该企业，不中断当前个人会话。

待批项始终归属原工作区。每次切换、登出、会话失效或 daemon 重启都隐藏旧卡片并作废旧挑战。再次进入时只恢复未过期且仍有权查看的 `pending`，重新签发挑战。旧会话或旧配置已批准但尚未消费的许可一律失效，审批置 `invalidated`，未发动作置 `denied`，需要继续时按新授权创建新动作。已消费的许可只核对结果。已提交的主观验收保留原记录，不进入新工作区。

### 4.2 IPC 白名单与 RPC

[Electron 主进程](https://www.electronjs.org/docs/latest/tutorial/security) 仅接受已登记窗口、可信应用来源和主 Frame 的结构化消息。启用上下文隔离与渲染沙箱，关闭 Node 集成。仅加载本地受信的 preload，通过 `contextBridge` 逐项暴露 `showWorkspacePicker`、`showModelSetup`、`showPlanConnection`、`showTaskResume`、`showEnterpriseSignIn`、`showSignOut`、`listSpaces`、`showSpaceCreation`、`openSession`、`submitTask`、`cancelTask`、`showApproval`、`showReview`、`showReviewRetraction`、`showAmendment`、`getSnapshot`、`subscribeSpace`。所有 `show*` 仅能请求打开原生确认界面。渲染器可以提交拟变更的草案，不能获得挑战、登录声明或任何密钥，也不能自行选择身份、提交批准、验收、撤回或配置决定。主进程校验参数并从 daemon 读取真实详情，禁止通用转发、任意频道、任意 URL 和直接暴露 `ipcRenderer`。

`POST /v1/rpc`，`application/json`。请求 `{request_id,method,params}`。响应 `{request_id,result}` 或 `{request_id,error:{code,retryable}}`，二者互斥。请求上限 1 MiB。`request_id` 仅用于关联传输。成功为 HTTP 200，输入错误为 HTTP 400 与 `ERR_INVALID_REQUEST`，连接或权限错误 401/403，版本、幂等和状态冲突 409，存储不可用 503。`retryable=true` 仅允许重试读取或按同一业务键核验，不允许生成新动作。RPC 失败时不返回越权资源存在性。当前会话未激活时仅允许 `profile.list`、`profile.personal.open`、`profile.enterprise.sign_in` 和 `profile.activate`。模型配置、凭据管理及下表业务命令均绑定当前活动工作区，拒绝客户端自报 `owner_id`、数据目录、API Key、浏览器回调参数或企业 Token。

| 方法 | `params` 必填字段 | 结果与约束 |
|---|---|---|
| `space.list` | `{}` | 仅返回当前身份可见的 `{space_id,label,privacy_mode,session_ids}` 列表。个人首次初始化会创建默认线和一个会话，重开复用。无额外目录、模型或外发授权。 |
| `space.create` | `operation_id, label, privacy_mode` | 可信界面确认后，按当前 owner 与操作 ID 幂等新建工作线和首个会话。返回 `space_id, session_id`。权限从本地基线及当前策略收紧，不继承其他工作区授权。 |
| `session.open` | `space_id, session_id` | 在已授权的线内打开主进程生成的新 ID 或复用同一已有会话。返回 `space_id, session_id, state`。禁止跨线复用、重开归档会话或扩大权限。 |
| `task.submit` | `space_id, session_id, task_id, goal, acceptance, source_refs` | 主进程生成稳定 `task_id`，提交时只传 `acceptance.criteria[]` 的 `criterion_id, kind, required, rule`。daemon 解析引用并生成来源和修订。返回 `task_id, revision, state, outcome`。相同任务键与 `submit_hash` 复用原任务，异参冲突，禁止新建执行根 |
| `task.resume` | `space_id, task_id, expected_revision, expected_config_revision, operation_id` | 主进程在可信界面展示受阻任务、原来源、新来源及计费影响，取得用户明确决定后提交。返回 `task_id, revision, state, outcome`。仅允许为同一任务创建新的合规请求 |
| `task.cancel` | `space_id, task_id, expected_revision` | 校验所属关系并按修订条件更新，返回当前 `task_id, revision, state, outcome`。旧修订不能覆盖新状态 |
| `task.amend.inspect` | `space_id, task_id, expected_revision, acceptance_revision, goal, acceptance, source_refs` | 传入当前任务及验收修订和完整新草案，形状同 `task.submit`。仅向主进程返回 `amendment_id, expected_revision, acceptance_revision, diff, diff_digest, challenge, expires_at_ms` |
| `task.amend` | `space_id, task_id, amendment_id, expected_revision, acceptance_revision, diff_digest, challenge` | 仅提交确认过的冻结差异，不接收第二份正文。返回 `task_id, revision, acceptance_revision, state, outcome` |
| `approval.inspect` | `space_id, approval_id` | 向主进程返回冻结的 `execution_id, request_hash, tool_name, target_refs, policy_revision, expires_at_ms, challenge` 及授权参数预览。仅待批时签发单次挑战 |
| `approval.decide` | `approval_id, challenge, decision` | `decision` 为 `approve` 或 `deny`。按挑战绑定的空间解析记录。返回 `approval_id, state`，未经可信确认、过期、目标或修订变化返回 `ERR_APPROVAL_STALE` |
| `review.inspect` | `space_id, task_id, criterion_id` | 仅对 `waiting_human` 的主观条件签发挑战。主进程读取 `review_id, task_id, acceptance_revision, criterion_id, evidence_digest, challenge, expires_at_ms` 及所看交付版本和证据 |
| `task.review` | `space_id, task_id, acceptance_revision, evidence_digest, criterion_id, review_id, decision, challenge` | `decision` 为 `accept` 或 `reject`。提交后返回 `review_id, evaluation_revision, outcome`。不得消费工具审批或覆盖其他条件 |
| `review.retract.inspect` | `space_id, task_id, criterion_id, review_id` | 只读回当前有效验收决定、关联交付版本和撤回影响，向主进程签发 `retraction_id, acceptance_revision, evidence_digest, challenge, expires_at_ms` |
| `task.review.retract` | `space_id, task_id, criterion_id, review_id, retraction_id, acceptance_revision, evidence_digest, challenge` | 仅撤回指定的有效决定。返回 `retraction_id, evaluation_revision, outcome`，新决定须重新签发挑战 |
| `space.snapshot` | `space_id` | 同一读事务返回 `cursor, tasks, messages, approvals, deliverables` 的授权投影。大内容以不可变引用代替。缺失实体必须从旧视图移除 |

`submit_hash` 对主进程提交的原始 `params` 取规范化摘要。任务、原始输入、验收修订及必要待投事件同事务落库，确认前不得启动执行。所有方法的操作空间和主体均通过当前会话复核，不信任客户端传入的权限、评估结果或来源标签。

`task.resume` 只允许恢复已知未完成的受阻推理。主进程从 daemon 重新读取冻结详情，在原生确认期间持有同一会话绑定和预期修订。daemon 复核当前主体、授权、路由、预算、任务状态及修订，存在 `needs_review` 或未结算的副作用时拒绝。以工作区、任务与 `operation_id` 为幂等键，参数摘要相同的重复提交只读回原回执，异参返回 `ERR_IDEMPOTENCY_CONFLICT`。以短事务记录决定、任务新修订及待办。下一次推理使用新的 `request_id` 和 `attempt_id`，重新构造合规上下文，不转交旧服务会话句柄。不重放既有工具、不重置预算，也不重启旧模型流。

**可信确认**。主进程按用途读取 daemon 的冻结详情并在原生界面取得决定。工具审批、主观验收、撤回和修改验收条件使用互不通用的高熵挑战，绑定方法、当前连接、实例、`owner_id`、`session_epoch`、`config_revision`、主体、空间、冻结字段与期限，有效期取 120 秒及业务剩余时限的较小值。工具审批入库时，`challenge_hash` 固定为 `SHA-256(JCS({owner_id,space_id,approval_id,actor_id,execution_id,request_hash,policy_revision,expires_at_ms}))`，用于绑定不可变审批对象。随机挑战仅留在进程内。重新查看同一确认对象立即使旧挑战失效，换代后所有未提交挑战作废。已提交的验收决定作为历史保留，工具许可按 §4.1.3 处理。

**任务变更、验收与撤回的幂等顺序**。先按主体和当前权限验证业务对象，再查 `(owner_id,space_id,event_id)` 下的 `feedback_events`。三个方法分别用 `amendment_id`、`review_id`、`retraction_id` 作事件 ID。已提交且方法、主体及业务参数完全匹配时只读回原回执，不重放动作、不恢复已撤回决定。比较时不含传输 ID 和挑战。相同 ID 异参返回 `ERR_IDEMPOTENCY_CONFLICT`。首次提交必须有有效挑战。任何新 ID 都不能绕过当前版本、权限、有效决定与条件状态检查。过期、已失效、迟到或 CAS 失败返回 HTTP 409 与 `ERR_APPROVAL_STALE`，重新读取后才可签发新挑战。

#### 4.2.1 变更已冻结条件

1. `task.amend.inspect` 校验完整任务键 `(owner_id,space_id,task_id)`、任务修订、验收修订及可变更状态。已结案、已接受、已取消或无关目标须关联新任务。`needs_review` 或外部结果未核实时拒绝并返回 `ERR_NEEDS_REVIEW`。暂停该任务新派发并结算在途动作，不跨等待持锁。期间修订发生变化时重新预览。
2. daemon 独立验证提交草案和资源版本，生成 `diff={before,after}`，两侧都含 `goal, acceptance, source_refs` 与冻结的必需子任务集合。按 `SHA-256(JCS(diff))` 得出 `diff_digest`。主进程展示新旧目标、分母、条件、检查器版本及会失效的在途计划。新草案不得提高授权上限或放宽驻留限制。挑战绑定本次差异、任务键、两项修订、来源及策略修订。
3. 只有人类确认才调用 `task.amend`。再次检查未发生新派发、未出现未知副作用、当前权限有效，短事务内按任务键、`revision=expected_revision` 和原 `acceptance_revision` 条件写入。将原快照、变更原因与新快照记录为 `event_type=task.amend`，保留原证据。失效旧批准，取消未发旧计划，拒绝跨版本复用主观决定及异步验证结果。
4. 同一事务更新目标和验收，任务修订及验收修订各加一，`evaluation_revision` 保持单调且本次不变，清空 `evaluation_json`，`outcome=pending`。写入审计、旧学习贡献撤回及所需待办和 UI 事件。需补做时转 `queued`，只需重验时保留 `completed` 并登记验证待办。不得重放已经发生的操作。拒绝预览、超时或提交失败均不得更改验收。释放临时暂停后按当前有效任务及权限重新判断能否继续。

#### 4.2.2 主观验收与改判

1. 仅允许对已完成执行且当前条件为 `human / waiting_human` 的任务签发 `review.inspect`。按[任务证据规则](task.md)计算 `evidence_digest`，挑战绑定任务键、任务及验收修订、结论修订、条件、所看交付版本与非主观证据摘要。提交前复核所有来源及证据可见性。证据或交付变化后必须重新查看，旧挑战不得用于新版本。
2. 每个 `(任务键, acceptance_revision, criterion_id, 交付版本, evidence_digest)` 最多存在一份有效决定。写事务中依据当前评价、`task.review` 和撤回事件核对无有效决定，并按任务键、`revision`、`acceptance_revision`、`evaluation_revision` 做 CAS。决定为 `accept` 或 `reject` 均消耗该次机会。两个窗口并发提交不同 ID 时仅一次可以生效。不能仅凭新的 `review_id` 覆盖原决定。
3. 写入 `event_type=task.review`、可信主体、绑定字段、决定及回执。追加 `review` 证据，更新检查项、任务修订及评价修订，并提交结论、审计和必要的学习与 SSE 事件。整笔事务一起提交或回滚。决定本身不参与所确认的证据摘要。主观验收、采用、赞踩及工具审批互不替代。
4. 改判须先经 `review.retract.inspect` 展示原决定及影响，再经 `task.review.retract` 复核当前决定仍然有效、证据未替换、主体有权撤回。按相同修订条件追加 `event_type=task.review.retract`，引用原 `review_id`，保留历史，原证据失效。该条件恢复 `waiting_human`，其他条件不变。重新归并结论、递增任务和评价修订、登记原学习贡献撤回及 UI 更新，全部同事务完成。迟到撤回不得影响后来签发的决定。改判必须重新执行 `review.inspect → task.review`，撤回本身不产生反向决定。

### 4.3 SSE 与快照交接

主进程经 `GET /v1/events/{space_id}` 订阅，复用本机认证头。每个 `(owner_id,space_id)` 单独维护持久顺序流，守护进程按照当前授权签发 `stream_id`，绑定 `mode`、`owner_id`、`session_epoch`、空间、会话可见范围和权限修订。Chief 仅维护当前活动工作区内已授权各工作线的游标。订阅者只接收本空间的数据，禁止拼接全局顺序号。

`Cursor {instance_epoch,stream_id,seq}` 用规范化 JSON 的 UTF-8 字节做无填充 Base64URL 编码，供 SSE 的 `id` 和重连头 [Last-Event-ID](https://html.spec.whatwg.org/multipage/server-sent-events.html) 使用。游标本身不授权。已提交事件使用 `event: change`，`data` 为 `{event_id,seq,entity,entity_id,revision}`，接收方按授权刷新对应实体。心跳仅发送注释，不分配序号。流式 Token 不作为可恢复的结果。

1. 每次业务变更同事务插入 `event_outbox(destination=sse, seq=head_seq+1)`，由触发器推进 `spaces.head_seq`。为避免长时间断线无限积累，首轮测试每空间保留最近 10000 条。推进 `trimmed_through` 时由触发器裁剪已提交的连续前缀。不得删除同事件的其他目的地记录。
2. 订阅时校验实例、流身份及 `trimmed_through ≤ seq ≤ head_seq`。无游标、无旧视图或越窗时，先取 `space.snapshot` 并应用读事务水位 `H`，再读取 `seq > H`。订阅期间每次唤醒与定期补读都以持久序号为准。
3. 按序应用，`seq ≤ 已应用序号` 去重，只有下一连续序号可推进游标。授权变化、隐藏事件造成缺口、重连错代或追赶再次越窗时返回 `ERR_STREAM_RESET`。打开流之前以 HTTP 409 返回，已打开时发送无 ID 的 `event: reset` 后关闭。先清除旧投影，再获取快照。禁止回放曾经可读但当前无权访问的字段。
4. 只在主进程的授权投影应用成功后确认水位。窗口重新创建时若没有与游标匹配的完整投影，必须从快照开始。平台审计 ACK 不能推进 SSE 游标。
5. 发送每个事件、接收快照及应用 UI 投影前均比对当前工作区和会话代次。切换、企业登录失效或登出后立即断开旧流，清空旧投影、缓存与游标，即使重新进入同一账户也先获取新快照。任何旧流迟到事件只丢弃，不前移新游标。企业失效不得通过 SSE 继续读取该工作区。

## 5. 单跳咨询与可靠投递

`EventEnvelope {protocol_version,event_id,trace_id,task_id,sender,recipient,task_revision,scope,kind,payload}` 只由 daemon 生成。入队和消费均复核同一活动 `owner_id`、授权及当前会话资格。跨工作线只允许发生在同一工作区，个人与企业之间不得通过咨询、引用或重投建立通道。`kind` 取蓝图的六类协同事件中的具体名称。`task_id` 与修订指向发送端正在推进的任务。`scope` 由实际输入及授权上下文生成。`task.consult` 与 `task.reply` 均通过内部总线传递，不开放渲染器直接派单接口。

| 顺序 | 操作及绑定 | 失败时行为 |
|---|---|---|
| 1. 调用线提出问题 | `task.consult` 载荷含 `consult_id, root_space_id, root_task_id, caller_space_id, target_space_id, question, allowed_fields, allowed_tools, read_only=true, hop_remaining=0, expires_at_ms`。daemon 分配稳定 `consult_id`，同时作为目标线的子任务 ID | 跨账户、未授权、已是咨询或一次性执行体再次委派时拒绝 |
| 2. 提交派单 | 按 §3 认领。授权后将派发、请求事件、审计与 `destination=local` 的待投项原子提交，提交后唤醒 InProcessBus | 进程退出后扫描未完成项。审计记录本身不能证明接收端已应用 |
| 3. 目标线接收 | 同事务创建关联父任务的受限子任务并确认本地消费。按 `(owner_id,space_id,event_id,destination,audience)` 去重，跨线关联使用明确的父空间与任务 ID | 消费确认失败则整笔回滚，重投复用任务 ID。期限已到不再调用工具 |
| 4. 目标线处理 | 工具上限取目标线允许操作、咨询许可及只读集合的交集。查询、PTC 回调和引用读取均不得写业务资源、再派单、再咨询或创建新执行根 | 无法合规推理时受阻，禁用远程降级。超时或撤权后关闭新派发 |
| 5. 返回结果 | `task.reply` 含 `consult_id, request_event_id, caller_space_id, target_space_id, fields, evidence_refs`。按授权字段、来源、版本逐项复核，回执及结果同事务应用。敏感来源继续限本机 | 迟到或不匹配的回复只保留必要本地审计。禁止将正文注入已关闭、无权或远程会话 |

测试默认超时 30 秒，取父级剩余期限与该上限的较小值。调用方超时后依据持久状态终止本次等待，不能换 ID 自动再派。Chief 只汇总获准的任务状态和验收结果。领域判断由目标 Space 完成，确定性核验使用证据与验收规则，主观条件交用户确认。

## 6. 最小故障测试

以下脚本化场景按[蓝图验收编号](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.2.md)关联，使用测试替身记录提交次数、实际外部动作及可见投影。每项均须核对持久状态与用户界面。

| 场景 | 注入点 | 必须观察到的结果 |
|---|---|---|
| A04 | 三个回调，第三个待批时强杀，再重复确认 | 前两个各执行一次，第三个只有一次派发资格，父行 `partial`，没有新的 VM |
| A05 | 普通有副作用工具已执行，结果提交前强杀 | 人工核对前无第二次外部动作。任务、账本均为 `needs_review` |
| A06 | 目标被替换、原生确认已过期、渲染器伪造决定 | 旧挑战无效或权限拒绝，派发次数为零 |
| A07 | 数据根别名同时启动、端口被其他进程复用 | 仅持锁者迁移与调度。公钥不匹配时不发送凭据 |
| A08 | `trimmed_through=30, head_seq=50`，游标先为 29 再为 30 | 29 触发快照，30 从 31 续传。快照读取后提交的 51 仅应用一次 |
| A10 | Guest 传越界偏移、死循环、宿主迟到 | 分别拒绝 ABI、终止预算、丢弃迟到回调。未新增越权副作用 |
| A11、A12 | 第一跳请求落库后强杀，重投期间尝试二跳 | 只创建一个受限子任务，拒绝所有二跳和变更执行根的尝试 |
| 主观验收 | 原生确认期间替换证据或变更验收条件，再重复提交原决定 | 旧决定失效，必须重新展示证据。同一合法决定只记录一次，不生成工具批准 |
| 验收改判 | 两个窗口使用不同 `review_id` 竞争同一条件，随后撤回并重新确认 | 只有一份决定生效。撤回前拒绝第二份决定，撤回后冲销原学习贡献，迟到的旧决定和撤回不影响新结论 |
| 验收变更 | 展示 40 改为 38 的范围差异后出现新的任务修订或未核对的外部动作 | 拒绝旧差异，原分母仍为 40。有效确认后验收只增一版，保留历史及原执行证据 |
| I01 · 个人首启 | 无企业网络和登录态，跳过模型设置后发起推理 | 个人工作区可打开并管理本地内容，推理受阻并返回 `ERR_MODEL_NOT_CONFIGURED`。无企业请求 |
| I02 · 密钥输入与失效 | 选择直连但缺 Key，在原生框设置测试凭据，随后替换或移除 | 缺密钥时返回 `ERR_CREDENTIAL_REQUIRED`。渲染器、RPC、命令行及日志无 Key。旧路由返回 `ERR_POLICY_CHANGED`，迟到结果失效，后台用途未经授权时不得发送 |
| I03 · 本机推理 | 无企业配置，仅启用本机模型，随后停用该模型 | 敏感输入留在本机。停用后敏感任务返回 `ERR_LOCAL_MODEL_REQUIRED`，无远程替代请求 |
| I04、I06 · 切换及重启 | 个人与企业有同名工作线，工具已获批未消费，旧 SSE 和模型流仍在返回 | 先停派再切换，旧批准不可恢复为授权。旧响应不修改当前投影、任务和学习。未知副作用仅在原工作区核对 |
| I05 · 企业失效 | 在企业任务执行中登出或登录过期，再用同名不同租户身份进入 | 企业数据保留但锁定，旧工作区不可见。不同身份不能复用原数据根，个人工作区仍可独立打开 |
| I07 · 身份绑定 | 旧库无 owner 或与索引不一致 | 禁止自动挂载或合并。可创建空白个人区，原库保持不变 |
| 套餐登录与授权 | 仅验证身份，未取得模型用量授权 | 显示 `identity_only`，请求返回 `ERR_PLAN_CONSENT_REQUIRED`，模型调用数为零 |
| 套餐取消与重连 | 先取消再回调，切换工作区后旧回调到达，或断开时旧续期返回 | 无旧凭据写入和越区授权，断开状态不因迟到回调恢复 |
| 用量来源切换 | 套餐已耗尽且同机有可用 API Key | 返回 `ERR_PLAN_LIMIT`，后台不换用 Key。原生确认改源并确认续办后只产生一个新请求，已完成工具不重做 |
| Google 与自定义端点 | 尝试将套餐授权用于 Google 或兼容端点 | 不支持的组合拒绝。Google 仅允许独立授权的 `api_key / api_project`，不复用 OpenAI 凭据 |
