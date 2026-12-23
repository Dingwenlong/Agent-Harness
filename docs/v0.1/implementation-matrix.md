# Centaurus 实施与验收矩阵

**V0.1 Beta 统一运行时**　[现行总稿](architecture-v0.1.md) · [当前架构](architecture-current.md) · [决策记录](architecture-decisions.md) · [v2.8 封存决议](../v2/phase-2/BASELINE.md)

跨版本核对请查[产品能力继承与回归矩阵](../regression/README.md)。以下保留各批次记录，原场景的当前处置见[早期基线](../regression/v0.1-base.md)与[统一任务](../regression/v0.1-tasks.md)。

**后续设计**　[V0.2.1 的 Bot 验收场景](../v0.2.1/acceptance.md)单独追踪，暂不计入本矩阵的实测能力。离线原型只用于交互走查。

新任务遵循 [AD30](architecture-decisions.md#ad30-统一任务架构) 和 [AD31](architecture-decisions.md#ad31-统一运行时与学习边界)。[G0 六项离线契约](../v2/phase-2/g0-verification.md)和[本机验证](../v2/phase-2/local-verification.md)保留原范围。G1 暂缓，工程执行和原目录写回关闭。旧预览的运行方式见[历史归档](../archive/README.md)。

[共用约束](#共用约束与后续能力) · [基础能力与模型](#1-基础能力与模型) · [工作空间和双模式](#2-工作空间和双模式) · [知识与插件](#3-知识与插件) · [工程执行与写回](#4-工程执行与写回) · [统一任务六阶段](#并行设计与验收边界) · [更新方式](#5-如何更新一项能力)

本页把 [v2.7 汇总场景](../archive/v2/architecture-v2.7.md#83-phase-1-验收场景)的 111 项与 [v2.8 工程场景](../v2/phase-2/acceptance.md)的 33 项按能力分组。编号用于找回原始验收条件。**共登记 144 个场景，均按原始条件单独判定。** 每行状态只描述列出的实现，原场景中的每个断言仍须有自己的证据。未附实测记录的部分不计通过。

| 实施状态 | 可据此判断的事实 |
|---|---|
| 预览 | 已有可体验的桌面路径，范围以该行和预览说明为限 |
| 部分 | 已有相关实现，但目标流程仍缺关键环节 |
| 离线 | 有替身、测试库或本地契约用例，尚不能证明真实端点、权限或设备行为 |
| 设计 | 有目标或契约，未找到该项完整实现入口 |
| 暂缓 | 已明确当前不启动该项实施 |
| 关闭 | 未放行实际动作。已有相关演示或拒绝测试也不改变此状态 |

## 当前运行时

本节对应 **V0.1 Beta（`0.1.0-beta.1`）**。下表列出代码入口与可复验用例。历史试用包与六阶段记录保留原范围。模型协议流和替身无法证明真实账号资格、计费、厂商可用性或发行质量。V0.2 的计划不计入本版实现。

| 桌面入口 | 当前实现 | 复核重点 |
|---|---|---|
| [标题栏](../../apps/desktop/web/shell.tsx)与[左栏](../../apps/desktop/web/centaurus.tsx) | Centaurus 右侧为 [1px 描边的 Beta 标签](../../apps/desktop/web/shell.css)，内含[构建时注入的版本号](../../apps/desktop/build.mjs)。标题栏提供工作区搜索与收件提醒。左栏固定「新对话」「任务记录」「资料库」「扩展中心」，下方为项目、最近对话、个人空间与设置 | [主窗口](../../apps/desktop/test/centaurus.mjs)与[搜索索引](../../apps/desktop/test/searchIndex.mjs)。Ctrl+K 只检索可见元数据。收件提醒不启动监听或导入 |
| [项目会话](../../apps/desktop/web/projectSessions.tsx)与[任务记录](../../apps/desktop/web/projectDesk.tsx) | 展开项目查看会话，项目行可新建对话或配置规则。当前项目新对话保留在该项目。最近对话可含未发送草稿，右键归档和恢复。任务记录按状态、项目或画布、工作类型筛选 | [项目任务](../../apps/desktop/test/projectTasks.mjs)与[画布投影](../../apps/desktop/test/projections.mjs)。归档不取消任务。只有同项目选材可用于画布，历史无归属对象按默认项目处理 |
| [模型选择](../../apps/desktop/web/conversation.tsx)与[模型与授权](../../apps/desktop/web/settings.tsx) | ChatGPT 套餐可关联多模型。OpenAI、Claude、Gemini、DeepSeek 各用独立 API Key，每家 1–32 个模型。相同 OpenAI 模型以 Token Plan 和 API Key 区分 | [目录](../../apps/desktop/test/planCatalog.mjs)、[厂商](../../apps/desktop/test/providers.mjs)、[凭据修订](../../crates/agent-daemon/src/personal/store/tests.rs)。思考深度仅存本机。选模不启动推理，云端正文与实际计费来源在隔离任务页另核对 |
| [资料库](../../apps/desktop/web/ProjectOutcomes.tsx) | 「文件与成果」按项目预览、筛选、分页和核对版本。「知识笔记」按本项目或个人通用提炼、审核、修订和停用。原文与相关知识可双向定位 | [资料库](../../apps/desktop/test/resourceLibrary.mjs)、[知识](../../apps/desktop/test/knowledge.mjs)、[成果](../../apps/desktop/test/outcomes.mjs)。检查来源变更、撤回、跨项目可见性。共享知识不开放源文件 |
| [扩展中心](../../apps/desktop/web/plugins.tsx)与[项目设置](../../apps/desktop/web/projectRules.tsx) | 插件目录和独立 Skill 仅导入静态内容。Skill 按画布启停，迷你应用展示内置工具和能力说明。项目规则另管资料检查、排版海报、逐份摘要、云模型限制与验收条件 | [静态包](../../apps/desktop/test/portable.mjs)、[迷你应用](../../apps/desktop/test/plugins.mjs)、[项目路由](../../apps/desktop/test/projectRouting.mjs)。外部脚本和任意插件执行关闭，导入不授权调用 |

| 范围 | 已实现及验证入口 | 仍有的边界 |
|---|---|---|
| 常驻服务 | [单进程连接](../../apps/desktop/electron/daemon.ts)与 [Rust 服务](../../crates/agent-daemon/src/desktop.rs)按配置目录互斥，复用三条逻辑通道。[进程回归](../../crates/agent-daemon/tests/desktop.rs) · [退出交接校验](../../apps/desktop/test/projectPlan.mjs) · [Windows 离线跨进程重连](../../crates/agent-daemon/src/desktop/handoff/tests.rs) | 只延续获准的项目循环。真实套餐已验证任务结束后冷启动恢复，仍需验证运行中退出、后台续跑及重连。普通文档断开失效，守护进程丢失、待审批或用量未知均不能重发 |
| 任务和模型 | [CTSK 6](../../crates/agent-storage/src/local_tasks/store.rs) 是唯一任务库。CTPA 只读导入并保留来源，[迁移和重启](../../crates/agent-daemon/src/personal/store/tests/cutover.rs)按绑定核对。默认绑定唯一，其他项目和会话分别[授权](../../crates/agent-storage/src/local_tasks/store/cloud.rs)。[内容库](../../crates/agent-storage/src/studio/content.rs)通过 `board_spaces` / `asset_spaces` 支持各项目独立画布与资料隔离并平滑升级旧库（[投影隔离单测](../../crates/agent-storage/src/local_tasks/store/projections/tests.rs)） | 旧 Studio 仅只读接续资料和未决结算，不能发起第二套任务；历史无归属画布仍严格锁定在默认个人项目。跨库核对仍需回执 |
| 云模型与步骤 | [ModelPort](../../crates/agent-kernel/src/model.rs)复核驻留。[ChatGPT 规划](../../crates/agent-kernel/src/orchestration.rs)和[四家 API 工具请求](../../crates/agent-kernel/src/tool_calling.rs)共用轮次、期限、取消和重复调用检查，以及[统计与分组](../../crates/agent-kernel/src/tool_calling/analysis.rs)的定义和计算。[回归](../../apps/desktop/test/providers.mjs) | ChatGPT 依据当步授权按序号或全部输入统计、按相同正文分组，仅反馈数值。四家 API 另支持工具发现、计算、指定文件片段、单层目录和项目知识查找。资料逐次审批，知识命中仅本机可见。API Key 渠道仅列离线证据 |
| AI 复盘 | [结构化建议](../../apps/desktop/reflection.ts)经隔离视图、原生确认和会话复核带回。[桌面联测](../../apps/desktop/test/projectPlanFlow.mjs) | 仅手动输入脱敏案例。用户可选填偏好草稿、勾选技能核对项。复盘回答不参与自动学习，不自动执行或发布 |
| 记忆与技能 | [个人空间](../../crates/agent-storage/src/local_tasks/store/memory/personal.rs)（`personal.memory`）、[会话学习](../../crates/agent-storage/src/local_tasks/store/memory.rs)与[技能归档](../../crates/agent-storage/src/local_tasks/store/learn.rs)接入真实任务与文本验收，主界面分离「个人空间」「会话偏好」浮层与「会话记忆与技能」管理页。[桌面回归](../../apps/desktop/test/learning.mjs) · [个人空间回归](../../apps/desktop/test/personalSpace.mjs) | 本机规则按独立验收和纠正更新自然语言偏好。个人记忆不自动注入云端，仅会话授权的明确偏好与另写的脱敏提示可加入普通文本系统指令。摘要和技能原文留在本机，脚本关闭 |
| 知识和分支 | [知识容量规则](contracts/folders-and-knowledge.md)与[Fork 预算](contracts/workspace-contracts.md)已写入契约 | 项目必需项和可选推荐已有不同路径。逐原子强制分类、真实分支和在线网页尚未放行 |

## 共用约束与后续能力

以下事项跨越多个场景或仅见于[阶段路线](../archive/v2/architecture-v2.7.md#82-三阶段演进路线)和[插件规划](../archive/v2/architecture-v2.7.md#811-插件建设顺序与验收)，单独追踪，不重复计数。规划中的优先级只说明接口设计顺序。

| 能力与决策 | 状态 | 实现或依据 | 补齐时必须保留的边界 |
|---|---|---|---|
| 统一类型、模块与存储 · AD01、AD13、AD19、AD31 | 部分 | [五个 crate](../../Cargo.toml) · [Rust 消息](../../crates/agent-proto/src/local_tasks.rs) · [桌面类型](../../apps/desktop/shared.ts) · [原始 DDL](../v2/phase-1/schema.sql) | 任务存储与本机工具已分层。旧 DDL 只用于契约验证。继续核对类型生成、版本协商和升级路径 |
| 上下文与观测 · AD03、AD04、AD07 | 部分 | [路由](../../crates/agent-kernel/src/routing.rs) · [上下文装配](../archive/v2/architecture-v2.7.md#42-三类效率与上下文装配) · [效率观测](../archive/v2/architecture-v2.7.md#84-效率观测) | 补齐前缀、压缩、缓存隔离和命中后核权。按根任务统计预算、返工与费用，未知用量不能按零结算 |
| Office、PDF、OCR、语义检索与知识图谱 · AD10、AD14 | 部分 | [文件导入](contracts/folders-and-knowledge.md) · [提取测试](../../apps/desktop/test/documents.mjs) | 已有本机文本和表格提取。OCR、语义关系与自动激活分别验收 |
| 代码智能、Git 与 Docker · AD21、AD22 | 部分 | [符号定位](../../apps/desktop/electron/symbols.ts) · [范围说明](../v2/phase-1/desktop-modes.md#项目工作区) | 保持只读索引。语言服务、可信差异与工程动作分别授权。普通插件不能获取引擎或宿主 Git 控制权 |
| 外部 Agent、MCP、计划任务与脚本 · AD16、AD17、AD26 | 设计 | [协同等级](../archive/v2/architecture-v2.7.md#62-协同等级与授权) · [阶段路线](../archive/v2/architecture-v2.7.md#82-三阶段演进路线) | Level 2、受控 MCP、定时任务及技能脚本分别评审。v2.8 工程验证范围不含这些能力 |
| 企业、金融数据、组织协作与漫游 · AD03、AD05 | 暂缓 | [企业接口](../archive/v2/architecture-v2.7.md#21-两种工作区与七项企业能力) · [端云交接](../archive/v2/architecture-v2.7.md#64-端云协同) | 个人区独立运行。企业服务、企微、技能注册、Level 3 与记忆同步按来源授权，对冲突、撤销和跨人权限分别复验 |
| 浏览器与桌面控制 · AD14、AD26 | 关闭 | [能力路线](../archive/v2/architecture-v2.7.md#82-三阶段演进路线) | 另验目标窗口、独占租约、敏感操作确认、撤权和急停。工程测试和插件启用均不能授予桌面控制 |

## 1 基础能力与模型

来源为 [M、A、I、B、R 场景](../archive/v2/architecture-v2.7.md#83-phase-1-验收场景)及 [Phase 1 验证边界](../v2/phase-1/README.md)。旧版安全反例只作回归参考，沿用 AD01。

| 场景 | 能力与决策 | 状态 | 现有入口或契约 | 缺口与下一项验收 |
|---|---|---|---|---|
| M01 | Chief 与多线分工 · AD06 | 部分 | [本机管家](../../crates/agent-daemon/src/chief.rs) · [写作](../v2/phase-1/chief-writing.md) | 在两条不同驻留工作线并行派单，确认汇总按权限裁剪 |
| M02、A04、A05、A06、A10 | 通用 PTC 与审批 · AD16 | 离线 | [父子账本](../v2/phase-1/execution.md) · [存储用例](../v2/phase-1/check_storage.py) | 实装只读 Guest 与回调桥。逐次验证挂起、过期审批、限额、强杀和未知结果不重放。现有函数验证器不覆盖此项 |
| M03、A09 | 双模式记忆、反馈与撤回 · AD11 | 部分 | [经验规则](../v2/phase-1/learning.md) · [真实库用例](../../crates/agent-storage/src/local_tasks/store/memory/tests.rs) | 已接入 hybrid、deep_dialectic、独立证据、摘要、增量注入与撤销抑制。长期衰减、跨设备冲突另验 |
| M04 | 从任务提炼并发布技能 · AD12 | 预览 | [发布与恢复](../../crates/agent-storage/src/local_tasks/store/learn/publish.rs) · [验收用例](../../crates/agent-storage/src/local_tasks/store/learn/tests.rs) | /learn 从已接受的轨迹起草，冻结摘要后批准并发布只读版本，加载前重验。第三方脚本和企业分发关闭 |
| M05、A07、A08 | 进程、连接与恢复 · AD18 | 部分 | [主进程](../../apps/desktop/electron/main.ts) · [复用通道](../../apps/desktop/test/daemon.mjs) | 桌面使用私有管道和单实例守护进程。跨窗 SSE 另验 |
| A01、A02、A03 | 驻留、外发与审计 · AD03 | 部分 | [模型出站](../../crates/agent-daemon/src/personal/providers.rs) · [存储契约](../v2/phase-1/storage.md) | Rust 复核授权和驻留，记录本机用量与审计。企业异步上报、撤权和混合输入另验 |
| A11、A12 | Bus 咨询与可靠投递 · AD17 | 设计 | [总线](../archive/v2/architecture-v2.7.md#6-跨-agent-协同总线plane-4) · [执行协议](../v2/phase-1/execution.md) | 验证单跳只读、拒绝转派、事务提交后唤醒前强杀及重复消费 |
| I01 | 个人离线启动 · AD02 | 预览 | [桌面回归](../../apps/desktop/test/centaurus.mjs) | 不带本机模型包，可离线管理资料、执行内置工具。无模型全场景仍需验收 |
| I03 | 旧本机模型推理 · AD31 | 关闭 | [拒绝旧配置](../../apps/desktop/test/projectModel.mjs) | 不恢复模型包。无合规通道时阻断受限推理，不改送云端 |
| I02、I06、I07 | 凭据轮换、授权代次与旧库 · AD03、AD04、AD19 | 部分 | [Windows 保护](../../crates/agent-daemon/src/personal/vault/secure.rs) · [原生输入](../../crates/agent-daemon/src/personal/provider_prompt.rs) | 旧 Electron 密钥须重录。旧库身份不明不得自动认领。真实撤权和跨设备迁移另验 |
| I04、I05 | 个人与企业区切换 · AD05 | 暂缓 | [工作区协议](../v2/phase-1/identity.md) | 后续用真实 SSO、换租户和离线失效验证隔离，个人资产不随企业绑定迁移 |
| B01、B02、B03、B04、B05、B06、B07 | 个人云模型与计费 · AD04、AD28、AD31 | 部分 | [个人模型](contracts/personal-models.md) · [离线记录](contracts/p0-ab/verification.md) · [协议测试](../../crates/agent-daemon/src/personal/provider_wire/tests.rs) | 支持 ChatGPT 套餐和 OpenAI、Claude、Gemini、DeepSeek 独立 API Key。禁止自动切换付费渠道。各家真实请求与用量仍需单独核验 |
| R01、R02、R03、R04、R05、R06 | 分阶段选模与限次复验 · AD07 | 预览 | [协作路径](../../crates/agent-daemon/src/personal/team.rs) · [内核用例](../../crates/agent-daemon/tests/review.rs) | Astra 规划与复核，Sol 执行与返工，用户最终验收。账号资格、真实多轮复验与跨提供方路由另验 |
| R07、R08、R09、R10 | 根预算、恢复与迟到结果 · AD07、AD19 | 离线 | [事务](../../crates/agent-storage/src/lib.rs) · [内核测试](../../crates/agent-daemon/tests/review.rs) | 接入正式服务和多任务并发，验证实际用量未知、收紧驻留、崩溃及取消后不重复结算 |

## 2 工作空间和双模式

来源为 [W01–W15](../archive/v2/architecture-v2.7.md#86-工作空间建设顺序与验收) 与 [D01–D15](../archive/v2/architecture-v2.7.md#89-双模式建设顺序与验收)。[独立 UI](../ui/README.md)只验证交互，以下运行入口均指桌面预览或契约。

| 场景 | 能力与决策 | 状态 | 现有入口或契约 | 缺口与下一项验收 |
|---|---|---|---|---|
| W01、W02 | 任务中心与前置依赖 · AD06、AD08、AD27 | 部分 | [统一入口](../../apps/desktop/web/projectDesk.tsx) · [实机回归](../../apps/desktop/test/centaurus.mjs) · [工作空间](../../apps/desktop/web/app.tsx) · [桌面回归](../../apps/desktop/test/workspace.mjs) | 已有待办、依赖和验收。新任务共用同一身份，旧记录按原权限结算。待验证自动拆分、并行调度、重复简报与撤回 |
| W03、W04 | 资料版本和撤权 · AD09 | 部分 | [统一资料空间](../../apps/desktop/web/ProjectOutcomes.tsx) · [Studio](../../crates/agent-storage/src/studio.rs) · [文件夹连接](../../apps/desktop/electron/inbox.ts) | 已融合项目成果与本机资料并按 `asset_spaces` 分项目隔离。待验跨会话、企业来源失权、旧视图和缓存遮蔽 |
| W05、W06、W07 | 无限画布、选区与回填 · AD03、AD09 | 预览 | [项目树与画布](../../apps/desktop/web/projectSessions.tsx) · [画布](../../apps/desktop/web/board.tsx) · [项目画布鉴权](../../crates/agent-storage/src/local_tasks/store/projections.rs) · [回填](../../crates/agent-storage/src/studio/chief.rs) | 已按 `board_spaces` 融合至项目树并禁止跨项目放置。继续回归多画布引用、混合驻留选区、布局变化和完成事件重投 |
| W08、W09、W10 | 多媒体生成 · AD14 | 设计 | [媒体契约目标](../archive/v2/architecture-v2.7.md#411-多媒体生成) · [现有海报](../../crates/agent-local-tools/src/studio/plugins/poster.rs) | 已有静态排版。生成图片、视频、语音、转写和音乐需插件接入，逐项核对部分交付、费用、重试和取消 |
| W11、W12 | 端云协作 · AD05 | 暂缓 | [交接规则](../archive/v2/architecture-v2.7.md#64-端云协同) | 待企业适配。断线、重复接管和迟到回执不得造成双重执行 |
| W13、W14 | Mini App 与升级 · AD14、AD15 | 部分 | [内置界面](../../apps/desktop/web/plugins.tsx) · [插件目标](../v2/phase-1/plugins.md) | 已有内置工具入口。外部界面隔离、升级拒绝和卸载需专项验证 |
| W15 | 升级与跨组件恢复 · AD19 | 部分 | [现有迁移](../../crates/agent-storage/migrations) | 已有局部迁移。媒体归档、投影和执行权交接之间的中断仍未联验 |
| D01、D02、D03、D04、D05 | 模式、预览与提交 · AD08 | 预览 | [模式存储](../../crates/agent-storage/src/studio/modes.rs) · [模式测试](../../crates/agent-daemon/tests/modes.rs) | 已有模式冻结、核对预览和提交。待验证完整 RPC 重连与 PTC、插件越权路径 |
| D06、D07 | 覆盖率与交付承诺 · AD07、AD21 | 预览 | [交付逻辑](../../crates/agent-local-tools/src/studio/modes.rs) · [双模式回归](../../apps/desktop/test/modes.mjs) | 缺输入必须保留缺口。要求工程测试时，导出补丁或人工点击不能改成通过 |
| D08 | 只读项目、差异与函数验证 · AD16、AD21 | 预览 | [索引](../../apps/desktop/test/index.mjs) · [补丁](../../apps/desktop/test/project.mjs) · [函数验证](../../apps/desktop/test/verify.mjs) | 仅覆盖选定快照和固定用例。待验证完整工程清单、未提交变更及磁盘漂移 |
| D09、D10、D11、D12 | 跨模式依赖、预算及迁移 · AD08、AD19 | 部分 | [任务模式契约](../v2/phase-1/task-modes.md) · [双模式用例](../../crates/agent-daemon/tests/modes.rs) | 已有同画布前置成果和撤回。补跨线最严驻留、共享预算、两类旧库及故障恢复 |
| D13 | 工程回归与目标漂移 · AD21、AD23、AD25 | 关闭 | [工程验收 §6](../v2/phase-2/acceptance.md#6-与既有放行条件的关系) | G2 可验证工程执行部分。完整场景还需 G3 并发写回拒绝证据 |
| D14 | 工具与方法分权 · AD12、AD26 | 关闭 | [技能导入范围](../archive/v2/phase-1/plugin-preview-272.md) | 静态版本可查阅。真实工具安装、启用、撤销和重启正例另验 |
| D15 | 写回与后续外部动作 · AD24、AD25、AD26 | 关闭 | [写回与恢复](../v2/phase-2/project-execution.md#8-写回与恢复) | 分别验证测试、写回、提交、推送和部署。拒绝未开放动作不能替代成功及故障用例 |

## 3 知识与插件

来源为 [K01–K20](../archive/v2/architecture-v2.7.md#810-知识驱动的任务验收)和 [P01–P20](../archive/v2/architecture-v2.7.md#811-插件建设顺序与验收)。[本机知识原子](../v2/phase-1/knowledge-atoms.md)支持手动整理、确认、引用与复核。v2.6 的统一知识快照和自动规则验收仍待实现。

| 场景 | 能力与决策 | 状态 | 现有入口或契约 | 缺口与下一项验收 |
|---|---|---|---|---|
| K01、K02、K03、K04 | 适用性、强制项、依赖、例外 · AD10 | 设计 | [规则契约](../v2/phase-1/task-knowledge.md#1-哪些规则适用) · [已有知识依赖](../../crates/agent-storage/src/studio/knowledge.rs) | 复用现有原子。补确定性解析、强制冲突阻断和待澄清事实 |
| K05、K06、K07、K08 | 预览、容量、撤权、幂等 · AD03、AD10 | 设计 | [预览与提交](../v2/phase-1/task-knowledge.md#2-预览选择与提交) | 绑定任务和快照，变化时重算。强制项超限不得静默丢弃 |
| K09、K10、K11、K12 | 逐项证据与独立复验 · AD07、AD10 | 设计 | [复验契约](../v2/phase-1/task-knowledge.md#3-执行与复验) · [已有验收逻辑](../../crates/agent-kernel/src/acceptance.rs) | 验收项绑定本轮规则和候选，检查器可信。附件命中不能补正文缺失 |
| K13、K14、K15、K16 | 跨模式引用、恢复与溯源 · AD08、AD19 | 设计 | [知识快照恢复](../archive/v2/architecture-v2.7.md#78-任务知识快照与恢复) · [原子测试](../../crates/agent-daemon/tests/knowledge.rs) | 验证撤权、证据位置、损坏快照和投影中断。禁止恢复时切换到最新规则 |
| K17、K18、K19、K20 | 纠错、撤回和可选语义检索 · AD10、AD11 | 设计 | [学习与兼容](../v2/phase-1/task-knowledge.md#5-生命周期学习与兼容) | 去重跨模式反馈，撤权清理授权视图。开关检索不改变强制项和预算边界 |
| P01、P02、P03、P04、P06 | 轻量启动、发现与调用绑定 · AD14、AD15 | 预览 | [内置目录](../../crates/agent-local-tools/src/studio/plugins.rs) · [工具测试](../../crates/agent-daemon/tests/plugins.rs) | 已有内置资料检查和海报。补空目录、多 owner、重装、PTC 等所有调用入口的失效检查 |
| P05 | 大量未命中工具的负载 · AD15 | 设计 | [性能验证](../archive/v2/architecture-v2.7.md#812-轻量发行与性能验证) | 同平台量测 30 个插件、300 个未命中工具的上下文、进程和空闲负载 |
| P07、P08 | 包验证与升级 · AD14、AD15 | 部分 | [内置状态](../../crates/agent-storage/src/studio/plugins.rs) · [迁移范围](../archive/v2/phase-1/plugin-preview-271.md) | 已有内置开关迁移。第三方安装、依赖冲突和断电恢复仍待验证 |
| P09、P10 | Wasm 与实例回收 · AD15 | 部分 | [受限排版](../../crates/agent-local-tools/src/studio/plugins/poster.rs) · [索引空闲用例](../../apps/desktop/test/indexIdle.mjs) | 补通用资源上限、并发租用、超限、实例退出和零孤儿证明 |
| P11 | 连接与监听 · AD15 | 预览 | [本机收件箱](../../apps/desktop/electron/inbox.ts) · [会话测试](../../apps/desktop/test/portable.mjs) | 已有按次授权和本机文件夹监听。通用后台连接仍需验证退避、撤销与无残留 |
| P12 | 外部动作丢回执 · AD16、AD24 | 设计 | [插件协议](../v2/phase-1/plugins.md) | 验证升级、崩溃和卸载后原操作键核对、保留未知预留和零重复计费 |
| P13、P14、P17 | 插件失效、强制项与驻留 · AD03、AD10、AD14 | 设计 | [核心与插件职责](../archive/v2/architecture-v2.7.md#414-核心与插件的职责) | 卸载不删除强制规则，检查器缺失明确待验证。OCR、媒体或向量插件不得外发仅本机内容 |
| P15、P16 | 个人技能库与静态导入 · AD12、AD15 | 预览 | [扫描](../../apps/desktop/electron/portableScan.ts) · [授权测试](../../crates/agent-daemon/tests/portable.rs) · [预览记录](../archive/v2/phase-1/plugin-preview-272.md) | 核对导入一次、跨画布独立版本和停用。MCP 仅待配置，DSH 不加载 Cordis，不执行第三方脚本 |
| P18 | 模型包分发 · AD04、AD15、AD31 | 关闭 | [历史说明](../archive/v2/phase-1/plugin-preview-271.md) | 个人版已移除本机模型包，保留内置确定性工具，不将旧任务转交云端 |
| P19 | 增量进度 · AD18 | 部分 | [进度合并](../../apps/desktop/web/progress.ts) · [进度测试](../../apps/desktop/test/progress.mjs) | 已有按任务增量。正式重放窗、断线和授权快照需独立证明 |
| P20 | 卸载后的历史交付 · AD09、AD14 | 部分 | [桌面工具用例](../../apps/desktop/test/plugins.mjs) | 已覆盖内置工具停用。补完整卸载后离线查看海报、版本、摘要及验收关联 |

## 4 工程执行与写回

**33 项均未完成全场景验收。** [AD27、AD29](architecture-decisions.md) 分别覆盖 G0 契约与后续离线验证。按编号查看[本机证据、可复验命令和剩余缺口](../v2/phase-2/local-verification.md)。E01、E02、E03、E15 待 G1 复验，E19、E24 待 G2 复验。沿用 [G0–G3 顺序](../archive/v2/architecture-v2.8.md#7-上线顺序)，G1 合成实验暂缓。G2 真实工程交付、G3 独立写回关闭。跨阶段场景要保留每个阶段的证据。G0 成功不会自动开放 G1，后续同理。

[S01–S15 风险原文](../v2/phase-2/security-review.md)保留 P0 八项、P1 五项、P2 两项。下表列出核验重点，完整步骤、复核角色及计数以 [E01–E33 原始矩阵](../v2/phase-2/acceptance.md)为准。[G0 离线验证](../v2/phase-2/g0-verification.md)列明复验命令、计数和未验范围。[桌面预览记录](../archive/v2/phase-2/g0-preview.md)保留首批结果。按[工程执行契约](../v2/phase-2/project-execution.md)定位目标接口。

| 场景 | 阶段 | 风险 | 决策 | 必须单独证明的结果 |
|---|---|---|---|---|
| E01 | G0/G1 | S01 | AD13 | 普通启动、Work、补丁和函数验证均不唤醒引擎，缺能力时不回退。[桌面回归](../../apps/desktop/test/centaurus.mjs)、[管道测试](../../crates/agent-daemon/tests/project_boundary.rs)和[替身计数](../../crates/agent-kernel/tests/project_g0.rs)通过，待 G1 实测引擎活动 |
| E02 | G0/G1 | S01 | AD21 | 旧接口保持原范围，拒绝角色伪造、跨域和越权调用。[旧协议](../../crates/agent-proto/tests/project_boundary.rs)和[授权协商](../../crates/agent-kernel/src/project/mod.rs)离线通过，待 G1 验证真实主体 |
| E03 | G0/G1 | S01、S13 | AD15 | 插件重装、重签或策略变化使旧计划和批准失效。[18 组绑定变化及中途撤权](../../crates/agent-kernel/tests/project_g0.rs)离线通过，待 G1 实测插件生命周期 |
| E04 | G1 | S02 | AD21 | 工程清单独立于索引，缺必需输入时不向引擎传源码 |
| E05 | G1/G2 | S02、S12 | AD22 | 同一提交的不同未提交改动可区分，宿主 Git、钩子和过滤器零调用 |
| E06 | G1 | S02 | AD22 | 拒绝根、路径或文件对象置换，根外零读取 |
| E07 | G1 | S03、S13 | AD22 | 只连接已授权的固定实例，拒绝共享或远程端点 |
| E08 | G1 | S03 | AD22 | 镜像或配置不符即停止，清点创建过的资源 |
| E09 | G1 | S03、S04 | AD03 | 无意外出站、宿主标记、控制通道或额外镜像请求 |
| E10 | G1 | S04 | AD22 | 锁与完整性不符即拒绝，无隐式脚本和在线修复 |
| E11 | G1 | S04 | AD03 | 缓存不跨域披露，缺依赖不下载 |
| E12 | G1 | S04、S09 | AD22 | 大小、展开量、帧和路径边界均受控，证据缺失不判通过 |
| E13 | G1 | S06、S09 | AD24 | 监督器独立止损，不能确认停止时保留占用并阻断后续派发 |
| E14 | G1 | S06、S09 | AD24 | 创建或回执丢失时只核对原动作，不重放，不清理无关资源 |
| E15 | G0/G1 | S01、S06 | AD24 | 业务动作幂等，批准最多消费一次，逐步扣次，取消与派发有序。[单次挑战和派发](../../crates/agent-kernel/src/project/run.rs)、[SQLite 并发与恢复](../../crates/agent-storage/tests/project_ledger.rs)离线通过，待 G1 验证原生窗口和监督器 |
| E16 | G1 | S06、S13 | AD24 | 撤权后不新派发，旧实例只允许受限停止、核对和结算 |
| E17 | G2 | S05 | AD23 | 结果来自客体外比较，伪造日志和报告不能通过 |
| E18 | G2 | S05、S10、S14 | AD23 | 只有三项证据时显示 3/4，不将重复项或静态项计入实跑。[计数单测](../../crates/agent-proto/tests/project_evidence.rs)仅作准备，G2 待实测 |
| E19 | G0/G2 | S05 | AD23 | 跨轮回执和任何绑定字段错配均拒绝，核对规范化摘要。[逐字段回执验证](../../crates/agent-proto/tests/project_receipt.rs)与 [Node 独立向量](../../crates/agent-proto/tests/project_receipt_vectors.mjs)通过，待 G2 实测采集与签发 |
| E20 | G2 | S05、S12 | AD23 | 补丁重建结果与实编输入逐字节相同，越界和漏编均受阻 |
| E21 | G2 | S05、S10 | AD07 | 首轮保留旧接口失败，新批准后全量复验，两轮计 4 次构建、16 次用例启动 |
| E22 | G2 | S05、S10 | AD07 | 分离设施、回归和未知结果，人工确认不能覆盖客观失败 |
| E23 | G2 | S04、S15 | AD03 | 混合来源经模型、日志、审计、资料与学习等出口无越权披露 |
| E24 | G0/G2 | S06、S11、S15 | AD19 | 迁移中断可恢复，核心一次结算，投影重建不重复派发。[隔离副本迁移](../../crates/agent-storage/src/project/copy.rs)和[故障重放](../../crates/agent-storage/tests/project_ledger.rs)通过，待 G2 验证真实升级和桌面投影 |
| E25 | G2/G3 | S07 | AD25 | 不合格后端或缺许可时原目录零变化，另存禁止覆盖 |
| E26 | G3 | S07 | AD25 | 并发编辑使条件不符时零提交，保留外部编辑 |
| E27 | G3 | S07 | AD25 | 别名竞争最多一个保留，单文件后端拒绝多文件写入 |
| E28 | G3 | S08 | AD25 | 恢复材料不可读或恢复演练失败时不发写入许可 |
| E29 | G3 | S08 | AD25 | 正例只条件提交一次并独立回读，失联区分已写、未写、部分和未知 |
| E30 | G3 | S08 | AD25 | 补偿使用新计划与新批准，保留用户后续编辑 |
| E31 | G2/G3 | S08 | AD26 | 各种批准不能相互替代，撤销与重启后不得恢复执行权 |
| E32 | G2 | S11 | AD11 | 接受后每个归因最多一次，撤回冲销，设施失败不罚技能 |
| E33 | G2 | S14、S15 | AD18 | 分列验证范围和写回状态，补齐进度缺口，无跨账号残留和常驻引擎连接 |

## 并行设计与验收边界

[AD30](architecture-decisions.md#ad30-统一任务架构) 的十项决策已采纳。以下按[六阶段清单](contracts/unification-plan.md)跟踪实施和退出条件。[六阶段本机专项及总体回顾](contracts/unification-review.md)已完成，当时项目库为 CTSK 4，当前为 CTSK 6。AD28 的个人模型优先级不变，真实渠道、分支、跨窗、网页与工程各自验收。

| 阶段 | 决策 | 状态 | 阶段目标与证据 | 验收 |
|---|---|---|---|---|
| 一 · 项目与会话 | V29-D01、D02 | 本机专项通过 | [会话恢复与迁移](contracts/unification-plan.md#阶段一实施记录)覆盖十个会话、草稿与附件、编辑、归档、隔离、旧库升级与重开 | T01、T03、T06、T14 |
| 二 · 任务生命周期 | V29-D03、D04、D08 | 本机专项通过 | [任务身份、执行与核账](contracts/unification-plan.md#阶段二实施记录)覆盖排队、预算、暂停、返工、关联任务与未知结果阻断。模型及嵌套回调采用隔离夹具 | T04、T15–T19 |
| 三 · 上下文与执行器 | V29-D07、D08、D10 | 本机专项通过 | 自动推断工作方式，混合子任务共用预算，无画布执行已开放能力 | T02、T20、T22 基准、R04，个人计划另验 T12–T13 |
| 四 · 成果与验收 | V29-D06、D08 | 本机专项通过 | 固定版本、生产尝试和证据，统一裁决，验证交接和撤回 | T07、T08 的核心断言、T21 |
| 五 · 可选画布 | V29-D05、D10 | 本机专项通过 | 同条件对照两入口，挂接、删除与重投不改变执行事实 | T07–T10、T22–T23 |
| 六 · 兼容切换 | V29-D09，复核全部 | 本机专项通过 | 单任务单写入方，旧记录可追溯，新提交不回落旧链路 | T11、T24–T25，真实分支另验 T05 |

[V29-T01–T25](contracts/acceptance.md#项目与任务) 属于沿用的 101 个场景，与原 144 个基线场景分别计数。新增风险见[安全评审](contracts/security-review.md)。以下为切换前各预览版的原验证范围和当时缺口。新入口以本页上表和[旧库切换记录](contracts/legacy-tests.md)为准。

| [项目与任务](contracts/task-space.md) | 当前依据 | 尚需验收 |
|---|---|---|
| T01–T06 · 无画布创建与隔离 | [preview.8 本机任务](../archive/v2/v2.9/project-tasks-preview.md)已覆盖无画布 Work / Coding、快照、验收、重启、重复提交和跨项目拒读。使用独立本机库 | 受保护身份与个人库衔接、多窗草稿、项目资料授权、撤权、分支和完整恢复仍待验证 |
| T07–T11 · 依赖、引用与兼容 | [旧 Studio](../v2/phase-1/desktop-modes.md)保留同画布前置成果和人工验收 | 验证同项目跨视图交接、去重、布局冲突、失权与旧对象显式映射 |
| T12 · 个人规划接续 | [preview.10](../archive/v2/v2.9/chatgpt-project-preview.md) 已离线联测个人项目规划、采纳与保存、文件快照、取消续办、单次交付与独立验收。云端响应为合成数据 | 真实套餐推理、项目资料空间选版与知识授权仍待验收 |
| T13 · 个人多步执行 | [preview.12](../archive/v2/v2.9/chatgpt-loop-preview.md) 在独立授权范围内逐轮选择工具，离线联测覆盖统计反馈、终止、持久去重、核验和人工验收 | 用真实套餐检查模型动作格式、决策效果、计量与授权到期行为 |
| 画布工作台 · 本机工具发现 | [preview.11 本机专项](../archive/v2/v2.9/tool-discovery-preview.md) 曾以本机模型验证清单统计和覆盖修复，模型包现已停用。脚本控制前台焦点和授权弹窗，使用临时库验证插件撤回和一次性保存 | 真实用户授权体验、项目任务接续、其他插件的权限与失败处理仍需独立验收 |

## 5 如何更新一项能力

1. 从本页找到场景和 AD 编号，回查原始断言。若同一组场景进度分化，拆成多行，保留各自的原编号。修订设计时同时更新[决策记录](architecture-decisions.md)和[当前架构](architecture-current.md)。
2. 将实现链接到实际入口，将结果链接到可复核的记录。记录应包含场景与阶段、代码和平台版本、授权范围、环境与夹具、预期和观测值、清理结果、结论及复核角色。只收录脱敏引用。工程验收按[实验与判定规则](../v2/phase-2/acceptance.md#1-实验条件与判定方式)执行。
3. 标清本次通过的具体范围、仍然关闭的动作及重验条件。只读检查、替身、界面演示、拒绝用例和真实成功用例分别登记。引擎、镜像、策略或后端变化后，重新核对受影响的场景。

**如何读现有记录。** [v2.7.2 测试摘要](../archive/v2/phase-1/plugin-preview-272.md#复验)记录当时的 101 项 Rust 测试与桌面预览验证。这是实现测试的数量，与本页按需求划分的场景编号没有一一对应关系。不能据此计算架构完成率。
