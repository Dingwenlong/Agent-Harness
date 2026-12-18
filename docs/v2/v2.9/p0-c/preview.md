# Centaurus 2.9.0-preview.2 · ChatGPT 文本任务

2026-12-18 · Windows x64 个人试用 · [上一版授权与选模](../p0-ab/preview.md) · [个人模型设计](../personal-models.md) · [验收条件](../acceptance.md)

**这一版可以逐次确认，用自己的 ChatGPT 套餐发送一个 Work 文本任务。** 已接入官方请求路径。真实账号的访问资格、返回内容与实际用量仍待本人验证。本地试用包未签名，仅供本人控制的设备使用。分发或托管前另行核对[接入范围](https://developers.openai.com/siwc/token-sharing-open-source)和[服务条款](https://openai.com/policies/sign-in-with-chatgpt-terms/)。

## 第一次使用

1. 退出旧的个人试用版，在完整目录中打开 `target/desktop-v29-text/Centaurus.exe`。请保留相邻的资源文件。开发版、普通离线包与自定义用户数据目录无法打开个人凭据。
2. 点侧栏「个人模型」，也可从 Work 首页点「ChatGPT」。已授权并已选模的用户可直接进入「ChatGPT 文本任务」。新用户点击「Continue with ChatGPT」，在系统浏览器中选择自己的账号和工作区，明确同意套餐用量权限，回到本机确认保存，再点「选择模型」。登录、获取目录和保存选择都不会试跑推理。
3. 在独立窗口点「试一句」或自行输入，例如“将周五例会改为线上，写一条简短通知。”点「核对并发送」或按 Ctrl + Enter。核对接收方、账号别名、模型、计费来源、固定指令及本次正文。长文需滚动至末尾。取消保留草稿，只有「确认发送一次」会允许推理。
4. 可以停止生成。仅完整通过校验的回答可供「采纳回答」或「不采纳」，两者只写本机评价。新任务不会附带上次问答。左栏最多展示最近 8 条，较早记录仍保存在本机。断开后可用「查看本机文本记录」读取。
5. 「管理用量」经确认后打开 [ChatGPT 用量设置](https://chatgpt.com/settings/usage)。套餐也可能消耗你另行启用的点数。服务端返回的 Token 与金额分别显示，未提供的金额保持未知。关窗、断线或停止都不能保证远端没有产生用量。

**兼容性。** 首次确认且本机成功登记发送时，个人 SQLite 库从 v4 升级至 v5，发送失败也可能已经升级。preview.1 无法再管理升级后的个人库。以后在 preview.2 中查看历史和断开授权。首次登录、查看历史、预览和取消不触发此升级。之前的程序、Studio 画布与 G0 数据独立保留。不要删除个人库来重试授权。

## 允许发送什么

- [文本窗口](../../../../apps/desktop/web/text.tsx)使用单独输入框，无文件、工程、记忆、画布、选区、历史和工具入口。每次最多 16 KiB UTF-8。用户自行键入或粘贴的内容无法自动识别其来源，请勿填入仅限本机的内容。任务正文和回答保存在当前 Windows 用户的个人库中。凭据另用 DPAPI 保护，数据库正文未做全库加密。
- [主进程](../../../../apps/desktop/electron/textHost.ts)为文本和确认窗口分别分配临时会话，拦截外部请求与导航，主画布没有发送接口。确认页由隔离的[预加载程序](../../../../apps/desktop/electron/reviewPreload.ts)逐字填充，不执行用户或模型文本。受信主进程只把本次选择返回给原始私有管道。关闭或重载使会话失效。
- [发送控制](../../../../crates/agent-daemon/src/personal/text.rs)只接受随机任务号、正文和预期配置修订。Rust 在可信窗口构造预览，确认后复核配对、授权范围、注册、模型与期限。必要时先安全续期。连接和推理采用不同操作，窗口不能传目标、凭据、许可或计费覆盖。
- [推理适配器](../../../../crates/agent-daemon/src/personal/oauth/inference.rs)遵循[官方推理协议](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference)，仅向 `POST https://api.openai.com/v1/responses` 发送选定模型、固定指令、单条用户输入、`stream=true` 与 `store=false`。关闭重定向、代理、自动重试和工具。`store=false` 仍涉及将确认内容交给 OpenAI 处理。
- 单任务只允许一次尝试，前台同时最多一个。120 秒和 64 KiB 输出均为本机接收限制，无法保证远端的 Token 或费用硬上限。有此要求时请取消。没有 API Key 回退、自动换号、后台执行、续问或自动探测用量。

## 中断和恢复

[账本](../../../../crates/agent-daemon/src/personal/ledger.rs)在同一事务内执行[迁移](../../../../crates/agent-daemon/src/personal/ledger/005.sql)、冻结新输入、创建根任务并登记一次可能已经外发的尝试。模板、账号别名、模型、主体、配置版本和输入均绑定到请求摘要。旧的冻结任务没有派发通道。事务失败不启动网络工作。未决尝试在下次打开时标为中断，不重放。审计事件不含正文、令牌或远端错误原文。

[流校验](../../../../crates/agent-daemon/src/personal/oauth/inference/events.rs)仅预览可见文本。通过顺序、内容、唯一完成事件和正常收尾校验并再次核权后，结果才进入待验收。停止、截断、工具项、重复终态、未知帧和超限均不交付半截答案。历史回读复核归属、来源和证据摘要。断开授权保留本机历史。

按[官方错误说明](https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery)区分明确的套餐限制、资格不足和临时错误。裸 HTTP 状态码与错误文案不能改变额度。明确限额或不符合资格后，该注册跨重启暂停发送。当前版本没有可信的自动解除渠道，也未实现 `task.resume`，重新登录不会解除限制。临时故障保留配置，不自动重试。

维护者可在试用包 `resources` 中分别以 `personal-connect.disabled` 和 `personal-text.disabled` 标记停用新授权和新发送。停用不撤销已发请求，断开和历史仍可用。配对清单仅用于版本一致性检查，不能防止有权替换整个程序的攻击者。

## 开发和验收

构建要求 Windows MSVC、Rust、Node 和 npm。使用新的输出目录，打包器不覆盖已存在的程序。

```powershell
cargo test --release --locked --workspace
cargo build --release --locked -p agent-daemon
Set-Location apps/desktop
npm ci
npm run build
npm test
npm run package:personal
node test/personal.mjs ../../target/desktop-v29-text/Centaurus.exe
node test/centaurus.mjs ../../target/desktop-v29-text/Centaurus.exe
```

| 范围 | 已取得的证据 | 尚待验证 |
|---|---|---|
| M07、M08、M13 | 固定目标、字段白名单、逐字预览与取消，隔离打包测试验证普通窗口不能直接发送 | 真实账号从浏览器授权到完成一次无敏感信息的官方请求，核对实际模型和次数 |
| M09、M10、M14 | 分片和错误帧、超时、停止、未知用量、限额持久化、事务失败和崩溃恢复。独立替身构建完成桌面流程 | 真实流事件兼容性、套餐用量与后续恢复。不要主动消耗完额度来触发限额 |
| M11、M12、M15、M16 | 个人库重开、隔离凭据回读、断开后查看本机历史、打包通道配对与用户目录隔离 | 真实账号续期、撤销、渠道限制和正式签名发行，仍未放行 |

工作区 192 项 Rust 测试通过，另行运行公开发现文档与签名密钥检查通过。TypeScript、11 组既有桌面测试及[新窗口测试](../../../../apps/desktop/test/text.mjs)通过。开发时的隔离替身未打包。真实账号、对话和额度没有用于自动化验收。候选 v2.9 的分支、网页、工程执行及写回保持原状态。
