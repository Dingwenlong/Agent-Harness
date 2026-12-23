# Centaurus V0.1 Beta

原 v2.9 的桌面应用与守护进程从 `0.1.0-beta.1` 重新编号。应用左上角在 Centaurus 后显示带 1px 描边的 `Beta v0.1.0` 标签。[V0.2](../v0.2/README.md) 承接原 v3.0 规划。控制台与小工具的后续实现范围见[产品能力继承与回归矩阵](../regression/README.md)。

## 从哪里开始

| 需要核对的内容 | 入口 |
| --- | --- |
| 本版本能做什么 | [快速开始](../../README.md#快速开始) · [已实现范围与测试](implementation-matrix.md#当前运行时) |
| 规则和边界 | [架构总稿](architecture-v0.1.md) · [现行规则索引](architecture-current.md) · [决策记录](architecture-decisions.md) |
| 主窗口与每页设计 | [分页目录](../ui/v0.1/README.md) · [离线交互稿](../ui/v0.1/index.html) · [资料库](../ui/v0.1/resource-library.md) |
| 任务、资产与模型 | [任务与项目](contracts/task-space.md) · [文件与知识](contracts/folders-and-knowledge.md) · [个人模型](contracts/personal-models.md) |
| 验收和历史 | [场景清单](contracts/acceptance.md) · [旧版验收记录](contracts/unification-review.md) · [历史归档](../archive/README.md) |

## 升级与兼容

- Windows 个人版沿用原数据目录。开发版和隔离测试目录保持独立。重编号不改变工作区身份、授权范围或计费渠道。
- 桌面端与 daemon 必须具有相同构建版本，使用 `task_space_v1` 与 CTSK 6。启动和打包前还会核对二进制摘要。[构建与验证](../../README.md#开发与验证)列出重建顺序。
- 旧决策、验收编号和历史包名保持原值。Rust 编译和旧库回归继续使用 [Phase 1 数据定义](../v2/phase-1/schema.sql)。[工程执行门禁](../v2/phase-2/BASELINE.md)维持原限制。
