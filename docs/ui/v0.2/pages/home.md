# 新对话

[页面目录](../README.md) · [打开离线稿](home.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

从一句目标开始，允许不选画布、不登录模型账号就准备本机任务。

## 布局与入口

左栏首项或 Alt + N 打开。主区居中只放标题和输入区。输入框底部为加号、模型和发送。所属项目、可选画布和会话偏好放在输入框下方。

## 主要操作

1. 直接在输入框写目标。首屏不显示快捷模板，空白目标不能发送。
2. 空白时可选项目。输入有效文字、关联画布、添加材料或引用、启用本会话偏好或技能后，项目名改为只读。首轮前清空全部上下文可重新选择，单独选择模型不会锁定项目。画布只列本项目，默认不关联。首轮发送后隐藏画布选择，项目与会话偏好移至[会话状态栏](conversation.md#会话状态栏)。关联画布的任务完成后默认回填结果卡。
3. 「选择模型」打开时仅读取本机配置，直接列出用户在设置中关联的全部套餐模型与 API Key 模型（重启后持久保留）。若尚未关联套餐模型，已授权的 ChatGPT 账号可直接点「读取全部套餐模型」或刷新按钮读取当前账号目录（不再弹额外确认窗口）。名称下方展示精确标识。点击列表中的模型即切换为默认并收起菜单，按钮显示新模型，保留输入草稿，不弹确认窗口或成功提示。OpenAI 分别标注 Token Plan 和 API Key。悬停或聚焦可选低、中、高、极高四档思考深度。该偏好仅在本机保存，实际请求沿用模型默认深度。点「管理模型」进入[设置](settings.md)的模型与授权页。
4. Enter 提交目标，Shift + Enter 换行。选择 [ChatGPT 套餐](../desktop-shell.md#新对话中的-chatgpt-套餐)后直接在新对话输入，应用在本机判断文本、规划或协作。切换模型不会试发任务。

## 边界与异常

带附件或关联画布时，不把材料透传给云端模型。提示用户移除材料、解除关联或改回本机处理。首页不展示预先编好的执行步骤。离线发送只打开固定的体验会样例，不把输入写入地址或磁盘。

## 走查

输入一句目标，检查未显示计划或示例结果。选 ChatGPT 后检查草稿仍在。添加资料后尝试提交，确认本机材料被拦住。重新进入未选模型的新对话，按 Enter 进入样例对话。

桌面对照　[projectDesk.tsx](../../../../apps/desktop/web/shell/projectDesk.tsx) · [conversation.tsx](../../../../apps/desktop/web/features/chat/conversation.tsx) · [centaurus.tsx](../../../../apps/desktop/web/shell/centaurus.tsx)

相关测试　[centaurus.mjs](../../../../apps/desktop/test/centaurus.mjs) · [projectRouting.mjs](../../../../apps/desktop/test/projectRouting.mjs)

[任务对话](conversation.md) · [项目与对话](projects.md) · [项目设置](project-rules.md)
