# v2.7.2 桌面预览 · 个人技能库与文件夹连接

[架构与验收](../architecture-v2.7.md#811-插件建设顺序与验收) · [个人技能库契约](../../../v2/phase-1/plugins.md#个人技能库) · [上版预览](plugin-preview-271.md)

## 试用个人技能库

在同一个本机个人工作区，技能只需导入一次。所有画布都能查看，每个画布分别选择是否启用以及使用哪个版本。只导入你愿意让各画布共用的内容。

1. 打开「Mini App → 个人技能库 → 导入插件目录」。选择程序旁的 `examples/portable`。可展开[示例技能](../../../../apps/desktop/examples/portable/skills/review/SKILL.md)和核对清单，检查来源摘要后点「确认导入」，再在系统对话框确认。也可以用「导入 Skill」单独选择 `SKILL.md`。
2. 在画布 A 点「启用技能」，核对系统对话框中的画布、标识和版本。在画布 B 打开个人技能库，能看到同一条目，初始为停用。两个画布可采用不同版本，分别停用。重复导入同一份内容会保留原设置。同名同版本内容改变时需换版本号。
3. 使用完整离线包或先[导入离线模型包](plugin-preview-271.md#试用)。打开写作或编程任务，选择「引用个人技能」，查看原文，选择一段或插入全文。目标合计最多 500 个字符，可在提交前编辑。提交后这些文字将交给本机模型。停用只阻止新引用，之前复制到任务的内容会保留。

轻量包和完整离线包使用同一套 v2.7.2 本机预览数据，切换前请退出另一版。旧版预览资料独立保留，本次不自动迁移。没有跨账号或跨设备共享。

## 试用文件夹连接

在「Mini App → 文件夹连接」选择本机普通目录，确认后只查看首层符合条件的文件名和大小。目录最多 256 个条目，支持非空、最大 256 KiB 的 UTF-8 Markdown 或 TXT 文件。点击「导入资料空间」并确认才复制对应文件。导入前会重新核对文件身份、大小与修改时间，文件发生变化时请刷新后重新选择。

监听默认关闭。单独授权后，主进程合并 300 毫秒内的变更通知，提示手动刷新，不自动复制、运行任务或上传文件。监听异常时按 1、2、4 秒有限重试。停止监听后保留手动刷新。断开连接、切换画布、重新加载界面或退出后释放会话，重新连接需再次选择目录。已复制的资料独立保留。

## 实现范围

| 环节 | 本次行为 |
|---|---|
| [导入扫描](../../../../apps/desktop/electron/portableScan.ts) | 参考 [Agent Skills 格式](https://agentskills.io/specification)与 [OpenAI 插件清单](https://developers.openai.com/plugins/build/plugins)。读取独立 `SKILL.md`、根 `plugin.json`、`extensions["com.openai"]` 与旧 `.codex-plugin/plugin.json` 的部分字段。支持根技能和 `skills/<名称>/SKILL.md` 及相邻一级 `references`、`docs`、`assets` 中的 MD、TXT、PNG、JPEG。仅提取正文和简单名称，不提供完整 YAML 解释器。 |
| [确认与复核](../../../../apps/desktop/electron/portable.ts) | 预览最长 5 分钟，确认后重新扫描并比对。路径越界、重复键、清单关键字段冲突或无法满足的必需项会拒绝读取或阻止整包导入。可另选独立 Skill。检查会排除部分疑似凭据文本，仍需人工核对正文、图片和附件。 |
| [版本与授权](../../../../crates/agent-storage/src/studio/portable.rs) | 个人库最多 64 个包版本，每包最多 32 份静态文件，扫描内容合计最多 746,000 字节，每份文本最多 64 KiB，图片最多 128 KiB。新版本默认停用。查看和启用分别处理。此预览尚无删除版本、自动升级或后台同步。 |
| [任务引用](../../../../apps/desktop/web/portable.tsx) | Work 与 Coding 手动引用当前画布启用的技能。文档和图片仅供查阅。导入不会把正文自动发送给模型，不执行脚本、Hooks、自定义前端或第三方 Wasm。DSH 只导入独立静态内容，不加载 Cordis。MCP 仅记录待配置标记，不保留端点、命令或登录凭据，不启动外部服务。 |
| [连接会话](../../../../apps/desktop/electron/inbox.ts) | 一次授权一个本机文件夹，使用临时标识和列表修订。技能授权与文件夹授权相互独立。未支持常驻后台服务、企业接入或远程连接器。 |

## 复验

按[构建流程](plugin-preview.md#构建与验证)准备 Windows 依赖和 Rust 可执行文件。以下命令从 `apps/desktop` 执行，使用空白输出目录，完整离线版需要已校验的模型目录。

```powershell
node package-win.mjs ../../target/desktop-v272 ../../target/release/agent-daemon.exe --lite
node package-win.mjs ../../target/desktop-v272-offline ../../target/release/agent-daemon.exe "$env:HARNESS_MODEL_DIR"
node test/portable.mjs "../../target/desktop-v272/Agent Harness.exe"
node test/portable.mjs "../../target/desktop-v272-offline/Agent Harness.exe"
```

本次未压缩目录约 390 MB 和 2,036 MB。Rust 工作区 101 项测试通过。[桌面测试](../../../../apps/desktop/test/portable.mjs)使用临时资料库，替代系统文件选择与确认对话框，覆盖取消、文件变更、清单冲突、跨画布独立授权、手动插入、文件夹撤销和重启。完整离线版覆盖任务中的技能插入。第三批仅交付以上预览能力，P01–P20 的完整验证仍需单独跟踪。
