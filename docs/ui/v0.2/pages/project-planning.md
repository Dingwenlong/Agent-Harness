# 当前项目 · ChatGPT 规划

[页面目录](../README.md) · [打开离线稿](project-planning.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

为已绑定的项目和对话选择一种本机工具，并在采纳后保存项目计划。

## 布局与入口

从对话内的 ChatGPT 规划入口进入。标出当前项目，不出现其他任务类型切换。侧栏显示本机最近规划。

## 主要操作

1. 检查项目规则和当前会话授权，只提交获准的目标和固定指令。
2. 核对返回的动作和计划，采纳后保存到当前项目。
3. 进入已保存计划页，再选资料和执行方式。

## 边界与异常

项目仅本机、授权过期或当前会话改变时阻止发送。保存回执缺失先回任务记录核对，不能重复扣费。

## 走查

对照普通规划，确认当前项目标签可见。通过结果示例进入已保存计划，检查尚未开始执行。

桌面对照　[text.tsx](../../../../apps/desktop/web/views/text/text.tsx) · [text.css](../../../../apps/desktop/web/views/text/text.css)

相关测试　[projectPlanFlow.mjs](../../../../apps/desktop/test/projectPlanFlow.mjs) · [projectRouting.mjs](../../../../apps/desktop/test/projectRouting.mjs)

[任务对话](conversation.md) · [已保存的计划](plan.md)
