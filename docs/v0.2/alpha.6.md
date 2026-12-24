# V0.2.0-alpha.6　任务内协作与经验纠错

[实施顺序](README.md) · [架构与角色](architecture-v0.2.md#5-自动路由与逐轮验收) · [验收表](acceptance.md) · [回归矩阵](../regression/v0.2.md)

**Windows x64 复验包**　`target/Centaurus-v0.2.0-alpha.6-p1-win-x64.zip`，未签名。SHA-256 为 `43EB696F3E762BE2683BBF68E4B3AF16D2BC5A3687ECF98E48202D19AB5FB3D9`。程序版本 `0.2.0-alpha.6`，协议 `task_space_v1`，CTSK 8。解压后从程序目录启动，使用独立的本机资料目录。

```powershell
.\Centaurus.exe --user-data-dir="$env:LOCALAPPDATA\Centaurus-Alpha6-Review"
```

## 动工前评审

**沿用 CTSK 8。** 不改表、视图、触发器和导入白名单。继续使用现有项目、会话、任务账本和授权。保留单执行者入口，协作只对用户在主窗口新建的协作任务生效。旧任务不补发请求。

| 决定 | 依据与失效条件 |
| --- | --- |
| 一次协作只有一个用户目标 | 复用个人工作台的 `text.team_start`、逐次原生确认和服务端顺序派发。底层保留每次请求的原账目，用 `budget_json.team` 的根标识、步号和前驱摘要串联。发起时冻结目标、必含项、用例和最多返工次数，规划完成后冻结条件。每次发送前复查项目许可、会话、账号、配置、时限和当前步。不能借协作授予素材读取权或追加费源。 |
| 执行、复核、验收分离 | 执行者提交完整候选。本机核对必含项或用例。复核者单独接收原目标、全部条件、本轮候选和本机结论，只能逐项提出意见。缺项、错序、伪通过、越界和过期交接均不产生可收下的结果。通过后仍须用户裁决。新候选重新核对全部条件，旧轮意见保留。 |
| 预算不叠加 | 新任务最多返工 0、1 或 2 次，首轮不计返工。含首次规划，分别至多 3、5、7 次请求。保留旧任务原有上限和序列化格式。用量缺失仍显示未知。没有后台续发、并行角色、自由派生、跨项目分派或自动模型降级。 |
| 学习需要有效证据 | 从 `feedback_events`、已验收的任务版本、`execution_routes` 中实际使用的技能及其归档生成待核对建议。限定本机同一主体、项目和会话，按独立根去重。拒绝授权、失败、取消和否决不作为技能失败。用户确认偏好与发布技能是不同操作，禁止默认写入全局或覆盖旧版。 |
| 撤回立即生效 | 查询、采纳、载入与分发前重验来源。沿用 `artifact_inputs`、`active_artifact_evidence` 和验收撤回事件，保留原始决定，阻断无效证据。建议读取不得写回任务状态。 |

现有任务更新与验收撤回沿用 CTSK 8 事件触发器。学习建议按有效证据推导，通过会话记忆修订和缓存摘要失效，无需另设任务水位。若要新增独立预算池、持久角色队列或跨根依赖，先单独评审迁库与回滚演练。

## 主窗口复验

1. 打开 ChatGPT 工作台，选「协作任务」，填写本次目标，在「协作最多返工」选择次数。选 0 时只有一轮候选。选 2 时最多三轮。每次发送必须单独核对，拒绝、过期或额度不足时停止。
2. 在「协作记录」展开各轮，核对执行和复核两行的候选版本与摘要。检查器只核对本次要求和用例，复核者的文字不能替代本机结果。只有通过全部检查的候选才能交给用户验收。复核通过仍不代表用户已收下。
3. 在同一会话完成并验收两项任务，分别点「告诉 AI 怎么改进」，记录同一条纠正。打开「会话偏好 → 管理本会话」，展开「查看验收依据」。取消「采纳建议」后，建议不进入任务。点「不再参考」忽略另一条待审核建议，该条不应出现在「已撤销或暂停的习惯」中。
4. 采纳一条建议，关闭建议后再撤销该偏好。点「恢复」，原生确认框应显示偏好全文和原验收任务数。取消后保持撤销，确认后仅在本会话本机生效。使原来源之一失效后，即使新增两项相同任务也不能恢复。
5. 重新开启建议。加载已发布的技能，在两个任务中使用并验收。在每个结果的改进面板点「此版本需要复核」，核对版本摘要。两个独立根明确标记同一在用版本才会出现复核建议。撤回一条反馈后建议消失。再次标记并点「查看提炼选项」，核对来源和名称，预览并确认发布新版。旧版横幅消失，历史反馈保留。
6. 撤回原成果验收，再尝试加载由它提炼的技能和依赖该技能的后续版本。重启后仍应拒绝。已确认的历史成果和用户单独指定的偏好保持原样。

### 存储与兼容

- 新协作在原首条请求中固定 `max_repairs`，候选标识绑定协作根、原始请求、首次规划、执行步号对应的请求标识和完整结果。旧记录缺少该字段时，保留原来的九次请求格式。新任务不继承旧上限。
- `inferred_ref` 只表示推断。首次升级时，缺少本机采纳记录的推断需重新核对。既有 `explicit_default` 和个人空间设置不变。采纳事件绑定当前主体、项目、会话、记忆修订及证据摘要。界面不能指定待采纳的正文。每次应用时重读支撑证据，禁止用另一组任务自动替换。
- 撤销会新增一个非激活修订。恢复推断条目时按直接前一版核对 `memory.reference`，因质量暂停的当前条目按本版核对。偏好和自由文本都必须有同一版、同一组证据的采纳记录，原始来源均须有效。格式与详略偏好还要从原始支持数中扣除明确反对票，净支持至少两项。关闭建议不影响用户恢复已采纳且仍有依据的偏好。恢复不授予外发权限。
- 复用最近 48 条有效范围内的反馈记录，按根去重。技能证据按包标识、版本、摘要三项核对。连续提炼最多回查 16 个上游技能，循环、超限、归档损坏、许可或验收失效均停止复用。核对旧归档不授予加载旧版的能力。

## 分项复验

| 范围 | 实测依据与条件 |
| --- | --- |
| C3-01、C3-03 | [协作账本](../../crates/agent-daemon/src/personal/ledger/tests.rs)注入合成模型回答，检查完整条件、相同正文跨轮回执拒绝、用户终审和返工次数。另用桌面 QuickJS 实际运行 TypeScript 兼容性用例，首轮将可选参数改成必填被拒，修正后重验通过。 |
| C3-02、C3-05 | [根预算竞争](../../crates/agent-daemon/tests/review.rs)与[主窗口交接](../../apps/desktop/test/workSurface.mjs)分别测试。桌面协作按同一套餐的总请求次数限制，费用与 Token 未知时保持未知。[旧计划](../../apps/desktop/test/projectPlanFlow.mjs)使用离线模型回执，实测停止、重启和重放限制。 |
| C4-01 | [会话记忆](../../crates/agent-storage/src/local_tasks/store/memory/tests.rs)与[主窗口学习](../../apps/desktop/test/learning.mjs)覆盖拒绝、去重、伪造采纳内容、关闭建议、技能反馈与撤回。使用隔离资料和自动应答的原生确认框。 |
| C4-03 | [技能来源](../../crates/agent-storage/src/local_tasks/store/learn/tests.rs)验证协作前序许可、串轮拒绝、同名版本区分、两级下游撤回和重启后阻断。[成果](../../apps/desktop/test/outcomes.mjs)另测资料引用和撤回。 |

首版 Rust 工作区常规用例合计 464 项通过。两轮整批运行时 Windows 分别拒绝启动 `project_approval` 和 `desktop`、`studio` 测试进程，分组重跑分别通过 6、5、6 项。合计数已去重。默认忽略的 3 项中，QuickJS 单独运行通过，联网发现和千任务压测本批未跑。

### Alpha.6 补丁复验

- 修正前 6 个 Rust 用例复现了未采纳建议恢复、证据被替换、归档版本仍被推荐等问题。修正后 28 个记忆与技能用例通过，包含相同来源更换指令正文、重启后忽略状态、反对票及异常验收的协作规划步。带 `team` 字段的云端验收样本必须通过候选轮次与全链复验，即使任务键与根键相同。
- `-p1` 定向 Rust 回归合计 178 项通过，包括存储单元 141 项（含上述 28 项）、审批与账本集成 17 项、复核集成 15 项、协作账本 5 项（含实际 QuickJS）。补丁未重跑整个工作区。
- 桌面构建和预检通过。核对了个人预览清单和全部 125 个解压文件。11 个桌面脚本通过，其中 9 个使用解压包，另 2 个使用临时隔离应用。主窗口覆盖伪造和过期恢复请求、原生确认与取消、忽略后关闭建议、来源反对以及发布 v2 后撤下 v1 复核建议。未连接真实付费渠道，合成回答不计入真实模型验收。

在仓库根目录复跑补丁用例。派发脚本另需 Alpha.3a 的 CTSK 7 复验程序。

```powershell
cargo build --release --locked --offline -p agent-daemon
cargo test --release --locked --offline -p agent-storage --lib --test project_approval --test project_ledger
cargo test --release --locked --offline -p agent-daemon --test review
Set-Location apps/desktop
npm.cmd run build
npm.cmd run pretest
cargo test --manifest-path ../../Cargo.toml --release --locked --offline -p agent-daemon --bin agent-daemon chatgpt_team -- --include-ignored --test-threads=1
$review = "../../target/desktop-v0.2.0-alpha.6-p1/Centaurus.exe"
foreach ($test in "learning","outcomes","projectRouting","projectTasks","conversation","personalSpace","planCatalog","distribution") {
    node "test/$test.mjs" $review
    if ($LASTEXITCODE) { throw "$test failed" }
}
node test/dispatch.mjs $review "../../target/desktop-v0.2.0-alpha.3a-p1/Centaurus.exe"
node test/workSurface.mjs
node test/projectPlanFlow.mjs
```

## 放行条件

本批只处理单任务串行协作。C3-04 的任意并行子任务归并、C4-02 的外部插件证据页和跨 Bot 路由不在本次开放。分项实测与设计条目分开记录。Alpha.6 签核后直接转入 V0.2 Beta，按两份验收表跑全量回归并分别核对真实模型渠道、用量与取消，模拟回执不计入渠道通过。
