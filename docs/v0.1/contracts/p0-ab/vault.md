# P0-A · 受保护索引和凭据恢复契约

[控制面](README.md) · [个人核心库](storage.md) · [ChatGPT 生命周期](chatgpt.md) · [PersonalIndex](contracts.rs)

本文规定 Windows 首版的读写和恢复顺序。当前仅有类型与状态测试，没有写入用户凭据、改动系统策略或创建生产索引。

## 1. 本机保护和记录格式

选择 Windows [DPAPI 当前用户保护](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata)及仅限当前用户和必要系统身份的目录 ACL。使用本机非漫游应用数据目录，禁用机器范围保护及交互回退。打开文件句柄后检查预期卷、目录、文件身份、所有者、访问控制及链接，拒绝重解析点、共享目录、同步目录和可被低信任进程替换的目标。不得把应用数据根暴露给文件工具、插件、模型、工作目录挂载或通用导出。

系统用户保护无法阻挡已控制本人 OS 账户的进程，也不能独立证明磁盘整卷未回滚。怀疑备份恢复、索引回退、安装身份不明或密钥不可用时封锁旧凭据，要求核验本机归属并重登。不能读取授权槽时保留已独立验证的本机业务入口。索引本身无法确认 owner 时不能借此绕过归属检查。

以下是受保护存储内部 v1 逻辑记录。固定结构，采用 UTF-8 JSON 严格解码后验证，整份索引与每一槽分别加密。仅在适配器和索引实现内部构造，禁止通过 RPC、普通数据库或配置导入导出。`id` 为密码学随机 128 位以上的不透明编号，`rev` 为正整数，`?` 表示可缺省，集合按键唯一。注册键内的外部值不做大小写或 Unicode 合并。

| 记录 | 必备字段和限制 |
|---|---|
| `Index` | `format_version=1, index_revision:rev, host_id?, profiles[owner_id]`。设备编号在首次开启注册前一次性生成。索引只接受同一 OS 用户和安装 |
| `Profile` | `owner_id:id, mode=personal, root_identity, init_operation_id:id, root_state, config_revision:rev, registrations[reg_id], active?, selection?, pending?`。根状态 `creating / ready / isolated`。根身份包含卷、目录和数据库对象身份 |
| `Registration` | `reg_id:id, host_id, issuer, verified_sub, issued_client_id, alias, quota_state, restricted_reason?`。四元登记键在 owner 内唯一。关联映射可有多个，一次仅一个活动绑定。不保存邮箱或头像 |
| `Active` | `reg_id, binding_id:id, auth_state, scopes[], slot_id?, credential_generation:rev`。只持久化 `identity_only / authorized / reauth_required`。无活动项即断开。`reauth_required` 不能签发许可 |
| `Slot` | `format_version, owner_id, reg_id, binding_id, slot_id, credential_generation, provider, auth_method, billing_source, resource, scopes[], access_token, refresh_token?, id_token?, received_at_ms, expires_at_ms, earliest_refresh_at?`。在密文内重复绑定信息以阻止替换。令牌只由专用类型持有 |
| `Selection` | `endpoint_id, family, model_slug, space_id, purpose, selected_at_revision`，套餐另含 `reg_id, binding_id`。`family` 对应 [RPC 两组合法组合](README.md)。旧选择不得隐式授权其他用途 |
| `Pending` | `op_id:id, kind, phase, expected_config_revision, expected_binding_id?, expected_generation?, candidate_slot_id?, retired_slot_id?`。按操作附带目标注册与受保护的核对信息。仅供崩溃恢复，不能恢复挑战、重发网络请求或重新产生人类确认 |

每用户单 daemon 排他管理索引。每次条件更新串行、跨进程受同一安装锁保护。每注册至多一个续期认领。锁只覆盖读取、写待决、切换和核对，绝不跨浏览器等待或 HTTP 持有。外部 I/O 后重取锁，复核 `op_id`、系统身份、授权上下文、配置修订、注册、旧槽、代次及许可期限。断开可抢先设置禁止使用的状态，旧操作只能丢弃结果。

## 2. 写入、回读和恢复

1. **准备。** 校验当前版本、完整性和恢复路径。新建只允许可确认的空白状态。更新前保存经回读确认的受保护旧版本作为事务恢复依据，限定在受保护存储内部，不写项目副本。任何旧槽都不能凭存在即被使用。
2. **候选。** `stage` 只接受适配器验证后的令牌集和匹配的 `Fence`。写入全新不可执行槽并落盘。`verify_slot` 由独立的受信进程在相同用户边界内重新读取、解密、验证字段和上下文，检查最小本地功能。验证者只回传绑定此次写入的单次证明，不返回令牌。不得通过命令行、环境变量或路径参数传递明文。
3. **生效。** 候选索引须在非生效位置回读验证，保留旧指针直至通过。最终比较并交换使用同卷原子替换和持久化屏障。切换期间禁止访问，重新从权威源回读并验证后才解除封锁、发布配置失效通知或应答。不能证明替换耐久性时维持封锁并进入核对。只回退到能够证明仍有效的受保护状态。已对外发生的轮换和撤销不能靠恢复旧文件撤回。
4. **清理。** 移除孤立候选、旧槽和恢复副本，失败时仍保留拒绝访问的标记并继续清理。前一次提交不能通过下次启动自动重做。换号后老注册只保留再登录所需映射及限制信息，旧令牌不再可用。候选在远端产生但未完成本机提交时，只有能证明与原活动会话隔离才可尽力撤销该候选，否则销毁本机材料并提示用户检查远端授权。

| 操作与持久断点 | 成功条件 | 中断或冲突 |
|---|---|---|
| `create_intent → verify_root → activate` | 唯一初始化键，独立回读首会话、库格式和文件身份 | 原意图核对或隔离。禁止误领旧库。详见[候选库事务](storage.md) |
| `bind` 前已暂存，仅有候选 | 尚无对外可用授权 | 清除候选和已失效流程，原有效绑定不变。已消耗的授权码不再用 |
| `bind` 或 `select` 已提交，回执丢失 | 当前指针、修订和槽相符，挑战已消费 | 按已提交状态返回快照，不补开浏览器、不补选模型。指针歧义则隔离 |
| `claim_refresh` | 在交给网络前持久写 `refresh / claimed`，冻结旧槽普通使用，生成同号 `RefreshLease` 和 `RefreshReceipt`，使旧目录失效 | 明确证明未交付网络才允许 `NotSent` 原修订解锁。崩溃即便只见认领也按不明处理 |
| `rotate` 前，包括收到替换令牌、写候选但指针未提交 | `VerifiedGrant` 与原注册相同，候选和回执均有效 | 请求可能已送达则 `Indeterminate`，确证不可续期则 `Terminal`。两者均停止使用该槽，清空套餐选择，进入 `reauth_required`，配置加一。重复处理同一回执无效 |
| `rotate` 已提交 | 新槽、代次加一和解除认领同次写入。仅权限缩减等有效变化再推进配置 | 只读回新槽。不能读回时封锁并要求重登，绝不试用旧刷新令牌 |
| `disable` | 确认后原子移除活动指针、套餐选择和旧待决，写 `disable / fenced` 与清理目标。生成 `DisableReceipt` 和至多一份 `RevocationLease` | 本机写失败保持进程内封锁并报错，不给成功回执。若已经持久封锁，重启只继续清理，不恢复旧槽或重发撤销 |
| `finish_disable` | 在本机密钥材料已清理且禁用状态核实后返回回执，远端结论单独提供 | 无最新有效刷新令牌、并发续期结果不明、超时、异常体或本机结束时未核实时，远端均为未确认。清理失败保留封锁并返回 `ERR_PLAN_VAULT`，原生界面注明清理待完成 |

同一注册的重新登录不得洗掉既有限制。不同注册有独立额度分区，但不能借切换重置任务预算。用户已失去发行准入时允许本机禁用，撤销端点不获准则直接结束本机清理。禁用期间没有新目录读取、续期或推理许可。

## 3. 可观察信息

每次操作只记录本机随机操作号、操作类别、修订、单调耗时、结果类别与是否需核对。错误、日志、审计、崩溃包、遥测、剪贴板和导出不含 URL 查询、令牌、Authorization、注册原值、槽位置、账号原文、工作线正文或模型响应。仅允许用户主动打开官方用量管理入口。授权及目录的脱敏证明与推理证据分别保存。真实 Windows 访问控制、故障恢复和清理验证见[复验清单](verification.md)。
