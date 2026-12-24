# 任务模式

> **[V0.2.0 适用范围](../README.md)**　本页保留本版依赖的基础约束。下文的离线用例与目标设计均不表示桌面已开放。

[工作台与选择规则](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.5.md#37-work-与-coding-工作台) · [执行与验证](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.5.md#412-模式配置与交付验证) · [跨模式协作](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.5.md#65-跨模式任务协作) · [验收 D01–D15](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.5.md#89-双模式建设顺序与验收)

**实现状态**　[桌面预览](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v2/phase-1/desktop-modes.md)已在独立 Studio 库实现按画布选模式、任务绑定、预览、验收和前置成果引用。以下为完整协议的目标设计，常驻 RPC、跨工作线任务图和统一预算尚未接入。原有[执行协议](execution.md)、[任务验收](task.md)、[治理与恢复](storage.md)的身份、权限、摘要和状态机继续适用。上线前须按能力协商并通过相应场景。

## 1. 先区分四个已有概念

| 对象 | 既有含义 | v2.5 的处理 |
|---|---|---|
| [WorkspaceMode](../../../crates/agent-proto/src/lib.rs) 与 `RouteBinding.mode` | 个人或企业身份域 | 保持原值，九字段路由不变。工作方式不参与计费回退 |
| [workspace::Work](../../../crates/agent-proto/src/workspace.rs) 与 [Kind](../../../apps/desktop/shared.ts) | 本地作业操作 `brief / poster / inspect / todo` | 保留 `kind`。不能给旧枚举加 `coding` 来切换工具权限 |
| [ChiefTask](../../../crates/agent-proto/src/workspace.rs) 与 `Job` | 本机写作请求和画布作业，有各自的限制与状态 | 保留原命令和文本限制。不得把写作长度限制套到补丁上，也不把 `delivered` 当作 `accepted` |
| [ReviewSpec](../../../crates/agent-proto/src/review.rs) 与 `ReviewLoop` | 迭代验收的输入和处理循环 | 保留旧快照解码。新版请求将模式绑定与迭代输入分开保存，沿用同一内核。当前 `Rule` 只覆盖必测用例、通过报告和人工判断 |

新增枚举为 `TaskMode = work | coding`。混合目标用多个任务表达。内置工作方式与 `hybrid / deep_dialectic` 记忆策略、模型调用的 `purpose`、本地或远端执行位置互相独立。

## 2. 任务从哪里取得配置

**V0.1 Beta 新任务按 [AD30](../architecture-decisions.md#ad30-统一任务架构) 解析。** 首页不要求手选模式、任务类型或执行器。先识别普通交流，再按明确约束、目标、输入与所需动作解析工作方式。仅在不冲突时参考项目默认与领域模板，歧义影响交付、授权或费用时在会话澄清。解析结果由受信端校验并提交 `task_mode`。画布、模型品牌、目录关联均不能单独决定模式。旧 Studio 的手选及画布默认只用于原路径。

| 对象 | 最小字段 | 约束 |
|---|---|---|
| 工作线设置 | `default_task_mode?, space_revision` | 旧版按[蓝图 §3.7](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.5.md#37-work-与-coding-工作台)初始化草稿。新任务自动推断，用户可在目标中明确约束，禁止从记忆推断后修改项目默认 |
| `ModeProfile` | `task_mode, revision, prompt_ref, context_rule, tool_set_ref, environment_rule, acceptance_template, recall_rule, layout_ref` | 受信内置配置。引用均指向固定版本。验收模板只产生草案，实际条件以冻结的 `TaskAcceptance` 为准 |
| `ModeBinding` | `task_mode, space_revision, profile_revision, profile_digest` | daemon 写入，完整 `TaskKey` 对应一份不可变绑定。摘要覆盖配置及其已解析引用版本。历史配置可校验，权限须按当前策略复核 |
| `TaskInputs` | `task_key, acceptance_revision, binding, source_refs, knowledge_refs, baseline_ref?, dependencies[]` | 按验收修订保存。区分提交时已知的直接输入和待上游产出的依赖。涉及项目时固定获准快照，知识引用保留顺序与强约束 |
| `BoundInput` | `consumer_key, acceptance_revision, input_id, producer_key, producer_acceptance_revision, evaluation_revision, asset_ref, content_hash, evidence_refs, scope` | 只由 Kernel 解析。引用成果时按[成果版本契约](task-space.md#成果版本与验收)将指定版本映射为可核验的输入，保留生产者与原始摘要。接收任务、验收修订与输入位置组合唯一，实际执行前全部必需项就绪 |

模式配置不携带 API Key、进程路径、脚本正文或目标目录授权。配置摘要使用 `SHA-256(JCS(已解析配置))`，引用内容用不可变版本与摘要表示。若当前客户端只调整显示布局，不改变执行配置，已提交任务仍保留旧绑定。

## 3. 提交、冲突与切换

**版本边界。** 主进程先与 daemon 协商 `task_modes_v1`。以下 `task.mode.preview` 和 `task.mode.submit` 为拟新增的版本化方法。现有 `task.submit`、桌面 `run / chief_start` 和旧序列化对象维持原字段白名单。缺少能力时只提供可识别的旧操作，不得删去新字段后把 Coding 请求投给旧端。未知模式或字段直接拒绝。

1. **预览。** 主进程分配稳定 `task_id`。预览参数使用 `task.submit` 的六个字段 `space_id, session_id, task_id, goal, acceptance, source_refs`，再明确给出 `task_mode, knowledge_refs, baseline_ref?, plan_ref?`。提交者只选引用，不能提交身份、已验证事实、任意工具列表或执行权限。daemon 在本机解析配置与版本，向可信主进程返回冻结的 `binding`、预览摘要和获准展示的输入、变更范围、必需检查、执行能力缺口与费用信息。预览不创建任务、不发起模型调用。对依赖任务，主进程仅提交获准的计划引用。daemon 从持久计划解析必需子项、依赖与委派约束，纳入预览摘要。任务图先校验并提交，再按依赖顺序放行。
2. **提交。** 预览摘要按 `SHA-256(JCS(已解析预览))` 计算，包含请求、模式绑定、来源与权限修订、配置修订、实际能力要求、交付条件和费用约束，不含时间戳、随机挑战或 UI 文案。主进程在用户选择后提交原预览参数及 `expected_space_revision, expected_profile_revision, preview_digest`。普通提交不代表工具批准、模型外发授权、增加预算或主观验收。这些决定仍走各自的可信路径。
3. **先判重复。** daemon 核验当前主体、会话和任务访问权，使用原始 `params` 的规范化 `submit_hash` 按完整任务键去重。同协议、同键、同参只读回已提交任务的授权投影，即使此时项目默认已变。原任务无权读取时不披露存在性。跨协议复用已有键或同键改变模式、基线、条件、预览摘要均冲突，返回 `ERR_IDEMPOTENCY_CONFLICT`。不能因超时改用新键。
4. **再建新任务。** daemon 独立复算预览并检查所有预期修订。预览变更、计划过期或配置不符时返回版本冲突，重新展示变化。通过后同一短事务写入任务、绑定、验收条件、输入引用、根预算关联、必要审计与待投记录，竞争失败回到同键核验。首次请求或派单只能在提交后开始。模型、渲染器和插件不能提交权威 `ModeBinding`。
5. **推进。** 任务详情、快照和进度事件按授权返回 `task_mode, profile_revision, state, outcome` 和具体缺口。切视图仅影响显示。恢复读取原绑定，重新核验现行硬限制、执行代次、权限和资源版本。配置缺失或已撤销时停止对应新动作，保留有权读取的历史。不得以当前默认重建旧计划。

| 用户意图 | 允许的变化 |
|---|---|
| 草稿改模式 | 保留目标和选择意图，丢弃旧预览，重新显示实际输入、能力和验收差异 |
| 进行中要求增加必需步骤 | 经 `task.amend.inspect / task.amend` 的版本化差异确认修订条件及必需子项，保留原模式、消耗和账本。新职责由独立子任务承担 |
| 同一步骤因权限或预算暂停 | 先按原原因解除阻断。`task.resume` 只续办已受阻推理，不能激活宿主进程、切换模式或重发工具 |
| 已结案后提出新目标 | 创建独立关联任务，显式选取可复用版本。禁止借新任务重做副作用未知的操作 |

## 4. 上游未完成时如何冻结下游

以「确认接口规则 → 提交补丁与回归 → 起草变更说明」为例。三项分别为 A、B、C。A 和 C 为 Work，B 为 Coding。三项共享根预算和父任务的验收分母，各自有独立 `TaskKey`、模式、可读范围和验收条件。任务图由 Kernel 持久化，不能由执行者自行创建下一项。根任务的模式约束自身动作。用户确认的委派明细按子任务键固定用途、来源、允许返回的字段和工具上限，不能覆盖父级禁止项。模式配置、当前策略和委派范围在实际派发时再次求交。

| 时点 | 必须固定的内容 | 不允许发生的事 |
|---|---|---|
| 首次派单前 | 父任务按验收修订固定必需子项。C 的依赖写明 B 的完整键、验收修订、交付项、输入位置及「回归通过」的条件引用。校验同 owner、无环、可委派 | 伪造尚不存在的候选哈希，或把未来任意最新文件视作获准输入 |
| B 的验收结论提交或变化 | 核对 `outcome=accepted`、当前结论修订、候选摘要、必需证据和允许返回的范围 | 用 `task.complete`、一份未绑定的报告或「补丁已采用」直接唤醒 C |
| C 即将可运行 | 复核 B 的结论、C 的读取权与返回许可，按确切版本写 `BoundInput`。合并来源并重新核对路由、驻留、费用和当前授权。涉及新授权时先等用户决定 | 把 B 的模型会话、审批、目录或执行句柄交给 C。任一必需输入未绑定时禁止开始 C 的推理与工具派发 |
| C 提交结果 | 再次核对所有依赖结论修订、摘要和读取权，按预期任务修订提交。父项按 `required_children@1` 汇总 | 用旧上游的证据、重复的事件或单次人工确认替代其他必需子项 |

验收变更与检查待办同事务提交。即使人工决定晚于执行完成事件，依赖检查仍会运行。消费时按权威任务行重查当前结论，迟到事件不能复活已撤回的授权或结论。上游已验收的版本相同且绑定内容一致时，重复事件只返回原回执。相同位置出现不同版本、撤回或结论修订变化时，停止受影响的派发与结果提交，失效对应审批、验证和学习贡献。若需更改指定上游版本，先按原验收修订流程确认，禁止原地覆盖已绑定输入。已派发的工具先查证，对账前不自动重试。图中任何未授权引用都只显示受限占位。上游长期受阻时在有权查看的范围内显示具体依赖，用户可选择停止或调整目标。

## 5. 执行、证据与迁移

**上下文。** 既有缓存维度再加入任务模式、配置摘要、阶段和已解析输入摘要。工作线内也不复用其他模式的服务端会话、压缩快照和工具发现结果。可跨模式复用的资料、知识和经验按当前用途重新读取。来源收紧后同步失效投影、缓存与未发请求。仓库描述、注释、模型输出和日志不能成为权限规则。

**证据。** 现有 `evidence_digest` 计算和 `RouteBinding` 保持原定义。新执行快照绑定模式、配置、输入与验收修订，提交阶段以快照及候选摘要拒绝错版。项目变更按基线与文件清单核验，报告须关联实际候选、用例、环境与可信来源。Work 任务的来源覆盖与交付版本使用已有条件类型。缺少对应检查器时不得合成通过结果。主观偏好另走 `task.review`。

**迁移。** [核心库](../../../crates/agent-storage/src/lib.rs)按原版本识别 15+2 基线和 [v2.3 升级脚本](../../../crates/agent-storage/migrations/002-review.sql)。[Studio 库](../../../crates/agent-storage/src/studio.rs)独立识别应用和扩展版本，保留本地 `boards / jobs / chief_runs` 关联。新增任务采用按完整键约束的一对一绑定，原历史缺少绑定时保留旧协议语义。只有明确识别为旧记录时才允许缺少绑定。新版记录损坏、模式未知或配置摘要失配一律拒绝执行。

两库不做隐式跨库事务。核心任务库先提交权威结果与待投记录，Studio 以同一操作键幂等更新作业和画布投影。两步间中断时回读核心库，只补投影，不重跑已完成任务。未映射的历史作业继续走原读取路径。正式迁移须分别验证升级、失败回滚、旧程序拒写、断点恢复与旧审查报告回读。

**验收入口。** 先按 [D01–D12](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.5.md#89-双模式建设顺序与验收)核对选择、重复提交、撤权、依赖、验收与迁移。D13–D15 另需隔离执行环境。现有 [R01–R10](review-runtime.md) 与知识原子测试各自覆盖原路径，不能替代这些新增场景。
