# ChatGPT 文本任务

[页面目录](../README.md) · [打开离线稿](chatgpt-text.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

在主窗口内的隔离视图提交一次文本请求，单独核对结果。

## 布局与入口

设置中进入已连接的 ChatGPT，或从会话进入。此处以模型侧栏取代项目树。左侧为返回、开始新任务、本机记录，右侧是账号、类型、输入与可选验收条件。

## 主要操作

1. 只写允许发送的文字。展开本机验收条件可填必含文字、指定结尾和最多字数。
2. 发送前核对本次正文、附加指令和已授权提示。
3. 完整结果可采纳或不采纳，保存到文件另行操作。

## 边界与异常

普通文本不自动携带任务轨迹、资料、知识、其他任务输入和验收条件。发送时阻止重复提交。异常结果不可自动重发。

## 走查

切换任务类型，展开本机条件，进入固定的核对示例。检查无项目菜单覆盖模型视图。

桌面对照　[text.tsx](../../../../apps/desktop/web/text.tsx) · [text.css](../../../../apps/desktop/web/text.css)

相关测试　[text.mjs](../../../../apps/desktop/test/text.mjs) · [personalSurface.mjs](../../../../apps/desktop/test/personalSurface.mjs)

[管理账号](chatgpt-account.md) · [历史结果](chatgpt-history.md) · [核对发送](review.md)
