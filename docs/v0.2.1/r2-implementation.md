# V0.2.1 R2 多客户端、事件流控与内部 SDK

**R2 离线与隔离部分已收口。** 从 R1 的 `7e1a93b` 进入首轮实施。多客户端与 SDK 沿用 CTSK 8、`task_space_v1` 和 `centaurus.runtime` 协议 1。历史续用另按[修订后的 CTSK 9](ctsk9/README.md)验证。保留[原验收编号](acceptance.md#r2-多客户端与-sdk)与[冻结矩阵](../regression/v0.2.1.md)的状态。以下结论限于当前 Windows 主机、隔离资料和合成任务。

## 项目配对与最小权限

| 本机入口 | 权限与生命周期 |
| --- | --- |
| `agent-daemon runtime client pair --project <space> --profile-stdin` | 输入第一行为已有资料根。项目号为 32 位小写十六进制。用已有写入方核对项目，Lite 显示准确项目号、名称、读写范围和期限。签署前后重读，项目变更即放弃。资料目录和应用配置均沿用 R1 校验 |
| 同一位置将 `pair` 换成 `status`、`restore` 或 `revoke` | 查询、恢复或撤销该项目的原生登记。异常停机冻结活动登记，恢复需重新证明原键、冻结代次、期限和范围。撤销为终态 |
| `agent-daemon runtime checklist --project <space> --profile-stdin` | 第二行沿用 R1 清单命令。缺省打开登记项目，显式请求其他项目直接拒绝。建单、解除暂停和接管继续逐次确认 |
| `agent-daemon runtime client observe --project <space> --profile-stdin` | 首行后使用逐行 JSON。仅在已配对项目中读取，声明会话后只允许下表四种帧。关闭输入结束连接。无写入、查历史、任务详情、模型或接管入口 |

首批每个项目一个原生登记，同一登记允许多个并存连接。既有无 `--project` 的 R1 登记单独保留，范围不变，无法订阅新增事件。项目编号只用于选取申请范围，不能证明主体。服务端按已验证映像、公钥及签名查回授权，项目和动作均参与连接证明。旧端不理解新字段时拒绝，不退回广域配对。

[登记库](../../core/agent-daemon/src/runtime/registry.rs)沿用原唯一索引。由服务端为每个项目构造 `runtime.project.v1.<space>`，将密钥按应用、资料实例、系统用户与项目隔离，私钥留在 DPAPI 内。禁止一个公钥跨登记复用。新配对替换时只封锁同项目原生登记。原生配对和应用语言登记相互独立。

## 观察帧与恢复

会话首帧为 `session.describe`，给出协议、版本、期限、项目和协商能力。每次最多一个请求在途。调用方应等待回包后再发下一行。

| 帧 | 响应或边界 |
| --- | --- |
| `{"op":"project.open"}` | 绑定登记项目。只给出 `space`、`scope_id` 和最多 8 个连接内 `task_ref`。不返回持久任务号、会话、标题、正文、恢复修订和翻页引用 |
| `{"op":"project.snapshot","space":"<space>"}` | 同一只读 WAL 事务获得首页和水位。增加 `subscription={cursor,seq:0}`。无可证明的连续水位或含外部投影时仅给快照，订阅为空 |
| `{"op":"events.next","space":"<space>","cursor":"<cursor>","wait_ms":1000}` | 等待 0–1000 ms。`idle` 保持序号和游标，`changed` 合并为一次提示、增加一个序号并轮换游标。允许重取上一提示，重取不消耗新批次。`reset` 要求重新取快照 |
| `{"op":"events.cancel","space":"<space>","cursor":"<cursor>"}` | 当前订阅返回 `cancelled`。其他连接或过时订阅的游标返回 `reset`，不能取消后建订阅 |

[流状态](../../core/agent-daemon/src/runtime/protocol/checklist/events.rs)仅保存在连接内。[读取器](../../core/agent-storage/src/local_tasks/store/checklist/reader.rs)绑定主体、实例、登记、连接、授权代次和首页范围。每次回放先复核权限和可见性。超过 128 条变更、失去连续性、页外变更、审批边界或 120 秒届满时重新取快照。失权和断线清空私有状态，重连不恢复旧游标、命令或执行资格。

[原生观察端](../../core/agent-daemon/src/runtime/protocol/observer.rs)不排队推送。每连接保留一个订阅和前后两个游标，普通帧上限 4 KiB，项目连接处理间隔至少 32 ms。等唤醒期间释放 WAL 和读取线程。宿主关闭后 Windows 可能仍有错误帧可读，空闲观察端每 40 ms 检查退出和未请求的数据，避免一直等待父进程的下一条输入。

## SDK 与能力切换

[HarnessClient](../../apps/desktop/shared/sdk/index.ts) 内部版本 `0.2.1-r2` 配协议 1，按宿主适配器与协商结果的交集开放操作。只读繁忙最多退避一次。写入先保留稳定操作键，明确提交前拒绝须匹配请求摘要，结果不明只查账。项目切换、流重置及权限变化清理旧引用。

- [桌面 React](../../apps/desktop/web/shell/runtimeWindow.tsx) 经[受限适配器](../../apps/desktop/web/shell/harnessTransport.ts)读取已有项目页、证据和获权的本机历史。原生交接仍由宿主单独核对手势。
- [独立 TypeScript 消费者](../../apps/desktop/test/harnessConsumer.ts)按浏览器目标构建，宿主注入四帧观察通道。Node 只用于仓库内测试驱动。SDK 无原生确认、密钥、登记管理或任意 IPC 接口。
- 清单写入适配器的查重、确认前拒绝、失联查账和禁止自动重发只做契约验证。两条只读路径都不获得该能力。未发布第三方包、浏览器端、VS Code、MCP、Bot 或例行执行器。

## 首轮隔离取证

| 编号 | 已验证的分支 |
| --- | --- |
| R2-01 | [原生多进程](../../core/agent-daemon/src/runtime/protocol/multiple.rs)分别配对两个项目，拒绝跨项目、伪造主体与观察端写入。三语确认披露项目标识。撤销时旧客户端待确认建单无效，另一个项目仍可提交。[登记库测试](../../core/agent-daemon/src/runtime/tests.rs)模拟撤销未提交、提交后丢回包和清理中断，冻结项分别恢复，撤销项不复活 |
| R2-02 | 复跑原清单幂等与写入方崩溃查账。[合成发生项](../../core/agent-daemon/src/runtime/protocol/checklist/tests/occurrence.rs)复用 Lite 核销和真实清单事务。同文异项、变更修订、拒绝和过期均零根，两窗竞争仅一次认领。未实现例行调度 |
| R2-03 | [真实 WAL 测试](../../core/agent-daemon/src/runtime/protocol/checklist/tests/streams.rs)覆盖另一连接借用游标、重复读取期间又有下一批、日志缺口、授权代次变化、流替换和积压越界。浏览器标签以独立连接模拟 |
| R2-04 | 15 个真实观察连接占满普通名额，额外普通连接被拒一次。甲项目 14 个连接在撤销后退出，乙仍能读取。连续 20 次乙项目空闲查询往返 P50 为 51.8 ms，P95 为 83.0 ms。一次撤销含进程启动约 730 ms。实例记账峰值 4,202,496 字节，乙退出后连接、待认证和计费缓冲均归零。另测 4 个读取工作线程和 64 个排队任务同时占满时的拒绝与回收。该值为协议预算，未测进程常驻内存峰值 |
| R2-05 | [契约回归](../../apps/desktop/test/harnessClient.mjs)覆盖协商、缺失能力、失权、过期、乱序、取消与丢包。[独立消费端](../../apps/desktop/test/harnessObserve.mjs)通过原生测试进程完成快照、等待和取消。隔离 Electron 完成独立 Runtime 回接、读取成果与交回本人验收 |

Rust 定向执行 Runtime 70 项、存储 34 项，另跑 R2 专项 8 项（部分重叠，含显式启用的独立 SDK 测试）。本次未重跑 Junction 重定向、人工首启与原 p21 回接。桌面通过 TypeScript 检查、构建、10 组定向脚本及隔离的语言、回接、暂停恢复和多步计划实测。均使用合成内容，无真实模型请求。

### 复核补测

修订后定向通过 11 项 Rust 测试及上述桌面回归。纯观察端空闲 30 秒关闭，含 Lite 确认的连接保留 135 秒。测试端连续请求但不读取回包，积压 323 帧共 65,406 字节后实例主动断开，另一空闲观察端在 30.04 秒退出，连接和缓冲预算全部归还。工作区恢复客户端拒收省略二次挑战的成功回包。SDK 在打开、取快照、准备和提交期间中止旧流时，等当前应答完成才处理取消，已替换的流不补发取消。

## 跨资料实例语言和审批

两个工作区使用不同根锁、任务库和工作区登记，共用同一个隔离应用配置。应用语言仍由单个 `preferences-v1.sqlite3` 写入方裁决。客户端在该配置的 `locale-writes` 下互斥处理本机待查记录，防止另一资料实例把还在发送的记录当作结果不明。

应用内部通过签名的 `settings.locale.subscribe` 登记随机回调端点。桌面请求不能直接指定回调地址。双方验证进程身份，写入方在同一临界区复核原登记、挂接订阅并取首个快照。每进程一条，最多 16 条。提交后用非阻塞管道只发修订号。从端按原登记回读，再更新 Lite 和桌面通知。回调不可用时仍能主动读取。重新挂接、回到窗口时以权威值补齐，不重发写入。

| 复验 | 结果 |
| --- | --- |
| LANG-07 · [配对与补读](../../core/agent-daemon/src/runtime/application/multi.rs) | 两进程得到一份登记。断开回调后丢失末条通知，重新读取取得修订 3。正常切换写入方后新实例收到修订 4。撤销重配后不能读旧回执，另一应用根独立从修订 1 起步。p21 无可导入的应用级语言值 |
| LANG-11 · 同修订竞争 | 两实例按相同预期修订分别保存英文和繁中，恰好一次成功和一次冲突。两份回执指向同一结果修订。跨实例重查不增行，错误摘要和异参被拒 |
| LANG-11 · 写入方崩溃 | 分别在提交前及提交后回包前终止合成写入方。保留旧管道句柄，两候选中仅一方接管。先冻结，恢复原登记后查账。提交前无回执并保留待查，提交后仅一份回执，再保存可通知另一端 |
| LANG-09 · [Lite](../../core/agent-daemon/src/runtime/lite/cross_client.rs) 与[桌面](../../apps/desktop/test/runtimeConfirm.mjs) | 独立进程推进简中、英文、繁中、简中。Win32 私有桌面的 Lite 在阅读时保留原说明、滚动位置、按钮状态和期限。排队的下一次确认用新语言。桌面长文、摘要不符和超时用内存 DOM 和 IPC 验证 |

24 项定向 Rust 测试通过，含应用端、跨进程与 Lite。隔离桌面 `runtimeLanguageFlow.mjs` 和 `runtimeAttach.mjs` 验证语言重启、重新配对、草稿保留、项目事件不变、成果读取和验收交回。未使用真实渠道或正式资料，跨 Windows 登录会话仍按 R1 缺口记录。

## 签核与后续验证

| 已签核提交 | 范围 |
| --- | --- |
| `c8d7b32` | R2 多客户端、事件流控与内部 TypeScript SDK |
| `ab173ac` | 跨资料实例语言同步、写入方切换和审批冻结 |
| `40e6411` | [修订后的 CTSK 9 定义与隔离演练](ctsk9/README.md)、[CTX-01–06 离线与隔离实现](history-implementation.md) |

收口时复跑桌面 `harnessClient`、`runtimeLocale`、`runtimeConfirm` 和 `context`，四组通过。三语检查覆盖 420 个语义键，审批检查使用模拟环境。正式用户库默认仍为 CTSK 8，未执行真实 ChatGPT 套餐历史续用联网验收。

**三语专项**　[LANG-01–12 复验记录](lang-verification.md)按原型、桌面和 Lite 分列。保留 [R1 的环境缺口](r1-implementation.md#r15-复核入口)，包括未安装 Node.js 和 Electron 的干净 Windows、真实锁屏及同用户跨登录桌面切换。原型与隔离结果不能代替这些实测。

**停用与回接**　先关观察连接并核对待结算项。只有仍在 8 的资料可直接回接原 R1 入口。已有 9 的新回执时保留原账并前向修复，禁止自动替换登记或重发操作。

**Preview 1 增补**　独立清单端的 `operation.get` 可按 `dispatch.release` 查询同一份受限继续决定。原桌面保持专用查账，详见[派发控制迁移](runtime-contract.md#客户端重启与查账)。双入口同时读取、排队写入、慢端与 Lite 等待共同负载的数据及复跑命令见[收口清单](closeout.md)。
