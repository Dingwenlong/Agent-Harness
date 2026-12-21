# 任务记录

[页面目录](../README.md) · [打开离线稿](tasks.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

在一处找到待决定的结果、已完成的交付、未执行计划和旧记录。

## 布局与入口

左栏第二项。标题右侧仅一个云端模型记录入口。状态筛选常显，归属与类型放入更多筛选。任务行显示目标、归属、状态。

## 主要操作

1. 优先按待确认或已完成定位，其他状态随现有记录出现。
2. 展开更多筛选，区分仅对话任务、项目、画布和任务类型。已选条件保持可见。
3. 打开结果看依据，打开已保存计划选择执行方式。模型记录按渠道独立查看。

## 边界与异常

按完整身份去重。普通对话不占任务数。没有匹配时提示调整条件。旧画布失效或会话归档不应使待结算项消失。

## 走查

选择待确认，再只看对话任务。清空条件后打开计划。核对云端模型记录菜单不会直接发出请求。

桌面对照　[projectDesk.tsx](../../../../apps/desktop/web/projectDesk.tsx) · [taskLifecycle.tsx](../../../../apps/desktop/web/taskLifecycle.tsx)

相关测试　[centaurus.mjs](../../../../apps/desktop/test/centaurus.mjs) · [projectTasks.mjs](../../../../apps/desktop/test/projectTasks.mjs) · [projectPlanFlow.mjs](../../../../apps/desktop/test/projectPlanFlow.mjs)

[验收与交付](task-detail.md) · [已保存的计划](plan.md) · [旧任务](legacy-task.md)
