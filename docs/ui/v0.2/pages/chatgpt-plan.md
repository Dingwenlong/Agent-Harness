# ChatGPT 规划任务

[页面目录](../README.md) · [打开离线稿](chatgpt-plan.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

从目标生成候选计划，先审阅建议，再决定是否采纳。

## 布局与入口

在模型视图切换到规划任务，目标与规划说明放在正文区。已绑定项目的专用规划页另列。

## 主要操作

1. 写清所需交付物，核对目标及固定指令。
2. 检查返回的结构、建议动作与本机条件。
3. 可用的计划须先采纳和保存，再从工作台确认实际执行。

## 边界与异常

保存并不启动工具。无法解析的回答保留原文供阅读，不能当作批准后的计划运行。输入材料、知识和条件不自动外发。

## 走查

先查看本机条件，再对照项目规划页的返回目标。核对输入时看不到本机条件。

桌面对照　[text.tsx](../../../../apps/desktop/web/views/text/text.tsx) · [text.css](../../../../apps/desktop/web/views/text/text.css)

相关测试　[text.mjs](../../../../apps/desktop/test/text.mjs) · [projectPlanFlow.mjs](../../../../apps/desktop/test/projectPlanFlow.mjs)

[当前项目规划](project-planning.md) · [保存后的计划](plan.md)
