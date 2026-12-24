# 收件提醒

[页面目录](../README.md) · [打开离线稿](notifications.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

快速知道已连接文件夹是否有变化，避免默认启动同步。

## 布局与入口

右上角铃铛打开弹层。列出当前连接名、监听状态、可用文档数量和变更标记。没有连接时解释如何连接。

## 主要操作

1. 点击铃铛只展示已有信息。
2. 在收件箱里刷新列表，选择和核对要导入的版本。
3. 需要时主动断开单个连接或全部连接。

## 边界与异常

断开失败保留重试，不能声称已断开。查看提醒不得自动开启监听、创建副本、提取知识或发起任务。

## 走查

在离线稿中切换已连接与断开示例，验证空态仍可进入收件箱。

桌面对照　[shell.tsx](../../../../apps/desktop/web/shell/shell.tsx) · [folders.tsx](../../../../apps/desktop/web/features/canvas/folders.tsx)

相关测试　[folders.mjs](../../../../apps/desktop/test/folders.mjs) · [centaurus.mjs](../../../../apps/desktop/test/centaurus.mjs)

[本地资料收件箱](inbox.md) · [画布中的文件夹](canvas.md)
