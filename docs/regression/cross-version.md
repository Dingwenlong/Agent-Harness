# 跨版本专项回归

[总矩阵](README.md) · [演进规范](evolution.md) · [构建与运行说明](../../README.md#开发与验证)

这些项目在页面操作之外单独取证。前六项从 V0.1 起继承，后四项由 V0.2 增加。数值与范围按对应批次记录。升级协议或限额须同步更新实现、契约和测试。

X-01–10 的历史口径保持不变。按[统一顺序](integration.md#统一顺序)另取 [INT-01–08](v0.2.3.md#int-跨版本联合验收)核对三版共同约束。INT 仅在 V0.2.3 明细计数，原贯穿验收并入 INT-08。

| 场景 | 能力与不可丢的行为 | 现状 | 设计或实现证据 | 回归检查与预期 |
| --- | --- | --- | --- | --- |
| X-01 | V0.1 · 界面与 daemon 同版 | 桌面 | [启动检查](../../apps/desktop/verify-build.mjs) · [错配测试](../../apps/desktop/test/verify-build.mjs) | 当前按包版本、task_space_v1、CTSK 8 和二进制摘要核对。摘要不符时不启动探测。成套旧产物也须拦截。版本标签不替代构建身份。 |
| X-02 | V0.1 · Windows 后台续跑与重连 | 部分 | [现有边界](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/architecture-current.md) · [内存管道测试](../../apps/desktop/test/daemon.mjs) | 分开测隐藏窗口、明确交接后退出、完全退出。校验管道证明后才发首帧，通道串线即关闭。断线先查账，不能重发决定。内存管道不证明真机交接。 |
| X-03 | V0.1 · 禁用旧模型来源 | 关闭 | [AD31](../v0.2/architecture-decisions.md) · [拒绝用例](../../apps/desktop/test/projectModel.mjs) | 对 installed 和 bundled 分别尝试旧设置，均拒绝，修订不增加，不建 Studio 库。不准备权重、不改投云端。单独运行此负向脚本。 |
| X-04 | V0.1 · 历史账本升级 | 桌面 | [历史策略](../v0.2/contracts/legacy-tests.md) · [历史套件](../../apps/desktop/test/legacySuite.mjs) · [当前路径](../../apps/desktop/test/projectTransition.mjs) | 单独用固定旧版 7dae8f6 构造隔离库。复读与结算两项原作业，旧批准不重放，旧入口新增作业为零。旧环路成功不能代替新项目规划。 |
| X-05 | V0.1 · 文档解析失败与资源回收 | 桌面 | [导入契约](../v0.2/contracts/folders-and-knowledge.md) · [异常样本](../../apps/desktop/test/documents.mjs) | 宏、非法 UTF-8、损坏压缩条目拒绝。两槽占满时第三份受阻，成功和失败后槽位均可复用。不得自动外发。 |
| X-06 | V0.1 · 索引租期与授权分离 | 桌面 | [索引入口](../../apps/desktop/web/features/coding/projectIndex.tsx) · [空闲测试](../../apps/desktop/test/indexIdle.mjs) | 切画布不可沿用索引，搜文件名不续租。到期只关闭一次，重开换新 ID。不得借全局搜索恢复访问。 |
| X-07 | V0.2 · 控制台性能和空闲代价 | 部分 | [Alpha.3a 样本](../v0.2/alpha.3a.md) · [窗口测试](../../apps/desktop/test/consoleWindow.mjs) | 千条打包主窗热首屏 P95 ≤300 ms，验收至计数更新 ≤1,000 ms。开关 50 次核对监听器与内存趋势，另空闲 10 分钟无新增业务记录。合并驾驶舱后重测。 |
| X-08 | V0.2 · 目录扫描与分发限额分开 | 桌面 | [Alpha.4](../v0.2/alpha.4.md) · [扫描测试](../../apps/desktop/test/directory.mjs) | 扫描实际读取前扣 4 MiB 总额内的本次额度，读取失败也计入。有效包内容限额 1 MiB，不能与扫描总量互换。 |
| X-09 | V0.2 · 分发包写入与失败恢复 | 桌面 | [目录契约](../v0.2/extension-directory-contract.md) · [分发测试](../../apps/desktop/test/distribution.mjs) | 按 Alpha.5 分发协议。最多 32 个非空文本，单个 ≤64 KiB，合计 ≤768 KiB。同父目录暂存并回读，目标已存在不得覆盖。不提交、不上传、不自动启用。 |
| X-10 | V0.2 · 版本与项目授权绑定 | 部分 | [画布引用](../v0.2/mini-tools-contract.md) · [目录状态](../../apps/desktop/electron/extensions/directoryStore.ts) · [分发回归](../../apps/desktop/test/distribution.mjs) | 同名换摘要、导出再导入、切项目、撤权和重启逐项核对。画布引用不能转授权，静态内容可读不代表可执行。真实小工具执行仍关闭。 |
