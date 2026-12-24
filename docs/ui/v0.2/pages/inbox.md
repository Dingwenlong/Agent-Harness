# 本地资料收件箱

[页面目录](../README.md) · [打开离线稿](inbox.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

在画布上管理临时文件夹连接，按需选取文档并确认导入。

## 布局与入口

从铃铛的「打开收件箱」进入。未连接时解释范围，已连接时按文件夹显示状态、变化、文件清单和批量操作。画布中的文件夹卡对应同一连接。

## 主要操作

1. 主动选择范围，只看目录第一层支持的文档。手动刷新和开启监听是独立动作。
2. 选择最多八项，决定加入画布、发起任务或摘录知识。核对每一份，确认后才保存副本。
3. 停止监听或断开，保留已导入的版本。

## 边界与异常

空文件、超限和不可用条目说明跳过原因。处理途中取消要说明已保留的项目。切换画布或退出后重新授权。离线稿不访问目录。

## 走查

选择两份文件，检查数量。打开监听样例再关闭，没有新增导入项。断开后显示未连接提示。

桌面对照　[folders.tsx](../../../../apps/desktop/web/features/canvas/folders.tsx) · [folderCards.tsx](../../../../apps/desktop/web/features/canvas/folderCards.tsx) · [shell.tsx](../../../../apps/desktop/web/shell/shell.tsx)

相关测试　[folders.mjs](../../../../apps/desktop/test/folders.mjs) · [workspace.mjs](../../../../apps/desktop/test/workspace.mjs)

[收件提醒](notifications.md) · [项目画布](canvas.md)
