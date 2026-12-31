# BOT-24　版本、可选引用与容量复验

[主验](acceptance.md)和[反例清单](b3-tech-review.md#16-项主验)所指的本机知识入口是项目工作任务。成员委托没有 Studio 知识列表。本次不向成员、模型、独立清单或画布添加新的引用权，也未引入后台索引。

## 如何核准和复盘

1. 在 CTSK 11 且学习入口、可信确认器均可用时，[桌面预览](../../apps/desktop/electron/native/library.ts)逐条给出已召回的名称、知识及来源版本、位置、正文与摘要。用户决定使用方式或取消，预览再次列出实际版本与省略原因。没有任意历史版本选择器。
2. [任务草稿](../../core/agent-proto/src/local_tasks.rs)只接受同一列表中的一种编码，旧路径为裸摘要，新路径为 `current:`、`fixed:` 或 `optional:` 加 64 位小写十六进制摘要。最多五项，跨模式也不能重复。[Studio](../../core/agent-storage/src/studio/library.rs)核验当前项目或个人范围。新任务只接受已审核、生效且来源仍新鲜的记录。
3. [执行路由](../../core/agent-storage/src/local_tasks/store/context/knowledge.rs)把本机资料库身份、原请求及各槽位的取舍绑定到预览。提交重核，实际落库后再比对同一选择。认领将实际选择及摘要与步骤扣费放进同一事务，`knowledge.used` 不存正文。改目标也受前次授权上限约束。结算前再核实际选择。失权、丢通知或重开都不能借旧缓存重新授权。
4. [回看](../../core/agent-storage/src/local_tasks/store/outcomes.rs)按已使用的槽位和版本核权，覆盖单件详情、成果批查及递归上游。历史不按今天的容量重算。被略过的项只有序号及原因，既不占用下一条实际引用，也不会随扩容复活。新任务必须重新核对。

| 选择 | 核准后发生变化 | 处理 |
|---|---|---|
| 必需当前版 | v2 替换 v1 或更新了原件 | 旧任务缺少必需项，停止且不换版。v2 需要新核准。 |
| 固定此版 | 本机笔记、导入件或示例有新版本 | 仅原执行可按原摘要复核 v1。重验只允许新鲜度及被取代状态变化。保留原审核时间、作用域、位置、内容及来源哈希，禁止用此模式冻结任务产出。 |
| 可选当前版 | 来源不可用或预算不足 | 认领前按已核准的范围省略，明示不可用或容量不足。认领后实际使用的引用失效时，禁止把它追改为未使用。 |
| 退役 | 旧版本仍被固定或成果已被下游引用 | 可明确退役已被取代的记录。受影响的已用版本及其下游停止复用，其他版本不受影响。 |

## 运行时容量

[项目规则](../../apps/desktop/web/features/projects/projectRules.tsx)中独立保存知识容量，范围 0–8,000 字节。按完整引用数组的 UTF-8 JSON 字节计，空集合不计费。先留必需项，再按原序分配可选项，最终展示顺序不变。不截断正文，不改项目模型规则、会话、附件或方法授权。必需项缺失或装不下返回 `ERR_REQUIRED_CONTEXT_UNAVAILABLE`。

[项目上下文](../../core/agent-storage/src/local_tasks/store/context.rs)使用既有 `feedback_events` 的项目本机事件 `knowledge.capacity`。没有设置时为修订 1、8,000 字节。按独立修订比较并交换，重复相同值不升版，提交前再验学习门禁及已绑定的执行端。旧库、学习未开启及旧草稿不自动获得固定权。裸摘要沿用原必需当前版及原历史可见性，显式设置过的容量在 CTSK 11 旧入口也生效。数据库和目录模式均不变。

## 对抗复验

| 检查 | 证据 |
|---|---|
| 存量入口 | [旧知识用例](../../core/agent-storage/src/local_tasks/store/tests/knowledge.rs)复验原有会话、撤源、5/6 条上限及停用技能。核对 `context`、`record`、`lifecycle`、`outcomes`、`checklist`、`bots` 的读写路径。独立清单拒收知识列表，成员不继承普通任务选择。 |
| 跨层口径 | [协议校验](../../apps/desktop/shared/knowledgePolicy.ts)按请求顺序核对模式、实际摘要和原因。主进程并不信任渲染层提供的正文或授权。 |
| 脏输入 | [策略反例](../../core/agent-storage/src/local_tasks/store/tests/knowledge/versions.rs)拒绝短摘要、控制符、双向字符、BOM、非法模式、重复引用、负数和 8,001。容量等于完整引用字节数时通过，少 1 字节时必需项零消耗。 |
| 多跳与撤权 | 同名异项目不可固定。已验收根经过两个下游传递，原件退役后重开，逐层拒读，未执行的末端不能推进。固定 v1、当前 v1、可选 v1 与新核准 v2 分会话核对，重放原提交不新建任务。 |
| 生命周期与竞态 | 预览至提交间改变取舍，旧摘要被拒绝。排队后缩容、扩容后修改目标、停通知重开、失活清理、两次同修订写和写入后提交前失活回滚分别验证。冻结后的核对只取已批准 ID，不再逐任务读取全部知识。 |

```powershell
cargo test --locked --offline --release -p agent-storage --lib -- knowledge --test-threads=4
```

首轮以上 11 项通过。测试仅使用隔离样本，未连接真实渠道。

## 复核修订

`f02952b` 的 1 项 P1 和 2 项 P2 已由 `de6fec9` 修复并通过[整批终验](b3-acceptance.md#bot-24-修订终验)。CTSK 11 与 DIR3 的定义、写入围栏和默认开关不变。

### P1　每个读入口都检查已完成轮次

[根任务核验](../../core/agent-storage/src/local_tasks/store/outcomes.rs)在标注状态和校验可读性时共用同一判断，先查画布、知识和上游权利。检查所有已完成首步且有知识策略的轮次。改目标后即使最新轮次仍排队、已失败或已取消，也不能用它覆盖旧证据的可见性。仅排队、未实际用到的可选项不产生知识依赖。

| 入口 | 校验及反例 |
|---|---|
| 列表、分页与会话执行 | `project_root` 在展示目标、进度及记录前核验。失权根不列入列表，按键读取也拒绝。 |
| 控制台 | [查询](../../core/agent-storage/src/local_tasks/store/console.sql)检查历史轮次，在搜索与计数之前应用核权。[事件读取](../../core/agent-storage/src/local_tasks/store/events/reader.rs)发现项目已有实际引用时，使用全量刷新。Studio 的独立退役不会推进任务库水位。首次认领写入的事件使旧订阅失效，未认领和全部省略的项目仍可用增量。 |
| 驾驶舱 | [批量核验](../../core/agent-storage/src/local_tasks/store/context/knowledge/snapshot.rs)按本页作用域读取已完成轮次与实际引用回执，在页面自持的 Studio 读事务中按作用域和条目 ID 批查。每轮仍按原库身份、原 ID、摘要和回执验证。根任务、成果和上下游使用同一裁决，无法验证时隐藏依赖项、标示覆盖不全并省略总数。没有独立 Studio 连接兜底。 |
| 画布、任务详情 | `Reference::Task` 投影和 `lifecycle::detail` 均先经 `outcomes::annotate`，再构造卡片或读取历次执行证据。 |

[跨入口用例](../../core/agent-storage/src/local_tasks/store/tests/knowledge/versions/visibility.rs)在同项目放入固定、必需当前、实际使用的可选及无引用四个根。更新来源并发布新版后只保留固定旧版和无引用根，明确退役后只剩无引用根。重开结果一致。另在临时 Studio 增加索引，使驾驶舱探测拒收而单项详情仍可读。降级页必须隐藏根任务与两级下游，恢复模式后重读。此反例在修订前返回了三条记录。旧轮次和[订阅](../../core/agent-storage/src/local_tasks/store/tests/knowledge/versions/subscriptions.rs)另查失效前后两侧。

### P2　维护态与缩容

- 停用已替代版本使用独立的[撤权判断](../../apps/desktop/shared/knowledgePolicy.ts)。已启用或维护状态可申请，断线和只查账状态不可申请。主进程在原生确认前后均校验。新增固定和改容量仍需完整的学习能力。见[维护包复验](b3-directory-boards.md)。
- [选择逻辑](../../core/agent-storage/src/local_tasks/store/context/knowledge.rs)对修改目标先读取仍有效的条目，在容量计算前应用原轮次上限。只有同一次执行的回读使用冻结 ID。此前从已缩容的数组二次查找会误报 `unavailable`。现有[缩容反例](../../core/agent-storage/src/local_tasks/store/tests/knowledge/versions.rs)验证首轮使用成功、缩至零、修改目标后状态为 `capacity`，执行前恢复容量仍不补入正文，回执提示容量不足。

### 修订提交前自检

1. 反查任务摘要、详情、画布、执行、订阅、成果单读与批读及历史来源调用方。未给成员任务、旧库或普通摘要增加固定权限。
2. Studio 现行版与固定版共用版本匹配，单项与批量核验共用实际引用判断。界面与主进程共用维护态撤权条件。
3. 本次没有新增文本入口。复跑策略、伪造摘要及 0、8,000、8,001 字节等边界用例。
4. 覆盖原件被替代和退役、两级传播、历史轮次与旧提交重放。停用取消、重复停用和旧任务回看分开核对。
5. 批量读取保留驾驶舱双库版本复验，未延长写事务。对比首次认领前后旧锚、未使用可选项及断线后的能力清理。
