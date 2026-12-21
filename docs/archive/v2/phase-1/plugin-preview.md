# v2.7.0 桌面预览 · 本机插件与任务进度

[架构批次](../architecture-v2.7.md#811-插件建设顺序与验收) · [完整目标](../../../v2/phase-1/plugins.md) · [桌面操作](../../../v2/phase-1/desktop-modes.md) · [首个清单](../../../../crates/agent-local-tools/src/studio/plugins/asset-inspector/plugin.json)

后续版本见 [v2.7.1 桌面预览](plugin-preview-271.md)。本文保留首版实现与验证记录。

## 试用

1. Windows 上启动轻量包或离线包。两者共用同一个 v2.7 预览资料库，切换前退出另一版。旧版预览资料库保持独立，不自动搬迁文件。
2. 在「Mini App」的 Work 页搜索「查重」，展开「查看能力」。这里可以查看权限、输入输出约束和包摘要。切到 Coding，资料检查应从当前工具结果中消失。上方管理卡始终可用。
3. 在画布选中 1 至 32 项，使用「资料检查」并开始检查。要验证重复计数，可先导入两份名称不同、内容相同的文本文件。报告应列出同一组的两个版本和一个重复副本。
4. 在任务中心检查报告来源及输入版本。停用工具并重启，验证原报告仍在资料空间，旧工具引用不可用于新任务。重新启用后须重新查找。

轻量包可用资料、知识、画布、手动任务和本机检查，无模型权重、隐式下载或付费回退。离线包增加经清单核对的本机推理组件，可用双模型写作和编程。两者均不加载外部插件代码，无 Cordis 依赖。

## 本地管道与持久化

主进程通过已有私有标准输入输出管道与 daemon 通信。[桌面桥接](../../../../apps/desktop/electron/preload.ts)仅增加窄接口。[Rust 命令](../../../../crates/agent-proto/src/workspace.rs)拒绝未知字段。这里的工具发现服务于本机 Work 操作，尚未向模型、PTC 或第三方开放通用调用入口。

| 命令 | 当前行为 |
|---|---|
| `state` | `plugins` 仅含目录修订、管理卡和启用状态。无 Schema 或 Skill 正文。缺失或无法登记内置包时，保留工作区、任务和成果读取。 |
| `tool_search` | 按画布、工作模式、检索词和启用状态筛选。只返回摘要和绑定，未命中返回空列表。 |
| `tool_describe` | 复核绑定后返回选中工具的输入输出约束、权限和使用说明。说明只供查看，未经审核不变成自动执行规则。 |
| `plugin_configure` | 内置包只支持启用与停用。按期望目录修订比较后写入，实际状态改变时更换工作区代次。 |
| `inspect_selection` | 在同一写事务内核对包、工具、工作模式、画布及修订、选区版本和操作键。重复提交相同请求回读历史，改动同键输入则拒绝。旧管道 `app` 和无绑定的 `run/inspect` 不能绕过检查。 |
| `chief_progress` | 按任务键与可选已知修订读取一条最新状态。修订相同返回空的 `run`。交付附带关联任务、产物及发生回填的画布。过期游标取该任务当前值，查询异常时由桌面重取状态。 |

[静态目录](../../../../crates/agent-local-tools/src/studio/plugins.rs)将固定资源随 Rust 二进制一起发行，启动时仅构造目录，按需解析 Schema。包摘要覆盖固定路径、长度和内容哈希。该摘要用于版本绑定，未实现第三方签名验证。受信变换仅接收名称、版本、字节数和摘要，输出分组下标。宿主验证分组覆盖、唯一性和同摘要约束，然后生成 Markdown。报告须经原任务验收流程。

[工作区存储](../../../../crates/agent-storage/src/studio/plugins.rs)沿用 `preferences.inspect`，增加 `plugin_epoch` 键和 `job_plugins` 来源表。旧任务来源为空。新增记录随任务和报告一并提交，停用后保留。通过现有桌面事务安装，未更改独立的 Phase 1 参考库。

[进度合并](../../../../apps/desktop/web/progress.ts)在有活动任务时每 900 毫秒查询一次，同一时间最多一个请求。UI 拒绝串任务、停止后倒退以及较旧画布。当前同步最新状态，不保证逐条重放中间事件。

## 构建与验证

在 Windows 仓库根目录准备 Rust、Node 和项目锁文件对应依赖，使用新的输出目录。离线包的第三个参数为本机模型目录，文件须符合[模型清单](https://github.com/Dingwenlong/Agent-Harness/blob/43a5f0c9c93796b073be0a404e30007db70a2d02/apps/desktop/models-win.json)和[许可要求](https://github.com/Dingwenlong/Agent-Harness/blob/43a5f0c9c93796b073be0a404e30007db70a2d02/apps/desktop/MODELS.md)。

```powershell
cargo test --workspace --all-targets --locked
cargo build --release --locked -p agent-daemon
Set-Location apps/desktop
npm ci
npm run build
npm test
node package-win.mjs ../../target/desktop-v27 ../../target/release/agent-daemon.exe --lite
node test/plugins.mjs "../../target/desktop-v27/Agent Harness.exe"
```

[Rust 用例](../../../../crates/agent-daemon/tests/plugins.rs)与[桌面用例](../../../../apps/desktop/test/plugins.mjs)覆盖权限变化、跨工作区及画布引用、同键重试、越界输入、重启与历史访问。[进度用例](../../../../apps/desktop/test/progress.mjs)覆盖重复交付、取消、旧版画布和跨任务响应。

在同一次 Windows 构建中，轻量目录约 388 MB，含模型目录约 2,034 MB，均为未压缩文件字节数的十进制近似。以同一条已中断的测试任务，通过 daemon 管道读取包含换行的 UTF-8 回复，4 份及 104 份资料的完整响应分别为 2,281 和 40,671 字节。两次单任务响应均为 335 字节，已知修订命中均为 98 字节。运行中的审查记录、交付产物及画布大小会影响实际响应。

上述抽样只覆盖磁盘与传输量。空闲内存、CPU、首启、负载曲线与模型费用尚未测定。海报迁移、第三方安装、受限 Wasm 插件、可选模型包管理、外部连接及企业接入未包含在本批。
