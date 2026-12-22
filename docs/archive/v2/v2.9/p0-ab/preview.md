# Centaurus 2.9.0-preview.1 · ChatGPT 个人试用

[授权契约](../../../../v0.1/contracts/p0-ab/chatgpt.md) · [个人区](../../../../v0.1/contracts/p0-ab/storage.md) · [故障恢复](../../../../v0.1/contracts/p0-ab/vault.md) · [分阶段验收](../../../../v0.1/contracts/acceptance.md)

本文仅描述 preview.1。当前构建与个人库兼容性见 [preview.2 套餐文本任务](../p0-c/preview.md)。

这个 Windows x64 试用包支持连接、续期、选择模型、切换与断开。**尚未开放云端任务。** 选择模型后仍由原有本机流程处理 Work 和 Coding。当前版本不会发测试提示词，不会自动改用 API Key。

## 试用步骤

1. 从完整的 `target/desktop-v29` 目录运行 `Centaurus.exe`，保留旁边的 `resources` 目录和运行库。请直接运行个人版，旧版、开发启动和自定义 Chromium 数据目录不能读取正式个人凭据。
2. 打开左侧栏底部的 **个人模型**，点击 **Continue with ChatGPT**。核对原生提示后选择“打开系统浏览器”。只在 OpenAI 官方页面登录并选择自己的账号、工作区及授权范围。
3. 回到 Centaurus，在原生窗口核对本次授权后选择“保存到本机”。如果只想体验授权，可以停在这里。显示“仅已登录”时可单独选择“授权套餐用量”。“套餐已授权”表示本机已核验授权范围，尚未核验剩余额度。
4. 如需选模，点“选择模型”，确认读取目录。按原生窗口中的编号选择，再核对实际标识和用量来源。查看当前选择也可以打开“查看或更换模型”，在读取目录前取消。用量由 [ChatGPT 设置](https://chatgpt.com/settings/usage)管理。
5. 再次启动并打开个人模型可查看本机状态。用“切换账号”选择已保存的本机别名，或添加另一个注册。断开将清除本机令牌和套餐模型选择，保留注册映射、本地资料和订阅。远端撤销未确认时，请在 ChatGPT 设置中核查。

首登时系统浏览器会接收用于注册和验证本次交互的参数。申请基本账号信息、离线续期和套餐用量权限。身份、注册与限制记录，以及可续期凭据仅保存在当前 Windows 用户的受保护区域。本版不读取其他程序的登录状态或 ChatGPT 对话。不要向任何人发送授权链接、回调地址或凭据文件。流程最多五分钟，本机确认最多两分钟。若取消、超时或窗口重载，请重新操作。

## 适用条件与实际边界

- 仅用于本人控制的 Windows 本机个人试用，不提供代用、代理、付费分发或托管服务。按 [OpenAI 支持范围](https://developers.openai.com/siwc/token-sharing-open-source)和[条款](https://openai.com/policies/sign-in-with-chatgpt-terms/)核对具体发行形态。实际能否使用套餐由服务方、本人账号和工作区决定。再次分发需独立复核。
- [主进程](../../../../../apps/desktop/electron/personal.ts)只接受预定义操作。允许的试用构建使用 `plan_connect_v1` 配对清单。独立的 [Rust 入口](../../../../../crates/agent-daemon/src/personal/mod.rs)检查私有管道对端、可执行文件及界面摘要。该清单用于发现版本错配，不能替代代码签名。首版未签名，不防御已经掌控本机用户或能整体替换安装包的攻击者。
- 实际传输沿用桌面端父子进程私有管道，每个受信主文档单独启动同一二进制的 `personal` 模式，避免阻塞 Studio。未启用通用 HTTPS RPC。根激活仅在这条没有其他业务权限的专用管道内发生一次。主进程负责原生确认，daemon 生成选项和一次性挑战。重载或退出时作废整条管道。候选契约要求的通用握手、签名发行与跨窗口授权尚待独立验证。
- [本机凭据](../../../../../crates/agent-daemon/src/personal/vault.rs)使用 Windows 当前用户 DPAPI、专用 ACL、独占锁和独立进程回读。[索引](../../../../../crates/agent-daemon/src/personal/store.rs)仅指向已确认的槽。首次建立独立 `Centaurus Personal Preview` 个人区，桌面样例数据独立保存在 `Centaurus 2.9 Preview`。不迁移 v2.8、Studio 或 G0 旧库。保留原程序和数据，回退可直接使用原版本。删除程序目录不会替你断开账号。
- [文本任务仓储](../../../../../crates/agent-daemon/src/personal/tasks.rs)仅提供内核内部冻结、幂等回执、撤权与投影能力。未桥接 Studio，也未新增可派发任务。[适配器](../../../../../crates/agent-daemon/src/personal/oauth.rs)仅提供登录、目录、刷新与撤销，生产路由中没有 Responses 请求。P0-C 另行验收。

## 构建与验证

本轮在 Windows x64 上使用 Rust 1.93.0 MSVC、Node 24 与 Electron 45.3.4。Rust 工作区 178 项测试通过。默认跳过的公开端点测试另行执行通过。TypeScript 类型检查、11 组既有桌面测试、打包版个人通道检查和桌面回归通过。全仓严格 Clippy 仍被原有内核枚举大小警告阻断。

在具备 Windows MSVC、Rust、Node 和 npm 的开发环境，从仓库根运行。目标输出目录须为新的独立目录，打包器不会覆盖已有程序。普通 `package:win` 不生成授权配对清单。

```powershell
cargo test --release --workspace --locked
cargo build --locked --release -p agent-daemon
Set-Location apps/desktop
npm ci
npm run build
npm run package:personal
node test/personal.mjs ../../target/desktop-v29/Centaurus.exe
node test/centaurus.mjs ../../target/desktop-v29/Centaurus.exe
```

| 已检查 | 证据和局限 |
|---|---|
| 注册协议 | 服务商的公开发现文档和 JWKS 实际读取及校验通过。可在仓库根显式运行 `cargo test --release --locked -p agent-daemon --bin agent-daemon public_discovery_and_jwks -- --ignored`。不使用用户账号 |
| Windows 存储和控制 | 实际回环套接字、合成签名、隔离的 DPAPI、跨进程回读、排他锁、个人库、令牌轮换中断、原绑定保护、角色与修订拒绝、撤销失败清理均有本机测试 |
| 桌面流程 | 独立测试目录验证首次创建、取消、重启。使用单独构建的替身测试授权保存、主动选模、重启读取与断开。交付包排除替身，另用[打包检查](../../../../../apps/desktop/test/personal.mjs)验证通道配对、输入和自定义数据目录隔离 |
| 仍待本人验证 | 真实系统浏览器同意、特定账号的实际权限、真实模型目录、到期续期、远端撤销及渠道资格。未使用真实账号、未发送用户任务、未做消费测试。以上不计作真实渠道验收通过 |
