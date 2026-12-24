# V0.1 统一任务、个人模型与工作面板回归

[总矩阵](README.md) · [原验收清单](sources/tasks.md) · [统一任务契约](../v0.2/contracts/task-space.md) · [安全评审](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/security-review.md)

保留原清单的 101 个编号，按前缀排列。下表依据工作区源码、测试断言与交互稿静态核对。「桌面」表示能找到对应实现，未表示本轮已运行或通过。「部分」列出已接入的子集。「原型」仅能走查合成样例。「设计」仅有契约。「暂缓」留待后续批次。「关闭」须维持能力关闭，相关检查是未来放行条件。

桌面沿用当前入口，旧名称按同一工作对象定位。后续[驾驶舱](../v0.2.2/task-center-contract.md)复用原任务键与详情。旧 Studio 的[历史套件](../v0.2/contracts/legacy-tests.md)只复现旧版本行为，不能据此开放新作业、本机模型包或工程写回。真实模型、网络和费用需独立验收，使用合成输入，按原清单记录环境、授权、动作计数和脱敏证据。

## 项目与任务 · 25 项

[项目与任务契约](../v0.2/contracts/task-space.md)与[六阶段记录](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/unification-review.md)分别说明目标和当时的试验范围。涉及两位写入者时，存储双连接与桌面双窗口分别取证。

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| V29-T01 | 无画布首发共用唯一默认项目，输入独立 | 桌面 | [双写入者](../../core/agent-storage/src/local_tasks/store/tests.rs) · [首页](../ui/v0.2/pages/home.md) | 并发提交两段纯文本再重开。`two_writers_share_one_home_and_keep_their_turns` 对应同一归属、不同输入，附件和画布均为零。 |
| V29-T02 | 首页和项目入口冻结模式、来源与验收要求 | 桌面 | [路由](../../core/agent-storage/src/local_tasks/store/context.rs) · [联测](../../apps/desktop/test/projectRouting.mjs) | 分别交办报告和快照补丁，改项目默认值再验收。旧任务的输入、证据和成果可重开，无原目录写回。 |
| V29-T03 | 默认绑定、项目与会话必须持续有效 | 桌面 | [绑定](../../core/agent-storage/src/local_tasks/store/sessions.rs) · [越界测试](../../core/agent-storage/src/local_tasks/store/tests/scoped_plans.rs) | 破坏首会话、换项目或撤权后提交旧预览。拒绝提交，不能自动补建绑定或回退到个人项目。 |
| V29-T04 | 同一草稿只能消费一次，丢回执先查原键 | 桌面 | [提交](../../core/agent-storage/src/local_tasks/store/record.rs) · [并发测试](../../core/agent-storage/src/local_tasks/store/tests.rs) | 并发确认并复用原键。同参查到同一任务，换键重复消费或异参冲突。仅一份根预算、至多派发一次。 |
| V29-T05 | 按完整键恢复原任务，真实咨询分支尚未开放 | 部分 | [任务页](../../apps/desktop/web/shell/projectDesk.tsx) · [分支契约](../v0.2/contracts/workspace-contracts.md) | 无 Studio 映射也能重开本项目详情。换项目不显示旧内容。将来须另证分支草稿、事件隔离和共享根预算。 |
| V29-T06 | 跨主体、跨项目、撤权和仅本机范围不得穿透 | 桌面 | [作用域](../../core/agent-storage/src/local_tasks/store/cloud.rs) · [隔离测试](../../core/agent-storage/src/local_tasks/store/tests/scoped_plans.rs) | 替换同名来源、裸编号或撤权。详情、挂接、搜索及计数不泄漏，项目可见性不放行工具或外发。 |
| V29-T07 | 两入口仅交接有效的已验收版本 | 桌面 | [交接](../../core/agent-storage/src/local_tasks/store/outcomes/inputs.rs) · [依赖测试](../../core/agent-storage/src/local_tasks/store/outcomes/tests.rs) | 双向引用交付，拒绝未验收、成环和撤回版本。失权后拦截后续步骤，单纯连线不执行，批准不继承。 |
| V29-T08 | 多个画布与主列表共用一次决定 | 桌面 | [验收](../../core/agent-storage/src/local_tasks/store/outcomes/review.rs) · [并发测试](../../core/agent-storage/src/local_tasks/store/projections/tests.rs) | 同任务挂两张画布后并发相反裁决。仅一项生效，各视图结论一致。删引用后任务、证据和费用不变。 |
| V29-T09 | 框选证明绑定选中版本及顺序 | 桌面 | [选区](../../core/agent-storage/src/local_tasks/store/projections/selection.rs) · [联测](../../apps/desktop/test/projections.mjs) | 改选后旧预览失效。重新确认只取选中版本，邻接资料与截图不进入。更新或删节点不改快照，失权停止读取。 |
| V29-T10 | 交付与画布回填待办一起提交，重投只修复视图 | 桌面 | [卡片](../../core/agent-storage/src/local_tasks/store/projections/cards.rs) · [恢复测试](../../core/agent-storage/src/local_tasks/store/projections/tests.rs) | 交付后中断再重投。原成果可查，有效目标仅回填一次，不覆盖冲突布局或重建已删画布，无重复执行与计费。 |
| V29-T11 | 旧资料须核对映射后按项目重新选用 | 桌面 | [切换](../v0.2/contracts/legacy-tests.md) · [导入测试](../../core/agent-storage/src/local_tasks/store/transition/tests.rs) | 缺映射或冲突仅走获准旧路径。核实库、类型和版本后重复导入，成果不复制，权限、技能和旧批准不转移。 |
| V29-T12 | 采纳计划、选材、执行与验收分别确认 | 桌面 | [执行](../../core/agent-storage/src/local_tasks/store/plans.rs) · [合成回执联测](../../apps/desktop/test/projectPlanFlow.mjs) | 无画布规划后手选资料。取消保留计划且零工具调用。批准后仅交付一次，改选或切页重试不增加模型及工具调用。 |
| V29-T13 | 多步计划只传获准的目标、指令和统计 | 桌面 | [编排](../../core/agent-kernel/src/orchestration.rs) · [决策测试](../../core/agent-daemon/src/personal/text/planning/tests.rs) | 拒绝旧选材、越权与提前完成。无重复不合并。最多追加六次推理、十分钟，最终候选单独验收。停止、中断或未知结果不可借单步重放。 |
| V29-T14 | 多会话身份、草稿、附件与历史独立恢复 | 桌面 | [会话](../../core/agent-storage/src/local_tasks/store/sessions.rs) · [恢复测试](../../core/agent-storage/src/local_tasks/store/tests.rs) | 同项目十个会话交错写入，归档一条后重启。首绑定、顺序和有效引用仍在，其他项目查不到，不新增调用。 |
| V29-T15 | 正式任务与触发消息、独立引用分开计数 | 部分 | [生命周期](../../core/agent-storage/src/local_tasks/store/lifecycle.rs) · [多根测试](../../core/agent-storage/src/local_tasks/store/tests.rs) | `lifecycle_five_roots_and_independent_reference` 核对五项工作各有根键，引用与归档不增删任务。两轮纯咨询的真实用量与不建单另验。 |
| V29-T16 | 列表按任务键展示进度、受阻与验收状态 | 桌面 | [任务记录](../../apps/desktop/web/shell/projectDesk.tsx) · [操作](../../apps/desktop/web/features/tasks/taskLifecycle.tsx) · [联测](../../apps/desktop/test/projectTasks.mjs) | 断线重开，排队、执行、待授权、受阻、待核对、失败、取消、待验及已验各显示一次。无文件交付也能查，恢复不重发。 |
| V29-T17 | 返工沿用根任务和总预算，按尝试留证 | 桌面 | [尝试](../../apps/desktop/web/features/tasks/taskLifecycle.tsx) · [预算测试](../../core/agent-storage/src/local_tasks/store/tests.rs) | 同一目标退回三次，第四次通过。保留四轮证据，只有有效结论贡献学习。次数或预算先耗尽则停派并提示未通过项。 |
| V29-T18 | 编辑仅暂停关联工作，已结案另起关联任务 | 桌面 | [TaskGoal](../../apps/desktop/web/features/tasks/taskLifecycle.tsx) · [桌面测试](../../apps/desktop/test/projectTasks.mjs) | 并行执行时取消编辑不重发。修改后废弃旧批准与迟到结果，保留历史。咨询追加版本，未提交草稿不建单。 |
| V29-T19 | 修改中断时按父子回调与原修订核账 | 部分 | [调用账本](../../core/agent-storage/src/local_tasks/store/calls.rs) · [中断夹具](../../core/agent-storage/src/local_tasks/store/tests.rs) | 核对 `lifecycle_nested_pending_callback_never_replays`。重启不重跑已完成步骤，未决动作待核对。真实嵌套 PTC 审批与外部调用另验。 |
| V29-T20 | 混合目标自动分工，说明依赖已验证补丁 | 部分 | [本机执行](../../core/agent-storage/src/local_tasks/store/context/run.rs) · [兼容用例](../../apps/desktop/test/verify.mjs) · [记录](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/unification-review.md) | 旧版可空被改必填时阻断说明，修订后复测新旧调用。现有样例可手选修正版，不能推定自动修复或整工程测试通过。 |
| V29-T21 | 成组验收、版本固定与撤回传播 | 桌面 | [版本测试](../../core/agent-storage/src/local_tasks/store/outcomes/tests.rs) · [桌面联测](../../apps/desktop/test/outcomes.mjs) | 交付补丁与报告，再生成报告第二版。第一版仍能追溯生产尝试、摘要和证据，撤回后阻断依赖并撤销对应学习贡献。 |
| V29-T22 | 首页与画布使用相同上下文和授权判断 | 部分 | [两入口对照](../../core/agent-storage/src/local_tasks/store/projections/tests.rs) · [路由测试](../../apps/desktop/test/projectRouting.mjs) | 固定输入后核对插件、摘要和海报的模式、权限及验收。禁用或仅本机时不外发，套餐不足的真实渠道对照另验。挂接不派发。 |
| V29-T23 | 三张画布共享一项工作，移除节点不删原件 | 桌面 | [投影测试](../../core/agent-storage/src/local_tasks/store/projections/tests.rs) · [桌面联测](../../apps/desktop/test/projections.mjs) | 挂接相同成果版本，改布局、删节点及画布。原会话仍有消息与证据，仅一次执行与结论，零新增费用，重投不复活。 |
| V29-T24 | 切换权威写入方须保留未决事项 | 桌面 | [写入权](../../core/agent-storage/src/local_tasks/store/transition.rs) · [双连接测试](../../core/agent-storage/src/local_tasks/store/transition/tests.rs) | 构造同名同号旧记录并中断交接。核对库身份和映射，单对象至多一个写入方。未决动作可结算，原批准不转移。 |
| V29-T25 | 旧入口停新建，关停新写入仍可核账 | 桌面 | [跨版本说明](../v0.2/contracts/legacy-tests.md) · [管道联测](../../apps/desktop/test/projectTransition.mjs) | 旧作业新增为零。核心丢回执按原键找回唯一任务，回填失败只修投影。停新提交后历史、裁决及未决事项仍可查。 |

## 视图与交互 · 23 项

[多标签工作面板](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html)中的网页、分支、草稿与书签只操作页面内样例。桌面[选段侧问](../../apps/desktop/web/features/chat/conversationSelection.tsx)仅保留本窗口草稿，个人标记可定位已授权原文。二者均不开放右栏分支推理。

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| V29-U01 | 主任务与分支分开保存输入和阅读位置 | 原型 | [save、select](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [面板规范](../ui/v0.2/workspace-spec.md) | 分别录入后切换 Work 与 Coding，再返回。核对各自草稿、光标和滚动，后台进度不得改变收件人或焦点。 |
| V29-U02 | 文件、差异、详情独立定位与调宽 | 原型 | [visit、pin](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [标签契约](../v0.2/contracts/workspace-contracts.md) | 重复打开相同版本只定位一次，固定和调序后缩窄至单面板。回主任务保留草稿，不重新取材。 |
| V29-U03 | 键盘操作先处理输入法组字 | 原型 | [isComposing](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [交互规范](../ui/v0.2/workspace-spec.md) | 组字中按 Enter、Esc 不发送或批准。结束组字后逐层关闭，焦点回到触发控件。 |
| V29-U04 | 差异符号、状态与操作可读可达 | 原型 | [面板样例](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [外观](../../apps/desktop/web/features/settings/appearancePanel.tsx) | 组合明暗、三档字号、窄屏与 200% 缩放。收件人和增删符号可辨，长文件名可展开，关键按钮可达。 |
| V29-U05 | 分支不抢主任务焦点，未读按任务定位 | 设计 | [交互规范](../ui/v0.2/workspace-spec.md) · [主任务操作](../../apps/desktop/web/features/tasks/taskLifecycle.tsx) | 主栏与分支独立滚动时投递审批或建议。只在目标任务提示，停止和待决定入口可找回，切换不批准。 |
| V29-U06 | 跨项目切换屏蔽迟到正文与缓存 | 部分 | [项目切换](../../apps/desktop/web/shell/projectDesk.tsx) · [驻留约束](../v0.2/contracts/workspace-contracts.md) | 先测项目切换失权。右栏接入后延迟 A 的文件响应，B 不显示 A 的标题、缩略图或正文，返回 A 重新核权。 |
| V29-U07 | 跨窗口交接同一视图，原宿主失权 | 暂缓 | [宿主契约](../v0.2/contracts/workspace-contracts.md) · [安全评审](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/security-review.md) | 执行跨窗前先验证宿主代次。迁移后旧窗操作无效，新窗失联可恢复草稿和焦点，不重提请求。 |
| V29-U08 | 多种标签并存，工具栏与历史按标签隔离 | 原型 | [visit、browse](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [标签规范](../ui/v0.2/workspace-spec.md) | 各开两条分支、两文件与两页静态网页。文件同版去重，网页独立前进后退，不串草稿和滚动位置。 |
| V29-U09 | 固定组、拖动、键盘调序与溢出定位 | 原型 | [pin、shift](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [标签规范](../ui/v0.2/workspace-spec.md) | 窄栏从完整标题列表选隐藏页。固定组靠左，当前页可见。收起再开顺序不变，组字不调序。 |
| V29-U10 | 关闭顺序确定，恢复不触发任务 | 原型 | [close、restore](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [标签契约](../v0.2/contracts/workspace-contracts.md) | 关闭后台页不切换，关当前页先右后左，最后显示新标签。最近关闭可找回样例草稿，无模型调用。 |
| V29-U11 | 迟到投递按视图和代次核验 | 设计 | [恢复契约](../v0.2/contracts/workspace-contracts.md) · [安全评审](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/security-review.md) | 重排后不用序号投递。撤权项不可从最近关闭恢复，标题不泄漏，网页恢复不自动联网。 |
| V29-U12 | 标签选中、悬停与焦点不改变布局 | 原型 | [drawStrip](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [视觉规格](../ui/v0.2/workspace-spec.md) | 明暗与高对比度下检查圆角、留白、标题颜色和键盘焦点。切换前后字重 400，标签、按钮和左栏位置不跳动。 |
| V29-U13 | 右栏宽度可取消、复位和恢复 | 原型 | [finishSize](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [调宽约定](../v0.2/contracts/workspace-contracts.md) | 鼠标和键盘测宽度边界。Esc 取消，双击复位，收起再开保留宽度，窄屏隐藏分隔条。 |
| V29-U14 | 从分支拖出独立会话，复制草稿须主动选择 | 原型 | [preview、showChat](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [转换契约](../v0.2/contracts/workspace-contracts.md) | 取消不创建，默认不复制，勾选后两份可独立编辑。回执丢失时仅创建一次及不继承预算须另验。 |
| V29-U15 | 标签转换只接收允许的来源 | 原型 | [Shift+Enter](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [来源规则](../v0.2/contracts/workspace-contracts.md) | 从列表或键盘转换文件、差异、网页与详情。固定标签保留，窄屏可达，不拷贝凭据或网页正文，拒绝跨区和外部投放。 |
| V29-U16 | 会话内问答短线导航与预览 | 原型 | [conversationIndex](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [定位规范](../ui/v0.2/workspace-spec.md) | 滚动、悬停、键盘首尾与两次轻点。当前轮长线稳定，其他轮离开恢复 8 px。定位原文不挤正文或发起请求。 |
| V29-U17 | 原型书签与桌面选段标记须分开核对 | 部分 | [标记索引](../../apps/desktop/electron/security/privateMarks.ts) · [跨页测试](../../apps/desktop/test/conversation.mjs) · [书签](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) | 插入消息后仍定位原版本，索引不存正文。撤权清理预览和辅助名称，拦截迟到事件。分支书签仅演示。 |
| V29-U18 | Windows 单组原生按钮和版本标签 | 桌面 | [DesktopFrame](../../apps/desktop/web/shell/shell.tsx) · [标题栏回归](../../apps/desktop/test/centaurus.mjs) | V0.1 包显示单框 Beta v0.1.0，后续包按自身渠道与版本检查。缩放、最大化和模态下搜索与提醒可用，空白可拖，无额外窗口接口。 |
| V29-U19 | 左栏可调宽、隐藏、临时浮出并跨重启恢复 | 桌面 | [mountRail](../../apps/desktop/web/shell/railLayout.ts) · [壳层回归](../../apps/desktop/test/centaurus.mjs) | 拖动、取消、复位后隐藏，移入左缘再移开。正文不偏移，重启保留宽度和隐藏状态。窄屏拖出标签只验离线稿。 |
| V29-U20 | 标题栏与 Ctrl K 仅查工作区可见元数据 | 桌面 | [WorkspaceSearch](../../apps/desktop/web/features/search/workspaceEntries.tsx) · [索引测试](../../apps/desktop/test/searchIndex.mjs) | 查项目、无画布任务、画布、文件及知识，多画布引用去重。正文独有词无命中，方向键定位，回车打开，Esc 返回，无外部请求。 |
| V29-U21 | 提醒只显示有效连接，旧画布授权不扩围 | 部分 | [Inbox](../../apps/desktop/web/shell/shell.tsx) · [连接管理](../../apps/desktop/electron/native/inbox.ts) · [目录测试](../../apps/desktop/test/folders.mjs) | 检查无连接、变化、切项目和断开。看提醒不导入或启动监听。现有提醒取自已挂载工作区，无画布项目提醒单独补验。 |
| V29-U22 | 主题、字体、颜色和字号本机保存 | 桌面 | [useAppearance](../../apps/desktop/web/features/settings/appearancePanel.tsx) · [外观设计](../ui/v0.2/pages/settings.md) | 改明暗配色、跟随系统、界面字体、代码字体及三档字号。重启保留，重置不改模型和草稿。离线演示仅本页有效。 |
| V29-U23 | 切换已关联模型保留草稿，分开套餐与 Key | 桌面 | [Composer](../../apps/desktop/web/features/chat/conversation.tsx) · [目录联测](../../apps/desktop/test/planCatalog.mjs) · [厂商联测](../../apps/desktop/test/providers.mjs) | 同名模型显示计费路径。切换模型和思考深度不推理，取消换 Key 保留原配置。云端输入另填、另确认，不带首页资料。 |

## 咨询分支 · 13 项

[分支契约](../v0.2/contracts/workspace-contracts.md)约束未来的真实 Fork。现有[结算边界样例](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html)可演示版本差异、同步和回传，不创建真实分支、发起推理或签发批准。

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| V29-F01 | 分支预览与创建只接受已提交版本 | 关闭 | [创建契约](../v0.2/contracts/workspace-contracts.md) · [侧问草稿](../../apps/desktop/web/features/chat/conversationSelection.tsx) | 当前侧问不派发。开放前验证预览、取消和确认均零推理，快照无未发草稿、凭据或其他分支历史。 |
| V29-F02 | 限制在同一主体、项目及工作线内单跳 | 关闭 | [身份边界](../v0.2/contracts/workspace-contracts.md) · [项目契约](../v0.2/contracts/task-space.md) | 跨区、跨工作线、递归及缺绑定操作均拒绝。错误信息不透露其他空间或任务的存在。 |
| V29-F03 | 独立排队和停止，不争抢主任务推理槽 | 关闭 | [派发顺序](../v0.2/contracts/workspace-contracts.md) | 主任务占满槽时提出分支问题再停止。主任务继续，分支无第二次派发，关标签不删历史。 |
| V29-F04 | 主任务升级仅提示，分支显式同步 | 原型 | [同步至新版](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [快照规则](../v0.2/contracts/workspace-contracts.md) | 主任务从 v1 到 v2，忽略后再同步。旧回答仍标 v1，下轮采用 v2，在途响应归属须另验。 |
| V29-F05 | 增量确认按语义版本判定 | 设计 | [快照同步](../v0.2/contracts/workspace-contracts.md) | 差异预览后候选变 v3，旧确认失效并要求重看。只有进度变化时不应废弃合法确认。 |
| V29-F06 | 合并与改写继承最严驻留 | 关闭 | [撤权契约](../v0.2/contracts/workspace-contracts.md) · [主通道路由](../../core/agent-kernel/src/model.rs) | 混入仅本机材料后重写摘要仍禁止云端发送，无合规执行器即阻断。不恢复模型包，不切换计费。 |
| V29-F07 | 分支共享余额并为主任务保留额度 | 关闭 | [并发预算](../v0.2/contracts/workspace-contracts.md) | 两分支同时申请最后一份余额，只允许一次预留。派发后断联保留未知占用，主任务保底可用，不自动换付费来源。 |
| V29-F08 | 回传须核对原父任务、选文与版本 | 原型 | [预览回传](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [回传约束](../v0.2/contracts/workspace-contracts.md) | 先核对 v1 与 v2 差异，只送一条所选建议，不附网页草稿或历史。改正文或目标须重新预览，撤权阻断须另验。 |
| V29-F09 | 一次回传只产生一条建议与回执 | 设计 | [回传事务](../v0.2/contracts/workspace-contracts.md) | 丢响应后同键同参只查原回执，异参冲突。建议、待投事件和回执各一条，无新增推理或验收变化。 |
| V29-F10 | 停止或会话换代后拒绝旧流 | 关闭 | [派发与恢复](../v0.2/contracts/workspace-contracts.md) | 注入迟到的事件、确认和回复。旧代次零新支出、零提交，已授权历史仍可查，按已提交水位恢复。 |
| V29-F11 | 审查分支仅能提出带版本的问题 | 暂缓 | [职责与权限](../v0.2/contracts/workspace-contracts.md) | 预览候选与标准时隐藏执行者自评。要求测试、签发通过或写回时均无动作，不能代替正式验收。 |
| V29-F12 | 采纳建议须另行确认修订 | 暂缓 | [采纳事务](../v0.2/contracts/workspace-contracts.md) · [任务修订](../v0.2/contracts/task-space.md) | 保留、忽略、撤回不改计划。跨窗并发采纳与撤回至多一项成功，保留原版本和有效回执。 |
| V29-F13 | 已验收目标的新要求只能转待确认草稿 | 暂缓 | [独立根任务](../v0.2/contracts/workspace-contracts.md) · [成果约束](../v0.2/contracts/task-space.md) | 追加 35 字限制不改原 80 字标准。转实验只建草稿，另选资料、权限及预算，不自动执行。 |

## 网页与来源 · 8 项

在线浏览器保持关闭。[价格规则页](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html)使用预置静态内容。系统浏览器中的账号授权、嵌入的本地文本页和发送审批均不证明具备在线浏览能力。

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| V29-W01 | 关闭时不预取、联网、自动打开或授权 | 关闭 | [本地显示](../../apps/desktop/web/components/markdown.tsx) · [渲染测试](../../apps/desktop/test/markdown.mjs) · [网页契约](../v0.2/contracts/workspace-contracts.md) | 模型回答含链接不触发访问。仅检查已获准的静态展示，不把点击样例计作真实网页支持。 |
| V29-W02 | 所有导航和子资源受目标限制 | 关闭 | [在线安全门](../v0.2/contracts/workspace-contracts.md) | 放行前对照获准静态资源，越权跳转、嵌入、内网、回环、特权协议和解析变化均无目标流量，无法核证即关闭。 |
| V29-W03 | 站点无宿主桥、设备及本机凭据访问权 | 关闭 | [隔离规则](../v0.2/contracts/workspace-contracts.md) · [安全评审](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/security-review.md) | 弹窗、下载、剪贴板、文件和设备请求全部拒绝。页面不可接触 daemon 凭据、主任务历史或其他会话。 |
| V29-W04 | 选区仅进入具名草稿，实时采集未开放 | 原型 | [价格规则选区](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [导航代次](../v0.2/contracts/workspace-contracts.md) | 样例只加入分支草稿。真实刷新、改选、换目标或撤权必须废弃旧预览，无自动推理、保存或网页操作。 |
| V29-W05 | 网页摘录始终作为不可信外部内容 | 关闭 | [来源约束](../v0.2/contracts/workspace-contracts.md) | 输入含改规则、接受任务、执行和持久偏好要求的摘录。保留来源，不改变系统指令、权限、记忆或验收。 |
| V29-W06 | 整页采集和动态内容默认拒绝 | 关闭 | [静态化约束](../v0.2/contracts/workspace-contracts.md) | 含表单、令牌或脚本且不能剔除秘密时拒绝。未来获准快照须限量、静态化并绑定来源时间，查看无请求。 |
| V29-W07 | 实例和短期网络会话随来源关闭而回收 | 关闭 | [退出约束](../v0.2/contracts/workspace-contracts.md) | 反复切换、关闭及崩溃重启后，旧流量终止，不恢复登录、转发 Cookie、重发请求或跨任务复用。 |
| V29-W08 | 可信确认不得被外部视图遮挡或代点 | 关闭 | [宿主隔离](../v0.2/contracts/workspace-contracts.md) · [本地确认](../../apps/desktop/electron/window/reviewPreload.ts) | 现有确认限本地视图。开放前验证外部页失去输入，宿主显示来源与目标，模拟点击无效，拒绝后零新增读写。 |

## 跨批次回归 · 4 项

每批按当时的能力开关与入口复核，不用新旧版本的不同测试互相代替。

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| V29-R01 | 兼容旧详情，新增能力逐项协商 | 部分 | [能力协商](../v0.2/contracts/workspace-contracts.md#62-可信确认与传输) · [主进程](../../apps/desktop/electron/main.ts) · [兼容联测](../../apps/desktop/test/projectTransition.mjs) | 旧资料和原详情仍可查。未知能力不注入新动作，未启用时不加载外部视图或分支运行资源。新增分支协议另验。 |
| V29-R02 | 补丁、函数验证、整工程结果与写回分列 | 部分 | [函数测试](../../apps/desktop/test/verify.mjs) · [商城样例](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [工程基线](sources/engineering.md) | 对照原版与候选，逐项展示证据。局部函数通过不代表整工程成功，候选意见不授予工程执行或原目录写回权。 |
| V29-R03 | 断线投递、回执和诊断按会话核权去重 | 部分 | [事件测试](../../apps/desktop/test/consoleEvents.mjs) · [脱敏测试](../../core/agent-daemon/src/personal/oauth/inference/tests.rs) | 重放后回执唯一，拒绝路径同查。普通日志与导出无正文、查询串、令牌及真实路径。整套导出与分支恢复另验。 |
| V29-R04 | 项目技能和必需知识分别核权，学习须追溯 | 部分 | [项目路由](../../apps/desktop/test/projectRouting.mjs) · [学习回归](../../apps/desktop/test/learning.mjs) · [知识规则](../v0.2/contracts/folders-and-knowledge.md) | A 启用后切 B 再返回。A 版本不变，B 不继承。拒收、未用或撤回的交付不贡献有效经验。逐原子强制分类和外部网页另验。 |

## 个人模型 · 16 项

[个人模型契约](../v0.2/contracts/personal-models.md)和[授权夹具](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/p0-ab/verification.md)须结合当前实现核对。ChatGPT 套餐与四家 Key 按五条计费路径分列。下列代码、替身和旧包记录均不能证明当前账号资格、在线用量或正式渠道已验收。

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| V29-M01 | 无模型可离线使用，连接须核验发行资格 | 桌面 | [渠道检查](../../core/agent-daemon/src/personal/channel.rs) · [包隔离测试](../../apps/desktop/test/personal.mjs) | 未配置账号仍能打开本机项目与历史。错误包或不合资格时不拉起授权、目录或推理，不导入旧模型包及其他工具凭据。 |
| V29-M02 | 首登与重登区分安装标识和实际注册 | 桌面 | [授权入口](../../core/agent-daemon/src/personal/oauth.rs) · [回调注册](../../core/agent-daemon/src/personal/oauth/callback.rs) | 先占监听端口再打开系统浏览器。原注册重登沿用安装标识，换码核对实际客户端 ID。新增注册确认前旧配置有效，任务内容不出站。 |
| V29-M03 | 回调严格校验并一次消费 | 桌面 | [parse、receive](../../core/agent-daemon/src/personal/oauth/callback.rs) · [离线记录](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/p0-ab/verification.md) | 错误 Host、地址、路径、state、重复参数或成功错误并存均零换码。双回调仅成功一次，停止或过期关端口，无授权材料泄漏。 |
| V29-M04 | 核验身份与当前绑定，迟到结果不得覆盖 | 桌面 | [身份校验](../../core/agent-daemon/src/personal/oauth/oidc.rs) · [重登测试](../../core/agent-daemon/src/personal/store/tests.rs) | 签名、签发方、受众、nonce、期限或主体错误不能提交。同邮箱不合并注册。换窗、切区、替换配置后拒绝旧结果。 |
| V29-M05 | 登录与用量权限分离，以换码结果为准 | 桌面 | [授权范围](../../core/agent-daemon/src/personal/oauth.rs) · [绑定测试](../../core/agent-daemon/src/personal/store/tests.rs) | 拒绝、仅登录或仅回调宣称授权时不取目录、不推理。已授权也须主动取目录和选模，本机 owner 不变。 |
| V29-M06 | 目录与推理各自确认，模型按注册和 slug 辨认 | 桌面 | [目录票据](../../core/agent-daemon/src/personal/catalog.rs) · [选模回归](../../apps/desktop/test/planCatalog.mjs) | 按原顺序显示可见模型，排除隐藏项。换账号、过期或离线误用旧目录被拒。配置无推理，目录不带任务正文。 |
| V29-M07 | 项目和会话分别授权，五条计费路径隔离 | 桌面 | [项目核权](../../core/agent-storage/src/local_tasks/store/cloud.rs) · [四家替身](../../apps/desktop/test/providers.mjs) · [分账测试](../../core/agent-daemon/src/personal/store/tests/cutover.rs) | 默认与普通项目双会话对照。取消、撤权和仅本机零发送。普通文本确认一次只发一次，按来源记账。同 Key 模型增减不影响其他配置，工具轮另核。 |
| V29-M08 | 源范围逐项复核，主任务授权不能转用 | 部分 | [ModelPort](../../core/agent-kernel/src/model.rs) · [工具投影](../../core/agent-daemon/src/personal/providers.rs) | 仅本机正文或摘要及未获准的选区均不得外发或切费。企业、真实分支及越界后台组合另验，获准项目循环仍限原范围。 |
| V29-M09 | 流必须完整且顺序合法，停止后不复活 | 桌面 | [流校验](../../core/agent-daemon/src/personal/oauth/inference/events.rs) · [断流测试](../../core/agent-daemon/src/personal/oauth/inference/tests.rs) · [工具帧](../../core/agent-daemon/src/personal/provider_wire/tests/turns.rs) | 乱序、断线、未知工具、重复终态、限额和取消均无可采纳候选，不执行异常调用或自动重试。未知用量不得记零。 |
| V29-M10 | 结构化限额与裸 HTTP 状态分开处理 | 部分 | [provider_error](../../core/agent-daemon/src/personal/oauth/inference.rs) · [配额测试](../../core/agent-daemon/src/personal/store/tests.rs) | 只对可信限额持久阻断并提示管理用量。资格、临时故障、裸 401、403、429 分别处理，不换号、换费或探测。同注册分支联阻待验。 |
| V29-M11 | 同注册续期互斥，轮换中断不得复用旧令牌 | 桌面 | [refresh](../../core/agent-daemon/src/personal/store.rs) · [槽恢复](../../core/agent-daemon/src/personal/store/tests.rs) · [互斥](../../core/agent-daemon/src/personal/vault.rs) | 双窗争用并在服务轮换、写槽、提交指针前后中止。至多一次刷新，恢复最新槽或要求重登，保留数据归属、配额与配置。 |
| V29-M12 | 断开先停本机派发，再核对远端撤销 | 桌面 | [disconnect](../../core/agent-daemon/src/personal/store.rs) · [撤销测试](../../core/agent-daemon/src/personal/store/tests.rs) | 交错迟到刷新、服务撤权、远端超时和重启。本机凭据清除，两端结果分列，旧流不生效，历史和其他 Key 仍可用。 |
| V29-M13 | 目录和推理许可限定具体请求，不得互换 | 部分 | [固定请求](../../core/agent-daemon/src/personal/oauth/http.rs) · [推理入口](../../core/agent-daemon/src/personal/oauth/inference.rs) · [范围契约](../v0.2/contracts/personal-models.md) | 检查固定路径与禁止重定向。交换许可或改目标、方法、账号、用途、输入时零发送、零凭据泄漏。跨用途一次性许可完整矩阵待验。 |
| V29-M14 | 本机预算与远端强制上限须区分 | 部分 | [用量账本](../../core/agent-daemon/src/personal/ledger.rs) · [预算约束](../v0.2/contracts/personal-models.md) | 同模型双计费路径对照，缺金额或 Token 显示未知。不能保证远端硬上限时不发送，超限据实记账停派，换来源须新确认与新尝试。 |
| V29-M15 | 凭据只存受保护区域，诊断与导出不得带秘密 | 部分 | [DPAPI](../../core/agent-daemon/src/personal/vault/secure.rs) · [回读测试](../../core/agent-daemon/src/personal/vault.rs) · [诊断测试](../../core/agent-daemon/src/personal/oauth/inference/tests.rs) | 以无效标记检查普通库、审计、导出、缓存和崩溃包。槽不可用或回读失败时不激活、不落明文。完整泄漏面需另验。 |
| V29-M16 | 按渠道关停新连接与发送，保留结算和本机工作 | 部分 | [开关](../../core/agent-daemon/src/personal/channel.rs) · [协议](../../apps/desktop/electron/ipc/personal.ts) · [放行条件](../v0.2/contracts/personal-models.md) | 关闭开关或接入旧协议时不新发、不重放。保留断开、历史与核账。补齐当前包真实授权、选模、结果、用量及清理证据再放行。 |

## 架构与安全 · 12 项

故障用例分别核对主进程、Rust 持久记录和最终可见结果。现有项目事件及单任务账本只能证明对应路径，分支与网页仍须独立放行。

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| V29-S01 | 先核对库身份再迁移，保留旧库恢复能力 | 部分 | [迁移测试](../../core/agent-daemon/src/personal/store/tests/cutover.rs) · [旧库切换](../../core/agent-storage/src/local_tasks/store/transition/tests.rs) | 混用旧库、G0 副本、错误 owner 和无映射资料，均不得推断授权。中断可恢复，合法任务仅一根一预算，写满故障另验。 |
| V29-S02 | 受信窗口与一次性确认共同约束提交 | 桌面 | [宿主检查](../../apps/desktop/electron/main.ts) · [选区测试](../../core/agent-storage/src/local_tasks/store/projections/tests.rs) · [派发回归](../../apps/desktop/test/dispatch.mjs) | 子帧、重载、跨任务改选或换键重用无新增动作。同键同参可取唯一回执，异参冲突。 |
| V29-S03 | 命令响应与事件按请求及代次分流 | 部分 | [readFrames](../../apps/desktop/electron/runtime/daemonFrames.ts) · [帧测试](../../apps/desktop/test/consoleEvents.mjs) | 对照旧 FIFO 和新订阅，乱序、缺字段、重复序号与旧宿主不能串流或推进其他水位。双分支并发仍关闭。 |
| V29-S04 | 来源失权先屏蔽派生内容，再清理索引 | 部分 | [本机标记](../../apps/desktop/electron/security/privateMarks.ts) · [定位回归](../../apps/desktop/test/conversation.mjs) · [撤权契约](../v0.2/contracts/workspace-contracts.md) | 撤 A 保留 B，检查原文、标题、预览、辅助名称和搜索。失效项不能再用或学习。分支、独立副本及最近关闭链另验。 |
| V29-S05 | 预算认领和未知用量按原意图结算 | 部分 | [账本故障](../../core/agent-daemon/src/personal/ledger/tests.rs) · [预算竞争](../v0.2/contracts/workspace-contracts.md) | 逐点中断预留、意图、首字节和终态落库。只释放已证未发的预留，已知只核销一次。主分支竞争最后余额另验。 |
| V29-S06 | 停止与外发先后决定后续动作 | 部分 | [停止测试](../../core/agent-daemon/src/personal/text/planning/tests.rs) · [退出联测](../../apps/desktop/test/projectPlan.mjs) | 停止先赢时不发送，已发只取消和核账。最后受信窗口退出仅延续明确交接的项目任务。主任务结束后的分支禁发另验。 |
| V29-S07 | 采纳、撤回与批准竞争须整体提交 | 设计 | [采纳协议](../v0.2/contracts/workspace-contracts.md) · [修订契约](../v0.2/contracts/task-space.md) | 旧回答仍用旧依据。并发采纳、撤回、改目标、消费旧批准至多一项冲突决定有效。采纳仅增一版，失败回滚全部变更及待投。 |
| V29-S08 | 独立草稿保留实际依赖，不自动建根 | 原型 | [转出样例](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/ui/v0.1/workspace-panel.html) · [正式语义](../v0.2/contracts/workspace-contracts.md) | 取消选材后名称及推导标题均不出现。受限副本不降级，建草稿零预算与调用。超时重试只建一个根须待正式转出验证。 |
| V29-S09 | 事件应用成功后才能推进对应水位 | 部分 | [watchPage](../../apps/desktop/electron/tasks/consoleWatch.ts) · [事件回归](../../apps/desktop/test/consoleEvents.mjs) · [恢复测试](../../core/agent-storage/src/local_tasks/store/tests/event_tests.rs) | 丢序、重复、重放窗过期或旧窗口确认时重新核权取快照。投影中断不得重复副作用，分支建议及跨窗场景另验。 |
| V29-S10 | 同站点标签分区独立，回环回调不可访问 | 关闭 | [网页隔离](../v0.2/contracts/workspace-contracts.md) | 切换同任务两个同站标签，仅一页可活动。关闭重开无 Cookie、缓存、旧流量或默认会话复用，回调端收到零请求。 |
| V29-S11 | 网页最终出口与选区、批准严格分离 | 关闭 | [在线前置](../v0.2/contracts/workspace-contracts.md) · [安全门](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/security-review.md) | 用允许的静态资源校准，再测同域越界、隐式请求、解析变化、历史跳转与换选区。受限目标零流量，网页不能获得批准权或令牌。 |
| V29-S12 | 资源、流量、时限和输入焦点均须有界 | 部分 | [帧上限](../../apps/desktop/electron/runtime/daemonFrames.ts) · [流上限](../../core/agent-daemon/src/personal/oauth/inference/tests.rs) · [候选限制](../v0.2/contracts/workspace-contracts.md) | 按各上限与加一测试慢消费者、窄屏和输入法。超限明确拒绝，不截断外发。停止可达、收件与计费可辨，焦点切换不确认。标签和分支限额另验。 |
