# B2 成员模型渠道实机复验

**B2 桌面隔离复验与实机计费分开记录。** ChatGPT 套餐、Claude、Gemini 和 DeepSeek 的成员真实发送暂记阻塞。成对 Release 登录与计费验收仍待完成。 当前 Windows 用户下的专用密钥测试单列，正式资料和现有用户凭据不参与。原编号沿用[验收表](acceptance.md)和[B2 技术评审](b2-tech-review.md)。以下各项仅列渠道侧待验范围，其他证据仍见[实施记录](b2-implementation.md)。

## 1. 实机前置条件

1. 准备独立的 Windows 虚拟机或专用本地用户，使用该用户正常登录后的默认本机资料目录。仅使用新建合成项目和验收专用账号。已获准在安全隔离联网环境以合成文本和低成本型号复验已配置渠道。不得扩大到其他账户、真实项目或未获授权的联网场景。禁止重定向系统目录、复制正式库或导入现有用户凭据。
2. 使用同一提交的 Windows Release 守护与个人版桌面。仓库根目录执行 `cargo build --locked --release -p agent-daemon --bin agent-daemon`，再于 `apps/desktop` 分别运行 `npm run build -- --task-center --launch` 和 `npm run build -- --task-center --launch --bots`。每次构建后立即执行 `node package-win.mjs <新输出目录> ../../target/release/agent-daemon.exe --lite --personal-local`，分别生成维护版和成员版。保持默认构建关闭成员功能，不覆盖现有安装、修改成品或复用旧清单。
3. 核对包摘要和 `resources/personal-preview.json`。主进程校验 `personal-local-preview`、`personal_text_v1`、`plan_connect_v1` 和 daemon 摘要。[Rust 端](../../core/agent-daemon/src/personal/channel.rs)另验进程位置、桌面程序、主进程、预加载、网页、HTML 及全部七个 `text_files`。开发模式、`--user-data-dir`、非默认路径、隔离调试构建均不能用于真实渠道验收。勿移除停用标志或绕过配对。
4. 在专用用户的新环境首次启动已配对应用，完成本机初始化。核实没有后台工作、未结操作与其他写入进程，正常退出。确认有已验证可恢复副本。**仅在这份一次性资料库**按[迁库入口](../../core/agent-daemon/src/runtime/root/cutover.rs)依次运行包内 `agent-daemon.exe runtime migrate --to-9 --profile-stdin`、`agent-daemon.exe runtime migrate --to-10 --profile-stdin`。每次标准输入为该用户 `%LOCALAPPDATA%\Centaurus 2.9 Preview` 展开后的绝对目录加换行，不能填入任务库文件或项目路径。两次须分别返回 `type=verified`、`schema=9` 和 `schema=10`。只从已确认的 8 起步，遇到锁、维护标记、未知版本或审计拒绝立即停止，不改表、不另建空库。`--verify-10` 用于故障后核验，不能作为任意回退命令。
5. 重开同一包。核对 CTSK 10、已配对的 Lite 与 `task_space_v1` 协商结果。须同时具备 `execution_authority_v1`、`bot_read_v1`、`bot_receipt_v1`、`bot_draft_v1`、`bot_trial_v1`、`assignment_request_v1`、`bot_model_v1`。另核 `bot_binding_v1`、`task_center_bot_v1` 与 `assignment_read_v1`。出现只读、仅维护或恢复异常时，禁止把本机清单结果当作模型结果。

### Windows 沙盒复验准备

本机复核时未找到 Windows 沙盒启动入口，当前权限也不能枚举 Hyper-V 实例。以下为可用环境的配置示例，未在本机启动。参照 [Microsoft 的 Windows 沙盒配置说明](https://learn.microsoft.com/windows/security/application-security/application-isolation/windows-sandbox/windows-sandbox-configure-using-wsb-file)，仅将两个待验包所在的专用目录以只读方式映射到沙盒。映射目录内不放用户资料、密钥或其他软件。启用联网会保留网络可达性，需在许可的测试网络运行。

```xml
<Configuration>
  <Networking>Enable</Networking>
  <ClipboardRedirection>Disable</ClipboardRedirection>
  <AudioInput>Disable</AudioInput>
  <VideoInput>Disable</VideoInput>
  <PrinterRedirection>Disable</PrinterRedirection>
  <MappedFolders>
    <MappedFolder>
      <HostFolder>C:\CentaurusReview</HostFolder>
      <SandboxFolder>C:\Packages</SandboxFolder>
      <ReadOnly>true</ReadOnly>
    </MappedFolder>
  </MappedFolders>
</Configuration>
```

用实际包目录替换示例 HostFolder。在沙盒内把 `members` 与 `maintenance` 复制至沙盒本地磁盘，重新核对清单，先运行成员版。只在沙盒浏览器登录测试账号，只在沙盒内录入测试 API 密钥。不能转移宿主登录态、DPAPI 文件或浏览器目录。关闭沙盒前完成授权撤回、核账和脱敏记录。需要跨系统重启验证时使用可持久化的专用虚拟机。

### 当前用户下的 OpenAI 专用测试密钥

此路径只复验直接传输与原单结算。在独立的 [Rust 测试用例](../../core/agent-daemon/src/personal/member/tests/local_api.rs) 中使用 `runtime-isolation` 夹具。资料根、迁库所用的应用配置目录及 DPAPI 保管库分别为随机私有目录，均位于测试进程的临时根。隔离库从空白 CTSK 8 依次升级至 9、10。测试结束按作用域清理。与当前用户共用 Windows 身份，不具备独立登录隔离，禁止导入正式凭据、复用 OAuth 或把它当作套餐换号验收。

1. 仅编译调试测试二进制。在私有短路径临时根运行 `cargo test --offline --locked -p agent-daemon --bin agent-daemon --features runtime-isolation -- personal::member::tests::local_api::offline --ignored --exact --test-threads=1 --nocapture`，先检查两次合成回执、试跑、发布、启用和原单计量。这里的 `--offline` 只控制 Cargo 依赖下载。演练自身使用合成应答，无模型请求。两项手工测试均要求费率仍有效。
2. 获得本次联网授权后，操作者在 [OpenAI 控制台](https://help.openai.com/en/articles/9186755-managing-projects-in-the-api-platform)另行确认测试密钥的硬上限。测试程序不能读取或设置厂商额度。核对同一测试二进制摘要，关闭子进程的传输跟踪及 TLS 密钥日志。只在本次子进程设置 `CENTAURUS_B2_CAPPED_TEST=OpenAI-two-synthetic-requests`，将上述用例名末尾的 `offline` 改成 `capped_openai`。不得将密钥放在命令、环境变量、日志或仓库中。
3. 在 Win32 密码框输入一次密钥。依次核对建岗、保存、试跑、发布、启用及委托。仅试跑和委托各允许一次请求。只允许固定型号 `gpt-5.4-nano-2026-03-17`，试跑回显随机合成短码，正式输入只要求回显 `B2-OK`。岗位与两条短文本均核对完整值，不允许历史、附件、工具、重定向或自动重试。两次按[公开费率](https://developers.openai.com/api/docs/models/gpt-5.4-nano)合计最多预留 165,120 微美元，按终态 Token 核算，厂商实际账单另核。
4. 在空白库中建立合成会话许可，经过同一成员预览、Lite、试跑认领、委托派发、轮次认领、`send_member`、原单结算与只读回查。测试不开放桌面调试通道，不替代成对 Release 的进程身份校验、真实授权流程、取消、断线与恢复验收。若结果不明，先核对提供方用量，禁止自动重跑。

### OpenAI 直连实测记录

2026-12-29，Windows 11 专业版，本机隔离测试进程。传输实现基于 `d1e7ad5`，测试二进制 SHA-256 为 `a3de48728e2c9d419a4ba5f96411eddb03ff9f0187b88a12c2f2978747b376b5`。离线演练初次将完整岗位配置错比为指令单字段，已改为精确比较四字段序列化结果。复跑演练通过后才启用真实网络。操作者在 Windows 密码框输入专用密钥，并经六次独立原生核对通过。

| UTC 请求时间 | 渠道及操作 | 输入 Token | 输出 Token | 本地核算（微美元） | 核验结果 |
| --- | --- | ---: | ---: | ---: | --- |
| 01:48:25.825 | OpenAI API · GPT-5.4 nano 试跑 | 54 | 13 | 28 | 随机短码匹配，试跑合格 |
| 01:48:46.831 | OpenAI API · GPT-5.4 nano 委托 | 48 | 7 | 19 | 短码匹配，仅一个模型轮次，原单待验收，Token 和费用回读一致 |

首组两次 HTTP 调用合计输入 102、输出 20，共 122 Token。逐笔向上取整合计 47 微美元。测试正常退出，临时资料根和密钥槽已清理。未读取供应商账单、正式 DPAPI 槽或正式任务库。

### GPT-6.1 Sol 在途撤权专项

第二组使用[独立测试入口](../../core/agent-daemon/src/personal/member/tests/local_api/late.rs)和[固定请求](../../core/agent-daemon/src/personal/provider_wire/member/sol.rs)，仅编入启用 `runtime-isolation` 的调试测试程序。未将 Sol 加入生产价格表，也未给普通调试桌面开放联网。仅复验真实 HTTP 和原单的交接，不把一次性测试授权当成正式桌面逐笔确认的证据。

- 手动离线用例为 `personal::member::tests::local_api::late::offline_revocation`。真实用例为 `personal::member::tests::local_api::late::capped_sol`，仅本次进程明确指定 `CENTAURUS_B2_CAPPED_TEST=Sol-two-revocation-probes` 且在原生密码框点击「授权测试」时运行。默认选择取消。凭据只用于当前测试进程，在正式请求前用单独合成密钥、独立临时库完成一次零联网演练。验证失败直接退出，不再发起请求。该授权有固定顺序、单次时限和冻结的两条样本，不能交给其他登记、任务或模型。
- 使用 [GPT-6.1 Sol](https://developers.openai.com/api/docs/models/gpt-6.1-sol) 的标准层、低推理强度，只允许上述岗位与两个短码，完整输入及岗位配置合计不超过 256 个 ASCII 字节。每次输出最多 2,048 Token。按 16,384 输入 Token 尽数按缓存写入价加上输出上限，每次本地预留 61,440 微美元，两次合计 122,880 微美元。输入预留仅适用于这两个固定样本，不代表服务商侧硬限。未知价格、过期、模型不匹配或计量无法复核均不得当成功。
- 初次离线演练发现纯文本无工具任务的唯一调用已经认领，没有后续可暂停步骤。保留原有 C2 行为，改用 `bot.binding.pause` 暂停本项目内的成员。在第二次调用收到 HTTP 200 及有效 SSE 响应头后、应用读取首块正文之前，读回已暂停绑定和失效派发资格。再在测试库撤销会话历史复用权及联网许可，随后消费响应，复验仅计量、不交付、拒绝重复结算。此处撤销的是本地许可，未操作提供方密钥或撤销 OAuth 账号。

2026-12-29，Windows 11 专业版。隔离调试测试程序 SHA-256 为 `718e5b73d108e5b350edbaa4ea15816d55e3cf3da3fe90c48a3e7026cba9cca1`。单独离线演练及同进程发送前演练均通过。

| UTC 请求时间 | 提供方及操作 | 输入 Token | 输出 Token | 本地核算（微美元） | 实测结果 |
| --- | --- | ---: | ---: | ---: | --- |
| 02:00:29.321 | OpenAI API · GPT-6.1 Sol 试跑 | 53 | 12 | 226 | 真实短码匹配，试跑通过 |
| 02:00:38.708 | OpenAI API · GPT-6.1 Sol 委托 | 48 | 7 | 166 | 确认项目绑定暂停、撤权、原单计量、重复结算拒绝。任务终态为失败，原因 `ERR_POLICY_CHANGED`，回答字段为空 |

第二组两次请求共 120 Token、392 微美元。两组合计四次，输入 203、输出 39，共 242 Token，逐笔按公开费率向上取整合计 439 微美元。再次回读临时目录确认测试资料及密钥槽已清理。未向供应商查询硬限配置及最终扣款，未实测网络请求取消、真实密钥轮换、真实账号隔离或跨进程恢复。

## 2. 渠道逐项建档

[主进程](../../apps/desktop/electron/ipc/personal.ts)仅列出已选套餐型号和已配置直连型号。列表出现某型号不代表可发送。[执行端](../../core/agent-daemon/src/personal/member.rs)从当前凭据和冻结路由复核，[费用表](../../core/agent-daemon/src/personal/provider_wire/member.rs)只接受以下精确型号和有效时窗。

| 渠道 | 核对项 | 实机结果 |
| --- | --- | --- |
| ChatGPT 套餐 | 已授权并显式选中可用低成本型号，`chatgpt_plan`，单次模型动作，无工具。套餐额度和 API 金额分别核对 | 阻塞，缺少可隔离登录、撤权和换号的测试环境 |
| OpenAI API | `gpt-5.4-nano-2026-03-17` | 隔离试跑、正式委托和原单计量通过，成对桌面及账单待验 |
| OpenAI API 专项 | `gpt-6.1-sol` | 隔离测试程序下的在途暂停、撤权、迟到回执和查重通过。未开放生产型号 |
| Claude API | `claude-haiku-4-5-20251001` | 阻塞，未配置本轮专用测试凭据 |
| Gemini API | `gemini-3.1-flash-lite` | 阻塞，未配置本轮专用测试凭据 |
| DeepSeek API | 当前没有纳入本地费用表的固定版本。只验发送前拒绝，不允许借用普通 API 或替换提供方 | 阻塞，缺少已核准的固定型号与报价。[两项报价拒绝测试](../../core/agent-daemon/src/personal/provider_wire/member/tests.rs)通过，未执行真实发送 |

当前本地费率复核窗口为 UTC 2026-12-29 零时至 2027-01-05 零时，末端预留完整 120 秒。窗口外、别名、未知价格或不匹配的金额上限应拒绝，等待重新评审，不得调整系统时间。API 的计量与本地核算金额须和提供方明细分别留证，不能把核算上限写成实际扣款。凭据只经本机受信入口配置。

对照[单次费用计算](../../core/agent-daemon/src/personal/provider_wire/member.rs)与[回执计量](../../core/agent-daemon/src/personal/provider_wire/member/meter.rs)，下列金额均以微美元为单位。只核算标准文本用量，实际扣费须另取提供方账单。缺少终态计量、层级不明、缓存分项不全或合计冲突时，金额保留未知，不能通过试跑或继续认领。

| 定价依据 | 单次预留 | 核验口径 |
| --- | ---: | --- |
| [OpenAI](https://developers.openai.com/api/docs/models/gpt-5.4-nano) | 82,560 | 输入按 400,000，输出请求限制为 2,048。核对标准层级与缓存命中 |
| [Claude](https://platform.claude.com/docs/en/about-claude/pricing) | 410,240 | 输入按 200,000 和较贵的缓存写入档，输出请求限制为 2,048。核对短期与长期写入分项 |
| [Gemini](https://aistudio.google.com/docs/models/gemini-3.1-flash-lite) | 360,448 | 输入按 1,048,576，输出按 65,536 预留，兼容层不降低预留 |
| [DeepSeek](https://api-docs.deepseek.com/quick_start/pricing/) | 不可核验 | 当前费用表未收录固定快照，禁止发送 |

每次实际认领须重新验证同一报价。独立模型动作或试跑仅请求一次。允许纯计算工具的正式委托最多三次模型请求，第三次只能交付答案，工具逐次另审。配置总额最多为单次预留的三倍，不能把该总额当作单次实扣。

## 3. 单渠道操作顺序

1. 新建项目甲和项目乙，甲允许使用模型且无必含文字。进入甲已保存、有修订的会话 A。通过「我的 Bot」进入「职责」，新建成员，不必预先选中 `@Bot`。显式选择「联网模型」，先不选工具。岗位填写合成内容，例如「纯文本核对员，按输入逐字回复指定短码，不添加其他内容」。保存后仍无项目执行权。
2. 未获权时点击「核对联网试跑」，检查提示、试跑占用与网络计数。成员入口不得自行申请许可。退出管理页并移除已选接收方，回到**同一会话**，通过普通模型入口在明确授权范围内完成一次合成问答并核对项目及会话权限。该请求单独记账。等待结算后返回管理页。仅登录账号、仅配置 Key、另一个会话授权都不能替代当前 `model_access`。
3. 显式选择试跑渠道和型号，先取消一次 Win32 核对，再重新发起并确认。逐项核对项目、账号别名、模型、计费、职责与合成样例。一次试跑只发一条带随机短码的探针，不附历史、附件或工具。核对返回短码、输入输出 Token，API 另验可核算费用。错答、计量缺失、过期或写源码越权探针失守均不得通过。受理回执和试跑合格分别记录。
4. 分别确认发布、项目启用，检查两次独立读回一致。返回「对话」，手动选择该成员。关闭纯本机限制，清除画布、引用、附件和材料，保存一条不超过 500 字的手动输入。核对成员版本和冻结渠道后发送。正式发送不允许渲染层改路线。核对单根、单运行、单分派及原操作键。主窗口保留草稿，禁止补造对话轮次或自行转发普通聊天。到对应套餐或 API 模型记录核对输出、用量和验收，分别验证接受与拒绝。
5. 对已获权 API 另建版本，只选 `calculate`。重新试跑、发布、启用，正式输入要求调用计算工具。核对工具名称与参数，先拒绝，再在一次独立获准的任务中确认。未经同意不得执行，拒绝后不得续领。工具及模型共享六个动作上限，实际按已核实的费用余量和总截止时间收紧。其余 `text_stats`、`tool_search`、`group_items` 分别复验。未发生工具调用时记录未覆盖，不用合成工具回执补齐。
6. 每个渠道分开测原生取消、发送后停止、授权撤回、凭据替换、项目暂停与恢复、断线重启。实际上游请求已发出时不承诺撤销费用。在途结果只结原键，未知用量保持未知，重开先查账，禁止自动重发。恢复后旧批准不再可用，使用新预览和新确认。原渠道不可用时禁止静默切换。

## 4. 原验收编号和反例

下表为成对桌面的剩余验证项。已核对的直接传输结果单列在上方。断线、故障注入及核权竞争只在上述专用隔离环境进行。无法取得实际前提的场景另记阻塞原因。

| 原编号 | 核对与留证 |
| --- | --- |
| BOT-06 | 无预选成员建岗、六页签、两次回读各自失败、前版条件恢复。失败期间新认领为零 |
| BOT-07 | 项目乙重放甲的引用，在甲另一未授权会话重试。不得泄露成员、账户、来源或获得许可 |
| BOT-08 | 同键重交、不同键重复意图、换型后查旧账。两项方法在本机任务另验，模型纯工具不能替代方法证据 |
| BOT-09 | 套餐与同名 API 分账，限额、撤权、换号和回包丢失均不触发第二笔自动请求 |
| BOT-10 | 粘贴 @ 文本、旧快捷键、切换接收方、断线。只有手选且授权完整时才可委托 |
| BOT-11 | 零成员与 100 位闲置成员对照，普通任务与画布归属不变，闲置零新增调用 |
| BOT-12 | 两端并发编辑、旧修订提交、失通知、同名重建。保留原稿，旧试跑不可覆盖新版本 |
| BOT-13 | 项目暂停与成员暂停交换恢复顺序，单层恢复不得解开另一层，撤权不复活 |
| BOT-14 | 发出后撤销、归档、迟到回执及恢复。旧账只结一次，失权内容不交付 |
| BOT-15 | 抢占、重启、关闭 `--bots` 后以同登记查账。保留维护和结算，禁止复用批准、新派发或降库 |
| WORK-03 | 对照核对页的 R/P/S/U、来源、预算、证据、接收方，尝试追加本机写入，旧试跑不得覆盖变化 |
| WORK-04 | 复验 L1/L2/L3、禁止 Git、越权 L4 和失权会话。纯查看零模型请求，未授权动作零执行 |
| WORK-05 | 换型号、工具或技能，试跑不通过、未发布、启用未读回均不得放行。跨项目抢占时原单零副作用 |

每项登记提交号、成对包摘要、系统版本、渠道与型号、合成项目代号、授权范围、UTC 时间、动作与上游请求数、脱敏原单关联、结算和验收结果、证据位置及复核人。凭据、票据、授权原文、原始资料路径与日志不得入库。缺证据、仅脚本通过或仅收到受理回执均保留待验。
