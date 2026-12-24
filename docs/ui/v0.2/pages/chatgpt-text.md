# ChatGPT 文本任务

[页面目录](../README.md) · [打开离线稿](chatgpt-text.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

在主窗口内的隔离视图提交一次文本请求，单独核对结果。

## 布局与入口

设置中进入已连接的 ChatGPT，或从会话进入。此处以模型侧栏取代项目树。左侧为返回、开始新任务、本机记录，右侧是账号、类型、输入与可选验收条件。

## 主要操作

1. 只写允许发送的文字。展开本机验收条件可填必含文字、指定结尾和最多字数。
2. 在输入页核对项目、会话、正文和附加指令。首次点「授权并发送」，已授权时点「发送」或按 Ctrl+Enter，均不另开核对窗。
3. 完整结果可采纳或不采纳，保存到文件另行操作。

## 边界与异常

普通文本不自动携带任务轨迹、资料、知识、其他任务输入和验收条件。发送时阻止重复提交。异常结果不可自动重发。

## 走查

展开本机条件，点「发送」后停留在当前页。切换到规划任务可打开受信核对示例。离线稿只演示界面，真实按键和授权在主窗口测试验证。

桌面对照　[text.tsx](../../../../apps/desktop/web/views/text/text.tsx) · [text.css](../../../../apps/desktop/web/views/text/text.css)

相关测试　[text.mjs](../../../../apps/desktop/test/text.mjs) · [personalSurface.mjs](../../../../apps/desktop/test/personalSurface.mjs)

[管理账号](chatgpt-account.md) · [历史结果](chatgpt-history.md) · [规划发送核对](review.md)
