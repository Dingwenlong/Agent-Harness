# 自定义模型

[页面目录](../README.md) · [打开离线稿](custom-models.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

分别配置 OpenAI、Claude、Gemini、DeepSeek 账户（同一 API Key 支持关联多个模型）并选择本次工具权限。

## 布局与入口

从设置、对话中的「打开 OpenAI / Claude」等入口进入隔离视图。左侧为四家厂商配置和当前会话历史，右侧分开显示已关联模型芯片、模型 ID 添加、配置操作和文本任务。

## 主要操作

1. 可为同一把 API Key 关联 1 至 32 个模型 ID（支持常用型号一键添加或手动输入）。密钥由独立 Windows 安全输入流程接收，页面不提供密钥输入框；保存密钥后增减关联模型无需重新输入密钥。
2. 本次辅助工具默认逐次确认。计算、统计、分组及发现可选择本次允许，读取本机材料另需逐次授权。
3. 发送前展示厂商、服务地址、计费方、输入及工具回传范围，完成或取消后恢复默认。

## 边界与异常

不同厂商单独计费。最多六轮。文件片段、目录名称回传需单独核对。知识匹配内容只在本机可见。离线稿不配置密钥，也不请求外部服务。

## 走查

切换四家厂商，核对标题和计费说明。关闭全部工具后本机资料选项不可用，重新开启时不带回先前勾选。

桌面对照　[customModels.tsx](../../../../apps/desktop/web/features/models/customModels.tsx) · [text.css](../../../../apps/desktop/web/views/text/text.css)

相关测试　[providers.mjs](../../../../apps/desktop/test/providers.mjs)

[API 模型记录](api-history.md) · [发送核对](review.md)
