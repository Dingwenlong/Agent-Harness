# 插件与轻量运行时

> **[V0.2.0 适用范围](../README.md)**　项目授权、可用目录和静态分发见[扩展目录契约](../extension-directory-contract.md)。小工具执行保持关闭。

[九项决策](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#13-插件架构的九项决策) · [职责边界](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#414-核心与插件的职责) · [运行方式](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#415-能力发现与按需运行) · [P01–P20](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#811-插件建设顺序与验收) · [性能验证](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#812-轻量发行与性能验证)

**V0.1 Beta 桌面范围。** [扩展中心](../../../apps/desktop/web/features/extensions/plugins.tsx)有「插件」「Skill」「迷你应用」三个页签。[静态导入](../../../apps/desktop/web/features/extensions/portable.tsx)只保留说明和素材。外部 Skill 启停只影响当前画布。迷你应用展示内置资料检查与排版海报，可启停、查找和查看能力说明。[项目设置](../../../apps/desktop/web/features/projects/projectRules.tsx)另行管理内置工具，会话提炼的技能按[学习契约](learning.md)审核与发布。导入包不安装外部代码，旧本机模型包已停用。

**分批实现。** [v2.7.0 桌面预览](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/phase-1/plugin-preview.md)已接通内置资料检查、按需工具发现、授权校验、来源记录与进度查询。[v2.7.1 桌面预览](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/phase-1/plugin-preview-271.md)接入第二个静态包、受限 Wasm 计算、启停状态迁移和本机模型包管理。[v2.7.2](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/phase-1/plugin-preview-272.md)支持个人技能库、静态包导入和本机文件夹监听。下文描述完整目标。外部代码安装、独立后台服务和通用 RPC 仍处于设计阶段。沿用[工作模式](task-modes.md)、[任务知识](task-knowledge.md)、[执行](execution.md)与[任务验收](task.md)的现有边界。

## 1. 信任与授权

`plugin_host_v1` 表示宿主支持受控包与能力目录。双方另行协商宿主 API 版本、贡献点、运行方式和资源上限。宿主不认识的必需能力必须明确受阻，不能删去不支持的限制后继续。未安装任何插件时原有基础操作与旧历史仍可使用。

| 对象 | 宿主确认的内容 | 不可由插件指定的权力 |
|---|---|---|
| 安装包 | 发布者身份、包 ID、版本、来源、内容摘要、宿主版本范围和完整依赖 | 核心信任级别、工作区身份、默认全局安装、签发权限 |
| 贡献点 | 宿主登记的种类、能力 ID、接口版本、输入输出 Schema 与副作用类别 | 覆盖同名系统工具、注册通用命令入口、替换 Policy 或 Agent Loop |
| 项目授权 | 工作区、工作线、授权人、发布者、安装代次、包摘要、用途、资源范围、目标与到期时间 | 跨工作区继承、凭据明文、任意文件、全部网络、永久执行 |
| 单次调用 | 任务、验收修订、模式、角色、阶段、租用实例、输入摘要、操作键与根预算预留 | 自行批准、绕过检查、另建无限预算、确认主观验收 |
| 受信实现 | 由宿主维护的受信来源、用途清单、接口测试与明确登记的版本 | 普通包自称官方、自己签发确定性证据、自己放行升级 |

每次求交采用「宿主能力 ∩ 组织与工作区策略 ∩ 项目及任务范围 ∩ 模式与阶段 ∩ 当前授权 ∩ 包声明 ∩ 隔离环境」。显式拒绝优先。能安装不等于能启用，启用不等于获准执行。即使用户批准一次执行，也不得放宽 `local_only`、跨 owner 边界或强制审批。

## 2. 插件包与清单

以下用「资料检查」说明最小包。第一阶段由声明式界面调用已登记、只接收选区元数据的受信变换。清单不能让任意代码在 daemon 中运行。只有当原生变换实际迁出且能独立关闭时，才能把该能力算作已完成迁移。

```text
asset-inspector/
├── plugin.json
├── ui/inspector.json
├── schemas/inspect-input.json
├── schemas/inspect-output.json
├── skills/check-assets/SKILL.md
└── assets/icon.svg
```

```json
{
  "id": "asset-inspector",
  "publisher": "harness",
  "version": "1.0.0",
  "host_api": 1,
  "modes": ["work"],
  "activation": { "type": "on_demand" },
  "runtime": { "type": "declarative" },
  "permissions": ["asset.metadata.selected", "artifact.create"],
  "contributes": {
    "tools": [{
      "id": "inspect",
      "description": "按选中版本统计资料大小与重复内容",
      "input": "schemas/inspect-input.json",
      "output": "schemas/inspect-output.json",
      "handler": "host.asset-summary.v1"
    }],
    "skills": ["skills/check-assets/SKILL.md"],
    "mini_apps": [{ "id": "inspector", "view": "ui/inspector.json" }]
  },
  "state_schema": 1
}
```

- **标识与完整性。** 宿主把已验证的发布者、包 ID 和本地能力 ID 组合为稳定名称。安装时计算包摘要并与受信发行清单或已确认来源比对。摘要覆盖规范化清单和排序后的文件相对路径、长度、内容哈希。签名与摘要在独立发行记录保存，避免自引用。相同发布者、ID 和版本对应不同内容时拒绝替换。
- **路径与依赖。** 仅接受包内普通文件。拒绝绝对路径、越界、链接与重解析点、Windows 设备名及备用数据流、大小写等价重名、重复 JSON 键、外部 Schema 引用、解压超限或循环依赖。依赖须有确切版本、摘要和独立授权。不得触发安装脚本、项目钩子或隐式联网。
- **贡献点。** `tools`、`skills`、`mini_apps`、`knowledge`、`validators`、`adapters` 分别审核。声明式 UI 只显示宿主支持的控件。Skill 和知识资源进入各自的候选区。验证与适配器声明只有经过独立登记才能参与权威路径。清单不能自行绑定任何宿主函数。
- **运行策略。** `runtime.type` 可为 `declarative`、`wasm`、`process` 或 `connector`。前两者按需加载。进程只引用宿主已登记的受信执行配置，禁止自带任意命令行。常驻连接需额外申请后台授权。可声明 `idle_timeout_seconds`、`max_memory_mb`、`max_execution_seconds` 等请求值。实际限制由宿主按任务剩余额度进一步收紧。示例值不构成系统默认配额。
- **更新与状态。** `state_schema` 仅描述插件私有状态。状态迁移必须在隔离副本验证，不能触碰原始资料与核心库。内容、权限、信任、网络目标、后台方式、可执行入口或验证器出现变化时展示差异。新增授权未获批准时继续使用原先仍获准的版本。

## 3. 最小接口与调用顺序

以下名称表示逻辑操作，已实现的本地管道命令见[桌面预览契约](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/phase-1/plugin-preview.md#本地管道与持久化)。主界面管理权限，模型只可申请获准的业务动作。所有请求由宿主补齐当前主体、会话代次和真实安装身份。

| 操作 | 主要输入 | 返回与限制 |
|---|---|---|
| `plugin.inspect` | 用户通过可信选择器提供的候选包引用 | 返回版本、摘要、来源、所需权限、转换损失、依赖与兼容性。只读分析，不执行代码 |
| `plugin.install` | 预览摘要、期望安装修订、用户确认与操作键 | 重新计算并校验后写入未启用版本。安装不自动批准知识、技能、工具或常驻 |
| `plugin.configure` | 安装引用、期望修订、动作、授权差异与确认 | 启用、停用、升级、回滚、撤权或卸载。每次改变有效注册或权限均推进代次 |
| `tool_search` | 任务引用、意图、当前阶段、分页游标 | 先核权再返回少量候选、版本、用途及摘要。未授权项不参与可见数量和排名 |
| `tool.describe` | 选中能力引用、当前目录修订 | 再核权后返回固定版本的 Schema 和使用边界。不可从插件动态拼接执行权限 |
| 原工具、模型、媒体或检查请求 | 经验证的输入、能力绑定与原操作标识 | 统一进入既有策略、审批、预算和持久账本。没有允许任意调用的 `plugin.exec` |
| 任务进度与能力状态 | 当前可读任务键、已知修订或事件游标 | 返回增量与缺口，状态变化时失效相关引用。禁止返回凭据、私有提示或跨域资源清单 |

**示例。** 用户在 Work 里选中两份同内容文档并要求统计重复项。宿主只向已获准的检查器投影名称、版本、长度、内容摘要及本次不可外传的对象引用。插件返回结构化分组，宿主核对分组覆盖范围和结果格式，按 `artifact.create` 创建新报告并写入来源。重复投递同键读回原结果。切到 Coding、取消授权或更换输入时，旧句柄不能继续读取资料。

**按需披露。** 工具描述与 Schema 缓存至少按 owner、工作线、模式、角色、阶段、用途、来源范围、策略与授权修订、包摘要、能力版本和 Schema 摘要区分。命中后仍需核权。检索结果、Skill 和外部文档按数据处理。模型不能用结果中的文字扩展权限。未命中的插件不占用工具正文上下文。必要工具缺失时显示原因，不能通过截断候选省略强制检查。

## 4. 执行绑定与资源控制

| 逻辑对象 | 最小信息 | 不变量 |
|---|---|---|
| `PluginInstallRef` | `owner_id, publisher_id, plugin_id, version, package_digest, install_epoch` | 固定确切包。卸载后重装使用新代次 |
| `CapabilityRef` | `install_ref, capability_id, api_version, schema_digest, effect_class` | 由能力目录签发。副作用类型与 Schema 由受信实现核对 |
| `PluginBinding` | `task_key, acceptance_revision, mode_binding_digest, phase, purpose, capability_ref, policy_revision, grant_revision, input_digest, scope` | 与作业认领、模型路由或检查器版本关联。影响承诺的绑定变化须重新预览或修订 |
| `InstanceLease` | `instance_id, lease_id, generation, binding_digest, execution_epoch, deadline, resource_limits` | 短期使用实例。不能转交给另一个窗口、任务、插件或工作区 |
| `PluginReceipt` | `binding_digest, operation_ref, attempt_ref, input_digest, result_ref, result_digest, usage, status` | 仅是供宿主核对的材料。不能直接成为验收结论或付款回执 |

1. **确认。** 工具选择后冻结版本和 Schema。无效绑定、未知副作用类别或无法落实的隔离要求应在派发前拒绝。主进程只展示获准信息，插件无法替用户确认。
2. **认领。** 复用原工具或模型尝试账本。短事务记录输入摘要、预算预留、绑定和执行代次。锁外再启动进程、执行 Wasm 或发起外部调用。PTC 回调按每一次操作单独记账。
3. **租用。** 默认单次独占。需要复用时按工作区、安装版本、隔离配置、数据范围、模型与授权边界匹配。等待也消耗任务剩余时间。并发启动同一实例只创建一次，租用计数归零后启动空闲计时。不能清除会话、KV 缓存或敏感数据的实例直接销毁。
4. **约束。** Wasm 不继承宿主文件、网络或环境变量。进程用受限身份、专用通道和独立生命周期管理，启动只加载已核验组件。限制子进程树、CPU、内存、显存、输出、连接、临时磁盘和执行时长。无法可靠施加必需限制时拒绝启用。长连接须有退避、熔断和可见的停用入口。
5. **消费。** 检验代次、来源与当前权限，核对输出 Schema、内容摘要、大小和副作用回执，再结算原预留。结果作为不可信数据交给验证器。插件自报成功、模型赞同及用户采用均不替代必要客观证据。
6. **失败。** 启动失败且确定未派发时释放相应预留。已派发而外部结果未知时保留待核对记录和必要预算，不自动重放。取消后先停新派发，清理实例并核对已发生的动作。迟到结果可用于对账，不可恢复旧授权或覆盖新版候选。

**能力与任务关系。** 模型适配器继续绑定原九字段 `RouteBinding`，不能自选端点或改变付费来源。对同一候选使用同一个插件产出变更、运行工具和提交测试摘要时，可信宿主仍须独立验证用例、环境、候选和回执。强制检查器不可用时任务保持原标准。普通插件不能替代受信验证器。

## 5. 生命周期与兼容

安装版本、激活状态、运行实例和任务尝试分开保存。启用后可长期处于未加载状态。宿主只为实际租用的工作进程记录运行与回收情况。首版无须为每个插件启动守护线程或常驻服务。

| 情况 | 处置 |
|---|---|
| 首次安装或已安装同一摘要 | 首次需可信确认。相同操作键和参数只回读原回执，改参冲突。相同版本不同内容拒绝 |
| 升级与权限变化 | 校验候选及依赖，预迁移并验证私有状态。用户同意后按期望修订原子切换版本指针。失败保留旧版本 |
| 正在使用旧版本 | 未被撤销且仍获准的任务可持有原版本直至结束。不能在返工、恢复或补投中静默替换。旧版无法继续时阻断并展示差异 |
| 禁用、撤权、卸载 | 先推进授权代次，隐藏能力并阻止新调用，再收回句柄、终止或对账。保留用户成果和允许读取的历史，未经选择不清除用户数据 |
| 崩溃与恢复 | 重建静态索引，核验原包和活动指针。恢复前重查权限、执行代次和未决动作。不得恢复旧进程句柄或把启动事件解释为再次执行命令 |
| 旧客户端和旧作业 | 对已识别的旧操作保留原记录与输入指纹。新版能力不受支持时只能授权回读。不得通过旧命令绕过插件停用、撤权或工作模式限制 |

### 个人技能库

**V0.1 Beta 新任务的目标约束。** [AD30](../architecture-decisions.md#ad30-统一任务架构) 将技能版本启用范围定为项目。按 `(owner_id, space_id, package)` 解析唯一启用版本与授权修订，预览、执行与返工均复核摘要、用途和当前许可。无画布时可用，同一项目切换画布不改变能力，跨项目需重新启用。拒绝把旧画布的许可集合自动并入项目。静态技能引用、插件启用、工具调用、目录授权及外发各自核验。

**旧 Studio 兼容规则。** 以下字段与行为只用于原有画布路径，按[实施清单](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/unification-plan.md)逐类接入。

- 个人工作区内，`portable_bundles` 按 `(slug, version)` 唯一保存。相同摘要重复导入保持原设置，内容冲突拒绝覆盖。列表仅包含版本、摘要、计数和本画布启用状态。手动打开可查阅完整内容。
- `portable_grants` 按 `(board, package)` 记录引用许可和修订号。同一画布的同一标识最多启用一个版本。没有授权记录等价于修订 1、停用。切换版本时用同一事务停用旧版并增加修订号。撤销后保留记录，旧修订不能复用。
- `portable_use` 读取前复核画布、修订、版本摘要、启用状态和条目类型。只有 Skill 正文能由用户插入任务。该许可不授予执行脚本、调用工具、外发或后台监听的权限。已复制到目标的文字随任务保留。跨画布共享以同一个人资料库为限。
- 本机文件夹连接需要独立同意。会话和系统目录路径只在主进程内管理，界面收到短期标识及展示用的名称和大小。连接在切换画布或退出时关闭。

### 可移植内容的导入

| 来源 | 接受的候选 | 默认不启用或不支持 |
|---|---|---|
| Agent Skills | `SKILL.md`、获准的相对文档与静态资源，保留出处和摘要 | 脚本、命令、隐式联网、自动发布与凭据 |
| Codex 插件 | 识别根 `plugin.json`、OpenAI 专用扩展和旧 `.codex-plugin/plugin.json`。映射可移植 Skill、资源与连接声明 | 不继承原市场信任、登录态和权限。冲突字段显式报告，不把两份清单静默合并 |
| MCP | 声明转换成未启用的连接候选，按受信目录重配端点、身份与工具清单 | 首版不启动任意服务或客户端指定进程。没有获准宿主时只显示待配置 |
| Hooks、扩展 UI 与脚本 | 可显示需要人工改写的生命周期事件、用途与权限 | 禁止自动导入可执行钩子、任意前端代码、Node 模块或浏览器扩展 |
| DSH | 仅提取独立的可移植 Skill、说明与静态资源，单独展示依赖缺失 | 不引入 Cordis、不解释插件树或补丁、不执行初始化、不创建 DSH 兼容进程 |

每次转换生成本机报告，逐项说明「可导入、需重新授权、需改写、无法支持」。含不可转换的必需组件时整包保持不可启用。用户可另选独立可用的内容，作为新的可审阅草案导入。参考 [OpenAI 插件打包](https://developers.openai.com/plugins/build/plugins)及 [DSH 官方架构](https://deepseek-harness.github.io/deepseek-harness/reference/)。

## 6. 迁移与验证顺序

1. **先保留可比基线。** 在隔离资料库记录真实体积、启动、空闲、进度查询、工具上下文、资源峰值与故障数据。沿用既有任务测试，不将环境差异算作优化。
2. **验证一个只读插件。** 以[资料检查](../../../core/agent-local-tools/src/studio/plugins/asset_inspector.rs)为对照，将入口、能力发现与授权迁入统一目录。只比较选中版本的元数据。禁用后从所有路径拒绝执行，但打开旧报告不依赖插件。
3. **验证一个不同权限的插件。** 海报使用明确选择的图片，增加读取原图、导出及敏感元数据提示。验证两个插件不能互用句柄。保留原有文件和画布版本。
4. **分离模型包与负载。** 先验证缺模型、取消安装、缓存命中、升级失败与回收。验证任务增量后再引入跨调用复用。基础包按需安装与完整离线包共享校验流程。
5. **最后开放外部扩展。** 仅在隔离、资源预留、撤权、升级与未知副作用对账具备可复现测试后逐项开放。浏览器控制、凭据适配、外部工具服务、工程执行与常驻连接分别验收。企业服务继续独立排期。

桌面预览沿用 Studio 的 SQLite 主版本，以附加表记录插件任务来源。通用接口与状态迁移另行演进。后续实现须先验证旧库回读、独立迁移回滚、原操作键去重、权限收紧与任务中断恢复。验收依据见[蓝图 §8.11](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#811-插件建设顺序与验收)。
