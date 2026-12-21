# Centaurus v2.9.0-preview.11 · 本机工具发现与返工

本次试用入口是「画布工作台」的多步工具面板，独立目录为 `target/desktop-v29-discovery-p11`。这份 Windows x64 试用包在 [preview.10](chatgpt-project-preview.md) 基础上加入本机工具发现，内含本机模型。个人项目中的 ChatGPT 规划沿用 preview.10 的单次接续，本机工具不会把结果传回套餐。

## 试用两条只读任务

1. 退出旧窗口，保留完整目录，打开 `Centaurus.exe`。无需登录。若之前停用了本机模型，请在设置中重新启用。
2. 在「画布工作台」选择一份 Markdown 笔记和一张图片，执行资料检查并验收。也可以在「任务中心」打开已有的、已验收的资料检查或完整资料报告。仅支持同一画布上仍然有效的 1 至 8 份原件。
3. 点击「让模型规划下一步」，选择示例，核对目标和勾选的工具，再点「核对并开始规划」。在系统窗口确认后保持前台。可随时点击「停止规划」。
4. 查看执行记录。示例只填入目标和所需的读取范围，不会立即执行，也不会开启保存。

| 示例 | 可核对的结果 |
|---|---|
| 统计清单 | 对下方笔记和一张图片，清单统计读到 1/2 份，共 2 个标题、1 项待办和 2 项已完成。图片不参与计数 |
| 排查覆盖缺口 | 首次预览覆盖 1/2。若模型选择修复，排除图片后再预览一次，显示保留范围内覆盖 1/1 和「选材范围已缩小」。原图仍在画布中 |

```markdown
# 筹备
- [ ] 核对资料
- [x] 审阅文案
## 交付
- [X] 校对
```

如果需要保存，另行勾选「允许申请保存报告」，并在目标中写明保存条件。勾选表示允许模型提出申请，模型仍可提前结束。系统会在写入前再次展示选材、被排除的资料和产物摘要。取消就不写入。最终报告为待验收任务，保留范围不会被当作原始范围。清单统计只展示数字，资料报告按原有规则摘录每份材料的前 320 个字符。

## 运行约束

- [工具目录](../../../../apps/desktop/electron/workTools.ts)通过 `tool_search` 和 `tool_describe` 发现当前启用的资料检查插件。只接受匹配画布、模式、目录版本和已知权限的绑定。停用插件后没有去重选项，其他已获准的本机工具可独立运行。
- [插件只读分组](../../../../crates/agent-local-tools/src/studio/plugins.rs)复用内置检查器。Rust 在同一事务读取所选原件的元数据，按 SHA-256 分组。主进程复核分组、顺序与覆盖。不会创建检查任务、删除副本或执行插件说明里的文字。
- [主进程](https://github.com/Dingwenlong/Agent-Harness/blob/8c5a785be3367d183964a3aaf2fe68f969414ece/apps/desktop/electron/toolLoop.ts)根据可用工具、用户授权、已执行步骤和真实结果重新计算下一步。规划模型仅接收用户目标、动作名和固定格式的汇总数字。插件说明、文件名、路径、摘要和正文均不作为规划上下文。用户自己写进目标的内容会交给本机模型。
- [规划器](../../../../crates/agent-daemon/src/chief/planning.rs)每轮只能返回一个允许的动作名或结束。工具参数由主进程构造，渲染层没有直接分组或调用规划模型的接口。最多 7 个工具动作、8 次模型决策、10 分钟。每次确认有效期 2 分钟。退出详情、窗口失焦或来源失效会阻止后续动作。停止不能撤销已经发出的写入。
- 正文和清单工具每份最多读取 1 MiB UTF-8 文本，清单按行识别井号标题和复选项，跳过围栏代码示例。二进制资料只参与元数据和覆盖核对。没有执行任意命令、写回原件或接入第三方插件的权限。
- 返工只处理首次报告预览的部分覆盖。必须已经获准修复，缺口数必须与正文统计一致，且至少还有一份可读原件。模型可选择结束或缩小选材。后者只触发一次新的只读预览。全部缺失、再次不完整、授权或摘要不匹配都无法保存。不会重试写入。
- [保存事务](../../../../crates/agent-storage/src/studio/modes.rs)将插件目录代次纳入该批报告的预览摘要。即使在最后一次检查后停用并重新启用插件，旧预览也无法提交。若提交回包丢失，先在任务中心按原来源核对，已有结果按同一任务键找回。重启后不复用授权，也不恢复未完成的规划步骤。

## 开发验证

在 Windows 上使用 MSVC 构建，准备好符合[模型清单](https://github.com/Dingwenlong/Agent-Harness/blob/43a5f0c9c93796b073be0a404e30007db70a2d02/apps/desktop/models-win.json)的目录，将路径传给 `CENTAURUS_MODELS`。打包目的地必须是尚不存在的目录。

```powershell
cargo test --release --locked --workspace
cargo build --release --locked -p agent-daemon
Set-Location apps/desktop
npm ci
npm run build
npm test
node package-win.mjs ../../target/desktop-v29-discovery-p11 ../../target/release/agent-daemon.exe "$env:CENTAURUS_MODELS" --personal-local
node test/toolDiscoveryApp.mjs ../../target/desktop-v29-discovery-p11/Centaurus.exe
node test/toolLoopApp.mjs ../../target/desktop-v29-discovery-p11/Centaurus.exe
```

[工具授权测试](../../../../apps/desktop/test/toolLoop.mjs)使用真实临时资料库和可控模型输出，覆盖权限撤回、未知动作、篡改分组、缩小选材、再次预览失败、丢回包和插件切换。两个打包测试使用隔离的用户目录、真实本机模型和脚本化系统确认。[新增示例](../../../../apps/desktop/test/toolDiscoveryApp.mjs)检查统计结果和零写入，[既有任务](../../../../apps/desktop/test/toolLoopApp.mjs)检查保存与重启。共享桌面可在命令末尾加 `--simulate-focus` 模拟测试窗口焦点。此项验证不包含真实账号、真实用户点击或云端请求。
