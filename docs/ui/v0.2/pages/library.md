# 文件与成果

[资料库总设计](../resource-library.md) · [打开离线稿](library.html) · [知识笔记](knowledge.md)

## 浏览与导入

左栏「资料库」默认进入此页。页首选择项目，支持刷新、新建笔记和导入文件。按全部、成果、文档、图片、收藏或全部版本筛选。搜索匹配文件名、任务或正文。左侧按系列列出最近版本，右侧预览精确版本，清空结果时隐藏旧预览。

## 预览与关联

- 文档与笔记可收藏、导出、加入画布和保存新版本。合格的最新文本提供「提炼知识」。点击后直接生成本项目候选，切到「知识笔记」核对。图片和旧版保留预览，不能直接提炼。
- 「相关知识」按来源版本列出已有记录，点击定位到知识笔记及其适用范围。来源更新后，旧版仍能查看原先提炼的知识。
- 从画布打开资料库时，「加入画布」优先放回来源画布。无画布的项目只在用户主动要求加入时创建画布。切换项目后不沿用旧画布。
- 采纳 ChatGPT 回答后，单独确认才复制正文到当前项目。不同项目分别保存副本。返回资料库后可提炼知识，也可按「准备本机简报」将该副本单独加入画布并预填目标，仍需用户发起任务。
- 有效交付成果优先「用于新对话」，可修订时显示修订。代码检查与对比收进「其他用途」。撤回、过期或失效的成果不能复用。普通笔记只保存原文，确认知识需另行操作。

## 走查

新建笔记后立即预览并提炼，确认后从相关知识打开该条，返回同版原文。切换版本、项目、收藏、搜索无结果，验证详情与选择一致。空项目只浏览时不新建内容库。

桌面对照　[ProjectOutcomes.tsx](../../../../apps/desktop/web/features/library/ProjectOutcomes.tsx) · [projectOutcomes.css](../../../../apps/desktop/web/features/library/projectOutcomes.css)

相关测试　[resourceLibrary.mjs](../../../../apps/desktop/test/resourceLibrary.mjs) · [projectKnowledge.mjs](../../../../apps/desktop/test/projectKnowledge.mjs) · [outcomes.mjs](../../../../apps/desktop/test/outcomes.mjs) · [projections.mjs](../../../../apps/desktop/test/projections.mjs)
