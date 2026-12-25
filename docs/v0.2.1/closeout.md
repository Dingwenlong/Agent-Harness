# V0.2.1 Preview 1 · 内部复验清单

**待独立复核。** 复验包对应源码提交 `a9b92a5`。本轮以 `c38a0c6` 为起点，保留 [p21](../v0.2/beta.md) 和既有签核的范围。按[本版 27 项](../regression/v0.2.1.md)追踪继承、增补和待验项。自动化数量与用户场景分别统计。未发布公开版本，也未切换正式用户资料。下一版仅提交 [B1 实施前技术评审](../v0.2.2/b1-tech-review.md)。

## 独立复核顺序

| 对照项 | 复核入口与边界 |
|---|---|
| R1-01、02 | [R1 本机证据](r1-implementation.md#r15-复核入口)覆盖显式初始化、根身份、并发启动、8.3 别名与独立客户端。核对下文 Junction 补验。无 Node.js / Electron 的干净 Windows 仍需单独跑四行清单。 |
| R1-03、04 | 对照 [R1 修订](r1-implementation.md)、[CTSK 9 演练](ctsk9/README.md)。断开仅撤前台资格，在途按原键结算。保留未决账。p21 只回接仍在 CTSK 8 的资料，已产生新回执的 9 不得用旧副本覆盖。 |
| R2-01、02 | 复核[多客户端与幂等](r2-implementation.md)。原登记、同一项目与同一摘要查账，跨登记和换参不能取得原决定。见下文查账增补。 |
| R2-03、04、05 | 复核断线、游标缺口、慢端隔离、SDK 停等与取消，以及下文双入口压测。SDK 的观察能力不扩为控制权限。 |
| LANG-01–06、07–12 | [三语专项与三项 P2](lang-verification.md)保留原型、桌面和 Lite 各自的签核范围。真实锁屏、同用户跨登录会话和系统输入环境单列，不能由隔离窗口或预检替身替代。 |
| CTX-01–06 | 对照 [历史续用](history-implementation.md#preview-1-补验)。已修复旧授权来源被 64 个失效项挤出、同前缀定位未命中。核对不可用来源不占候选预算、按原会话轮次和消息摘要重新核权，撤权和过期后拒绝定位。未新增表、索引、触发器或外发许可。 |

## 真实目录联接

本机由 Rust 子进程直接执行 `mklink /J` 时 Windows 拒绝创建。用 [junction.ps1](../../core/agent-daemon/tests/junction.ps1) 在 Rust 新建的私有临时根中由父进程预置三条真实联接，Rust 核对挂载点标记和实际目标。入口从原根改到第二根时拒绝继续，原根仍被锁定，第二根未建库。切回原根也不恢复旧访问资格。独立运行两次均通过，未修改系统权限。直接创建失败仍报错。

## 查账与并发

独立清单 `operation.get` 新增受限的 `dispatch.release` 查询，复用 [原 C2 预约和回执](runtime-contract.md#客户端重启与查账)。[帧级测试](../../core/agent-daemon/src/runtime/protocol/checklist/tests.rs)逐项比较专用与通用入口的在途、异摘要与查无回执情形。未知结果禁止自动重发。旧桌面保持专用通道，纯观察端和不支持的动作不得借用该入口。

[复合压测](../../core/agent-daemon/src/runtime/protocol/dual_entry.rs)在 Windows x64 发布配置下运行。保留 1,000 条可见历史和 2 个活动根，Lite 挑战保持待确认，观察端停止读取并积压 25,000 B。三个已配对独立进程每轮并行读取 `conversation.find`、`task.get`、`operation.get`。同一旧桌面连接先发 `task.review`，不等回复即排入 `console.snapshot`。计时包含写入排队和管道往返，不含 Electron 渲染。

| 首屏样本 | P50 | P95 | 最大 | 8 秒超时 |
|---|---:|---:|---:|---:|
| 预热 5 次后连续 100 次，每次 50 行，零剔除 | 150.881 ms | 189.070 ms | 222.097 ms | 0 |

P95 低于 300 ms。并行查询收到 300 个有效应答，100 个验收决定可回读，取消 Lite 后零增根。断开后连接配额与缓冲预算归零。

另跑 [旧桌面单入口基准](../../core/agent-daemon/tests/desktop/console_load.rs)，相同数量的历史与活动根。首屏、第二页、按键详情、并发验收、排在 8 个 Studio 读取之后各 40 次，P95 分别为 56.622、51.914、2.160、65.131、58.391 ms。外部验收到通知及到新快照各 20 次，P95 分别为 221.217 和 276.904 ms。

```powershell
& .\core\agent-daemon\tests\junction.ps1
& .\core\agent-daemon\tests\junction.ps1 -Workspace
cargo test --release --locked --offline -p agent-daemon --bin agent-daemon runtime::protocol::flow_tests::multiple::dual_entry::dual_entry_reads -- --exact --ignored --nocapture --test-threads=1
```

## 回归与产物

本机使用合成资料和单用户私有临时目录。桌面脚本在空目录先显式初始化，重开不补建。仅隔离测试使用 `runtime-isolation` 调试程序。生产包按[构建说明](../../README.md#开发与验证)使用默认特性重新构建。

- Rust 工作区 `--release --workspace --offline --locked` 通过 610 项，失败 0 项，默认忽略 8 项。忽略项中的两组压测、QuickJS、SDK、同根回接、迁库演练均已另跑。需本人操作的原生首启和在线 OIDC 发现本轮未跑。
- CTSK 9 隔离演练 5 项通过。开启 `CTSK9_VERIFY_P21=1` 补验旧包拒绝 9、回滚副本重开 8。八处中断点均只观察到完整的 8 或 9。87 个约束拒绝、24 笔事务，模式摘要与[签核版本](ctsk9/README.md)一致。
- TypeScript `tsc --noEmit` 通过。按 `package.json` 逐项运行桌面 `pretest` 5 项、`test` 43 项。首次构建配对校验发现并行发布配置的 Rust 测试替换了目标程序。43 项脚本全部通过，恢复默认特性构建后 5 项前置检查全部复跑通过。
- 独立 Runtime 进程集成 6 项通过，1 项交互配对默认忽略。另跑 p21 同根回接四个阶段、独立 TypeScript SDK 观察与取消、真实 QuickJS 校验，均通过。
- 旧版 `7dae8f6` 在隔离目录建立 Studio 数据，当前版本复核两次结算，新增作业为零。历史 3 个命令行和 6 个桌面脚本均通过。
- LANG-01–06 离线三语原型、`runtimeReviewWindow`、`runtimeLanguageFlow` 与 `runtimeAttach` 通过，覆盖首启、配对、重启回读、原生确认、撤销后直接配对、旧桌面附着与原交付核验。
- 复验顺序为 Rust 全量与选跑压测、`cargo build --release --locked -p agent-daemon`、桌面构建、桌面校验及打包。避免在桌面构建与打包之间执行共享同一目标目录的发布配置测试。桌面隔离夹具需先构建 `--features runtime-isolation` 的调试程序，按根目录说明传入绝对路径。
- 回归矩阵 555 项、8 份明细，检查器 17 个测试、33 组页面、跨版原型与 5 份离线契约检查均通过。

### Windows x64 复验包

- 使用成包的 `Centaurus.exe` 与独立临时资料运行 `test/centaurus.mjs`，首页、画布切换后会话草稿、原生拒绝、重启和主题检查通过。
- 未签名的 Windows x64 内部复验包为 `target/Centaurus-v0.2.1-preview.1-win-x64.zip`，173,635,038 字节。SHA-256 为 `faba499b43c5996008d4d86dcb3fab9f81e17f4bf932c77db04c3157758fd8a2`。
- 从 ZIP 重新读取的 125 个文件逐一匹配打包目录。`personal-preview.json` 中 6 个主文件及 7 个附加文件均匹配。桌面版本 `0.2.1-preview.1`，协议 `task_space_v1`，默认 CTSK 8，支持 8 和 9。

## 保留项

正式用户库默认 CTSK 8，CTSK 9 需显式离线升级并另行授权。未向真实 ChatGPT 套餐发送历史问答，未替代 Claude、Gemini、DeepSeek 真实渠道验收。未执行真实断电、锁屏与跨登录桌面切换，也未在未安装 Node.js 和 Electron 的干净 Windows 上完成实机验收。上述缺口继续单列。B1 技术评审不开放新入口或任何 Bot 写权限。
