# 旧库切换与未决任务结算回归

对应[阶段六](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/unification-plan.md#阶段六旧记录兼容与切换)及[验收清单](../../regression/sources/tasks.md)的 T11、T24、T25。新任务由项目核心接收，旧 Studio 只处理其已有工作、资料和配置。测试分别验证旧版本的原行为、跨版本读取与新版本的执行边界。

## 复验

从仓库根目录执行。桌面依赖按锁文件安装，Node 需支持 `node:sqlite`。Electron 端到端测试需要可用桌面，建议串行运行。

```sh
cargo build --locked --release -p agent-daemon --bin agent-daemon
cargo test --locked -p agent-storage --lib local_tasks::store::transition
cd apps/desktop
npm run build
npm test
npm run test:legacy
```

- `npm test` 在当前桌面与当前 daemon 上运行。单独检查切换可用 `node test/projectTransition.mjs`，另可传入打包后的桌面可执行文件路径。
- [历史套件](../../../apps/desktop/test/legacySuite.mjs)用本地 Git 对象 `7dae8f671c84567bccadd89416c3d5ca83a08fe9` 的源码和测试。它在独立临时目录解包，核对依赖锁，复制已安装依赖，用 `cargo build --offline --locked` 编译旧 daemon，退出时清理。需要本地 Git 历史、tar、Rust 依赖缓存和 Electron 运行时。缺少历史对象、依赖变化或构建失败都会报错。脚本不切换当前分支，不触碰真实工作区，也不在产品内留下测试开关。
- `npm run test:legacy -- cli` 运行跨版本校验和三组旧命令行测试。选择 `-- ui` 时运行同一跨版本校验和六组旧桌面测试。省略参数运行全部。旧环境测试结果只说明旧行为可重现。

## 迁移对照

| 场景 | 历史套件保留 | 当前执行依据 |
|---|---|---|
| 旧项目库升级与交接 | 升级前的项目和 Studio 分库存储 | Rust `transition` 以 v3 项目表构造在途和待批准记录，校验两连接竞争、冻结、交接、回执、预算和撤销旧批准。T24、T25 |
| 旧 Studio 作业与模式任务 | `legacySuite` 先用旧程序建立真实待办和报告 | 新程序逐项核对作业、模式任务、执行记录和资料，验收两条原记录，拒绝过期决策和新增作业。T24、T25 |
| 旧调用及项目映射 | 旧入口在原版可发起任务 | `projectTransition` 直连 Rust 和 Electron 两层，检查旧提交拦截、原作业结算、映射确认与取消、暂停和重启恢复。Rust `transition` 补测错库、同内容异来源、失权和冲突。T11、T25 |
| 桌面与画布 | `centaurus`、`workspace` 的旧简报、前置待办、海报、知识引用和任务详情 | 同名当前测试检验外观、草稿、框选、拖动、版本、素材导出防覆盖、知识审核与搜索。项目执行和验收见 `projectTasks`、`projectRouting`、`outcomes`，画布引用及回填见 `projections` |
| Coding 与资料 | `modes` 的旧模式提交、补丁、前置失效 | 当前 `modes` 验证选材顺序、授权目录、索引快照和搜索翻页。编译与验证器继续由 `compileProject`、`verify` 实测，任务分发由 `projectRouting` 实测 |
| Mini App 与文本副本 | `plugins`、`workCopy` 的旧检查作业与知识简报 | 同名当前测试保留工具发现、启停、撤权、许可复核、去重、资料选择和草稿隔离，断言未新增旧作业 |
| 个人规划与工具 | `planGate`、`roundGate`、`toolLoop`、`planFlow` 的旧授权、批准、真实工具反馈、中断恢复与验收 | 当前 `projectPlan`、`projectPlanFlow` 覆盖项目计划和人工确认，`projectTransition` 检查旧计划执行、轮次和工具循环入口拒绝新提交 |

## 结果边界

历史测试中旧模板的逐项行为不能算作统一执行器的功能覆盖。旧前置待办、知识自动带入、旧模型循环、旧导出与撤回联动如在新版再次开放，需要用项目任务、当前权限和新成果版本单独回归。新海报路径已在[画布与能力对照](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v0.1/contracts/unification-review.md#阶段五画布与能力对照)中独立验证。保留历史查阅和结算不会授予新执行许可。

默认套件使用合成资料，未验证真实账号或外部额度。当前 [projectModel.mjs](../../../apps/desktop/test/projectModel.mjs) 单独验证旧配置 `installed` 和 `bundled` 被拒绝、修订不变，无需本机模型包。真实账号、安装包等专项独立记录。依赖旧模型包或旧写入口的脚本只适用于相应历史版本。见[跨版本专项](../../regression/cross-version.md)。
