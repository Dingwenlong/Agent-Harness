# 项目规则

[页面目录](../README.md) · [打开离线稿](project-rules.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

查看当前项目的交付限制、可用本机工具和模型联网开关。

## 布局与入口

从左栏项目行右侧的齿轮图标进入弹层（标题显示「项目设置 · 项目名」）。顶部说明作用范围与规则版本徽标；分组卡片按优先级排列：置顶「纯本机模式」联网隐私开关 → 「项目小工具」开关列表 → 「成果必含文字」交付要求 → 默认折叠的「高级：代码自动验证用例」。底部提供未保存状态提示、取消与保存操作。变更在页内核对，点击「保存规则」一次提交。

## 主要操作

1. 设置成果必须出现的文字。
2. 分别控制资料检查、排版海报、逐份摘要工具，或禁止本项目联网调用模型。
3. 核对修改后再保存，查看授权和规则版本。

## 边界与异常

项目规则限制现有权限，不授予新权限。版本已变化须重读，旧预览不能继续。禁止联网时不能自动换其他云服务。

## 走查

切换纯本机模式，核对并取消。回到编辑区时仍能核对当前项目，页面不能更改真实设置。

桌面对照　[projectRules.tsx](../../../../apps/desktop/web/features/projects/projectRules.tsx) · [projectDesk.tsx](../../../../apps/desktop/web/shell/projectDesk.tsx)

相关测试　[projectRouting.mjs](../../../../apps/desktop/test/projectRouting.mjs) · [projectPlanFlow.mjs](../../../../apps/desktop/test/projectPlanFlow.mjs)

[新对话](home.md) · [扩展中心](plugins.md) · [项目核对](reconcile.md)
