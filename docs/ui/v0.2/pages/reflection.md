# ChatGPT 复盘

[页面目录](../README.md) · [打开离线稿](reflection.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

用户另写脱敏案例，核对后带回建议，保留是否采用的决定。

## 布局与入口

在会话记忆与技能的学习区域主动打开。仅列复盘记录，输入保持空白。正文直接解释哪些内容会发送。

## 主要操作

1. 手写做法、问题和纠正结果。核对复盘指令和已授权的会话提示。
2. 采纳回答后，只能带回结构检查通过的偏好或核对项建议。
3. 在原会话另行决定是否保存偏好或将核对项加入模板草案。

## 边界与异常

不自动填入任务、个人记忆、技能正文和纠正历史。复盘回答不当作独立成功证据。会话发生变化时停止回填。

## 走查

从会话记忆打开，检查输入为空，输入案例后退出。原偏好与已保存的模板不变。

桌面对照　[text.tsx](../../../../apps/desktop/web/views/text/text.tsx) · [text.css](../../../../apps/desktop/web/views/text/text.css)

相关测试　[learning.mjs](../../../../apps/desktop/test/learning.mjs) · [projectPlanFlow.mjs](../../../../apps/desktop/test/projectPlanFlow.mjs)

[会话记忆](session-memory.md) · [常用模板](skills.md)
