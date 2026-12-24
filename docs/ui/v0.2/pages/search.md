# 工作区搜索

[页面目录](../README.md) · [打开离线稿](search.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

从标题栏或 Ctrl + K 查找当前工作区内有权限看到的对象。

## 布局与入口

桌面端以全局搜索弹层打开。首行搜索框和语法帮助，接着是类型筛选、分组结果与归属说明。输入聚焦，首个候选可直接打开。

## 主要操作

1. 可组合多个词、连续短语、排除项、类型和通配符。离线稿演示名称包含、按类型过滤和 `*.md`。
2. 方向键上下切换，Enter 打开。结果保留项目或画布名，任务去重。
3. Esc 关闭搜索返回原页，打开目标时重新检查权限。

## 边界与异常

不遍历本机磁盘，不抓取正文、不联网。目录相对路径和收件文件名仅在已有有效授权范围内显示，搜索不续权。

## 走查

输入 *.md，核对只剩文档。清空后选任务并回车，到达相应详情。试一个无结果词后恢复。

桌面对照　[workspaceSearch.tsx](../../../../apps/desktop/web/features/search/workspaceSearch.tsx) · [workspaceEntries.tsx](../../../../apps/desktop/web/features/search/workspaceEntries.tsx) · [searchIndex.ts](../../../../apps/desktop/web/features/search/searchIndex.ts)

相关测试　[searchIndex.mjs](../../../../apps/desktop/test/searchIndex.mjs) · [centaurus.mjs](../../../../apps/desktop/test/centaurus.mjs)

[资料库](library.md) · [项目内源码](project-index.md)
