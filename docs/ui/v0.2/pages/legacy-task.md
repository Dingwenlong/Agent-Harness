# 旧任务详情

[页面目录](../README.md) · [打开离线稿](legacy-task.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

找回旧画布下的执行证据和未决结果，保留其原始处理范围。

## 布局与入口

从任务记录或项目画布树的旧任务进入。显示画布、历史目标、当轮结果及已保存的核对材料，回到统一任务列表。

## 主要操作

1. 打开旧任务时核对其原始画布和来源。
2. 展开旧记录中的输入及核对条件，必要时查看已保存的差异。
3. 仅在原账本仍有合法未决动作时处理对应的确认或拒绝。

## 边界与异常

来源失效时停止复用。已结算任务只读。旧账本不承接新任务，不因关联操作转移凭据或许可。

## 走查

切换旧记录的依据区域，查看原始版本。返回任务记录后应仍可区分旧任务与新计划。

桌面对照　[centaurus.tsx](../../../../apps/desktop/web/shell/centaurus.tsx) · [app.tsx](../../../../apps/desktop/web/app.tsx) · [writing.tsx](../../../../apps/desktop/web/features/tasks/writing.tsx) · [taskModes.tsx](../../../../apps/desktop/web/features/tasks/taskModes.tsx)

相关测试　[legacySuite.mjs](../../../../apps/desktop/test/legacySuite.mjs) · [modes.mjs](../../../../apps/desktop/test/modes.mjs)

[任务记录](tasks.md) · [项目核对](reconcile.md)
