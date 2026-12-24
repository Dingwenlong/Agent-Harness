# ChatGPT 任务记录

[页面目录](../README.md) · [打开离线稿](chatgpt-history.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

回看本机账户下的回答、验收和用量状态。

## 布局与入口

在 ChatGPT 文本任务视图中，从侧栏选择最近八条记录之一。正文依次显示当时的目标、当前结果、核对条件、用量和采纳状态。

## 主要操作

1. 打开一条记录时按原任务身份读取。
2. 对完整回答可采纳或不采纳，另行决定是否保存到当前项目的资料库。保存后返回「文件与成果」查看该份正文，原有对话和授权不会随副本转移。
3. 需要继续工作时主动新建任务，默认不带入上一次正文。

## 边界与异常

断线或不完整时说明结果与用量可能未知，不能按零处理。网络详情默认收起。切换账户和撤权后按原域核验。

## 走查

查看已采纳示例和网络详情，再点新建任务，检查上次回答未出现在输入区。

桌面对照　[text.tsx](../../../../apps/desktop/web/views/text/text.tsx) · [text.css](../../../../apps/desktop/web/views/text/text.css)

相关测试　[text.mjs](../../../../apps/desktop/test/text.mjs) · [personalSurface.mjs](../../../../apps/desktop/test/personalSurface.mjs)

[任务记录](tasks.md) · [文本任务](chatgpt-text.md)
