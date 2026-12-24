# 项目工作区

[页面目录](../README.md) · [打开离线稿](project-index.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

从画布临时查看授权目录内的源码，在带入完整快照前检查命中范围。

## 布局与入口

画布更多菜单的「浏览项目源码目录」打开独立对话框。无授权时展示权限和限制，授权后是查询、结果与片段预览。

## 主要操作

1. 首次选择目录后只读建索引，最多 600 份源码、合计 8 MiB。
2. 按目标或符号查看相关路径、函数和引用关系。核对后可选最多四份。
3. 确认带入后完整快照保存在本机文件中。切换画布或退出时断开。

## 边界与异常

跳过不可访问和超限内容。过期时重新授权。目录本身不随项目任务获得写权限，查看结果不会执行源码。

## 走查

切换到查询示例，输入函数名，检查无命中与恢复。目录查看与收件箱的用途应能区分。

桌面对照　[projectIndex.tsx](../../../../apps/desktop/web/features/coding/projectIndex.tsx) · [codeSource.tsx](../../../../apps/desktop/web/features/coding/codeSource.tsx)

相关测试　[compileProject.mjs](../../../../apps/desktop/test/compileProject.mjs) · [indexIdle.mjs](../../../../apps/desktop/test/indexIdle.mjs) · [symbols.mjs](../../../../apps/desktop/test/symbols.mjs)

[项目画布](canvas.md) · [工作区搜索](search.md)
