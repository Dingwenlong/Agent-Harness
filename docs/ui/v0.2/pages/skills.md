# 常用模板

[页面目录](../README.md) · [打开离线稿](skills.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

把已验收的工作步骤存成本机技能，在指定会话中主动加载。

## 布局与入口

管理页的第二个标签。平时先呈现已有模板，从任务下方或 /learn 进入时优先显示提炼区。顶部仍显示项目与会话。

## 主要操作

1. 筛选模板，查看名称和版本。每个会话同时加载至多一项。
2. 选一条当前有效且已验收的来源，填名称，查看草案正文与版本。确认发布后可供选择。
3. 切回会话，在会话偏好中启用或卸载。发布不会替用户加载。

## 边界与异常

没有可用来源时指向先完成任务。失效交付不可提炼。脚本关闭，模板不继承原任务审批或模型权限。云端参考另需撰写脱敏提示。

## 走查

查找「体验会」，切换加载状态。检查草案核对页可取消，取消后先前加载状态不变。

桌面对照　[projectLearning.tsx](../../../../apps/desktop/web/features/learning/projectLearning.tsx) · [projectDesk.tsx](../../../../apps/desktop/web/shell/projectDesk.tsx)

相关测试　[learning.mjs](../../../../apps/desktop/test/learning.mjs) · [projectPlanFlow.mjs](../../../../apps/desktop/test/projectPlanFlow.mjs)

[会话记忆](session-memory.md) · [交付与反馈](task-detail.md) · [插件与 Skill](extensions.md)
