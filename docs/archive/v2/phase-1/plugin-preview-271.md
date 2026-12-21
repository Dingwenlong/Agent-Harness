# v2.7.1 桌面预览 · 海报与离线模型

[架构批次](../architecture-v2.7.md#811-插件建设顺序与验收) · [上版预览](plugin-preview.md) · [插件目标](../../../v2/phase-1/plugins.md) · [模型清单](https://github.com/Dingwenlong/Agent-Harness/blob/43a5f0c9c93796b073be0a404e30007db70a2d02/apps/desktop/models-win.json)

## 试用

本次 Windows 预览使用独立的 v2.7.1 资料库。轻量包和完整离线包共享该资料库，切换版本前退出另一版。不会自动读取或迁移旧版预览的用户文件。

1. 打开「Mini App」。资料检查与排版海报有各自的启停开关。在 Work 搜索「海报」可查看文件权限和排版参数。两个工具目前均不面向 Coding。
2. 在画布选择 1 至 32 份资料，点「排版海报」，输入 1 至 12 个字符，生成 SVG。也可以从小应用点「制作海报」。有多个图片时仅嵌入首张受支持的 PNG、JPEG 或 WebP，最大 5 MiB。未选照片时使用内置图案。
3. 在任务中心检查来源、输入版本并人工验收。停用海报后原 SVG 仍可查看和导出。**导出的 SVG 可能包含完整原图、图片元数据和素材名称。** 分享前请检查内容。
4. 完整离线包可直接使用双模型写作和编程。轻量包可在「Mini App → 离线模型」点击「导入模型包」，选择完整离线包的 `resources/models` 目录。导入另需约 1.65 GB 空间。选择期间可取消，复制时可中止。停用只关闭推理入口，保留已导入的文件。若计划长期使用完整离线包，可直接使用随附模型。

## 实现边界

| 能力 | 本次行为 |
|---|---|
| 工具发现与绑定 | [静态目录](../../../../crates/agent-local-tools/src/studio/plugins.rs)分别登记检查与海报。`poster_selection` 和 `inspect_selection` 只接受各自的工具引用。包哈希、工作区代次、画布、工作模式与修订均须匹配。任一启停变化会刷新目录修订，其他工具可重新发现。旧管道的无绑定提交不能生成新报告或海报。 |
| 状态迁移 | [插件存储](../../../../crates/agent-storage/src/studio/plugins.rs)在 Studio 打开事务中校验旧开关，把旧资料检查偏好迁至 `plugin_states`，保留原开关值。海报沿用原可用状态。无效旧值中止迁移，遇到不支持的单包状态版本则阻断对应工具。原成果与 `job_plugins` 记录不重写。仅覆盖当前内置状态，尚无外部包版本管理。 |
| Wasm | [排版模块](../../../../crates/agent-local-tools/src/studio/plugins/poster/layout.wat)在构建时编译并随二进制固定，模块内容计入包摘要。[宿主](../../../../crates/agent-local-tools/src/studio/plugins/poster.rs)按需创建一次性 wasmi 实例。上限 16 KiB、4096 个燃料单位、零导入、零线性内存及表，禁用启动函数。只传入标题字符数，返回 48–96 像素的字号。Rust 校验总宽度并完成图片读取、转义和 SVG 合成。无用户代码加载入口。 |
| 提交与恢复 | 新海报先查操作键并核权，在写事务外计算排版，事务内复核绑定与画布选区后写入成果和来源。同键相同请求回读历史，修改同键输入则拒绝。客体计算失败不创建文档。 |
| 本机模型 | [主进程](https://github.com/Dingwenlong/Agent-Harness/blob/43a5f0c9c93796b073be0a404e30007db70a2d02/apps/desktop/electron/modelPack.ts)通过目录选择器从允许列表复制文件，分块核对摘要，通过后发布到专用目录。渲染器不能指定路径或执行命令。[Rust](https://github.com/Dingwenlong/Agent-Harness/blob/43a5f0c9c93796b073be0a404e30007db70a2d02/crates/agent-daemon/src/chief/packs.rs)按构建时清单复核引擎、动态库和权重，拒绝额外文件及重解析点。切换前先校验，任务运行期间禁止切换。每个新模型任务启动推理前再次校验，并在任务期间持有只读文件句柄。无自动下载、订阅或付费 API 回退。 |
| 资源回收 | Windows 上每次推理与隔离验证使用独立的[作业对象](../../../../crates/agent-daemon/src/chief/process_guard.rs)，限制一个进程，附加失败则终止。沿用超时、取消与等待退出。索引工作线程在最后一个查询完成 5 分钟后回收，进行中的请求不计空闲。过期后需重新选择目录。 |

活动包仅支持当前固定的 Qwen 2.5 两个模型及对应引擎。已导入目录不会自动覆盖。导入完成后若文件损坏，需恢复与清单一致的文件后重新启用，或使用完整离线包的随附来源。暂未提供自动修复、删除模型、任意模型导入、第三方 Wasm 安装、常驻连接或企业接入。模型首轮前的全量校验有磁盘读取开销，本版未测得内存或时延的改善幅度。

## 复验

按[构建流程](plugin-preview.md#构建与验证)准备 Windows、Rust 和桌面依赖，选择新的输出目录。以下命令从 `apps/desktop` 执行，环境变量 `HARNESS_MODEL_DIR` 指向已下载、与清单匹配的离线目录。轻量版无需该变量。

```powershell
node package-win.mjs ../../target/desktop-v271 ../../target/release/agent-daemon.exe --lite
node package-win.mjs ../../target/desktop-v271-offline ../../target/release/agent-daemon.exe "$env:HARNESS_MODEL_DIR"
node test/plugins.mjs "../../target/desktop-v271/Agent Harness.exe"
node test/indexIdle.mjs "../../target/desktop-v271/Agent Harness.exe"
node test/modelPack.mjs "../../target/desktop-v271/Agent Harness.exe" "../../target/desktop-v271-offline/resources/models"
node test/index.mjs "../../target/desktop-v271-offline/Agent Harness.exe" --verify
```

本次未压缩目录约 390 MB 和 2,036 MB。Rust 工作区 96 项测试通过。桌面用例在独立临时资料库中覆盖启停、海报原图回读、取消导入、校验失败、模型停用与重启、真实写作与编程、补丁隔离验证及索引回收。空闲用例在测试进程中缩短计时器，验证续期、失效和重新授权。运行时仍使用 5 分钟。
