# 任务详情

[页面目录](../README.md) · [打开离线稿](task-detail.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

先读交付结果，再按需检查证据，明确表达是否收下这一版。

## 布局与入口

从对话任务卡或任务记录进入。上方保留原始目标、状态和项目。正文默认展示原文，右侧核对依据按需展开。决定紧邻对应交付版本。

## 主要操作

1. 适合排版的文本可以切换阅读方式。原始输出、版本、摘要和导出内容都不随排版改变。
2. 打开依据核对条件、来源版本、执行证据和摘要。多件交付一起决定。
3. 「满意，收下结果」后显示改进和存为模板入口。不满意时保留原记录。

## 边界与异常

执行完成不代表用户已确认。等待、暂停、上游撤回、引用失效和版本变化均应按真实状态限制操作。原始 HTML 不得作为可执行内容。

## 走查

切换排版和原文，展开依据。分别预览采纳与不采纳。模板入口只在可复用的样例结果上出现。

桌面对照　[projectDesk.tsx](../../../../apps/desktop/web/shell/projectDesk.tsx) · [markdown.tsx](../../../../apps/desktop/web/components/markdown.tsx) · [taskLifecycle.tsx](../../../../apps/desktop/web/features/tasks/taskLifecycle.tsx)

相关测试　[projectTasks.mjs](../../../../apps/desktop/test/projectTasks.mjs) · [markdown.mjs](../../../../apps/desktop/test/markdown.mjs) · [learning.mjs](../../../../apps/desktop/test/learning.mjs)

[任务记录](tasks.md) · [常用模板](skills.md) · [文件与成果](library.md)
