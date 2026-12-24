# 发送前核对

[页面目录](../README.md) · [打开离线稿](review.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

让用户在操作前读完接收方、计费来源、本次发送内容和授权范围。

## 布局与入口

此页演示规划等需要独立确认的请求。[普通文本](chatgpt-text.md)在输入页直接发送。接收方和模型在上，完整正文、已授权补充提示和指令使用可滚动的纯文本区域。保留固定的取消与确认。

## 主要操作

1. 先核对接收方与费用来源，正文不得折叠截断。
2. 滚到末尾才允许当前确认。每次新内容重新评估，取消始终可用。
3. 厂商 API 请求还需展示地址、工具范围与回传摘要。本机知识命中正文不回传。

## 边界与异常

静态稿只演示阅读与解锁，不产生授权。真实规则由[确认预加载脚本](../../../../apps/desktop/electron/window/reviewPreload.ts)与主进程核对。滚动不等于批准，批准不能复用。

## 走查

打开固定示例，确认按钮在未读完时禁用。聚焦正文按 End，核对按钮启用，点击后不产生真实发送。

桌面对照　[review.html](../../../../apps/desktop/web/views/review/review.html) · [review.css](../../../../apps/desktop/web/views/review/review.css)

相关测试　[text.mjs](../../../../apps/desktop/test/text.mjs) · [providers.mjs](../../../../apps/desktop/test/providers.mjs) · [projectPlanFlow.mjs](../../../../apps/desktop/test/projectPlanFlow.mjs)

[普通文本](chatgpt-text.md) · [厂商 API](custom-models.md)
