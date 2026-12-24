# 自定义 API 模型记录

[页面目录](../README.md) · [打开离线稿](api-history.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

查看当前会话内厂商请求的输入、回答、用量和采纳决定。

## 布局与入口

打开自定义模型后，从左栏当前会话最近记录选择。保留厂商和模型的原始关联，正文和计费说明分开。

## 主要操作

1. 只读取有权访问的原始条目。
2. 检查完整回答与用量，未核对的数字标为未知。
3. 采纳仅记录本机判断，不再次调用模型。

## 边界与异常

异常中断、未完成或结果未知时禁用完成态操作，不能自动重试。模型配置变更不应把旧记录改到另一个计费来源。

## 走查

切换厂商应回到其输入页。展开记录检查明确的厂商标记和用量状态。

桌面对照　[customModels.tsx](../../../../apps/desktop/web/features/models/customModels.tsx) · [text.css](../../../../apps/desktop/web/views/text/text.css)

相关测试　[providers.mjs](../../../../apps/desktop/test/providers.mjs)

[模型配置](custom-models.md) · [任务记录](tasks.md)
