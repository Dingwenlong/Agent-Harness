# V0.2.0-alpha.4　扩展目录与项目授权

[实施顺序](README.md) · [目录契约](extension-directory-contract.md) · [验收表](acceptance.md#扩展目录验收) · [上一版复验](alpha.3b.md)

**Windows x64 复验包**　`target/Centaurus-v0.2.0-alpha.4-p1-win-x64.zip` 未签名。打开解压目录中的 PowerShell，用独立资料目录复验。

```powershell
.\Centaurus.exe --user-data-dir="$env:LOCALAPPDATA\Centaurus-Alpha4-P1-Review"
```

桌面与 daemon 同为 `0.2.0-alpha.4`，协议 `task_space_v1`，任务库 CTSK 8。独立资料目录隔离项目、许可和审计，系统用户的 `~/.centaurus` 仍是用户级发现来源。请勿用正式资料试验旧库升级。

## 用户可见词表

「扩展中心」是主窗口唯一的扩展管理入口。「工具箱」是旧称，统一改称「扩展中心」，不增加同名页面、分类或授权范围。保留前三个页签及其顺序，第四个页签为「小工具」。项目设置中现有的三个开关统称「内置任务能力」。

| 页签 | 用户在这里管理什么 | 授权范围 |
| --- | --- | --- |
| 插件 | 有版本的扩展包，可附带 Skill 或小工具 | 项目启用提供包后，附带项仍须单独选择 |
| Skill | 描述工作方法与验收步骤的技能。独立包、插件附带和项目提炼分别标明来源 | 外部 Skill 按项目核对静态版本。项目提炼沿用原审核、载入和撤回流程 |
| 迷你应用 | V0.1 已有的资料检查、海报排版等交互界面 | 保留内置实现、开关和历史。磁盘资源不能替换它们 |
| 小工具 | Mini Tools，描述一项可独立调用的操作 | 本批只登记声明和项目许可。执行、画布引用另行验收 |

「发现」只列出候选。「项目启用」固定来源、版本和许可上限。「画布启用」只指旧导入包在原画布的许可。「执行批准」仍按任务逐次确认。会话中提炼的技能仍称「技能」，与扩展中心的 Skill 指同一类方法。

## 本批边界

以 `50fab56` 为起点，先落实 DIR1 的只读发现，再落实 DIR2 的项目绑定、换版与旧库兼容。保留 CTSK 8。DIR3 的保存与分发、小工具画布交互和执行属于后续批次。

## 存储评估

- [项目策略](../../core/agent-storage/src/local_tasks/store/context.rs) 已将内置技能、资料检查与海报排版分别存入 `task_profiles`，未配置时三个值均为关。继续使用原有确认、不可变修订和审计。项目策略修订参与任务审批与提炼技能校验，扫描外部目录不应使项目审批全部失效。
- [扩展注册表](../../core/agent-storage/src/studio/portable.rs) 已提供旧包的摘要、静态内容和画布级决定。按原身份复核，只复用内容，不改动原画布许可。内置迷你应用的开关不授予项目任务执行权。
- 新增的发现根、静态版本、项目只读许可与审计保存在主体绑定的本机目录索引，独立于任务表。未提供目录能力的客户端继续沿用原有范围。无 CTSK 9 迁库。

## 从主窗口复验

1. 新建两个项目。打开「扩展中心」，核对当前项目名。个人目录的候选可在各项目看到，新项目未绑定发现根，未启用任何外部版本。项目设置中的三个内置能力也默认关闭。
2. 在项目甲点「管理目录 → 添加项目目录」。选择项目根，核对原生确认框中的项目与路径。只能读取该根下的 `.agents/skills`、`.centaurus/plugins` 和 `.centaurus/tools`。最多绑定八个根，同名目录以短码区分。项目乙不显示甲的根、私有项目条目或计数。
3. 点「核对」查看标识、实际版本、摘要和声明的依赖。点「项目启用」先固定版本，点「允许本机阅读」才能在本项目查看静态说明。选择「改为仅登记版本」可以缩小许可。每次变更都需单独确认，默认取消。任一选项均不提供运行、写回、联网、模型输入和外发权限。
4. 同一标识的多个版本可并列。确认换版后只保留一个活动版本。插件及其附带项分别确认，停用提供插件时一并停用附带项。「个人导入库」中的技能启停仍只适用于对应画布。
5. 打开「授权记录」核对最近 30 次项目目录决定和失效记录。撤销发现会撤销该根及附带项的项目许可，保留历史。关闭发现后停止目录读取并暂停已有许可，恢复发现不会恢复许可。旧导入库和内置能力仍可从原入口核对。

### 主窗口实测

以下两张截图来自本版 Windows 解压包，使用合成样例。列表保留来源和版本，已启用行标明许可上限。「核对」展开后可读摘要与声明，只有获准阅读的版本提供「查看说明」。

![浅色主窗口中的小工具、提供插件与项目许可](../ui/v0.2/extensions.png)

![960 像素深色窄窗中的版本核对与本机阅读](../ui/v0.2/extensions-dark.png)

## 发现与授权边界

- [Windows 文件检查](../../core/agent-daemon/src/local_tasks/directory.rs) 复用原生文件身份检查。只接受本机固定磁盘，固定父目录句柄，拒绝设备路径、重解析点、目录联接和多硬链接文件。每类每根最多 64 个包，每包最多 64 个子项、六层子目录、768 KiB。声明文件上限 64 KiB，单个附属文件上限 256 KiB。文件按相对路径和字节摘要核对，私有脚本不登记、不加载执行。
- 同一根下三类扩展共享两项限额。每次扫描最多读取 4 MiB 文件内容，读取前按文件长度预扣，失败也计入。整包通过原生遍历、声明编码和必要入口检查后才计入 1 MiB 有效包额度。插件和小工具的入口须为 JSON 对象。主进程再核对各字段、贡献项和内容限制。
- [私有管道](../../core/agent-daemon/src/desktop.rs) 单独协商 `extension_directory_v1`。目录扫描借用 Studio 的 I/O 队列，在扫描前后短暂核对项目身份，不持任务锁读文件。旧包按原资料库身份和摘要投影，最多 64 个包、2 MiB 静态投影，不创建 Studio、不查询画布许可。项目提炼沿用原审核、有效性和归档校验，返回最多 50 条通过复核的候选摘要。
- [主进程](../../apps/desktop/electron/extensions/directoryHost.ts) 只接受固定操作和本窗口签发的短期引用。项目根来自系统选择器。用户目录来自系统主目录，分别检查 `.centaurus/plugins`、`.centaurus/skills` 和 `.centaurus/tools`。不跟随配置指定的新路径，忽略 `config.toml` 的权限要求。清单只供本机核对，未启用正文不会交给页面或模型。刷新、切换项目和断线后须重新取得行引用。引用最多有效 120 秒。
- [目录索引](../../apps/desktop/electron/extensions/directoryStore.ts) 位于独立资料目录下的 `project-tasks/extension-directory.sqlite3`。按主体、任务库身份和项目分区，版本绑定实际来源、类别、标识、提供插件和摘要。事务内核对授权修订，同步记录决定。发现只保留版本指纹，获准阅读后才保存静态说明快照。审计中不包含说明正文、绝对路径、密钥或模型消息。
- 确认前后重新核对目标、授权代次、版本和来源。读取说明时重查当前来源及冻结正文。来源失效、同版本内容冲突或提供插件失效时阻止新使用，不按名称替换。没有后台监听，目录变化在打开、刷新、窗口重新聚焦和使用时核对。

### 合成包示例

在测试根的 `.centaurus/plugins/review-kit/plugin.json` 中声明贡献项。附带文件必须在包内对应位置。也可以直接将独立的小工具声明放入 `.centaurus/tools/count/tool.json`。

```json
{
  "id": "review-kit",
  "name": "交付核对",
  "version": "1.0.0",
  "contributes": {
    "skills": ["skills/review/SKILL.md"],
    "tools": ["tools/count/tool.json"]
  }
}
```

小工具声明举例

```json
{"id":"count","name":"清点条目","version":"1.0.0","description":"核对清单中的条目总数。","effects":["none"]}
```

独立 Skill 以 `SKILL.md` 为入口。未显式标注版本时，列表显示内容指纹的前 12 位。完整摘要可在「核对」中查看。

## 复验范围

| 用例 | 本轮核对范围 |
| --- | --- |
| DIR1-01–04 | [主窗口专项](../../apps/desktop/test/directory.mjs) 检查用户级候选、两个同名项目根、独立及附带项、受保护的内置标识、越界清单、目录联接、硬链接、超限文件和无效授权配置 |
| DIR2-01 | 两个项目分别固定同一小工具的不同版本。项目目录接口不接收画布参数。实际小工具调用未接入 |
| DIR2-02 | 核对重复发现、确认期间同版本替换、换版、窗口断线、拒绝读取及许可修订。现有项目策略变更继续使旧审批失效 |
| DIR2-03 | 项目停用、提供插件停用、同路径根替换、撤销发现、关闭与恢复发现、重启后复核。未开放外部执行，无在途调用样本 |
| DIR2-04 | [原导入库](../../apps/desktop/test/portable.mjs) 的两张画布保留不同许可，项目另行确认。[项目提炼](../../apps/desktop/test/learning.mjs) 只登记原归档引用，不载入正文，不新建 Studio 库。未模拟断电或强杀 |

DIR3、画布中的小工具交互、真实执行和任务级调用证据仍待后续验收。本轮使用隔离样本和自动应答的原生确认框，未使用真实模型或正式用户资料。

### Alpha.4 初版构建与回归

- Rust 工作区默认回归通过 458 项，默认忽略 3 项。新增覆盖 Windows 路径与请求边界、项目默认值、跨项目隔离和策略审计。未重跑千条历史压测。
- 桌面构建和 4 项预检通过，38 个脚本均有通过记录。首次串行运行在 `planCatalog.mjs` 等待内嵌页显示模型时超时，续跑时该脚本通过。`projectPlanFlow.mjs` 另有一次等待离线模型选择器超时，单独复跑通过。两次等待超时的原因尚未确定。
- 解压包通过 `directory`、`portable`、`learning`、`plugins`、`planCatalog` 和 `dispatch` 六个脚本。派发专项以 Alpha.3a 复验包创建独立样本，覆盖 CTSK 7 恢复与升级、旧版拒入和暂停后的重启。125 个文件和个人预览清单均已复核。ZIP 的 SHA-256 为 `A3C3429CCD6E532F2EA37AA8F5E4C8A4729520C9B80B086CB0C9E67E8B07D204`。

### Alpha.4 复验包 `-p1`

- 项目目录与旧导入库中的 Skill 均允许 HTTP 和 HTTPS 说明链接。盘符按边界匹配，正文混入本机绝对路径仍会被拒绝。旧插件内的 Skill 标识按小写核对，根 Skill 与子目录标识冲突时，整个包不进入项目候选，原画布记录保留。
- Rust 与桌面用例均先让两个无效包读入合计 1 MiB 的附属文件，核对后续合法包仍可见。Rust 另测缺失入口、无效编码、错误 JSON 和两种额度分别不足时的拒绝行为。
- 停用按确认前复核所得修订提交。来源刚失效可直接确认停用，确认期间发生另一笔决定则拒绝。模拟授权落库失败后，原许可保留，新增快照和审计随事务回滚。

Rust 工作区通过 459 项，默认忽略 3 项。桌面构建、4 项预检及源码版的 `directory`、`portable` 通过。解压包通过下列 6 个脚本，125 个文件与预览清单均已核对。本轮未重跑全部 38 个桌面脚本。原包保留，`-p1` 仅用于区分交付文件，内部版本与 CTSK 8 不变。

复验包 ZIP 的 SHA-256 为 `D4AF6CDD7A2421FD6B5F1BD023D60E295B3BDEF4F83A85A95959CB2A2DE332FC`。

在仓库根目录复跑。最后一条命令要求保留上一版 CTSK 7 的隔离测试程序。

```powershell
cargo build --release --locked --offline -p agent-daemon
cargo test --release --locked --offline --workspace --no-fail-fast
Set-Location apps/desktop
npm.cmd run build
npm.cmd run pretest
node test/directory.mjs
node test/portable.mjs
$review = "../../target/desktop-v0.2.0-alpha.4-p1/Centaurus.exe"
node test/directory.mjs $review
node test/portable.mjs $review
node test/learning.mjs $review
node test/plugins.mjs $review
node test/planCatalog.mjs $review
node test/dispatch.mjs $review "../../target/desktop-v0.2.0-alpha.3a-p1/Centaurus.exe"
```
