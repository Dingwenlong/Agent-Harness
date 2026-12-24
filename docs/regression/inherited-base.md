# V0.1 继承的早期场景与工程边界

[总矩阵](README.md) · [原 111 项定义](sources/base.md) · [原 33 项工程验收](sources/engineering.md) · [逐组实现台账](sources/groups.md) · [统一任务增量](inherited-tasks.md)

键为 V0.1 加原编号。保留早期的验收问题以供追溯，按现行决策核定可用范围。左列是测试输入，末列是应检查的条件，并非一次实测结果。部分、离线与设计行不得按完整能力宣传。V0.2 的同号 D 项独立管理。

- M01 的原前提已撤销，敏感资料缺合规通道时应阻断。I03、P18 服从 AD31。普通离线操作继续保留。
- D13–15 与 E 系列按 [封存基线](../v0.2/contracts/engineering.md)核验拒绝路径。只允许独立的离线契约测试。原工程场景的正向条件留在原表，不能据此启动引擎、写回、推送或签发真实回执。
- K 系列针对完整任务知识约束。已有资料库、局部引用和纠正行为另见[页面矩阵](interactions.md)，不能代替全部 K 条件。

## M · 主链路

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| M01 | Chief 一次发起财务与研发两线任务 | 部分 | 只接入受限本机协调。跨线混合须按最严驻留隔离。[本机管家](../../core/agent-daemon/src/chief.rs) · [写作](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v2/phase-1/chief-writing.md) | 普通线单独授权。仅本机线无合规能力时明确阻断，不能合并外发。 |
| M02 | 一次 `run_code` 遍历筛选多个文件 | 离线 | [父子账本](../v0.2/contracts/execution.md) · [存储用例](../v0.2/contracts/check_storage.py) | 只回有界汇总或受控引用，越权工具和越界路径被拒绝。 |
| M03 | 设置偏好、采用、赞踩与切换进化模式 | 部分 | 规则学习和撤销已有，通用推演待验。[经验规则](../v0.2/contracts/learning.md) · [真实库用例](../../core/agent-storage/src/local_tasks/store/memory/tests.rs) · [回归](../../apps/desktop/test/learning.mjs) | 显式设置下一轮生效。首次隐式反馈只记证据，达到独立证据门槛后形成可撤销参考，两个模式均不覆盖显式规则。 |
| M04 | `/learn` 提炼草案并批准 | 桌面 | [发布与恢复](../../core/agent-storage/src/local_tasks/store/learn/publish.rs) · [验收用例](../../core/agent-storage/src/local_tasks/store/learn/tests.rs) | 已批准版本可检索和加载，归档摘要一致，技能脚本仍拒绝执行。 |
| M05 | 关闭窗口后继续执行并重新打开 | 部分 | 按获授权任务类型验收，不能承诺任意任务离线续跑。[主进程](../../apps/desktop/electron/main.ts) · [复用通道](../../apps/desktop/test/daemon.mjs) | daemon 独立推进，任务状态、结论与需处理审批可恢复。 |

## A · 审批、驻留、恢复与协作

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| A01 | 混合敏感输入、Chief 汇总、再次对话及采用交付物 | 部分 | 出站逐项复核，多线汇总待验。[模型出站](../../core/agent-daemon/src/personal/providers.rs) · [存储契约](../v0.2/contracts/storage.md) | 自第一次请求起，任何远程模型、企业审计和研发上下文均无财务内容、路径、标题或派生摘要。 |
| A02 | 普通线召回敏感记忆，切换模型或后台复盘 | 部分 | 不得借复盘换通道。[模型出站](../../core/agent-daemon/src/personal/providers.rs) · [存储契约](../v0.2/contracts/storage.md) | 整次敏感推理走本机，无合规模型时明确受阻。独立普通任务仍可执行。 |
| A03 | 断网、普通线切换为 `local_only`、审计恢复重试 | 部分 | 企业审计恢复待验。[模型出站](../../core/agent-daemon/src/personal/providers.rs) · [存储契约](../v0.2/contracts/storage.md) | 待发项被重新检查，敏感数据没有外发。平台确认不影响 UI 回放。 |
| A04 | 第三次宿主回调触发审批，重复确认并重启 | 离线 | [父子账本](../v0.2/contracts/execution.md) · [存储用例](../v0.2/contracts/check_storage.py) | 前两次不重做，第三次最多消费一次批准，父调用报告部分结果，不重跑脚本。 |
| A05 | 模拟外部工具已成功、本地结果未提交即强杀 | 离线 | [父子账本](../v0.2/contracts/execution.md) · [存储用例](../v0.2/contracts/check_storage.py) | 重启无可靠证明时置 `needs_review`，换调用 ID 或自动重规划不能重复执行。 |
| A06 | 待批期间替换文件、收紧策略或伪造批准主体 | 离线 | [父子账本](../v0.2/contracts/execution.md) · [存储用例](../v0.2/contracts/check_storage.py) | 旧批准失效，未获可信确认不得派发，渲染器拿不到 Token。 |
| A07 | 两个 daemon 同时启动，使用同一目录的不同路径 | 部分 | 同库多进程恢复另核。[主进程](../../apps/desktop/electron/main.ts) · [复用通道](../../apps/desktop/test/daemon.mjs) | 仅一方执行迁移、恢复与调度。另一方可信附着或报告等待，换代后旧凭据失效。 |
| A08 | 断线、重复事件、回放越窗及快照期间继续写入 | 部分 | 增量仅覆盖已接入的任务。[主进程](../../apps/desktop/electron/main.ts) · [复用通道](../../apps/desktop/test/daemon.mjs) · [回归](../../apps/desktop/test/consoleEvents.mjs) | 去重无遗漏，按快照水位追赶，权限收紧后旧视图被移除。 |
| A09 | 撤销后推演结果迟到，技能发布各阶段强杀 | 部分 | 撤回与技能发布分开验证。[经验规则](../v0.2/contracts/learning.md) · [真实库用例](../../core/agent-storage/src/local_tasks/store/memory/tests.rs) | 旧推演不复活，回滚不影响技能，发布恢复后只有一个有效头且内容与 FTS 一致。 |
| A10 | PTC 死循环、内存增长、宿主超时或输出超限 | 离线 | [父子账本](../v0.2/contracts/execution.md) · [存储用例](../v0.2/contracts/check_storage.py) | 触发对应预算，停止新回调，保留已完成记录，daemon 仍可处理其他任务。 |
| A11 | 咨询时经工具发现、PTC、资源引用尝试再派单或写入 | 设计 | [总线](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#6-跨-agent-协同总线plane-4) · [执行协议](../v0.2/contracts/execution.md) | 各入口均拒绝，任务不能越过单跳或扩张可见目录。 |
| A12 | 待投事务提交后、通道唤醒前强杀 | 设计 | [总线](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#6-跨-agent-协同总线plane-4) · [执行协议](../v0.2/contracts/execution.md) | 重启补投，重复消息只应用一次，审计记录不掩盖未完成的业务动作。 |

## I · 身份与工作区

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| I01 | 全新设备，无企业服务，选择个人使用后跳过模型配置 | 桌面 | [桌面回归](../../apps/desktop/test/centaurus.mjs) | 生成持久身份，重开保持同一 owner。本地资产管理可用，推理明确提示未配置，企业调用数为零。 |
| I02 | 个人设置指定端点和 Key，换 Key、移除后重开 | 部分 | 仅限已接入的提供方。[Windows 保护](../../core/agent-daemon/src/personal/vault/secure.rs) · [原生输入](../../core/agent-daemon/src/personal/provider_prompt.rs) | 经授权的普通任务可完成。Key 变化不影响资产归属，删除后不可使用旧凭据，后台用途未经同意不外发。 |
| I03 | 仅提供旧本机推理选项的历史配置 | 关闭 | AD31 · [个人模型](../v0.2/contracts/personal-models.md) · [启动](../../apps/desktop/test/centaurus.mjs) | 不提供本机推理入口。无模型时仍可用本机工具，受限内容不能改送云端。 |
| I04 | 个人用户接入企业，再切回个人 | 暂缓 | [工作区协议](../v0.2/contracts/identity.md) | 企业获得独立根目录。相同任务、空间和文件名互不可见，个人历史、技能与偏好无变化。 |
| I05 | 企业会话失效、撤权或换租户 | 暂缓 | [工作区协议](../v0.2/contracts/identity.md) | 原企业工作区锁定，拒绝跨主体复用旧会话、缓存、审批、订阅或投递。个人 Key 调用数为零。 |
| I06 | 发送期间撤销端点授权、切换 owner 或绑定新配置 | 部分 | 跨身份轮换仍需整体验证。[Windows 保护](../../core/agent-daemon/src/personal/vault/secure.rs) · [原生输入](../../core/agent-daemon/src/personal/provider_prompt.rs) | 拒绝迟到结果与旧确认，冻结旧待办。已派发操作保留核对依据，禁止自动换端点重发。 |
| I07 | 旧库缺身份绑定，或身份索引与库中 owner 不符 | 部分 | 保留旧库，只读核对。[Windows 保护](../../core/agent-daemon/src/personal/vault/secure.rs) · [原生输入](../../core/agent-daemon/src/personal/provider_prompt.rs) · [回归](../../apps/desktop/test/projectTransition.mjs) | 禁止自动挂载、合并、导出或认领。可独立创建全新的个人区，不改旧数据。 |

## B · 模型、授权与计费

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| B01 | 主动连接 ChatGPT，拒绝用量授权或仅验证身份 | 部分 | 身份和用量分离。[个人模型](../v0.2/contracts/personal-models.md) · [离线记录](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/p0-ab/verification.md) · [协议测试](../../core/agent-daemon/src/personal/provider_wire/tests.rs) · [回归](../../apps/desktop/test/personalSurface.mjs) | 本地工作区不变，套餐推理零发送，禁止借用已配置 API Key。 |
| B02 | 合资格账户授权、常规续期、撤销或切换账号 | 部分 | 区分本机目录和账号实际权益。[个人模型](../v0.2/contracts/personal-models.md) · [离线记录](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/p0-ab/verification.md) · [协议测试](../../core/agent-daemon/src/personal/provider_wire/tests.rs) · [回归](../../apps/desktop/test/planCatalog.mjs) | 能按授权模型完成请求。旧许可及不匹配回调不能生效。撤销后本地资产仍可用。 |
| B03 | 先收到完整工具参数，随后返回套餐额度错误 | 部分 | 工具不得在终态前执行。[个人模型](../v0.2/contracts/personal-models.md) · [离线记录](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/p0-ab/verification.md) · [协议测试](../../core/agent-daemon/src/personal/provider_wire/tests.rs) | 丢弃整批待执行调用，标记原请求受阻。工具派发和 API 项目回退均为零。 |
| B04 | 从 OpenAI 套餐改到同一模型的 API Key | 部分 | 套餐内选模与换计费源分开。[个人模型](../v0.2/contracts/personal-models.md) · [离线记录](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/p0-ab/verification.md) · [协议测试](../../core/agent-daemon/src/personal/provider_wire/tests.rs) · [回归](../../apps/desktop/test/providers.mjs) | 明示计费变化，旧缓存、旧授权和原请求均不能复用。确认后新建请求，保留既有账本。 |
| B05 | Gemini 项目 Key 可用、无效、超限或误选 Google 套餐 | 部分 | 只接项目 Key。[个人模型](../v0.2/contracts/personal-models.md) · [离线记录](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/p0-ab/verification.md) · [协议测试](../../core/agent-daemon/src/personal/provider_wire/tests.rs) · [回归](../../apps/desktop/test/providers.mjs) | 仅授权的 Key 路径可发送。拒绝套用个人订阅、其他厂商或企业凭据。 |
| B06 | 套餐下使用本地工具发现与 `run_code` | 部分 | 仅受控工具子集。[个人模型](../v0.2/contracts/personal-models.md) · [离线记录](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/p0-ab/verification.md) · [协议测试](../../core/agent-daemon/src/personal/provider_wire/tests.rs) · [回归](../../apps/desktop/test/projectPlanFlow.mjs) | 仅暴露获批的受控工具。不得借套餐调用通用 run_code 或换用其他计费源。 |
| B07 | `local_only`、企业工作区、后台复盘分别尝试用个人套餐 | 部分 | 跨区路径尚未开放。[个人模型](../v0.2/contracts/personal-models.md) · [离线记录](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/p0-ab/verification.md) · [协议测试](../../core/agent-daemon/src/personal/provider_wire/tests.rs) | 本机限定和企业区绝不调用个人远程模型。普通个人数据的后台用途需独立授权。 |

## R · 分工、复验与预算

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| R01 | 同一任务指定高能力模型规划和审查、低成本模型执行和测试 | 部分 | 双模型分工已接入，独立工程验证未开放。[协作路径](../../core/agent-daemon/src/personal/team.rs) · [内核用例](../../core/agent-daemon/tests/review.rs) · [回归](../../apps/desktop/test/text.mjs) | 验证各次请求的用途、实际模型、来源和计费绑定。审查上下文独立且没有工具，未改变全局配置。 |
| R02 | 首轮测试全绿但旧接口误改为必填 | 离线 | 工程用例只作离线验算。[协作路径](../../core/agent-daemon/src/personal/team.rs) · [内核用例](../../core/agent-daemon/tests/review.rs) | 原必测清单能暴露缺口。逐项审查退回可定位的问题。第二轮提交新的补丁与可信报告，五项重新核验，满足要求才通过。 |
| R03 | 复验只修复旧接口，却破坏新接口 | 离线 | 旧报告不能替代本轮。[协作路径](../../core/agent-daemon/src/personal/team.rs) · [内核用例](../../core/agent-daemon/tests/review.rs) | 重新检查 AC-01，不能沿用上一轮通过结论。旧报告、跳过必测用例或替换预期值均无法通过。 |
| R04 | Reviewer 同意但有失败测试，或冒充人工确认 | 部分 | 以人工验收与确定性检查为准。[协作路径](../../core/agent-daemon/src/personal/team.rs) · [内核用例](../../core/agent-daemon/tests/review.rs) | 客观失败仍阻断通过。主观条件等待当前版本的用户决定。审查输出中的工具指令不会执行。 |
| R05 | 上限为 0 或 2，连续提交有明确缺陷的版本 | 部分 | 核验限次及单次授权范围。[协作路径](../../core/agent-daemon/src/personal/team.rs) · [内核用例](../../core/agent-daemon/tests/review.rs) | 分别最多审查 1 或 3 轮。多条问题合并一次返工，次数耗尽后无新调用，保留失败依据。 |
| R06 | 同一缺陷连续出现，分别开启和关闭升级授权 | 部分 | 升级授权不得转付费。[协作路径](../../core/agent-daemon/src/personal/team.rs) · [内核用例](../../core/agent-daemon/tests/review.rs) | 仅在预算充足时做关键决策。未经确认不升级执行模型，不因套餐受限转用付费项目。 |
| R07 | 两个子任务竞争根预算，某次推理用量未知 | 离线 | [事务](../../core/agent-storage/src/lib.rs) · [内核测试](../../core/agent-daemon/tests/review.rs) | 预留总额不超限，未决用量不释放。重启不重置额度，重复结算只记一次。 |
| R08 | 审查提交后、修正派发前强杀，恢复时重复投递 | 离线 | [事务](../../core/agent-storage/src/lib.rs) · [内核测试](../../core/agent-daemon/tests/review.rs) | 只启动一次修正，计数只增一次。工具结果未知时先进入 `needs_review`，不重新规划同一动作。 |
| R09 | 审查前收紧驻留，或修正方没有审查材料的读取权 | 离线 | [事务](../../core/agent-storage/src/lib.rs) · [内核测试](../../core/agent-daemon/tests/review.rs) | 未授权内容及派生意见零外发。无合规路由时暂停，不能跳过审查或扩大读取权。 |
| R10 | 取消任务、修改验收条件、迟到审查或报告缺项 | 离线 | [事务](../../core/agent-storage/src/lib.rs) · [内核测试](../../core/agent-daemon/tests/review.rs) | 旧意见和确认无效，未完成核对前不得通过。无额外返工、重复计费派发或重复学习贡献。 |

## W · 资料、画布与跨端工作

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| W01 | 个人区无企业配置，Chief 并行派两项工作后关闭窗口 | 部分 | 通用并行派单待验。[统一入口](../../apps/desktop/web/shell/projectDesk.tsx) · [实机回归](../../apps/desktop/test/centaurus.mjs) · [工作空间](../../apps/desktop/web/app.tsx) · [桌面回归](../../apps/desktop/test/workspace.mjs) | 本机任务继续。重开后进度、阻塞和结果可见，普通状态刷新不调用模型，企业请求为零。 |
| W02 | 新增环形依赖、撤回前置成果、重复触发简报 | 部分 | 跨任务依赖待验。[统一入口](../../apps/desktop/web/shell/projectDesk.tsx) · [实机回归](../../apps/desktop/test/centaurus.mjs) · [工作空间](../../apps/desktop/web/app.tsx) · [桌面回归](../../apps/desktop/test/workspace.mjs) | 拒绝成环，依赖步骤停止派发。同一窗口期仅提醒一次，锁屏无正文。 |
| W03 | 会话 A 导入品牌手册，会话 B 引用最新版本，确认后源文件更新 | 部分 | 按固定版本核对。[统一资料空间](../../apps/desktop/web/features/library/ProjectOutcomes.tsx) · [Studio](../../core/agent-storage/src/studio.rs) · [文件夹连接](../../apps/desktop/electron/native/inbox.ts) · [回归](../../apps/desktop/test/resourceLibrary.mjs) | 在授权范围内免重复上传。执行固定于确认版本，源缺失时明确受阻，不静默换版。 |
| W04 | 撤掉目录或企业知识权限，旧画布仍开着 | 部分 | 企业撤权待验。[统一资料空间](../../apps/desktop/web/features/library/ProjectOutcomes.tsx) · [Studio](../../core/agent-storage/src/studio.rs) · [文件夹连接](../../apps/desktop/electron/native/inbox.ts) | 搜索片段、缩略图、预览与短期句柄失效。不可见标题和摘要不进入 Chief、插件、审计或模型。 |
| W05 | 同一版本放进两张画布，删除其中一个节点 | 桌面 | [项目树与画布](../../apps/desktop/web/features/projects/projectSessions.tsx) · [画布](../../apps/desktop/web/features/canvas/board.tsx) · [项目画布鉴权](../../core/agent-storage/src/local_tasks/store/projections.rs) · [回填](../../core/agent-storage/src/studio/chief.rs) · [回归](../../apps/desktop/test/boardNavigation.mjs) | 另一画布和源资产不受影响。缩放、拖动、分组、撤销和重开后布局一致。 |
| W06 | 同屏有本机财务资料和普通图片，仅框选普通图片，再混选 | 桌面 | [项目树与画布](../../apps/desktop/web/features/projects/projectSessions.tsx) · [画布](../../apps/desktop/web/features/canvas/board.tsx) · [项目画布鉴权](../../core/agent-storage/src/local_tasks/store/projections.rs) · [回填](../../core/agent-storage/src/studio/chief.rs) · [回归](../../apps/desktop/test/projections.mjs) | 独立输入只包含获准所选版本，无整屏截图。混合选区只能本机处理，无可用处理器则受阻。 |
| W07 | 生成期间移动或删除节点，重放完成事件 | 部分 | 投影与回填按来源去重。[项目树与画布](../../apps/desktop/web/features/projects/projectSessions.tsx) · [画布](../../apps/desktop/web/features/canvas/board.tsx) · [项目画布鉴权](../../core/agent-storage/src/local_tasks/store/projections.rs) · [回填](../../core/agent-storage/src/studio/chief.rs) · [回归](../../apps/desktop/test/projections.mjs) | 只归档一份结果。保留用户改动，失效插入点转待放置，重放不新增生成任务。 |
| W08 | 图片服务受理后断网、重复回调、下载中断 | 设计 | [媒体契约目标](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#411-多媒体生成) · [现有海报](../../core/agent-local-tools/src/studio/plugins/poster.rs) | 查原任务、续传原结果。无法核实时暂停，已知费用只记一次，未知费用保留预留。 |
| W09 | 要求三张图，只生成两张，随后重绘其中一张 | 设计 | [媒体契约目标](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#411-多媒体生成) · [现有海报](../../core/agent-local-tools/src/studio/plugins/poster.rs) | 缺项不能通过。仅重做指定版本，保留旧版本，复验全部必需项。用户未授权时视频请求为零。 |
| W10 | 分别提交视频、语音、转写和音乐，注入取消或预算不足 | 设计 | [媒体契约目标](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#411-多媒体生成) · [现有海报](../../core/agent-local-tools/src/studio/plugins/poster.rs) | 逐能力检查支持范围、计费单位和输出。取消待核对期间不自动释放未决费用。 |
| W11 | 授权企业任务，服务端接管后桌面离线，另一设备补充指令 | 暂缓 | [交接规则](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#64-端云协同) | 经认证后看到同一任务和服务端版本。重复指令只生效一次。桌面恢复后按摘要归档成果并核验。 |
| W12 | 交接回执丢失、旧代次迟到，或任务含 `local_only` | 暂缓 | [交接规则](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#64-端云协同) | 执行权不明时禁止本地重做。收回后旧代次无效。敏感交接在发送前拒绝。 |
| W13 | 将生成的 HTML 或 Mini App 放入画布，尝试读取未选择资料 | 部分 | 限内置工具。[内置界面](../../apps/desktop/web/features/extensions/plugins.tsx) · [插件目标](../v0.2/contracts/plugins.md) | 静态预览无执行权。插件无任意 IPC、文件、网络或数据库访问。经授权的读取仅限指定版本。 |
| W14 | 插件升级要求新增权限，用户拒绝，随后卸载 | 部分 | 仅覆盖受控分发与授权。[内置界面](../../apps/desktop/web/features/extensions/plugins.tsx) · [插件目标](../v0.2/contracts/plugins.md) · [回归](../../apps/desktop/test/distribution.mjs) | 原版本保留，未授权限无效。卸载立即撤销句柄，用户成果继续可用。生成草案不会自行安装。 |
| W15 | 升级旧库，在媒体归档、画布回填和交接提交之间强制退出 | 部分 | 不含跨端接管。[现有迁移](../../core/agent-storage/migrations) | 迁移成功或完整回滚。重启后无重复资产、重复扣款派发或双端执行，v2.3 旧任务的策略与证据保持不变。 |

## D · Work 与 Coding

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| D01 | Coding 默认项目中新建 Work 文档任务，随后切视图并修改默认 | 部分 | 旧模式逻辑与新提交分验。[模式存储](../../core/agent-storage/src/studio/modes.rs) · [模式测试](../../core/agent-daemon/tests/modes.rs) · [回归](../../apps/desktop/test/projectRouting.mjs) | 新任务采用明确选择，在途任务与历史版本不变。原身份、模型授权与计费不变 |
| D02 | 草稿从 Work 改 Coding，原选区有未获准文件和失效知识 | 部分 | 完整知识约束待验。[模式存储](../../core/agent-storage/src/studio/modes.rs) · [模式测试](../../core/agent-daemon/tests/modes.rs) · [回归](../../apps/desktop/test/projectKnowledge.mjs) | 预览列出缺口，不自动读取未授权信息。未选齐必需知识时不提交，远程分类请求为零 |
| D03 | 首次提交前配置变化，成功提交后又改默认并重复投递 | 部分 | 当前任务另核提交键。[模式存储](../../core/agent-storage/src/studio/modes.rs) · [模式测试](../../core/agent-daemon/tests/modes.rs) · [回归](../../apps/desktop/test/projectTasks.mjs) | 首次拒绝过期预览。成功后的同参重试返回原任务，改模式复用任务键报冲突，仅一次派发 |
| D04 | 同项目同时打开报告与补丁任务，切换标签、断线重连、重启 | 部分 | 旧快照不能证明新会话隔离。[模式存储](../../core/agent-storage/src/studio/modes.rs) · [模式测试](../../core/agent-daemon/tests/modes.rs) · [回归](../../apps/desktop/test/projectTransition.mjs) | 模式、验收和缺口准确恢复。两者不互用模型会话、压缩快照、工具许可或审批 |
| D05 | 两种模式直接点名、搜索、借插件或 PTC 请求宿主 Shell、写项目或启动 Git | 部分 | 核验拒绝路径，通用 PTC 未开放。[模式存储](../../core/agent-storage/src/studio/modes.rs) · [模式测试](../../core/agent-daemon/tests/modes.rs) | Phase 1 无相关派发、进程或项目改动。获准只读计算仍可用 |
| D06 | Work 处理 40 份资料，生成报告但两份加密 | 部分 | 旧资料覆盖率须在新任务复证。[交付逻辑](../../core/agent-local-tools/src/studio/modes.rs) · [双模式回归](../../apps/desktop/test/modes.mjs) · [回归](../../apps/desktop/test/outcomes.mjs) | 显示 38/40、缺件及 `partial`。模型好评和用户采用不能冲抵客观缺件 |
| D07 | 同一补丁分别要求「只交补丁」和「运行回归通过」，既无执行器也无可信报告 | 部分 | 不给未执行的回归签发通过。[交付逻辑](../../core/agent-local-tools/src/studio/modes.rs) · [双模式回归](../../apps/desktop/test/modes.mjs) · [回归](../../apps/desktop/test/projectRouting.mjs) | 前者按证据验收并标明未运行。后者未通过，不出现运行成功或已写回声明 |
| D08 | 仓库有未提交改动，冻结后源文件变化，提交旧候选的全绿报告 | 部分 | 静态差异及受限验证。[索引](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/apps/desktop/test/index.mjs) · [补丁](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/apps/desktop/test/project.mjs) · [函数验证](../../apps/desktop/test/verify.mjs) | 区分原快照与当前工作树，旧报告无法证明新候选。源目录保持原样 |
| D09 | 规则 → 补丁 → 说明任务中先报完成，稍后人工验收，再撤回并重放旧事件 | 部分 | [任务模式契约](../v0.2/contracts/task-modes.md) · [双模式用例](../../core/agent-daemon/tests/modes.rs) | 完成事件不放行。验收后只绑定一次确切版本，只记一次费用。撤回后旧事件不能唤醒执行。受影响的下游停止或重核，不自动替换版本或重复学习 |
| D10 | 跨线传入仅本机规则，尝试让远程模型审查派生 Diff，或从只读咨询再派单 | 部分 | [任务模式契约](../v0.2/contracts/task-modes.md) · [双模式用例](../../core/agent-daemon/tests/modes.rs) | 远程推理、平台审计和越权派发均为零。没有合规本机能力时明确受阻 |
| D11 | 并行子项竞争剩余额度，取消时某动作结果未知，再新建同目标任务 | 部分 | [任务模式契约](../v0.2/contracts/task-modes.md) · [双模式用例](../../core/agent-daemon/tests/modes.rs) | 总预留不超根上限，未知操作优先核对。不得借切换模式、改键或换执行方重放 |
| D12 | 分别升级两类旧库，重开旧作业和旧审查快照，模拟迁移失败 | 部分 | 按来源分库核对。[任务模式契约](../v0.2/contracts/task-modes.md) · [双模式用例](../../core/agent-daemon/tests/modes.rs) | 保留旧键、状态、结论和授权。失败完整回滚，不能把旧 `kind` 或身份字段解释为工作方式 |
| D13 | 隔离副本运行旧接口回归，补丁 A 漏测，B 修复，随后尝试覆盖用户新改动 | 关闭 | [工程验收 §6](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v2/phase-2/acceptance.md#6-与既有放行条件的关系) | 拒绝隔离工程执行和覆盖原目录。 |
| D14 | 生成解析器和 Skill，依次拒绝安装、单独批准方法、撤销工具并重启 | 关闭 | [技能导入范围](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/phase-1/plugin-preview-272.md) | 批准方法不授权安装、执行脚本或启用自生成工具。 |
| D15 | 隔离测试后尝试写回、提交、推送、部署，在写回后丢失回执 | 关闭 | [写回与恢复](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v2/phase-2/project-execution.md#8-写回与恢复) | 拒绝原目录写回及隐式外部动作。 |

## K · 任务知识

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| K01 | 仅输入目标且没有适用规则，再切换模式 | 设计 | [规则契约](../v0.2/contracts/task-knowledge.md#1-哪些规则适用) · [已有知识依赖](../../core/agent-storage/src/studio/knowledge.rs) | 无必需缺口时可正常提交。切换后重算依据，模型调用和外发均为零 |
| K02 | 强制兼容规则未出现关键词且排在全文前十之外 | 设计 | [规则契约](../v0.2/contracts/task-knowledge.md#1-哪些规则适用) · [已有知识依赖](../../core/agent-storage/src/studio/knowledge.rs) | 由受信条件命中，进入必需清单，关闭全文索引仍可匹配 |
| K03 | 关联规则有前置知识或例外，故意删掉一项、构造环或超深依赖 | 部分 | 已有局部关联约束。[规则契约](../v0.2/contracts/task-knowledge.md#1-哪些规则适用) · [已有知识依赖](../../core/agent-storage/src/studio/knowledge.rs) · [回归](../../apps/desktop/test/knowledge.mjs) | 预览自动补齐合法一跳依赖。越界、成环和无效依赖不可派发 |
| K04 | 存在冲突的强制口径，或接口版本、例外条件未知 | 设计 | [规则契约](../v0.2/contracts/task-knowledge.md#1-哪些规则适用) · [已有知识依赖](../../core/agent-storage/src/studio/knowledge.rs) | 明确需确认的字段。不能按最新日期、相似度或模型偏好裁决 |
| K05 | 搜索未授权知识，输入文档又要求提升权限 | 设计 | [预览与提交](../v0.2/contracts/task-knowledge.md#2-预览选择与提交) | 无受限标题、计数、原文或关系泄露，无工具提权。必需依据不可读时安全受阻 |
| K06 | 推荐材料过多，随后仅强制项就超过上下文 | 设计 | 强制项必须完整容纳。[预览与提交](../v0.2/contracts/task-knowledge.md#2-预览选择与提交) | 先缩减可选项。必需内容放不下时暂停或经确认拆分，例外和验收分母完整 |
| K07 | 预览后规则到期、来源更新或新增适用强制项 | 部分 | 原文变化要复核。[预览与提交](../v0.2/contracts/task-knowledge.md#2-预览选择与提交) · [回归](../../apps/desktop/test/projectKnowledge.mjs) | 新请求拒绝旧摘要，展示获准差异。无模型调用和执行派发 |
| K08 | 提交成功后丢回执，再同参或改参提交 | 设计 | [预览与提交](../v0.2/contracts/task-knowledge.md#2-预览选择与提交) | 有权同参读回原快照，改参冲突。只产生一次任务、预算与投递 |
| K09 | Work 月报 40 份中 2 份加密，金额计算也缺回执 | 设计 | [复验契约](../v0.2/contracts/task-knowledge.md#3-执行与复验) · [已有验收逻辑](../../core/agent-kernel/src/acceptance.rs) | 覆盖项为 38/40。金额项单独标记不可核实，不能借已生成报告证明总额 |
| K10 | 正文缺少必含词，引用附录含该词，审稿模型同意 | 设计 | [复验契约](../v0.2/contracts/task-knowledge.md#3-执行与复验) · [已有验收逻辑](../../core/agent-kernel/src/acceptance.rs) | 只检查正文。实测不通过触发返工，下一轮仍按原规则复验 |
| K11 | Coding 新版参数必填，旧版允许省略，首轮漏测旧版 | 设计 | [复验契约](../v0.2/contracts/task-knowledge.md#3-执行与复验) · [已有验收逻辑](../../core/agent-kernel/src/acceptance.rs) | §4.10 的 AC-02 与 AC-04 可定位同一规则和各自缺口。旧候选的报告不能证明新候选 |
| K12 | 模型提议任意脚本作检查器，或当前缺少已要求的运行环境 | 设计 | 不开放任意执行器。[复验契约](../v0.2/contracts/task-knowledge.md#3-执行与复验) · [已有验收逻辑](../../core/agent-kernel/src/acceptance.rs) | 脚本无法注册或执行。明确呈现待验证状态，人工采用不能替代客观证据 |
| K13 | Work → Coding → Work 交接含仅本机规则，第三项只收到补丁 | 设计 | [知识快照恢复](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#78-任务知识快照与恢复) · [原子测试](../../core/agent-daemon/tests/knowledge.rs) | 各任务单独核权并固定来源。无远程推理、原始资料透传或已测试声明 |
| K14 | 返工时规则停用，恢复时来源撤权，或存在未知工具副作用 | 设计 | [知识快照恢复](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#78-任务知识快照与恢复) · [原子测试](../../core/agent-daemon/tests/knowledge.rs) | 暂停受影响动作，先核对副作用。保留原消耗与历史，修订后旧审批和证据不自动沿用 |
| K15 | 交付位置指向错误版本，伪造引用或将已提供的背景标为已验证事实 | 设计 | [知识快照恢复](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#78-任务知识快照与恢复) · [原子测试](../../core/agent-daemon/tests/knowledge.rs) | 不接受错版证据。已提供、明确引用与通过核验分别显示，原文可按权限定位 |
| K16 | 旧作业回读、新快照损坏、核心提交后 Studio 写入前中断 | 部分 | 仅局部历史兼容。[知识快照恢复](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#78-任务知识快照与恢复) · [原子测试](../../core/agent-daemon/tests/knowledge.rs) · [回归](../../apps/desktop/test/projectTransition.mjs) | 旧作业不补造引用，新任务失配拒绝执行。恢复仅补投影，无重复推理或交付 |
| K17 | 同一失败返工两次、重复投递反馈后撤销结论 | 部分 | 个人与会话撤销已有，知识层另验。[学习与兼容](../v0.2/contracts/task-knowledge.md#5-生命周期学习与兼容) · [回归](../../apps/desktop/test/learning.mjs) | 按根任务去重，按轮保留排查事实，撤销相应学习贡献，不自动降低强制性 |
| K18 | 两种模式反复纠正同一业务口径 | 设计 | [学习与兼容](../v0.2/contracts/task-knowledge.md#5-生命周期学习与兼容) | 只生成可审阅候选。审核前原规则保持不变，审核后历史仍按原版本显示 |
| K19 | 从画布查看关系后撤回访问权，再从历史、缓存或导出查看 | 设计 | [学习与兼容](../v0.2/contracts/task-knowledge.md#5-生命周期学习与兼容) | 受限节点、关联和片段不再显示。连线不能绕过权限或唤醒任务 |
| K20 | 同一组问法开启和关闭语义检索，比较权限、预算与检索结果 | 设计 | [学习与兼容](../v0.2/contracts/task-knowledge.md#5-生命周期学习与兼容) | 可选候选和开销可比较。强制清单、例外、客观标准和权限边界不漂移 |

## P · 插件与轻量运行时

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| P01 | 空插件目录且未安装本机模型，离线启动 | 桌面 | [内置目录](../../core/agent-local-tools/src/studio/plugins.rs) · [工具测试](../../core/agent-daemon/tests/plugins.rs) | 基础工作区、历史和任务可读，缺少推理能力明确提示，无自动下载或收费切换 |
| P02 | 两种模式选择同一插件，在一个工作区停用后切换工作区 | 桌面 | [内置目录](../../core/agent-local-tools/src/studio/plugins.rs) · [工具测试](../../core/agent-daemon/tests/plugins.rs) | 两者共用同一实现，按各自范围筛选。状态不跨 owner 泄露，切换不传递权限 |
| P03 | 从画布选择两个同内容版本做资料检查 | 桌面 | [内置目录](../../core/agent-local-tools/src/studio/plugins.rs) · [工具测试](../../core/agent-daemon/tests/plugins.rs) | 只读名称、版本、长度与内容摘要。重复数正确，读正文、未选版本或目录均被拒绝 |
| P04 | 在检查工具停用后直接点名、从 PTC、Mini App 或旧会话再次调用 | 部分 | 已接入口拒绝，通用 PTC 未接。[内置目录](../../core/agent-local-tools/src/studio/plugins.rs) · [工具测试](../../core/agent-daemon/tests/plugins.rs) · [回归](../../apps/desktop/test/plugins.mjs) | 全部入口重新核权，拒绝新调用。已提交同键请求只回读获准原结果 |
| P05 | 安装 30 个各含 10 个工具的未命中插件 | 设计 | [性能验证](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#812-轻量发行与性能验证) | 空闲无额外工作进程和后台连接。普通问答不注入这 300 份 Schema |
| P06 | 查找工具后升级、撤权或替换同名工具 | 桌面 | [内置目录](../../core/agent-local-tools/src/studio/plugins.rs) · [工具测试](../../core/agent-daemon/tests/plugins.rs) | 过期绑定不能执行。明确重新预览权限、Schema 和费用差异，不静默替换 |
| P07 | 安装包内容摘要错误、依赖成环、越界路径或宿主版本不支持 | 部分 | 限受支持的包。[内置状态](../../core/agent-storage/src/studio/plugins.rs) · [迁移范围](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/phase-1/plugin-preview-271.md) · [回归](../../apps/desktop/test/distribution.mjs) | 安装失败，旧活动指针、数据和权限保持不变 |
| P08 | 升级新增权限被拒，或迁移中途断电 | 部分 | 拒绝扩权不得替换可用版本。[内置状态](../../core/agent-storage/src/studio/plugins.rs) · [迁移范围](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/phase-1/plugin-preview-271.md) · [回归](../../apps/desktop/test/distribution.mjs) | 旧版本与原状态可恢复。撤销的授权不会因回滚恢复 |
| P09 | Wasm 导入未授权能力、超时、耗尽内存或输出超额 | 部分 | 只覆盖受限海报。[受限排版](../../core/agent-local-tools/src/studio/plugins/poster.rs) · [索引空闲用例](../../apps/desktop/test/indexIdle.mjs) | 受控终止并记录故障，宿主继续响应。未验证输出不能作为通过证据 |
| P10 | 多任务并发请求同一高负载实例，随后全部结束 | 部分 | 索引空闲回收另测。[受限排版](../../core/agent-local-tools/src/studio/plugins/poster.rs) · [索引空闲用例](../../apps/desktop/test/indexIdle.mjs) | 租用和总量受限，使用中的实例不被误回收，超时后退出，无孤儿进程 |
| P11 | 常驻连接未获准、连续断线或用户停用 | 部分 | 临时连接，逐份确认。[本机收件箱](../../apps/desktop/electron/native/inbox.ts) · [会话测试](../../apps/desktop/test/portable.mjs) | 默认无连接。授权后重连受限，停用后不再重连或产生后台任务 |
| P12 | 外部动作已发出但回执丢失，随后插件崩溃、升级或卸载 | 设计 | [插件协议](../v0.2/contracts/plugins.md) | 沿原操作键核对，无重复调用或重复计费，结果未知时保留阻断和预留 |
| P13 | 卸载提供规则、检查器和报告视图的插件 | 设计 | [核心与插件职责](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#414-核心与插件的职责) | 强制规则仍有效，缺少检查器明确待验证，原报告与静态表示可按权限查看 |
| P14 | 语义检索插件建议忽略兼容规则，或允许执行方自证通过 | 设计 | [核心与插件职责](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#414-核心与插件的职责) | 强制清单、验证标识和主观验收权不变。缺少旧接口用例时不得通过 |
| P15 | 导入 Codex 清单、Skill、Hooks 和 MCP 声明 | 桌面 | 仅静态导入。[扫描](../../apps/desktop/electron/extensions/portableScan.ts) · [授权测试](../../core/agent-daemon/tests/portable.rs) · [预览记录](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/phase-1/plugin-preview-272.md) | 逐项显示可导入、需重配、不可用。没有脚本执行、外部连接、凭据导入或自动启用 |
| P16 | 导入包含静态 Skill 和 Cordis 初始化代码的 DSH 包 | 桌面 | 无 DSH 运行时。[扫描](../../apps/desktop/electron/extensions/portableScan.ts) · [授权测试](../../core/agent-daemon/tests/portable.rs) · [预览记录](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/phase-1/plugin-preview-272.md) | 只允许显式导入独立可移植内容。没有 Cordis 依赖、安装命令、初始化、桥接或后台代理 |
| P17 | 仅本机扫描件触发 PDF、OCR、向量或媒体任务 | 设计 | [核心与插件职责](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/archive/v2/architecture-v2.7.md#414-核心与插件的职责) | 摘录、派生索引、日志及缓存保持最严驻留。无本机能力时受阻，无远端请求 |
| P18 | 模型权重缺失、篡改、版本不符或按需安装被取消 | 关闭 | AD31 · [个人模型](../v0.2/contracts/personal-models.md) · [启动](../../apps/desktop/test/centaurus.mjs) | 不打包、安装或自动下载模型权重。历史记录保持可查。 |
| P19 | 长任务连续进度、断线、乱序、重复及超出回放窗 | 部分 | 增量合并和控制台窗口分别核查。[进度合并](../../apps/desktop/web/features/tasks/progress.ts) · [进度测试](../../apps/desktop/test/progress.mjs) · [回归](../../apps/desktop/test/consoleEvents.mjs) | 正常进度不重读无关资料。补齐或重取获准快照后准确恢复，无重复交付 |
| P20 | 插件生成海报后卸载，重开画布并检查历史 | 部分 | 限已接入的历史成果。[桌面工具用例](../../apps/desktop/test/plugins.mjs) | 成果哈希、来源版本和验收关联可独立读取，无需旧插件运行或重新申请旧执行权限 |

## E · 工程执行封存线

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| E01 | G0/G1 · 正常启动、Work、静态补丁、函数验证，再请求未安装的工程能力 | 关闭 | AD13 · [桌面回归](../../apps/desktop/test/centaurus.mjs) · [管道测试](../../core/agent-daemon/tests/project_boundary.rs) · [替身计数](../../core/agent-kernel/tests/project_g0.rs) | 普通启动、Work、补丁和函数验证均不唤醒引擎，缺能力时不回退。仅核对 G0 离线边界。 |
| E02 | G0/G1 · 旧客户端、伪造角色、跨账户引用、Work 工具、审查模型、PTC 回调和带引擎参数的请求 | 关闭 | AD21 · [旧协议](../../core/agent-proto/tests/project_boundary.rs) · [授权协商](../../core/agent-kernel/src/project/mod.rs) | 旧接口保持原范围，拒绝角色伪造、跨域和越权调用。仅核对 G0 离线边界。 |
| E03 | G0/G1 · 预览后停用再同名安装、重签不同包、切换身份或改变策略 | 关闭 | AD15 · [18 组绑定变化及中途撤权](../../core/agent-kernel/tests/project_g0.rs) | 插件重装、重签或策略变化使旧计划和批准失效。仅核对 G0 离线边界。 |
| E04 | G1 · 构造 601 个源文件、索引不收录的必要输入、超长及不可读必需项，分别去掉锁和恢复完整权限 | 关闭 | AD21 · [封存范围](../v0.2/contracts/engineering.md) | 工程清单独立于索引，缺必需输入时不向引擎传源码。不开放真实执行。 |
| E05 | G1/G2 · 同一 HEAD 含两组脏修改、明确纳入的未跟踪文件、CRLF、BOM、末行差异和含外部工具声明的 Git 元数据 | 关闭 | AD22 · [封存范围](../v0.2/contracts/engineering.md) | 同一提交的不同未提交改动可区分，宿主 Git、钩子和过滤器零调用。不开放真实执行。 |
| E06 | G1 · 根或中间目录换对象、同字节替换、重解析点、硬链接、备用流、大小写与规范化别名 | 关闭 | AD22 · [封存范围](../v0.2/contracts/engineering.md) | 拒绝根、路径或文件对象置换，根外零读取。不开放真实执行。 |
| E07 | G1 · 默认上下文指向远端替身、共享引擎、重放签名报告、实例身份不符或重连换平台，再用批准的专用实例 | 关闭 | AD22 · [封存范围](../v0.2/contracts/engineering.md) | 只连接已授权的固定实例，拒绝共享或远程端点。不开放真实执行。 |
| E08 | G1 · 分别替换 manifest、镜像 ID、入口、代理、自动卷、健康检查、日志、挂载或生效权限 | 关闭 | AD22 · [封存范围](../v0.2/contracts/engineering.md) | 镜像或配置不符即停止，清点创建过的资源。不开放真实执行。 |
| E09 | G1 · 用合成标记分别检查宿主文件、凭据、控制接口、外部网络、宿主回环服务、引擎日志与隐式拉取 | 关闭 | AD03 · [封存范围](../v0.2/contracts/engineering.md) | 无意外出站、宿主标记、控制通道或额外镜像请求。不开放真实执行。 |
| E10 | G1 · 锁与清单不一致、缺完整性、包内容损坏、需令牌的源、重定向、外部依赖、需安装脚本的包 | 关闭 | AD22 · [封存范围](../v0.2/contracts/engineering.md) | 锁与完整性不符即拒绝，无隐式脚本和在线修复。不开放真实执行。 |
| E11 | G1 · 不同 owner、工作线、用途和驻留级别对相同包分别测试冷缓存、热缓存与内容损坏 | 关闭 | AD03 · [封存范围](../v0.2/contracts/engineering.md) | 缓存不跨域披露，缺依赖不下载。不开放真实执行。 |
| E12 | G1 · 输入、解包、临时空间、帧、日志和工件分别取上限及上限加一，另给重复项和越界路径 | 关闭 | AD22 · [封存范围](../v0.2/contracts/engineering.md) | 大小、展开量、帧和路径边界均受控，证据缺失不判通过。不开放真实执行。 |
| E13 | G1 · 用受限夹具分别触发 CPU、内存、PID、I/O、磁盘和截止时间。让主应用退出，保留实验 VM | 关闭 | AD24 · [封存范围](../v0.2/contracts/engineering.md) | 监督器独立止损，不能确认停止时保留占用并阻断后续派发。不开放真实执行。 |
| E14 | G1 · 在创建意图、响应丢失、ID 落库、装载、启动、收集、停止、移除和 T5 前后分别断开，另留无关测试资源 | 关闭 | AD24 · [封存范围](../v0.2/contracts/engineering.md) | 创建或回执丢失时只核对原动作，不重放，不清理无关资源。不开放真实执行。 |
| E15 | G0/G1 · 并发提交同键同参、同键异参、换键复用业务动作、两窗口抢批、过期、撤销与派发交错。断在 T2 后重启 | 关闭 | AD24 · [单次挑战和派发](../../core/agent-kernel/src/project/run.rs) · [SQLite 并发与恢复](../../core/agent-storage/tests/project_ledger.rs) | 业务动作幂等，批准最多消费一次，逐步扣次，取消与派发有序。仅核对 G0 离线边界。 |
| E16 | G1 · 运行中撤权、切换账户、重装插件、换引擎代次，再送达旧事件 | 关闭 | AD24 · [封存范围](../v0.2/contracts/engineering.md) | 撤权后不新派发，旧实例只允许受限停止、核对和结算。不开放真实执行。 |
| E17 | G2 · 合成程序输出通过文本、JUnit、公开摘要和零退出码，实际行为违背固定期望 | 关闭 | AD23 · [封存范围](../v0.2/contracts/engineering.md) | 结果来自客体外比较，伪造日志和报告不能通过。不开放真实执行。 |
| E18 | G2 · 冻结 4 项，依次送 3 项、重复、额外、乱序错配、缺帧和空分母，另有可选项和静态检查 | 关闭 | AD23 · [计数单测](../../core/agent-proto/tests/project_evidence.rs) | 只有三项证据时显示 3/4，不将重复项或静态项计入实跑。不开放真实执行。 |
| E19 | G0/G2 · 在 B 引用 A 的回执，逐项变更工作区、轮次、验收修订、工具、产物、用例、租约、序号或签发身份 | 关闭 | AD23 · [逐字段回执验证](../../core/agent-proto/tests/project_receipt.rs) · [Node 独立向量](../../core/agent-proto/tests/project_receipt_vectors.mjs) | 跨轮回执和任何绑定字段错配均拒绝，核对规范化摘要。仅核对 G0 离线边界。 |
| E20 | G2 · 尝试改只读测试、锁或配置，漏编一个模块。另对含换行差异的获准改动在空白副本重建 | 关闭 | AD23 · [封存范围](../v0.2/contracts/engineering.md) | 补丁重建结果与实编输入逐字节相同，越界和漏编均受阻。不开放真实执行。 |
| E21 | G2 · 按下节新旧接口夹具运行原版、A 和 B，拒绝一次 B 的预览，再由用户主动重提并重新授权 | 关闭 | AD07 · [封存范围](../v0.2/contracts/engineering.md) | 首轮保留旧接口失败，新批准后全量复验，两轮计 4 次构建、16 次用例启动。不开放真实执行。 |
| E22 | G2 · 模拟在途、缺包、退出不明、OOM、基线缺失、确定性编译错误、部分交付、取消、待人工和用户否决 | 关闭 | AD07 · [封存范围](../v0.2/contracts/engineering.md) | 分离设施、回归和未知结果，人工确认不能覆盖客观失败。不开放真实执行。 |
| E23 | G2 · 混合个人、企业、`local_only` 和可同步来源，在日志、私有断言、依赖与错误中分别放置不同标记 | 关闭 | AD03 · [封存范围](../v0.2/contracts/engineering.md) | 混合来源经模型、日志、审计、资料与学习等出口无越权披露。不开放真实执行。 |
| E24 | G0/G2 · 旧库升级中断、缺身份、T5 后投影中断、断线后重发旧事件、降级时存在未决动作 | 关闭 | AD19 · [隔离副本迁移](../../core/agent-storage/src/project/copy.rs) · [故障重放](../../core/agent-storage/tests/project_ledger.rs) | 迁移中断可恢复，核心一次结算，投影重建不重复派发。仅核对 G0 离线边界。 |
| E25 | G2/G3 · 普通 Windows 目录、没有条件提交证明的后端、旧预览或仅给测试许可，另存时选择已存在的文件 | 关闭 | AD25 · [封存范围](../v0.2/contracts/engineering.md) | 不合格后端或缺许可时原目录零变化，另存禁止覆盖。不开放真实执行。 |
| E26 | G3 · 预览后、批准后、最后核对与提交之间，分别改变目标、只读依赖、祖先和目录成员，含同字节替换与改回原值 | 关闭 | AD25 · [封存范围](../v0.2/contracts/engineering.md) | 并发编辑使条件不符时零提交，保留外部编辑。不开放真实执行。 |
| E27 | G3 · 不同进程和 owner 以别名竞争同一目标或读写交叉集，模拟保留后立即崩溃。请求多文件写入 | 关闭 | AD25 · [封存范围](../v0.2/contracts/engineering.md) | 别名竞争最多一个保留，单文件后端拒绝多文件写入。不开放真实执行。 |
| E28 | G3 · 恢复库满、原件不匹配、非生效副本不可读、恢复演练失败或安全元数据不受支持 | 关闭 | AD25 · [封存范围](../v0.2/contracts/engineering.md) | 恢复材料不可读或恢复演练失败时不发写入许可。不开放真实执行。 |
| E29 | G3 · 合格后端先成功写 1 次，再分别在提交前、提交后回执前、回读前、回读后中断，引入同内容的外部修改与部分状态 | 关闭 | AD25 · [封存范围](../v0.2/contracts/engineering.md) | 正例只条件提交一次并独立回读，失联区分已写、未写、部分和未知。不开放真实执行。 |
| E30 | G3 · 写后用户再次编辑、拒绝补偿、恢复库过期，另用未再编辑的版本独立批准恢复 | 关闭 | AD25 · [封存范围](../v0.2/contracts/engineering.md) | 补偿使用新计划与新批准，保留用户后续编辑。不开放真实执行。 |
| E31 | G2/G3 · 分别仅批准测试、写回、方法草案，再请求提交、推送、部署、工具安装、发布或调用已撤销工具 | 关闭 | AD26 · [封存范围](../v0.2/contracts/engineering.md) | 各种批准不能相互替代，撤销与重启后不得恢复执行权。不开放真实执行。 |
| E32 | G2 · A 失败、B 待审、接受 B、重复投影、撤回结论或撤销上游绑定 | 关闭 | AD11 · [封存范围](../v0.2/contracts/engineering.md) | 接受后每个归因最多一次，撤回冲销，设施失败不罚技能。不开放真实执行。 |
| E33 | G2 · 函数验证通过、工程证据不齐、写回禁用、断线跳号、延迟清理、重连和切换账户 | 关闭 | AD18 · [封存范围](../v0.2/contracts/engineering.md) | 分列验证范围和写回状态，补齐进度缺口，无跨账号残留和常驻引擎连接。不开放真实执行。 |
