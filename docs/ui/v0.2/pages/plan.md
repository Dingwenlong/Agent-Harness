# 已保存的计划

[页面目录](../README.md) · [打开离线稿](plan.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

在采纳规划之后单独选择资料、执行方式和本次授权范围。

## 布局与入口

从任务记录中的计划进入。顶部展示归属、原目标和计划名称。中段展示单步或多步方式，文件顺序和验收条件，底部保留范围和主操作。

## 主要操作

1. 选择本机单步，只在本机执行。切到多步显示额外套餐请求上限、期限、统计字段及停止后果。
2. 按计划选取适用的输入。切换方式时重新选择。两版对比允许核对顺序。
3. 核对后另行批准执行。运行中的任务从任务记录找回。

## 边界与异常

计划保存不授予执行权限。已停止、已消费或无法核对的计划不能重放。审批前取消保留可继续的原计划。

## 走查

在两种方式之间切换，检查主按钮文案和用量说明同时变化。离线稿只展示范围。

桌面对照　[projectPlanView.tsx](../../../../apps/desktop/web/features/tasks/projectPlanView.tsx) · [projectDesk.tsx](../../../../apps/desktop/web/shell/projectDesk.tsx)

相关测试　[projectPlan.mjs](../../../../apps/desktop/test/projectPlan.mjs) · [projectPlanFlow.mjs](../../../../apps/desktop/test/projectPlanFlow.mjs)

[生成规划](chatgpt-plan.md) · [任务记录](tasks.md)
