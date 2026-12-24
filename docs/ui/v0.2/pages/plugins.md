# 扩展中心 · 迷你应用

[页面目录](../README.md) · [打开离线稿](plugins.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

查看本机迷你应用能处理的资料、开关状态和可用能力。

## 布局与入口

左栏「扩展中心」包含「插件 / Skill / 迷你应用」三个页签。切到「迷你应用」后，首屏是迷你应用列表，卡片说明用途和本机运行边界；能力查找置于下方，技术细节按需展开。

## 主要操作

1. 按单个工具启用或停用，已保存的报告继续可读。
2. 选择文档与整理或代码检查，再输入用途。只显示当前模式可用的已启用工具。
3. 从工具卡进入画布后还需选择材料、核对权限与执行范围。

## 边界与异常

工具开关不代替项目规则或单次审批。区分查找中、无匹配与读取失败。扩展包单独管理。

## 走查

输入「查重」，切换到代码检查确认不会返回同一组工具。停用后检查列表仍保留工具说明。

桌面对照　[plugins.tsx](../../../../apps/desktop/web/features/extensions/plugins.tsx) · [plugins.css](../../../../apps/desktop/web/features/extensions/plugins.css)

相关测试　[plugins.mjs](../../../../apps/desktop/test/plugins.mjs) · [directory.mjs](../../../../apps/desktop/test/directory.mjs)

[插件与 Skill](extensions.md) · [项目规则](project-rules.md)
