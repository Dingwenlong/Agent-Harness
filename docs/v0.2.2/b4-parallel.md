# B4 多会话开发与合入计划

[实施前技术评审](b4-tech-review.md) · [接口清单](b4-contract.json) · [五条提交前自检](../regression/precommit.md)

**评审候选，尚未创建开发工作树。** B4 用同一套接口按业务拆成四份。每份自带 Rust、桌面、三语和反例，不让桌面会话等待后端全部完成。B5 可并行整理评审问题和合成样例，不得对 B4 未签核表、字段或启动行为建立真实依赖。

## 1. 主会话先交付什么

| 顺序 | 唯一责任人 M 的交付 | 下游准入 |
|---|---|---|
| 0 本轮评审 | 以 `bdc0b0c` 反查现状，冻结候选的接口、读写归属、判据和争议项 | 独立复核后先做联合存储专项。文档通过不等于已有可编译接口 |
| 1 存储专项 | 单一负责人统筹 CTSK 与 Studio 候选模式、BOT-17 版本决定、旧端拒写、开库清单、故障注入和成对恢复。检查所有读写入口 | DDL、两库指纹和恢复证据另行签核。并行会话只能提前整理离线输入或只读审查，禁止各自起迁移 |
| 2 公共基线 | 签核后在 `codex/v0.2.2` 一次提交冻结清单、受控迁移入口、公共类型、校验、特性位、三语键目录、模块入口及无能力的默认适配器 | 每个分支独立编译与跑夹具，默认构建仍关闭新能力。共同起点为该笔完整 SHA，记作 F，不能以评审提交或浮动分支名代替 |
| 3 并行开发 | 分发同一个 F 和正反向基准样例。主会话做接线与只读审查，不修改分支拥有的模块 | 按下表收各分支提交、证据和未决事项。热点仅在主线串行合入 |
| 4 验收 | 在干净集成工作树重建所有二进制，按登记、人工、自动三道门放行 | 每道门独立证明允许与拒绝。不得凭模块测试、模拟回执、提前合入或构建开关声明通过 |

**公共接口先行。** `core/agent-proto/src/routine.rs` 和 `apps/desktop/shared/routine.ts` 拟由 M 维护。按清单校验动作、别名、权限子集、输入键、返回类型、计量单位、原因与错误码。编译进产品前以同一份固定向量双向解码，运行时不得读取 docs 或从页面加载策略。三语使用 `routine.<域>.<语义>`，Lite 用同版必显字段。F 包含受信调用方、时钟、引用、取消、预算与票据接口，能力缺失时一律拒绝。测试时钟、合成确认及故障注入仅限测试编译或隔离测试宿主，不能通过生产环境变量启用。

### 会话间交接的类型

以下是 F 必须给出的最小签名。`T` 为有类型字段，所有可失败调用都返回 `Result<T, RoutineError>`，存储函数接收受控事务引用。时刻为 UTC 毫秒，活态截止另用单调时钟。只有 M 的事务协调器可提交、回滚和发布唤醒，禁止模块间调用对方公开写端。

| 提供者 → 使用者 | 输入 → 输出 | 补偿与禁止项 |
|---|---|---|
| A → M、B、C | `resolve(scope,draft,spec) → FrozenRule`，`due(rule,watermark,now) → SlotBatch`。规则含稳定键、修订、触发 ID、许可向量、依赖摘要、动作及 limits。时槽含本地键、UTC、偏移、漏跑原因和下一水位 | 纯计算与授权证明分离，空来源不是授权。M 在事务内调用 `recheck(tx,proof)`。只传冻结选择，不传客户短引用 |
| B → M、C | `readAfter(scope,cursor,limit) → ImportBatch`，含库身份、连续事件及前摘要、封口快照时钟、固定 `cut_seq` 及尾摘要。B 按提交时间划窗，M 持久化水位和成员，C 只接已封口证明。`resolveInput(rule,basis) → SourceProof`，含实际版本、有序摘要、驻留、允许用途、屏障代次 | 供 A 的时钟路径和 B 的事件路径共用。未批正文只出元数据。缺段或换库返回 `source_gap`，不能兜底扫描 |
| A、B → M | `stage(tx,rule,basis,proof) → OccurrenceDelta`。`basis=Slot 或 ImportWindow`，携带发生键、成员键、预期游标、判定和下一游标 | M 持有唯一的去重、冻结、CAS、通知失效与提交逻辑。重复送达可读原状态，不重置基线 |
| C → M、D | `decide(tx,occurrence,seal) → DecisionReceipt`，`claim(tx,decision,eligibility) → RunTicket`，含发生、运行、分派、原日志键、预留和代次。`settle(tx,step,receipt) → Settlement` | M 在事务内合并 D 的停止判定，提交后才交 worker。未知效果保留预留，禁止从决定直接启动工具 |
| D → C、M | `observe(tx,run,subgoal,step,evidence) → ProgressDecision`，`project(snapshot,scope) → RoutineProjection` | 前者给出继续、等待、暂停或待核对和理由，后者只给已核投影。D 不直接派工、结算或更新调度游标 |

## 2. 四个会话分别写什么

下列均为拟新增路径。`S` 表示 `core/agent-storage/src/local_tasks/store/routines/`，`R` 表示 `core/agent-daemon/src/runtime/routines/`，`E` 表示 `apps/desktop/electron/tasks/routines/`，`U` 表示 `apps/desktop/web/features/routines/`，`T` 表示 `apps/desktop/test/routines/`。会话只写下表同名子目录及其模块测试。Rust 父模块声明、三语汇总和公用夹具在 F 完成，各自的文案文件随模块存放。

| 会话与分支 | 独占范围，五个前缀都取同一子目录 | 可单独展示的成果与交接 |
|---|---|---|
| A 规则和日历，`codex/b4-rules` | `rules/` | 从 A-17 选来源、编辑、预览、受信启停及授权差异。实现时区和恢复水位。用假的 SourceProof 跑缺口、折叠、撤源和维护态撤权。交付 BOT-25、27 |
| B 入库事件，`codex/b4-imports` | `imports/`，另有 `core/agent-storage/src/studio/import_events/` | 可信批次工具、同事务事件插入函数、筛选器、去重、封口、断流与资料选择 UI。持真实合成 Studio 库演练半批失败和重启。交付 BOT-26 及 AD53 的事件断言 |
| C 授权与执行，`codex/b4-claims` | `claims/` | 发生决定、一次核销、预算、受限动作、原单核对与单次确认 UI。以 F 的假时钟和已冻结输入做双端抢占、预算与迟到回执。交付 BOT-28、29、31、32、34 |
| D 进展与通知，`codex/b4-progress` | `progress/`，另有 `core/agent-kernel/src/progress/` | 无进展判断、现状投影、发生列表、提醒和恢复跳转。用原步骤回执样本跑两路线、失权和未知状态。交付 BOT-30、33、TC-15、WORK-11、12 |
| M 主会话，`codex/v0.2.2` | 公共层和下列既有入口。禁止代改 A–D 的实现 | 唯一服务与事务协调、真实连接与身份、独立 launcher 受信停服和交接、事件失效、完整回退，主验 INT-02，集成后复核全部 14 项 |

**先交一条可演示路径。** 用同一个合成项目和原因码做契约测试。A 产出周一 09:00 规则及两个预期时槽。B 提供同项目两个版本和另一项目同名版本。C 消费第一槽冻结的版本，模拟两次决定与原单迟到。D 用该根三份观察断言第 4 次被挡，并从通知跳回原根。M 再用真实受管接口替换所有测试替身。F 的时钟、引用或 SQLite 适配不能跑通该链时，优先修复公共基线。

**热点清单由 M 独占。** 任何切片发现缺入口时，只给出接口变更建议、影响范围和失败样例，由 M 确认并统一发补丁。未涉及的分支可继续，受影响分支合入同一补丁并复跑向量。签核语义或 DDL 变动必须回到相应签核点。

- 数据及执行包括SQL、指纹、依赖清单及锁文件、`studio.rs`、`studio/content*`、`store.rs`、`bots/learning.rs`、`bots/assignment.rs`、`bots/review.rs`、`lifecycle.rs`、`dispatch*`、`workers.rs`、`center/*`、Kernel 既有回合、普通/成员工具、个人账本和迁移审计。
- 守护和受信界面包括`desktop.rs`、`desktop/bots.rs`、`workspace.rs`、`runtime/protocol.rs`、`runtime/lite*`、服务退出与交接。各分支提供本域披露数据和断言，只有 M 注册挑战、必显校验、可信点击和语言清单。
- 桌面入口包括`build.mjs`、`package.json`、`main.ts`、`preload.ts`、`ipc/projectTasks.ts`、`learningHost.ts`、`botHost.ts`、`workCopy.ts`、`inbox.ts`、`taskCenter.ts(x)`、`uiLocale.ts`、`projectDesk.tsx`、`shell.tsx`、`botMembers.tsx`、`handoff.tsx`。原入口只放适配和路由，业务判断回到所属模块。

## 3. 工作树隔离与交付

- 签核后由 M 确认 F、分支和路径均未占用，再从同一提交分别创建四个工作树。例如 `git worktree add -b codex/b4-rules ../Centaurus-b4-rules <F>`。已存在则先盘点归属，禁止强制复用。每个会话先回报 `git rev-parse --show-toplevel`、当前分支和 HEAD，逐项匹配后再写入。只读评审可共用基线，不得在该目录构建。
- 各自独立 `target/`、`apps/desktop/node_modules/`、`dist/`、打包输出、测试资料根及 `--test-app-root`，不得通过链接指回主树。特别核查子进程继承的 `CARGO_TARGET_DIR`、守护路径和本地构建开关。只在当前构建进程覆盖目录，不改系统环境。禁止接正式 AppData、真实密钥或远端模型。
- 资源有限时先并发 A、B、C，先完成者释放执行槽给 D。D 仍从 F 起步。重型 Release 链接、原生确认、多窗口和机械盘压测串行预约，保持测试报告可归因。可利用独立评审等待期准备下一批设计，不读取其他分支未提交的实现。
- 每份交接附 F 和本分支 SHA、`git diff --name-only F...HEAD`、所属编号、先失败后通过的反例、复跑命令及限制、五条自检结果和需 M 接线的函数。越目录、临时文件、失配向量、额外依赖、默认开关变化均退回原会话。子会话不推送、不自行合入主线、不共用暂存区，不改统一验收矩阵。

## 4. 合入与实机联验

| 合入顺序 | M 的动作与阻断条件 |
|---|---|
| A → B | 先核 F 祖先与差异范围，逐笔引入。接日历与真实导入并跑相同的登记事务。两规则、缺号、目录变化、B3 撤源和中断恢复通过前，生产能力最多为候选登记 |
| D → C | 先接观察与阻断，再接 C 的本机动作。D 的判定缺失、失权或未知一律禁止执行。C 的决定 UI 与 D 的通知导航共用同一原单解析器。任何跨分支冲突按权限与回执逐行复核，禁止整文件选一侧 |
| 仅登记包 | 隔离升级、同名项目、双窗口、交接、断开最后窗口、时钟与半批导入。验证三个计数均为 0，即任务根、执行预留、执行器装载。此阶段先测受限执行器的合成隔离用例，不公开自动能力 |
| 人工批准包 | 单独打开人工认领，真实 Lite 与两端并发，覆盖认领前后进程中断、在途撤权、旧键补账、用量和停派。没有手工确认的分支仍是零认领 |
| 受限自动包 → 维护包 → 重新启用 | 前两道门独立通过后，在隔离包另批指定本机动作。在前台完成分层授权，关闭最后窗口并有序交给独立服务，查一次性票与预算，测试紧急停派与交回，再关开关，维护态查原单、撤许可、迟到只结一次。重开要求重新确认，暂停期间零补派。不以 B2 的成对 Release 结果替代 |

集成前后都逐项执行[对抗检查](../regression/precommit.md)。① 反查全部入口、关闭分支、旧库及个人端。② 同一向量走 Rust、Lite、IPC、TS 和三语。③ 脏输入和伪引用逐项拒绝。④ 反查两跳撤源、异登记、重放与提交竞争。⑤ 迟到回包、切页、BUSY、锁序、单独压测和回退。真实结果按[验收清单](b4-tech-review.md#九验收与否决条件)登记，由独立只读复核给出结论。复核不通过只回修责任模块和受影响接线，复跑其消费者及整合反例。
