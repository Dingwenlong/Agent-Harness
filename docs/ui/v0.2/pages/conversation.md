# 任务对话

[页面目录](../README.md) · [打开离线稿](conversation.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

读已提交的目标和本轮结果，在同一对话继续补充或打开关联任务。

## 布局与入口

从新对话提交或左栏最近对话进入。顶部为对话上下文顶栏（项目徽标、首句标题与轮次），中间按时间流统一展示用户消息与 Centaurus 回复／任务交付卡，底部以分隔线固定后续输入区（模型菜单及思考深度子菜单向上展开并防溢出视口）。首轮发送后不再提供画布切换。

## 主要操作

1. 按消息顺序回看，每一轮回复均统一展示 Centaurus 头像与说明卡片或带标题、类型、时间与状态徽标的任务卡，点任务卡进入对应详情。缺少资料时在原对话补充。
2. 只有最后一条可编辑的消息提供修改操作。悬停或键盘聚焦后显示编辑，核对再提交。
3. 从「会话偏好」切换本次要求或管理模板。
4. 选择已配置的 ChatGPT 后分别提供[文本任务](chatgpt-text.md)与[项目规划](project-planning.md)入口。选择 OpenAI API Key、Claude、Gemini 或 DeepSeek 时只提供对应的[自定义模型](custom-models.md)入口。文本在对应页面另填，发前重新核对。

## 边界与异常

对话属于原项目。修订需要复核已派发工作，不能借编辑重放已执行步骤。历史记录受限时显示原因，不恢复已撤权材料。

## 走查

从首页进入本页。核对附件和模型入口仍在、画布选择已消失。打开任务卡与会话偏好，检查对象正确。

桌面对照　[conversation.tsx](../../../../apps/desktop/web/features/chat/conversation.tsx) · [projectDesk.tsx](../../../../apps/desktop/web/shell/projectDesk.tsx) · [projectSessions.tsx](../../../../apps/desktop/web/features/projects/projectSessions.tsx)

相关测试　[centaurus.mjs](../../../../apps/desktop/test/centaurus.mjs) · [projectTasks.mjs](../../../../apps/desktop/test/projectTasks.mjs)

[任务详情](task-detail.md) · [会话记忆](session-memory.md) · [模型规划](chatgpt-plan.md)
