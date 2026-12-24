# 项目画布

[页面目录](../README.md) · [打开离线稿](canvas.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

在项目内整理资料卡，明确选中要用的版本，再把它们交给同一套任务流程。

## 布局与入口

展开左栏项目，在「画布」组打开或创建。顶栏左侧是标题及保存状态，右侧常显新建笔记、导入资料和更多。点阵画布居中，右边为「用资料提问」。

## 主要操作

1. 无画布时可主动启用。选择、移动、缩放和移除卡片只作用于画布布局与引用。
2. 点选卡片后显示本次选择。两版对比可交换顺序，预览任务前确认目标和输入。
3. 更多菜单容纳重命名、连接文件夹、浏览项目源码目录与移除空画布。当画布内无资料卡、文件夹卡、任务引用卡及关联任务／知识／工具包记录（且工作区仍保留至少一张画布）时，可在画布空状态、顶栏「更多」菜单或左栏画布列表悬停图标处直接移除该空画布，无需额外弹窗。文件夹资料须逐份确认，不能自动进入任务。

## 边界与异常

禁止跨项目拼接输入。打开弹窗、进入设置或离开画布后，画布快捷键不得接管焦点。卡片移除不会删除来源文件。离线稿只示意选材，不实现画布引擎。

## 走查

点选两张卡再取消其中一张，检查数量。打开「更多」，进入目录或收件箱。空白任务仍能从左栏独立发起。

桌面对照　[app.tsx](../../../../apps/desktop/web/app.tsx) · [board.tsx](../../../../apps/desktop/web/features/canvas/board.tsx) · [folderCards.tsx](../../../../apps/desktop/web/features/canvas/folderCards.tsx) · [ProjectionCards.tsx](../../../../apps/desktop/web/features/canvas/ProjectionCards.tsx)

相关测试　[centaurus.mjs](../../../../apps/desktop/test/centaurus.mjs) · [projections.mjs](../../../../apps/desktop/test/projections.mjs) · [folders.mjs](../../../../apps/desktop/test/folders.mjs)

[文件夹连接](inbox.md) · [源码目录](project-index.md) · [资料库](library.md)
