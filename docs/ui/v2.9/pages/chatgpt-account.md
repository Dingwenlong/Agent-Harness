# ChatGPT 账号与模型

[页面目录](../README.md) · [打开离线稿](chatgpt-account.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

区分账号登录、套餐使用许可、模型选择和一次任务发送。

## 布局与入口

从设置的「管理 ChatGPT」进入。先呈现授权状态，再显示计费来源、模型与用量。账号动作和开始文本任务分组。

## 主要操作

1. 未连接时解释系统浏览器授权。仅完成身份登录时仍需授权套餐用量。
2. 已授权后选择可用模型，管理用量、切换或断开账号。
3. 已配置时进入文本任务，未就绪时仍可查本机历史。

## 边界与异常

本机凭据由受保护的宿主处理。离线稿不请求凭据。过期、限额、目录不支持时说明原因，不切换付费来源。

## 走查

展开未登录和已授权状态，检查授权不会直接发送。打开文本任务，核对历史与正文分区。

桌面对照　[personal.tsx](../../../../apps/desktop/web/personal.tsx) · [settings.tsx](../../../../apps/desktop/web/settings.tsx)

相关测试　[personalSurface.mjs](../../../../apps/desktop/test/personalSurface.mjs) · [personal.mjs](../../../../apps/desktop/test/personal.mjs)

[设置](settings.md) · [ChatGPT 文本任务](chatgpt-text.md)
