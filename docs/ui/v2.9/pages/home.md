# 新对话

[页面目录](../README.md) · [打开离线稿](home.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

从一句目标开始，允许不选画布、不登录模型账号就准备本机任务。

## 布局与入口

左栏首项或 Alt + N 打开。主区居中只放标题和输入区。输入框底部从左到右为可选画布、加号、模型、发送。项目、会话偏好与更多设置单列在下方。

## 主要操作

1. 直接在输入框写目标。首屏不显示快捷模板，空白目标不能发送。
2. 切项目与关联画布分开。选择画布仅列本项目，默认不关联。加号选择本次材料。未关联画布时，「更多设置」可选「结果只发文字，不存文件」。关联后隐藏该选项，任务完成后默认回填结果卡。
3. 模型入口默认「本机处理」。只显示已配置的云端选项。尚未连接时只保留本机与「管理模型」，后者定位到[设置](settings.md)中的模型选择区。离线稿展示各渠道均已配置的样例。
4. Enter 提交目标，Shift + Enter 换行。选云端模型后先到[任务对话](conversation.md)明确打开对应页面。仅切换模型不触发请求。

## 边界与异常

带附件或关联画布时，不把材料透传给云端模型。提示用户移除材料、解除关联或改回本机处理。首页不展示预先编好的执行步骤。离线发送只打开固定的体验会样例，不把输入写入地址或磁盘。

## 走查

输入一句目标，检查未显示计划或示例结果。选 ChatGPT 后检查草稿仍在。添加资料后尝试提交，确认本机材料被拦住。切回「本机处理」，按 Enter 进入样例对话。

桌面对照　[projectDesk.tsx](../../../../apps/desktop/web/projectDesk.tsx) · [conversation.tsx](../../../../apps/desktop/web/conversation.tsx) · [centaurus.tsx](../../../../apps/desktop/web/centaurus.tsx)

相关测试　[centaurus.mjs](../../../../apps/desktop/test/centaurus.mjs) · [projectRouting.mjs](../../../../apps/desktop/test/projectRouting.mjs)

[任务对话](conversation.md) · [项目与对话](projects.md) · [更多设置](project-rules.md)
