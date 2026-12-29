# B2 成员模型渠道实机复验

**状态为待验。** 本文记录生产入口的代码核对和复验步骤，未使用正式资料、读取真实凭据、发送请求或产生计费证明。原编号沿用[验收表](acceptance.md)和[B2 技术评审](b2-tech-review.md)。以下各项仅列渠道侧待验范围，其他证据仍见[实施记录](b2-implementation.md)。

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

## 2. 渠道逐项建档

[主进程](../../apps/desktop/electron/ipc/personal.ts)仅列出已选套餐型号和已配置直连型号。列表出现某型号不代表可发送。[执行端](../../core/agent-daemon/src/personal/member.rs)从当前凭据和冻结路由复核，[费用表](../../core/agent-daemon/src/personal/provider_wire/member.rs)只接受以下精确型号和有效时窗。

| 渠道 | 核对项 | 实机结果 |
| --- | --- | --- |
| ChatGPT 套餐 | 已授权并显式选中可用低成本型号，`chatgpt_plan`，单次模型动作，无工具。套餐额度和 API 金额分别核对 | 待验 |
| OpenAI API | `gpt-5.4-nano-2026-03-17` | 待验 |
| Claude API | `claude-haiku-4-5-20251001` | 待验 |
| Gemini API | `gemini-3.1-flash-lite` | 待验 |
| DeepSeek API | 当前没有纳入本地费用表的固定版本。只验发送前拒绝，不允许借用普通 API 或替换提供方 | 拒绝路径待验，真实发送阻塞 |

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

每行实机状态均为**待验**。断线、故障注入及核权竞争只在上述专用隔离环境进行。无法取得实际前提的场景另记阻塞原因。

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
