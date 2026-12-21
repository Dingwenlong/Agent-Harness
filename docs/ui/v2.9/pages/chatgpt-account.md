# ChatGPT 账号与模型

[页面目录](../README.md) · [打开离线稿](chatgpt-account.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

区分账号登录、套餐使用许可、模型选择和一次任务发送。

## 布局与入口

从「设置 → 模型与授权 → OpenAI → Token Plan 授权」进入。先呈现授权状态，再显示计费来源、模型与用量。账号动作和开始文本任务分组。

## 主要操作

1. 未连接时解释系统浏览器授权。仅完成身份登录时仍需授权套餐用量。
2. 已授权后点「读取全部模型」，原生确认后按服务端顺序展示名称与模型标识。超过 6 项时可搜索。当前模型显示勾选标记。点击其他项直接保存并更新勾选，不再弹窗。
3. 已配置时可进入文本任务，未就绪时仍可查本机历史。套餐选择也用于项目规划。双模型协作单独核对所需模型。

## 边界与异常

开发版与隔离数据目录不能读取个人版凭据。目录只保留在当前连接内，最多 120 秒。过期时可重新读取，保留已保存的模型。离线稿不请求凭据。过期、限额、目录不支持时说明原因，不切换付费来源。

## 走查

展开未登录和已授权状态，检查授权不会直接发送。连续切换两个模型，确认名称和勾选同步变化，选择期间没有弹窗。打开文本任务，核对历史与正文分区。

桌面对照　[personal.tsx](../../../../apps/desktop/web/personal.tsx) · [settings.tsx](../../../../apps/desktop/web/settings.tsx)

相关测试　[套餐选模](../../../../apps/desktop/test/planCatalog.mjs) · [personalSurface.mjs](../../../../apps/desktop/test/personalSurface.mjs) · [personal.mjs](../../../../apps/desktop/test/personal.mjs)

[设置](settings.md) · [ChatGPT 文本任务](chatgpt-text.md)
