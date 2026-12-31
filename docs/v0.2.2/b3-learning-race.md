# B3 双窗学习与发布复验

对应 [B3 技术评审的继承项](b3-tech-review.md#继承与故障复验)和[整批验收](b3-acceptance.md)。本项只验收 Windows 本机同一写入方的两种提交顺序。

## 运行条件与边界

- [Rust 隔离驱动](../../core/agent-daemon/src/desktop/bots/tests/race.rs)每次在专用临时目录从 CTSK 8 迁至 11 并初始化 DIR3。按同一属主、同一项目创建四个已验收的合成本机清单根。一个 `Tasks`、一个桌面执行登记、一个 `Channel`。测试使用独立临时应用目录、DPAPI 和真实学习回执。无模型、密钥或网络请求。
- [双窗脚本](../../apps/desktop/test/learningRace.mjs)在两个独立 Electron 进程中各开一个真实窗口。两边独立缓存短引用、使用独立 Chromium 会话，共享相同项目资料和待查账目录。单主进程里 [learningPending](../../apps/desktop/electron/security/learningPending.ts) 对同一登记同一项目串行化，所以用两个进程让两条请求都能抵达写入方，保留每端原有互斥。
- [测试主进程](../../apps/desktop/test/learningRaceMain.mjs)使用原 preload、项目 IPC、学习宿主。学习写入通过测试按钮的可信点击和 [Win32 Lite](../../core/agent-daemon/src/runtime/lite/automated.rs) 私有非活动桌面确认。两个窗口均使用真实预览和意图，没有向渲染层提供摘要审批能力。技能发布、加载和撤回验收使用原 Electron 确认路径，由夹具核对窗口、按钮和披露摘要后应答。
- 两个窗口走测试专用的 Playwright 与子进程管道，复用已绑定桌面的执行身份和能力协商。该测试不覆盖正式桌面多开、独立客户端配对、生产传输或跨端登录。普通界面对已采纳的依据只显示撤回，重复采纳用宿主支持的同修订请求验证。查账时以错误登记调用存储入口，验证身份不匹配被拒。不会创建第二个正式登记。

从仓库根目录执行。Windows 需可用的 Node、Electron、已安装的桌面依赖和允许创建私有非活动桌面的交互用户。将当前进程的 `TEMP` 与 `TMP` 指向同一个用户私有临时目录。脚本不写仓库 `dist`，测试退出时由驱动释放临时资料。

```powershell
cargo --config 'profile.release.package.agent-daemon.debug-assertions=true' --config 'profile.release.package.agent-storage.debug-assertions=true' test -p agent-daemon --release --features runtime-isolation --bin agent-daemon isolated_desktop_learning_race -- --ignored --nocapture --test-threads=1
```

## 并发观察

两个真实窗口都在修订 1 取到同一学习目标的独立预览。第一道屏障等两个 `bot.prepare` 返回，再让两端分别登记待查账项。第二道屏障等两条 `bot.commit` 到达，按指定顺序提交。发布场景等两个原生确认流程都到达提交点再分别放行。此处观测的是两个在途请求的确定性串行顺序，未依赖启动延迟或通知到达顺序。

| 场景 | 断言 |
| --- | --- |
| 采纳先行 | 采纳提交修订 2，丢弃该提交回包。撤销按旧修订失败。重开采纳端，按原登记查到账，再查无未结项。 |
| 撤销先行 | 撤销提交修订 2。采纳按旧修订失败。两端重读均只有第一轮的一个有效依据。 |
| 发布先行 | 只有一个版本发布成功。撤回原成果验收后不能加载、搜索或重新从原根提炼。 |
| 撤回先行 | 撤回成功，已预览的发布被拒绝，活动版本数不增加。 |

## 实测结果

2026-12-31 在 Windows 运行 `isolated_desktop_learning_race`，1 项通过，0 项失败，耗时 111.52 秒。Node 24.16.0，Electron 45.3.4，启用调试断言的 Release 隔离测试程序 SHA-256 前 12 位为 `4d0103a98db2`。两份桌面脚本均通过 `node --check`。

- 两个竞争组中的第二个请求均收到绑定请求摘要的 `ERR_APPROVAL_STALE`。对应窗口的 preload 返回 `ERR_LEARNING_CHANGED`。采纳胜出的客户端丢回包后先收到 `ERR_LEARNING_UNKNOWN`，重启查账依次返回 `accepted` 和 `none`。换登记查询返回 `ERR_SCOPE_INVALID`。
- 两个原始归因目标各有 2 个决定，共 3 条 `learning_credit` 记录、2 个独立候选、1 个有效归因。两次按原键查账均无新增决定。两次撤回原成果验收均成功，两个根均不可再次预览提炼。
- 脚本初版将任务总数预期为 4，实得 6。核对[发布账本](../../core/agent-storage/src/local_tasks/store/learn/publish.rs)后分别断言 4 个原任务根的项目、会话和标识保持不变，另有 2 个独立的 `skill.publish` 审计根，每次冻结草稿各建一个。全程 `personal_inference` 为零行。此项只覆盖本机清单，未产生真实模型费用。

## 提交前自查

按[五项清单](../regression/precommit.md)核对。

1. **入口**　新增驱动仅在 `cfg(test)`、`runtime-isolation` 和调试断言同时开启时编译，显式运行忽略测试。所有根来自当次迁库。未改生产入口、默认开关及冻结模式。
2. **跨层**　分别验证桌面提交结果、权威回执以及只读数据库的任务、学习决定、独立候选与模型尝试数。双端通过原绑定和 IPC 检查，授权仍由 Rust 复核。
3. **输入**　没有新增生产文本、查询或导入入口。将首窗合法短引用交给另一窗，要求拒绝且决定数不变。
4. **失权与重放**　每组两条提交只增加一条决定。按原操作键和摘要重复查账，逐字段比较回执，错误登记不得读取。重复采纳不增加独立候选，撤回原成果立即阻断技能。
5. **生命周期**　主动丢弃已提交回包并重启原 Electron 客户端。只重查，不重发。守护侧持续运行。没有增加产品写锁、轮询、磁盘预取或重试。
