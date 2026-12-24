# 个人空间

[页面目录](../README.md) · [已有会话](personal-space.html) · [首次打开](personal-space.html#empty) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

管理本人在这台电脑上的记忆和回答偏好。进入页面不会创建对话。

## 布局与入口

从左下角头像进入，设置按钮独立。页首只显示头像、标题和仅本机标记。从左栏选择「新对话」，或在「最近对话」中打开原会话继续编辑草稿。个人记忆排在回答偏好之前。桌面正文最大宽 816 px，窄栏把行内操作移到下一行。

## 主要操作

1. 首次进入展示一句可直接仿写的例子。点「添加记忆」填写单行纯文本，最多 240 个 Unicode 码点。超过 5 条显示搜索，满 32 条暂停新增。
2. 当前会话已绑定时显示所属项目和「带入会话」。只预填这一条，核对并确认后才替换本机自定义偏好。取消不改会话。
3. 回答详略与呈现形式各选一项，即选即存。选「自动」清空该维度。不同项目都能沿用，已生效的会话选项优先。
4. 移除前说明已带入会话的副本和本机历史版本仍保留。移除不触发会话修改。

## 边界与异常

读取失败给重试入口。并发保存遇到版本变化须重新读取，不能覆盖另一份改动。正文不自动进入搜索索引、其他会话、云端提示或复盘。详见[本人数据边界](../../../v0.2/contracts/learning.md#本机个人空间)。

## 走查

分别打开首次使用和已有会话两种状态，核对「带入会话」的可见性。添加、编辑、取消移除。分别切换两组偏好，检查互不影响。桌面端另测空白页不产生会话、取消带入、跨项目和草稿恢复。

桌面对照　[personalSpace.tsx](../../../../apps/desktop/web/features/personal/personalSpace.tsx) · [personalSpace.css](../../../../apps/desktop/web/features/personal/personalSpace.css) · [projectDesk.tsx](../../../../apps/desktop/web/shell/projectDesk.tsx)

相关测试　[personalSpace.mjs](../../../../apps/desktop/test/personalSpace.mjs) · [centaurus.mjs](../../../../apps/desktop/test/centaurus.mjs)

[会话偏好](session-memory.md) · [设置](settings.md)
