# V0.2.1 三语专项验收记录

[验收条件](acceptance.md#离线原型走查) · [语言契约](language-contract.md) · [R2 跨实例验证](r2-implementation.md#跨资料实例语言和审批)

**本机离线与隔离范围已签核**　独立复核基线为 `92fa3c4`，P0 和 P1 均为 0 项，另有 3 项 P2 建议。自 `84193fb` 起，先走查 LANG-01–06 离线原型，再复验 LANG-07–12 桌面与 Lite。以下两节记录签核基线的证据，[签核后修订](#签核后-p2-跟进)与[当前环境未实测项](#当前环境未实测)单列。

## 离线原型

使用 [languagePrototype.mjs](../../apps/desktop/test/languagePrototype.mjs) 直接打开[本地页面](../ui/v0.2.1/index.html)。Edge 159.0.4402.78，每个初始语言使用独立浏览器上下文，禁用网络并检查请求和页面异常。

| 编号 | 实测与结果 |
| --- | --- |
| LANG-01 | 英文和台湾繁体环境首次打开均预设简中。设置和快捷选择器的选项依次为简体中文、English、繁體中文（台灣）。 |
| LANG-02 | 切到英文、台湾繁体再回简中，核对设置、新对话、驾驶舱、启航原句和时间格式，保留任务标题、筛选及展开行。驾驶舱与启航仅验证 B1 预览。 |
| LANG-03 | 中英混合草稿的换行、尾部空格和表情逐字保留。未提交，未观察到文件以外的请求。手选历史后不会额外叠加跨会话主题样例。 |
| LANG-04 | 刷新后保留台湾繁体，写入未知语言后刷新回简中。 |
| LANG-05 | 模拟存储禁写，英文当次生效，提示未保存。恢复写入后重试并刷新，仍为英文。 |
| LANG-06 | 三语键盘操作、焦点、缺译、整键缺失、旧版本、未知风险、取消与滚动检查通过。复现并修复 320 × 640 下失败提示遮挡底部链接，以及读完后从 1024 缩至 320 时仍可确认的问题。重排后重新检查是否读到底，缺译回退的文字标明实际语言。 |

## 桌面与 Lite

测试使用合成文本、临时应用配置和独立资料目录。主窗口使用实际渲染器与应用语言写入方，首启配对由隔离测试驱动完成。原生确认使用自动化输入，无模型外发。下表注明替身和故障注入的位置。

| 编号 | 证据和结论 |
| --- | --- |
| LANG-07 | [首启与重启](../../apps/desktop/test/runtimeLanguageFlow.mjs)验证旧版无值时默认简中，重启首屏恢复台湾繁体。切换项目、重置外观不改语言修订，切语不改主题和字号。p21 无应用级语言值，[多进程用例](../../core/agent-daemon/src/runtime/application/multi.rs)用合成旧值验证读取失败不建库，首次初始化实际写入 SQLite，再开不重读。两个资料实例均读到台湾繁体、修订 1，语言操作回执为 0。另测共用登记、末条通知丢失后补读和写入方切换。跨登录会话用预检替身验证零试连。 |
| LANG-08 | 在真实本机清单上切换三语，核对项目、筛选、时间、Bot 详情、任务 ID 和事件计数。运行中列表用 21 条只读投影模拟，保持第 2 页和轮询，未重新派发。[文本页](../../apps/desktop/test/workSurface.mjs)使用隔离模型替身，检查串流、历史、复盘、编辑器、验收条件和发送次数。原始草稿、样例及请求正文保持不变。 |
| LANG-09 | [桌面审批窗口](../../apps/desktop/test/runtimeReviewWindow.mjs)实测三语长文、切换语言后保留原文和阅读位置、最小窗体 520 × 540、脚本点击拒收、有效输入一次核销与取消。[Lite 跨进程](../../core/agent-daemon/src/runtime/lite/cross_client.rs)在 Win32 私有桌面复验冻结、期限和下次切语。[摘要反例](../../apps/desktop/test/runtimeConfirm.mjs)使用内存 DOM 与 IPC。系统事件注入范围见下文。 |
| LANG-10 | 普通键逐条回退，整键缺失用简中基线，基线不存在显示可读提示。修复空白译文、畸形参数和未绑定占位符处理。审批仅缺译时整组回退同版本简中，缺基准、旧说明、未知费用字段和错误摘要拒绝确认，保留取消出口。 |
| LANG-11 | [应用事务与恢复](../../core/agent-daemon/src/runtime/application/tests.rs)、多进程和[桌面控制器](../../apps/desktop/test/runtimeLocale.mjs)覆盖禁写后手动重试、恢复记录写失败、非法语言、同修订竞争、丢回包、重复键、异参、错误摘要、乱序和撤销重配。分别在提交前后终止合成写入方，保留旧管道句柄验证接管，原登记恢复后按应用作用域查账。结果不明不自动重发。 |
| LANG-12 | 桌面 740 个普通语义键三语逐项检查重复键、参数、实际取值和回退。审批另查[桌面资源](../../apps/desktop/shared/reviewCopy.ts)和 [Lite 资源](../../core/agent-daemon/src/runtime/lite/disclosure/words.tsv)的说明版本、必显字段、参数及呈现摘要。采用合成任务和历史记录比对状态与证据。C2 v1 的签名确认仍固定简中，单独本机核对上次操作时，时间、状态和按钮跟随界面语言。 |

[桌面审批用例](../../apps/desktop/test/runtimeReviewWindow.mjs)另用真实 Electron Tray 和 Menu 核对三语提示和菜单项，检查传给退出弹窗的按钮与默认选择。Windows 打包入口使用退出守卫，托盘验证在隔离宿主进行。重配时的撤销选择、本机清单的执行预览通过测试宿主代答。

一次并行复跑等待“撤销配对”按钮可见时超时，单独复跑通过。用例已在切语前确认窗口焦点，关闭设置后等待窗口内的选择器卸载，保留按钮可见且可用的断言。相同构建、全新临时资料连续两次串行复跑通过。

## 签核后 P2 跟进

| 建议 | 修订与复验 |
| --- | --- |
| P2-01 | 外观自定义色值的格式与对比度提示、主对话任务类型、项目规则、进度、重试及错误提示随界面切语。[外观回归](../../apps/desktop/test/runtimeLanguageFlow.mjs)核对无效色值不会写入偏好。[主对话回归](../../apps/desktop/test/planCatalog.mjs)用隔离模型核对切语时草稿、实际请求内容和发送次数。已保存的会话正文保持原样。 |
| P2-02 | [台湾繁体词表](language-contract.md)统一使用「主控台」、修订号「版本」和模型「請求」。用户条件「附加要求」与 Lite「可要求的操作」保留原义。审批资源及摘要未改动。[语义键回归](../../apps/desktop/test/runtimeLocale.mjs)逐项复验 804 个普通键，[文本页回归](../../apps/desktop/test/workSurface.mjs)核对模型请求用词。 |
| P2-03 | 核对 Windows 打包入口，首屏等待 Runtime 回读最多 2.5 秒，不另存偏好副本。控制器注入断线与 `other_session`，验证冷启动无值回退简中、进程内断线保留显示值、临时选择不写回。等待时长由源码核对，真实跨登录会话仍待实测。 |

这次复跑通过桌面构建、产物校验、TypeScript 类型检查及上述定向回归。Rust 与 Lite 沿用签核基线证据。

## 当前环境未实测

- 同一 Windows 用户在两个真实登录会话中同时运行、实际切换登录桌面，以及物理锁屏和解锁。桌面注入 `powerMonitor` 锁屏事件，Lite 向隔离窗口投递会话锁定、解锁和远程断开通知，验证旧点击失效。未改动当前登录状态。
- 未安装 Node.js 和 Electron 的干净 Windows。Lite 已在当前主机的独立 Rust 进程与私有桌面上验证，仍需在干净机复验。
- 真实模型联网、正式用户库升级和历史续用外发不属于本专项。未使用真实账号或正式资料，正式库默认仍为 CTSK 8。

## 复跑入口

1. 在 `apps/desktop` 运行 `node test/languagePrototype.mjs`。可传本机 Chromium 可执行文件路径。
2. 在仓库根运行 `cargo test --locked -p agent-daemon --bin agent-daemon --features runtime-isolation -- runtime::application:: runtime::lite:: runtime::tests::lite_queue --test-threads=2`，37 项通过。用同特性构建隔离 daemon，保留同次构建的 libtest 驱动。另构建默认特性的 release daemon。
3. 在 `apps/desktop` 运行 `node node_modules/typescript/bin/tsc --noEmit`、`node build.mjs`、`node verify-build.mjs`。直接运行 `test/` 下的 `runtimeLocale.mjs`、`runtimeConfirm.mjs`、`runtimeReviewWindow.mjs` 和 `dispatch.mjs --boundary`。
4. 按 [R1 隔离方式](r1-implementation.md)在仅本人可读写的临时目录运行 `node test/<名称>.mjs --isolated <daemon> <driver>`。首启与回接使用 `runtimeLanguageFlow`、`runtimeAttach`。运行 `dispatch`、`workSurface`、`text` 时省略驱动参数。仅对子进程设置隔离环境。
