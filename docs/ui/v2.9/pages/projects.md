# 项目与对话导航

[页面目录](../README.md) · [打开离线稿](projects.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

从项目树找到原对话、画布或存档，从编辑区切换项目。

## 布局与入口

本稿把左栏导航和选择项目弹层放在一起对照。实际窗口内左栏常驻，初始项目行收起。点项目先列对话，再展示可折叠的画布组。项目抬头的加号和单行加号分别负责创建项目、创建该项目的对话。

## 主要操作

1. 首次使用有个人项目。点输入框下的当前项目可切换或创建新项目。
2. 已有画布时展开「画布」查看数量、标题和关联任务。没有画布时提供「启用画布」。
3. 最近对话按同一会话键打开，归档后可恢复。

## 边界与异常

个人空间保存本机偏好，个人项目承接任务。切换时保存草稿，原项目的附件和授权不可迁移。归档不会停止后台任务。

## 走查

展开左栏的个人项目和画布，再切换归档。核对折叠与新建入口分开，个人空间不在项目列表中。

桌面对照　[projectSessions.tsx](../../../../apps/desktop/web/projectSessions.tsx) · [projectDesk.tsx](../../../../apps/desktop/web/projectDesk.tsx) · [shell.tsx](../../../../apps/desktop/web/shell.tsx)

相关测试　[centaurus.mjs](../../../../apps/desktop/test/centaurus.mjs) · [projectTasks.mjs](../../../../apps/desktop/test/projectTasks.mjs)

[新对话](home.md) · [项目画布](canvas.md) · [个人空间](personal-space.md)
