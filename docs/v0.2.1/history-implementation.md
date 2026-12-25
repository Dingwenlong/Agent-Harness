# CTX-01–06 · 历史续用实施与复核入口

本轮从 `9550866` 的[已签核存储方案](ctsk9/README.md)接入，沿用该版本的 [DDL](ctsk9/candidate.sql)。[验收条目](acceptance.md#会话历史)仍待独立复核。以下验证均使用隔离资料和合成问答，未调用真实模型。

## 使用范围

- CTSK 8 继续提供「找回历史」。旧会话、旧套餐答复和已验收成果均不会自动获得对外参考许可。
- CTSK 9 的「历史参考」仅用于本人主窗口的 ChatGPT 套餐普通文本。普通新库仍建为 8。历史不会随客户端更新、首次联网或登录自动打开。API Key、规划、协作、工具、SDK 和观察端不使用这条发送路径。
- 用户分别选择「自动参考范围」和「本轮问答可供」的范围，初始均关闭。要跨会话使用，先在原会话允许以后供本项目参考，再产生一轮新问答。新会话可以选择一次性引用，或使用已授权的本项目范围。点击「本次不用历史」可去掉本轮历史，不扩大未来许可。
- 在新对话暂选时不建空会话。目标草稿保存后核对接收方与入选原文。首次联网与历史用途分别授权，确认联网后重新取预览。变更授权、换账号、改稿或撤回来源后，原预览不能授权发送。手动发送前可移除不想提供的片段。断线时清空预览，未决操作只能查账。
- 只读入历史、不准将来复用的答复仍为 `local_only`。可供后续参考的答复使用 `conversation_reuse_v1`，既不补授学习许可，也不作为规划或项目复制的输入。未结算的历史回复暂不流式展示。结算时来源失效，保留模型尝试和服务方已给出的用量，丢弃回答，不记成可用轮次。

## 维护窗口

只在持有原资料及应用登记的本机账户下进行。先停止已有桌面和 Runtime，核对未结任务与不明回执。以下为[离线子命令](../../core/agent-daemon/src/runtime/root/cutover.rs)，每次从标准输入读取一行资料根路径，沿用物理根锁与原绑定。不要把路径、账户或令牌写入命令行或日志。

| 操作 | 预期结果 |
| --- | --- |
| `agent-daemon runtime migrate --rehearse-9 --profile-stdin` | 在无业务放行的维护窗口内完成备份、8 → 9、受控恢复与原文件重开，返回 8。演练会写入目标库，复核时只使用隔离样本 |
| `agent-daemon runtime migrate --to-9 --profile-stdin` | 只接受有效 8。先验证可恢复副本与登记、待查槽摘要，再原文件升级。复核模式、身份和原账后返回 9。运行中、错版或重复升级均拒绝 |
| `agent-daemon runtime migrate --verify --profile-stdin` | 仅用于中断后仍有维护标记的原根。按标记、备份与冻结摘要核验实际 8 或 9，无法核对继续停写 |

备份与核验记录保存在该根的私有 `ctsk9-backups` 子目录。升级放行后如有任何新效果或状态不明，保留 9 和原账，使用兼容 9 的版本查账与前向修复。禁止用旧副本覆盖。p21 只回接已验证的 8。

## 实现与验证

[主进程](../../apps/desktop/electron/models/context.ts)把临时选择引用映射到来源标识。渲染层不能提供历史正文或构造请求体。[私有模型通道](../../core/agent-daemon/src/personal/text/context.rs)的 `text.context` 负责策略、找回、预览和查账，`text.context_send` 在当前登记和连接上消费一次性预览。独立 Runtime 原有 `conversation.find` 保持本机只读。两条接口不共用发送能力。

| 条目 | 隔离复核入口与预期 |
| --- | --- |
| CTX-01 | [存储测试](../../core/agent-storage/src/local_tasks/store/history/tests.rs)的 `exact_previous` 对照真实尾轮、改版、缺失和单次关闭。上一轮不可用时不跳到更早的答复 |
| CTX-02 | `manual_first_question` 与[账本联测](../../core/agent-daemon/src/personal/ctsk9.rs)从空白页选取片段，先核对零写入，再绑定新目标。手选上限 20 条。回答后根据已提交的清单重新核权 |
| CTX-03 | `project_candidates` 验证跨会话相关性和歧义。项目自动匹配在最近 64 个候选中筛选，更早的可按关键词找回。禁止将日期推断为最近一次触碰 |
| CTX-04 | [组装器](../../core/agent-storage/src/local_tasks/store/history/assembly.rs)的 `wire_budget` 按最终序列化 UTF-8 字节核对总计 16 KiB、自动历史 8 KiB。手选优先，同文异轮保留各自身份。历史不参与路由，跨会话片段保留发言人并隔离为引用 |
| CTX-05 | `revoke_vs_claim` 与 `history_upgrade_atomic_send_and_lost_reply` 核对改稿旧预览拒绝、原请求查重、在途撤权、重开查账。新路径在同一事务中写入轮次与结算，桌面按位置与版本回读。未决槽只在核对原回执、明确的提交前拒绝或人工确认清理后释放 |
| CTX-06 | [迁移测试](../../core/agent-storage/src/local_tasks/store/ctsk9/schema/tests.rs)、[CLI 演练](../../core/agent-daemon/tests/runtime.rs)、[旧版回接](ctsk9/README.md)与 `legacy_and_upgrade` 覆盖旧库不补权、伪造和缺失证据拒绝、旧客户端拒写、中断重开及原登记查账 |

桌面复核参见[历史参考通道测试](../../apps/desktop/test/context.mjs)与[主窗口联测](../../apps/desktop/test/planCatalog.mjs)。模型边界使用模拟应答。Rust 联测消费已提交的真实请求体并以合成结果结算。两者不构成套餐实机验收，也不改变 V0.2.0 的公开 Beta 状态。

## 本轮复核记录

- Rust 迁移及兼容性 14 项通过，含原 p21 拒开 9、恢复 8 后回接，以及独占升级 CLI。历史核心 6 项通过。daemon 的账本、套餐通道、旧库导入与历史联测 54 项通过，含需单独启用的 Electron / QuickJS 校验。另 1 项消息格式测试拒绝缺少预览联网许可的授权请求及渲染层注入的正文或请求体。
- 桌面通过 TypeScript 检查、构建、版本配对、`context`、`runtimeLocale`、`planCatalog`、`conversation`、`dispatch` 和 `projectPlanFlow`。构建要求 daemon 声明 `supported_schemas=[8,9]`，只声明 8 的旧二进制不能用于生成新桌面。
- 模型目录回归采用 `runtime-isolation` 调试构建和当前测试进程独占的临时资料目录，在桌面目录执行 `node test/planCatalog.mjs --isolated <调试版服务路径>`。普通开发入口未进入配对测试流程。隔离用例曾在编译并行期间等待模拟回答超时，单独重跑通过。
