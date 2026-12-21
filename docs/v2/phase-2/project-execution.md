# v2.8 工程执行契约草案

[蓝图](../../archive/v2/architecture-v2.8.md) · [安全评审](security-review.md) · [验收矩阵](acceptance.md)

本文定义拟实现的消息、数据和事务语义。没有修改运行中的协议、Rust 类型或 SQLite DDL。未特别说明的授权、状态及幂等规则继承 [执行协议](../phase-1/execution.md)、[持久化契约](../phase-1/storage.md)、[模式绑定](../phase-1/task-modes.md)和[插件绑定](../phase-1/plugins.md)。

## 1. 调用面与版本

按工作区协商 `project_execution_v1`，核心还要确认真实身份、`task_modes_v1`、可信插件绑定、持久审批与恢复均可用。能力目录分别公布 `project_snapshot_v1`、`docker_project_v1`、`project_evidence_v1`、`project_writeback_v1` 及受信配置 ID。写回默认不公布。无法满足必需版本时返回受阻原因。旧 `project_start` 继续只接受选区和可选函数用例，新工程意图不可删字段转交旧接口。启用插件、授予读取和派发执行是三次不同决定。

| 逻辑操作 | 请求 | 结果与约束 |
|---|---|---|
| `project.capabilities` | 当前任务引用或当前空间、模式 | 仅返回可见能力、配置版本、缺口代码。未经授权不探测引擎、不列本机项目或镜像 |
| `project.inspect` | 主进程确认的配置引用和一次性本机检测授权 | 仅做无项目输入的实例、工具链、监督与资源预检，返回受信能力证明、绑定代次及期限。不得安装或启动引擎 |
| `project.capture` | 主进程交付原生只读授权句柄、范围规则、容量及操作键 | 返回 `snapshot_ref`、清单摘要、排除计数、缺口和过期时间。渲染器只持不透明引用 |
| `project.preview` | `task_key, revision, acceptance_revision, snapshot_ref, candidate_ref, profile_ref, suite_ref, scope_request` | daemon 重建差异，返回 `plan_ref, plan_digest, diff_ref, coverage, cost_ceiling, effects, blockers, expires_at_ms`。没有候选只能估算，不能签发运行确认 |
| `project.submit` | `plan_ref, plan_digest, expected_task_revision, operation_key` | 再验全部绑定，返回工程轮次、`project.authorize` 引用及待批项。重试先查原操作键。不能传命令或批准结果 |
| `approval.inspect / approval.decide` | 原执行协议的主进程专用接口 | 可信窗口展示 daemon 解析的冻结详情。单次挑战与具体动作绑定，原生批准后仍须事务内消费 |
| `project.progress` | `task_key, known_revision` | 返回授权增量、失效引用或快照缺口。进度消息不能触发动作 |
| `project.cancel` | `task_key, expected_revision, operation_key` | 先设置取消栅栏，返回停止中和未核对项。清理与结算完成后才确认终态 |
| `project.reconcile` | 当前有权主体、原 `execution_id`、期望修订 | 只调可信核对器，返回事实或未决原因。禁止上传“成功”或自选容器、路径、日志以消除阻塞 |
| `project.write.preview` | 已验收版本或其余条件均通过的 `ready_to_write` 引用、补丁引用、原生重新选择的目标授权 | 返回只读漂移报告、能力证明和写回计划。缺少条件提交能力时只给导出选项 |
| `project.restore.preview` | 原写回 `execution_id`、已写版本、恢复库引用、新目标授权 | 核对原回执和当前版本，返回反向差异、恢复计划和阻断项。结果未决时只可核对 |
| `project.write.submit / project.restore.submit` | 各自新预览的摘要、期望修订和操作键 | 分别建立写回或补偿账本，必须重新审批。恢复不能借用原写回批准 |

渲染器只能表达意图、查看授权投影或请求打开可信视图。高权限操作不存在 `exec`、`shell`、`docker_args`、URL、环境变量、宿主路径、任意进程名、控制管道、SQL、任意补丁应用或“标记已通过”字段。原生选择器的绝对路径仅在可信侧用于建立首个句柄，后续以经验证的句柄和不透明版本引用操作。所有接口拒绝未知字段、重复键、越界整数或跨 owner 引用。

**Rust 边界。** 下列为逻辑签名。`SandboxPort` 在 `agent-sandbox` 定义可选子接口，执行器只接受进程内由受信编排路径签发、不可经 Serde 构造的认领凭据。`agent-daemon` 注入实现。`agent-kernel` 不依赖 Docker 客户端，`agent-storage` 不持引擎句柄。

```text
inspect(profile_ref, local_binding)             -> CapabilityProof | Blocker
capture(read_grant, selection, limits)          -> SnapshotRef + CaptureReport
prepare(claim, frozen_action)                   -> LeaseRef + EffectiveSpec
dispatch(claim, lease_ref, input_refs)           -> ObservationRef
stop(owned_lease, fence)                        -> StopEvidence
reconcile(original_claim_ref, trusted_binding)   -> KnownFacts | Unknown
release(owned_lease, cleanup_claim)             -> CleanupReceipt
compare_and_replace(write_claim, guarded_target) -> FileReceipt | Unknown
```

`prepare` 若创建资源，必须在对应动作 `dispatched` 提交后开始。每次会改变引擎或文件状态的微步骤在动作内有独立意图和回执。`stop / release` 受仅能收紧权限的清理许可约束，不能派发新任务。未注册子能力时返回不可用。

## 2. 冻结对象与摘要

传输使用 UTF-8 JSON，键名 snake_case，UTC 毫秒用于持久时间，执行超时另用单调时钟。以下对象引用均限定同一授权域。`TaskKey` 是 `owner_id, space_id, task_id`。时间、修订和计数要求非负安全整数。版本从 1 开始。会话、实例、租约和尝试标识不可预测、不可复用。

| 对象 | 必需内容 |
|---|---|
| `CapabilityProof` | `device_binding_ref, vm_instance_ref, supervisor_key_ref, engine_ref, engine_epoch, platform_manifest_digest, measured_policy_digest, limits, nonce, expires_at_ms, signature`。受信本机通道先证明对端实例，监督器再对去除签名的证明摘要签名。随机挑战只验一次，禁止以历史材料代替当前检测 |
| `ProjectBinding` | `task_key, root_task_key, session_id, active_identity, actor_id, task_revision, acceptance_revision, mode_binding_digest, scope, source_refs, policy_revision, grant_revision, execution_epoch, knowledge_snapshot_ref`。无知识时明确为空。模型产生的计划另关联原模型尝试和路由 |
| `ProjectSnapshot` | `root_ref, capture_generation, selection_digest, inventory_digest, entries[], members_digest, exclusions[], gaps[], tree_digest, captured_at_ms`。本地受限存储另存根、目录与对象身份 |
| `Candidate` | `round, snapshot_ref, transform_version, ordered_edits, read_set_digest, write_set_digest, tree_digest, patch_digest, artifact_ref`。这里指工程候选，不能替代旧审查循环的 `Candidate` |
| `ExecutionProfile` | `profile_id, revision, plugin_install_ref, engine_ref, engine_epoch, device_binding_ref, vm_instance_ref, platform_manifest_digest, platform, image_manifest_digest, image_id, launcher_digest, toolchain_digest, dependency_digest, action_catalog_digest, verifier_digest, isolation_digest, limits` |
| `Suite` | `suite_id, revision, owner_ref, harness_digest, required_cases[], optional_cases[], baseline_policy, visibility, oracle_ref`。每项含唯一 ID、输入引用、预期引用、比较器版本、超时和是否允许向修复模型披露。预期及私有清单不交给客体 |
| `RunPlan` | 上述绑定和引用、`plan_id, protocol, round, allowed_actions[], effect_set, plan_digest, max_rounds, budget_ref, deadlines, expires_at_ms` |
| `Action` | `plan_ref, round, side, stage, unit_id, attempt_no, execution_id, input_digest, prerequisite_receipts[], reservation_ref, lease_generation`。`side` 可为 `baseline / candidate / control` |
| `Receipt` | 原动作键、`request_hash, intent_digest, dispatch_digest, input_digest, effective_spec_digest, actual_tree_digest, artifact_digest, observations_ref, exit_kind, resource_usage, started_at_ms, ended_at_ms, cleanup_state, issuer_ref, receipt_digest`。阶段不产生工件时显式标明 |
| `WritePlan` | `plan_id, project_binding_digest, accepted_or_ready_ref, evidence_digest, root_identity_ref, read_set_digest, members_digest, target_versions[], post_images[], patch_digest, backend_proof, recovery_policy, expires_at_ms` |
| `RestorePlan` | `plan_id, project_binding_digest, original_execution_id, original_receipt_digest, written_versions[], recovery_ref, originals_digest, reverse_patch_digest, root_identity_ref, read_set_digest, members_digest, backend_proof, expires_at_ms` |

**可重算规则。** 原 `request_hash` 仍为 `SHA-256(JCS({tool_name,tool_version,arguments,target_refs}))`，`target_refs` 按既有契约规范排序。下列新摘要使用 `H(tag,x) = SHA-256(UTF8("agent/project/v1/" + tag) || 0x00 || UTF8(JCS(x)))`，输出 64 位小写十六进制。文件、补丁和工件本体直接对原始字节取 SHA-256。摘要不自包含，引用依赖按下列顺序生成。路径按原样 UTF-8 字节序，集合去重后排序，测试 ID 唯一，保序数组不重排。

```text
tree       = H("tree", [{path, kind, byte_length, raw_sha256, executable} ...])
baseline   = H("baseline", {root_ref, capture_generation, selection_digest,
              inventory_digest, members_digest, role_map, tree, exclusions, gaps})
candidate  = H("candidate", {baseline, transform_version, ordered_edits,
              read_set_digest, write_set_digest, tree, patch_digest})
project_binding_digest = H("project-binding", ProjectBinding)
profile_digest = H("profile", ExecutionProfile)
suite_digest   = H("suite", Suite)
plan       = H("plan", {plan_id, protocol, round, project_binding_digest, candidate,
              profile_digest, suite_digest, allowed_actions, effect_set,
              max_rounds, budget_ref, deadlines, expires_at_ms})
write_plan = H("write", WritePlan)
restore_plan = H("restore", RestorePlan)
action_key = H("action", {task_key, acceptance_revision, plan, round, side,
              stage, unit_id, attempt_no})
intent_digest = H("intent", {action_key, execution_id, request_hash, execution_epoch,
              lease_generation, input_digest, prerequisite_receipts, challenge_nonce})
dispatch_digest = H("dispatch", {intent_digest, effective_spec_digest, resource_identity})
```

`plan` 中的绑定使用预览时的冻结版本。`task_revision` 为该时点的修订。计划只引用不可变的安装证明、依赖包闭包和工具声明，不含逐动作生成的插件调用凭据或未来构建结果。所有内容引用均绑定版本及字节摘要，不能按名称解析最新值。`allowed_actions` 冻结有向无环的步骤、次数和输入来源。下游实际输入摘要由上游已核验的产物确定。写回或补偿动作以各自的计划摘要代入 `action_key` 中的 `plan`，使用独立阶段。

每个插件动作按[插件执行绑定](../phase-1/plugins.md#4-执行绑定与资源控制)以已确定的实际输入生成 `PluginBinding`。将其摘要和执行器版本放入请求参数，再求 `request_hash`，禁止引用后续租约和回执。配置只冻结稳定实例、策略和版本，单次检测的随机挑战不参与跨轮环境比较。T3 固定 `intent_digest`，T4 验证实际资源、环境和启动参数后才固定 `dispatch_digest` 并放行输入。无需客体时以受信本地实现及其版本代替资源身份。未通过预检的动作只记失败事实，禁止捏造派发证明。回执摘要为 `H("receipt", Receipt 去除 receipt_digest 及认证标签)`。采集端在摘要外认证，判定端重新计算整条链。

任务后续由本计划推进的合法修订用单调 CAS 链追踪，不能因轮次推进重算原键，也不能忽略外部修订。请求 `arguments` 持有计划摘要、动作键和固定输入引用，不包含尚未生成的派发摘要。`operation_key` 用于客户端重试，在同 owner 和操作类型下唯一，建计划前先查。同键异参冲突，换键不得绕过同一业务动作或未决目标。`attempt_no` 只能由 Kernel 在前一尝试已确定结算、允许重试且有新授权时递增。换模型、刷新界面和重连不增加次数。

**证据链。** `challenge_nonce` 由监督器为单次派发生成，与审批挑战不同。它和报告验证密钥均不进客体。凭受保护通道的本地采集身份核对回执，跨受信进程时使用一次性通道及消息认证，绑定序号与载荷哈希。外部插件没有签发权。持久化只保留受信发行者、验证记录、不可变报告摘要与引用，不保存密钥。回显公开哈希不能证明运行。工程证据作为新版本的 `ExecutionEvidence` 材料进入原 `evidence_digest` 计算，保持旧 `digest(candidate)`、验收挑战和历史序列化不变。

## 3. 目录与候选

**采集策略。** 拒绝盘符根、UNC、映射网络盘、设备命名空间、重解析点、符号链接、硬链接数不为一的文件、非普通文件、备用数据流、保留设备名、绝对/上跳/空段、尾点尾空格、控制或双向字符。校验原生路径与客体路径的大小写、规范化及短名别名冲突，碰撞即拒绝，禁止悄悄改名。跳过真实 `.git`、凭据、私钥、`.env*`、`.npmrc`、本地依赖与生成目录，记录排除类别。拒绝依赖被排除对象的配置。允许经过类型和内容检查的点文件须逐个登记。秘密扫描只作补充。

1. 可信代理固定根句柄及卷身份，按目录句柄逐段解析，禁止跟随任意重解析点。以句柄读取字节、类型、卷与文件 ID、链接数、长度、修改标识和必要安全元数据。路径字符串只用于展示或相对定位。Windows 的重解析点、硬链接和共享访问须各自处理，见 [Reparse points](https://learn.microsoft.com/en-us/windows/win32/fileio/reparse-points)、[Hard links and junctions](https://learn.microsoft.com/en-us/windows/win32/fileio/hard-links-and-junctions) 与 [CreateFileW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew)。
2. 在读取前冻结清单分母，读取后复验身份、内容和成员。稳定枚举不等于文件系统事务快照。若要求同一时点一致性，必须有可信快照或排他机制。对运行只承诺清单所列的不可变字节，对写回另行验证现场状态。
3. 每项角色固定为可编辑源码、只读源码、依赖描述、构建输入、受保护测试或数据夹具。首批仅允许修改现有普通 UTF-8 源码，禁止文件创建、重命名、删除、模式变化与修改受保护输入。没有权限、文件占用、超限、未知模块或必需项缺失时明确列出缺口，停止工程验证。
4. 按原始字节和固定目标重建候选，验证范围外逐字节一致。差异只从受信侧的两份冻结清单计算。Git 兼容补丁禁止绝对路径、路径歧义、二进制变换、模糊匹配、三方合并和忽略空白。受信重放的树摘要必须与候选一致。展示时转义控制符，另外列出纯换行、编码和未跟踪文件变化。

## 4. 动作与隔离单元

| 顺序 | 动作 | 输入与结果 |
|---|---|---|
| 1 | `dependency.prepare` | 只读锁、清理过的依赖声明和核准的离线包。得到平台与内容绑定的依赖树、安装清单。独立拒绝归档穿越、设备、重复项、嵌套炸弹与链接。首批禁用包管理器创建 bin 链接，工具用固定绝对路径 |
| 2 | `project.build` | 原版或候选完整树、只读依赖、固定编译参数。受信工具列举编译单元、产物及错误。禁用项目自定义编译器、配置继承到根外和插件。实际单元须覆盖冻结分母 |
| 3 | `project.case` | 新隔离单元装载同一构建产物和只读依赖，只给出本例输入。一个尝试只收一个符合 Schema 的观察值。驱动独立比较，额外帧、超长、错误退出或未完整收尾均无成功证据 |
| 4 | `project.diagnostic` | 后续可选的注册仓库测试动作。明确标出可能执行任意项目代码，输出仅供诊断。首批不开放 |
| 5 | `project.diff` | 在受信侧对基线和候选重建与复核。仅产生不可变差异和范围证明，不消费写回许可 |
| 6 | `project.write / project.restore` | 分能力、分目标、分审批的文件操作。首批不开放 |

预览差异由只读快照直接计算。`project.diff` 是执行完成后的独立复算，须与预览和实际运行树同时相符。`dependency.prepare` 产出的已核验依赖树在同一轮两侧只读共用，清单和树摘要同时进入构建与测试输入。基线与候选分别运行构建和全部用例。每轮重新装载，允许重用相同且经过复验的不可变包输入，不复用成功回执、工作目录或可写层。用例顺序固定，首批串行。跳过未执行的后缀须标明原因。受信配置将动作映射为确定的可执行文件和参数数组。该映射与镜像共同冻结，拒绝插值、项目提交的启动参数和命令解释器。无权限的 PTC 调用不能借注册动作取得容器控制权。

**启动顺序。** 先验证平台、固定本机对端、专用引擎策略与镜像身份。禁止隐式拉取。创建不含业务数据的容器，按引擎返回的不可变 ID 核对配置，再启动受信装载器。必须细查所有挂载、环境、入口、健康检查、自动卷、网络、命名空间、端口、日志、设备、安全配置、资源和重启策略。拒绝未声明覆盖、被注入代理、未受信的 `VOLUME` 和逃离配额的临时目录。受信侧将目录装载到隔离域内的一次性只读输入介质，关闭写入并回读树摘要。执行客体只读装载该版本，单独验证实际挂载和限制后才开始项目代码。禁止把控制通道、预期值或签发材料置于项目进程可见的文件、参数或环境中。

**可强制性。** 采用专用非特权 UID、空 capability、禁止新增权限、受审系统调用策略、私有 PID/IPC/网络命名空间与无设备直通。执行器必须能在宿主应用崩溃后兑现绝对租期，例如由受管 VM 侧独立的限时监督器强制停止任务及其子进程。由客体自行计时或只杀本机 CLI 不满足要求。无法证明租期、限额或实际配置时，仅可做无项目数据的能力检查，禁止装载源码和运行仓库代码。参见 [Docker 资源约束](https://docs.docker.com/engine/containers/resource_constraints/)、[seccomp](https://docs.docker.com/engine/security/seccomp/)、[拉取策略](https://docs.docker.com/reference/cli/docker/container/run/#set-the-pull-policy---pull)、[日志驱动](https://docs.docker.com/engine/logging/configure/)。

### 4.1 资源与隐私预算

下表是首个小型 TypeScript 工程的**设计上限**。实际取发行配置、企业策略、用户批准、剩余根预算和引擎可强制上限的最小值。放大任一项需重新预览。

| 范围 | 初值 | 超限处理 |
|---|---|---|
| 输入 | 10,000 个条目、深度 24、单文件 4 MiB、合计 128 MiB | 停止采集，报告缺口，不以部分输入继续 |
| 依赖及临时存储 | 压缩包总计 256 MiB、解包 512 MiB、最多 50,000 项、膨胀 50 倍、每单元写入空间 1 GiB | 按流量和文件数双计，超限即中止，废弃本轮缓存 |
| 计算 | 每根任务并行 1、每引擎并行 1，2 vCPU、2 GiB 内存、128 PID、禁止额外交换、根累计 CPU 时间 2,400 秒、受控读写总量 32 GiB | 达限停止全进程树，核对退出和残留。OOM 不能判测试通过 |
| 时间 | 准备 120 秒、每次构建 180 秒、每例 15 秒、清理 30 秒，根任务总计 1,200 秒 | 等待、复验、返工和清理均计时。先留出清理预算，剩余不足不开工 |
| 验收 | 首批 1–16 个必测、可选项计入同一 16 项上限、最多返工 2 次 | 无必测不接收验证承诺。实际允许轮数受最坏资源预留限制 |
| 输出 | 每流 256 KiB、总诊断 2 MiB、单例响应 64 KiB、工件 64 MiB/2,000 项 | 受信端流式截断并标记。证明数据截断、缺帧或产物超限则无有效回执 |
| 运行留存 | 运行临时区结算后立即清理，失败诊断默认本地 24 小时，恢复材料默认 7 天 | 未决不按普通缓存回收。达到配额先阻断新动作，按组织保留和删除策略对账 |

模型预算沿用原根账本。工程动作增加耗时、CPU 时间、峰值内存、字节与并发租约预留。首次预览对所承诺轮次逐轮预留最坏执行和清理成本。每次派发再检查剩余预算，未获预留的返工不能启动。以上限计算，包含 n 个用例的单轮需要 `120 + 30 + 2 × (180 + 30 + n × (15 + 30))` 秒。4 例为 930 秒，16 例为 2,010 秒，后者在默认期限内拒绝。各维度上限不承诺同时可用。四例两轮的合成实验可选预先审核的紧凑配置，准备 30 秒、构建 45 秒、每例 5 秒、每次清理仍留 30 秒，每轮 490 秒，共 980 秒，余下 220 秒用于预检、确认、返工和收尾。等待超出余额即停止。时限与实际资源须在拟准入平台实测。资源未核实前保留上界和占用。业务额度耗尽也保留只能停止和清理的独立救济通道。

工程原文、清单、补丁、诊断、名称、依赖图、返回值、测试与缓存均继承最严格的来源限制。个人/企业、工作线和用途分区。`local_only` 禁止远程引擎、远程推理、联网取件、外部日志、跨区缓存及包含项目线索的审计上送。默认可同步也须逐目的授权。主对话、进度、崩溃报告、审计、资料空间、返工上下文与学习分别重验。日志按不可信数据转义并删除终端控制序列、路径和凭据。原始私密断言不进入模型。不得向未授权方暴露文件数、摘要、缓存命中和工作线名称。

## 5. 认领、审批与恢复

**动作粒度。** 在一个根任务内按基线、候选、阶段和用例建立编排关系。每个独立动作使用普通根 `tool_journal` 行，`parent_execution_id` 和 `call_ordinal` 为空，`tool_call_id` 非空。不得伪装成 `run_code` 子调用。模型产生的根动作沿用原调用 ID、计划、路由和尝试记录。由 Kernel 为受控验证计划派生的确定性动作使用保留命名空间及持久化步骤号，记录原计划和触发动作，不伪造模型票据。序号由事务内唯一约束分配，重试查旧行。引擎 create、装载、启动、停止、移除各有动作内序号与不可重放的副作用意图。

**审批粒度。** `project.submit` 创建独立根动作 `project.authorize`，它只登记本轮计划许可，无引擎或写入能力。必须由可信主进程经 `approval.inspect / approval.decide` 展示本轮原版、候选、步骤、风险、次数和期限并确认。T3 消费审批，T5 持久发布许可回执，可在一个无外部 I/O 的事务内完成。许可固定 `plan_digest, round, actor_id, session_epoch, execution_epoch, policy_revision, grant_revision, expires_at_ms` 和逐步骤次数上限。没有该回执不能进入执行。每个动作仍单独求值、预留和认领，计划确认不能替代逐项审批。命中 `ask` 的动作必须有自己的审批和挑战，不能批量共用一个 `approval_id`。首版每轮用户确认实际候选，不能预批尚未产生的 B。用户拒绝即终止该计划，不再自动询问。仅用户主动重新发起可生成新计划，原消耗和轮次上限继续累计。自动返工可以生成 B 和差异，未重新授权前不运行 B。可取消未发动作。写回、补偿、联网取件、安装和发布永不包含在测试批准内。

| 事务或步骤 | 条件和写入 | 锁外操作 |
|---|---|---|
| T0 建立计划 | 校验真实身份、任务/验收修订、输入和模式。登记操作键、冻结计划及其步骤图，先建立授权动作。依赖完成 T5 后才能创建下游不可变请求与账本行，禁止回填或篡改已签摘要。相同键同请求读回，异参冲突 | 展示范围、差异、配置和预算 |
| T1 策略 | 显式拒绝置 `denied`。需审批先置 `pending_approval`，再建 `pending` 审批、任务等待状态和待投事件 | 可信主进程按冻结详情取一次性挑战，不能在事务里等人 |
| T2 用户决定 | 复核 actor、连接、owner、会话及配置代次、空间、作用域、执行 ID、请求、目标、策略、安装代次、验收修订和期限。确认只将审批置 `approved` | 重新取得只读句柄与预检证明。拒绝和失效不触发派发 |
| T3 派发 | 在同一核心库短写事务内复核取消标记、权限、依赖、当前修订和目标保留，对运行步骤再核对本轮许可及所有代次，以唯一步骤键扣减剩余次数，预留根预算，按需先 `approved → consumed` 再将动作 `pending_approval → dispatched`。仅有本轮许可且策略直允的运行步骤可走 `planned → dispatched`。授权、写回和补偿动作必经审批。建立首次意图和租约 | 仅提交成功者重新验证 I/O 资格后调用受信适配器 |
| T4 观察 | 短事务按执行 ID、实例代次、租约、阶段和序号追加意图或回执。写入不可变证据引用前先验证其可读性及摘要 | 每一步先有已提交意图再调用。容器 ID 与回执落地前禁止发源码或下一步 |
| T5 结算 | 同事务核对证据、结算预算和清理证明、更新动作终态或 `needs_review`、任务修订、审计和事件。发布条件按 §7 单独判断 | 已提交结果只补投，不重做工具。迟到结果仅用于原任务对账 |

沿用[原生确认绑定](../phase-1/execution.md#42-ipc-白名单与-rpc)。挑战有效期为 120 秒与业务剩余时限的较小值，仅驻内存，窗口刷新、重看或切换身份即失效。`challenge_hash` 仍绑定原审批对象。插件和执行器信息进入 `arguments` 摘要。事务内每项条件写恰好命中一行，否则全回滚。等待模型、引擎、网络、用户或文件操作不得占用数据库事务。

**生命周期。** 工程动作的细分进度为 `reserved → creating → identified → loading → running → collecting → cleaning → settled`，按动作裁剪。它是账本的进度明细，不扩展旧 SQL 枚举。每个微步骤以 `(execution_id, generation, ordinal)` 去重。预先持久化随机所有权标识、固定引擎、操作摘要、预期资源和绝对租期。先建空资源并记录引擎签发的 ID，再装载。禁用自动删除直到回执可核对。停止后采集终态、核对退出及资源、按 ID 清理专有资源，再确认不存在。共享只读包由独立引用计数管理。

| 断点 | 核对与动作 |
|---|---|
| 已批准但未认领 | 仅同一有效代次、证明从未派发时允许按原行再求值。重启、切换或配置失效后，旧未消费审批置 `invalidated`、动作置 `denied`。已签发计划许可失效。继续须新动作与新授权，见[生命周期](../phase-1/execution.md#413-切换登出与凭据失效) |
| 已认领，创建结果不明 | 在同一受信引擎按预存所有权标识、实例凭证及完整配置查证。仅名称、标签、路径或查无容器均不足以证明没有执行。无法唯一确定时保留预算并置 `needs_review` |
| 容器可能仍活动 | 先禁止派发新步骤，核对真实 ID 与归属。只允许受限监督器停止所属进程树。客户端退出不代表容器退出。引擎失联等待受信租期或重新核对，不在另一引擎重建 |
| 运行已结束但报告缺失 | 仅从原可信收集器补取同一不可变回执。无法恢复证据且已确认无未决外部效果时，标明结果不可核实。不可重跑填补旧报告 |
| 取消、撤权、身份切换或清理失败 | 取消先提交则不派发。派发先提交则停止后续动作并核销。原授权域仅允许已登记的受限止损和结算，不恢复业务可见性。未确认停止或回收时保留占用、禁止复用，未知转待核对 |
| 文件变更或写后丢回执 | 按 §8 原执行 ID、对象和持久回执核对。只有相同内容仍不能判明因果。禁止以新 ID 或新窗口绕过 |

重启先扫描账本、恢复冲突保留并关闭新派发，再进行只读核对。扫描本身不执行工具。停止与清理须由先前认领的受限监督器或新的受控清理动作完成，按执行 ID 和资源身份处理，禁止全局清理。`needs_review` 只允许带 `review_json` 转入已核实的终态，不能返回 `dispatched`。确需重做时先结清旧动作，再经新计划、新授权和新上限启动，不能重放原许可。

## 6. 状态归属与升级

以每个 owner 的核心工作区库为工程任务唯一权威源，复用 `tasks / tool_journal / approvals / deliverables / audit_logs / event_outbox`。当前 [Studio](../../../crates/agent-storage/src/studio.rs) 与审查库分离，不能假设跨 SQLite 文件的原子提交。实施次序是先在核心库建立合法空间、会话、任务和冻结来源，再开启工程执行能力。缺少绑定就拒绝，不把演示用 `personal` 或画布 ID 当成权威身份。

拟在 [002-review](../../../crates/agent-storage/migrations/002-review.sql) 之后新增版本化迁移。下表只规定逻辑关系，具体 DDL 留待实现。实际迁移版本以实施时的最新核心库为前置，禁止猜测旧库版本。

| 关系 | 最小键、约束与索引 |
|---|---|
| `project_plans` | 主键 `(owner_id, space_id, plan_id)`，外键到完整任务键。唯一 `(owner_id, operation_kind, operation_key)`。存请求、计划摘要、只读对象引用、验收修订、根预算引用及来源修订。冻结后不可改，重新预览生成新计划 |
| `project_steps` | 主键 `(owner_id, space_id, execution_id)`，分别外键到计划和同域账本，事务验证二者 task 一致。唯一 `(owner_id, action_key)` 及计划内 `(round, side, stage, unit_id, attempt_no)`。授权步骤保存有限许可回执，运行步骤引用对应授权行。已认领行永不删除，事务内按授权和步骤统计已用次数。含依赖、预留、引擎绑定、租约、取消栅栏、进度修订、终态回执引用。按 owner、未决状态、deadline 索引 |
| `project_events` | 同域步骤外键，主键为步骤键加 `generation, ordinal, kind`。`kind` 限定为 `intent / receipt`，同序号先意图后回执，只能追加且各最多一份。包含资源身份引用、请求摘要、实际摘要、结果分类、已用量、时间和认证来源。本地恢复用，不向客户端直接开放 |

不可变大对象以 owner 分区、加密、配额和内容校验管理。先持久写入并回读，再在短事务中发布引用。未提交孤儿按租期回收，未决动作、证据保留期内和恢复材料不回收。删除或权限收紧立刻阻断业务读取，依法规和策略决定清除或限制于恢复用途。原始源码、恢复内容与日志不塞入审计或事件正文。

写回还需**设备级冲突保留**。按本机受信代理的密钥对卷、祖先和叶对象身份、父目录与规范名生成不透明冲突键。对同根重叠写集和读写交叉按稳定顺序独占保留，检测跨账户或别名冲突时只返回忙碌。先持久保留再在工作区 T3 引用其代次，只有原账本已核销并证明无在途变更才释放。两个存储间失败宁可留占用。孤儿保留仅经双方核对释放，不靠 TTL 自动放行。无法在全部相关实例间强制唯一保留时禁用写回。此机制只约束 Harness，不能代替对其他编辑器的条件提交。

**投影与降级。** 结论、证据指针、本地审计和待投事件在核心库同事务提交，Studio 按完整任务键、验收修订和事件序号幂等投影。事件缺口重取权威快照，不能从卡片反推许可。升级在非生效副本验证来源、外键、触发器、旧账本幂等、故障回滚和重开。旧任务没有工程绑定时保持原语义。新任务绑定丢失或上版客户端不支持时只读拒绝，不转成旧 `patch`。降级前禁派发、排空或核对所有未决实例，禁止恢复陈旧数据库抹掉外部事实。

## 7. 验证与修复

**控制流。** 模型 `TaskTesting` 票据仅结算建议用例。工程动作不占用该票据，也不能藏在一次同步模型调用里。Kernel 在工程尝试明细登记 `awaiting_evidence`，释放模型线程。以任务修订、候选摘要、有效期和租约 CAS 消费独立回执后，再驱动同轮 `Reviewing`。停止阶段不接受新业务回执。缺少支持此分段流程的运行时，不启用工程模式。

```text
RoundEvidenceV1
  task_key / acceptance_revision / plan_digest / round / patch_digest
  baseline_digest / candidate_digest / profile_digest / suite_digest
  dependency_receipt_ref / baseline_run_ref / candidate_run_ref / diff_receipt_ref

RunEvidenceV1
  side / actual_tree_digest / dependency_digest / executable_digest
  build_execution_id / build_receipt_digest / compilation_units_digest
  required_ids / case_receipt_refs / scope / observed_at / issuer_ref
  complete / cleanup_state / evidence_ref

CaseReceiptV1
  execution_id / action_key / dispatch_digest / side / case_id / attempt_no
  build_receipt_digest / executable_digest / input_digest / comparison_revision
  observed_ref / observed_digest / exit_kind / started / finished
  output_complete / resource_usage / collector_ref / receipt_digest
```

1. 验证器核对授权、有效来源、任务和验收修订、模式、插件代次、执行权、实际环境、树摘要、编译清单、工件及用例关联。采集器必须独立于客体签发证据。没有正确发行者、绑定不符、输出截断、重复或未声明的用例均不得进入成功路径。
2. 验收分母取冻结非空 `required_ids`。原版和候选分别绑定各自构建及独立的逐例执行 ID 与回执摘要。同一轮每侧每个 ID 只准一次实际运行，后续重试需新计划和新一轮，禁止挑选最优结果。按冻结 ID 逐一归类，未运行也有一项状态。区分 `passed, failed, error, skipped, missing, unknown`。有效分项之和等于分母。实际启动数单列，不能从返回记录数推断。基线、静态检查、编译和补充用例各自计数。
3. 所有要求的基线观测应完整。预期会变化的原版行为按计划单列。原版缺测、环境不可比则没有对照结论。修改版需要完整、可信且全部必测通过。保留 `tests_passed@1` 和 `required_cases@1`，先由 `project_evidence_v1` 核对来源与完整性后再向旧规则投影，缺项不能靠填默认值通过。
4. 对明确可修正的编译错误或行为回归，只向执行模型投影获准的文件、诊断码、有效位置与公开期望。禁止私有测试输入、控制序列、脚本指令、令牌和无关原文。独立审查在新上下文看真实候选、原始要求和核实过的依据。既有知识与权限在每轮重验。
5. A 失败后从同一原版重建 B。新计划包含新候选与完整动作，新一轮完整复验。必要条件、测试集、依赖或工具版本需要变化时先暂停，在无未决动作后走 `task.amend` 或新任务，保留原消耗与失败。用户只要静态补丁也要明确变更承诺，界面显示“工程验证未完成”。
6. 先核对在途项，按[原验收优先级](../phase-1/task.md#4-outcomeevaluation-归并顺序)合并。受阻、运行中和待核对保持 `pending`。已确认取消为 `cancelled`。终态按明确失败、未知、部分、待主观验收、全部通过依次判断。不得把所有未接受情况归为返工耗尽。通过不能推导已写回。
7. 只有权威 `accepted` 且当前仍有效的具体成果可进入[学习治理](../phase-1/learning.md)。以根任务、验收与评价修订、证据和归因对象去重。撤回、依赖失效和环境不再可信要失效下游新使用及冲销信号，不擦除历史事实。拒权、断线、限额、诊断红绿或单轮模型意见不能直接给记忆与 Skill 加减权重。

## 8. 写回与恢复

**能力契约。** 首版安全出口为展示差异和独占新建导出文件。导出须通过原生另存确认，只能在授权项目外的安全目录独占新建普通 `.patch` 文件。按 §3 复核目录链，禁止系统目录、自动执行位置和链接替换，目标已存在时拒绝。导出沿用单独的工具动作与回执，不能消费写回权限。普通 Windows 项目目录没有已获本设计认证的写回后端。将来只准入能以受信事务或等效互斥机制同时保证下列条件的后端。任一条件缺失返回 `ERR_CONDITIONAL_WRITE_UNAVAILABLE`。不得让用户点“仍然覆盖”绕过。

- 单个既有普通源码文件。写集、只读依赖、目录成员、新旧树、文件身份、权限和安全元数据在提交点仍匹配。覆盖条件须覆盖外部编辑器和命名空间替换。多文件仅在同一事务域能整批提交时支持。逐文件改名不具备该承诺。
- 受支持的本地介质、完整目录链和底层版本令牌可验证。禁止链接、ADS、云占位、网络共享、卷边界跨越、特殊 ACL、系统配置、凭据、钩子、自动执行文件和未识别元数据。写入源码可能触发外部文件监听，应要求用户确认已停止监听，禁止自启构建或重载。
- 仅“哈希相等后按路径替换”不满足原子条件写。Windows [ReplaceFileW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-replacefilew) 有多种中间失败结果和属性合并语义，其写穿标志不受支持。关闭排他句柄后再替换不能证明提交瞬间未变化。没有可证明的后端时保持关闭。

**两阶段流程与故障决策**

| 阶段 | 允许的工作 | 拒绝或恢复 |
|---|---|---|
| 准备 | 从可信文件代理重获目标，复验整个读集与成员，重建获验候选。核对检测方法、磁盘限额、权限及恢复通道。在项目、程序、交付目录外的同安全域保存加密原件、必要元数据与恢复索引，独立回读、哈希校验并在非生效副本验证恢复 | 不能完整恢复、恢复副本不可读、目标变化或权限不足，一律不写。不得遗留备份副本到项目 |
| 审批 | 可信确认展示前后差异、目标身份、读写集、验证摘要、状态、风险与恢复期限。挑战绑定本动作与执行代次。签发独立写回许可 | 人工验收、导出授权、测试通过或曾经写回不能代替此次审批 |
| 提交 | 持久保留冲突范围，T3 认领。在非生效位置回读候选，复验哈希。以同一受信后端的条件提交原语提交并记录不可复用操作号。事务条件包含完整读集令牌、预期原件、目标权限和后端代次 | 条件不符且确证未写时失效旧批准，展示三方差异，重选基线并重验。提交结果无法证明时保留冲突和预算，禁止发第二次写入 |
| 核销 | 独立进程由持久源按受信身份重新打开目标，核对字节、权限、成员及回执，执行与承诺匹配的最小验证。成功后发布状态，不触发服务、网络、Shell、登录、安全配置或发布 | 确定失败且后端仍能安全中止时事务内回滚、回读核实。已对外生效则停止，转恢复流程，不盲目覆盖 |
| 恢复 | 只读核对后端操作记录、权威回执和现场版本。明确已提交且副本匹配则补记。明确未提交则关闭旧动作。确定部分生效则标 `partial` 并列出逐项事实。无法判明因果保持 `needs_review` | 磁盘恰好等于原值或新值均不能单独证明因果。恢复中断不自动重试 |
| 补偿 | 仅在当前仍为同一已写对象及版本时，从已验证恢复库创建新的反向差异与 `project.restore` 审批，以相同条件机制执行并独立回读 | 用户又编辑过、恢复材料丢失或状态未知，禁止覆盖。仅提供经授权的恢复导出和人工核对 |

写回是验收后新增需求时，新建关联任务并重新检查上游有效性。若原承诺包含写回，先冻结通过其他条件的 `ready_to_write` 证据并取得独立许可，再以写回回执参与最终验收。`ready_to_write` 只表示已具备申请写回的条件，验收结论仍为 `pending`。撤回已交付的决定停止后续授权，不自动修改磁盘。

## 9. 错误与可观测性

| 代码 | 处置 |
|---|---|
| `ERR_SANDBOX_UNAVAILABLE / ERR_PROFILE_MISMATCH` | 显示缺少的能力或版本，禁止回退。环境变化使旧许可失效 |
| `ERR_CAPTURE_INCOMPLETE / ERR_SOURCE_DRIFT` | 重新选择范围或版本，列出获准显示的缺口，勿复用旧报告 |
| `ERR_DEPENDENCY_UNAVAILABLE / ERR_LIMIT_EXCEEDED` | 返回缺包类别或限额维度。不得隐式联网、调高配额或算作代码错误 |
| `ERR_POLICY_DENIED / ERR_APPROVAL_STALE / ERR_IDEMPOTENCY_CONFLICT` | 拒绝请求，不派发。保留已有账本 |
| `ERR_EVIDENCE_INVALID / ERR_RESULT_UNAVAILABLE` | 不得标绿。可恢复则受阻，已结算且缺证按未知处理 |
| `ERR_NEEDS_REVIEW / ERR_CLEANUP_PENDING` | 保留占用和目标冲突，显示待核对事实及允许的停止、核查操作 |
| `ERR_CONDITIONAL_WRITE_UNAVAILABLE / ERR_RECOVERY_UNAVAILABLE` | 写回关闭，仅允许查看或另存补丁 |
| `ERR_STORAGE_UNAVAILABLE` | 认领前失败不下发，派发后失败按原意图核对 |

记录分阶段时长、输入及输出字节、预算预留与实际使用、有效用例覆盖、未决动作数、残留数量与最老年龄、重启核销耗时和拒绝原因类别。只在授权域内保留关联标识。外部审计只投递政策允许的最小元数据投影，禁止任务正文、路径、依赖名、命令、报告与原始摘要。受治理策略要求的本地审计不能持久化时拒绝派发。
