# 项目核对

[页面目录](../README.md) · [打开离线稿](reconcile.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

核对本机任务与旧版记录的来源和版本，找回需要处理的历史事项。

## 布局与入口

从设置的「数据与核对」进入。有多个项目时先选择要核对的项目。上方展示项目提交状态、账本代次和刷新。下方按当前项目与旧画布库区分记录。

## 主要操作

1. 检查待核对事项与来源，按版本查看摘要和关联回执。
2. 符合条件时由用户确认关联，已有回执仅可查看。
3. 暂停新提交后继续处理在途结果，恢复前核对最新状态。

## 边界与异常

核对不会执行旧任务、迁移审批或复制账号权限。冲突及未知结果要先刷新，不能按名称猜测归属。

## 走查

切换两个来源。旧记录显示版本和可处理状态，空列表不显示可执行项。

桌面对照　[ProjectTransition.tsx](../../../../apps/desktop/web/features/settings/ProjectTransition.tsx) · [projectRules.tsx](../../../../apps/desktop/web/features/projects/projectRules.tsx)

相关测试　[projectTransition.mjs](../../../../apps/desktop/test/projectTransition.mjs)

[项目规则](project-rules.md) · [旧任务详情](legacy-task.md)
