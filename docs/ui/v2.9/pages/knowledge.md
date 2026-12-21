# 知识笔记

[页面目录](../README.md) · [打开离线稿](knowledge.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

从文件中挑出可核对的知识，用户确认后才可在选定范围内引用。

## 布局与入口

左栏进入。标题旁先选项目或个人通用范围，右侧为手动添加和可选的旧画布知识。导入区、状态筛选、笔记与原文依据按阅读顺序排布。

## 主要操作

1. 选择文件或从我的文件选择。支持 TXT、Markdown、Word、Excel、CSV 和文字版 PDF。点击「自动挑重点」开始本机处理。
2. 在「待你确认」查看原文、位置和版本，可编辑、忽略或确认生效。批量确认仅含所选有效候选。
3. 「使用中」可查看当前依据。原文变化进入「原文已变」，改用新版重新整理。
4. 点左栏「新对话」或项目旁的加号，直接进入空白对话。原会话的草稿和附件可从最近对话找回。

## 边界与异常

个人通用和单项目范围分开。来源或依赖失效的条目停止引用。无有效原文时保留说明，不能编造新知识。个人记忆不经此处自动导入。

## 走查

展开原文依据，确认一条示例，再到使用中查看。切换到原文已变，检查不能直接确认旧内容。

桌面端从「我的文件」进入「知识笔记」，再用左栏按钮、项目旁的加号或 `Alt + N` 开始新对话。检查中途不闪回文件列表，不误报操作占用，新对话不带入旧附件。

桌面对照　[projectDesk.tsx](../../../../apps/desktop/web/projectDesk.tsx) · [knowledgeHub.tsx](../../../../apps/desktop/web/knowledgeHub.tsx) · [knowledge.tsx](../../../../apps/desktop/web/knowledge.tsx)

相关测试　[projectKnowledge.mjs](../../../../apps/desktop/test/projectKnowledge.mjs) · [knowledge.mjs](../../../../apps/desktop/test/knowledge.mjs)

[我的文件](library.md) · [旧画布知识](legacy-knowledge.md) · [个人空间](personal-space.md)
