# 知识笔记

[资料库总设计](../resource-library.md) · [打开离线稿](knowledge.html) · [文件与成果](library.md) · [旧画布知识](legacy-knowledge.md)

## 来源与范围

「资料库」的第二个页签。默认使用本项目知识，可显式切换到「个人通用」。项目决定原件归属，知识适用范围决定确认后哪些本机任务可引用。选择最多 16 份最新有效的文本进行批量提炼，或手动添加有来源的知识。右上角「导入文件」与文件页共用，同一份资料无需重复导入。支持 TXT、Markdown、Word、Excel、CSV 和文字版 PDF。

## 核对与复用

1. 「全部」「待确认」「使用中」「待复核」「历史」按状态筛选。左侧选条目，右侧展示正文、别名、出处、适用范围及可执行操作。搜索可匹配来源。
2. 仅来源仍有效的候选可勾选，批量确认或忽略限定于当前可见范围，每批最多 256 条，原生审核框默认取消。确认后本机任务才可参考。已生效知识允许停用。
3. 「查看来源」定位对应文件及版本。旧依据保留，来源变化的候选不得确认。「用新版更新」重新提炼，不能自动通过。
4. 查看旧画布知识时保持原范围。个人记忆与知识分开管理。离开页面停止未完成的提炼，保留已经写入的候选。

## 走查

从无画布项目导入资料，提炼、核对、确认并回查原文。检查跨项目切换、旧版失效、批量选择、无结果和取消审核。用左栏、项目旁加号或 Alt + N 新建对话，确认不会误带旧附件或提示操作占用。

桌面对照　[projectDesk.tsx](../../../../apps/desktop/web/shell/projectDesk.tsx) · [knowledgeHub.tsx](../../../../apps/desktop/web/features/knowledge/knowledgeHub.tsx) · [knowledge.tsx](../../../../apps/desktop/web/features/knowledge/knowledge.tsx)

相关测试　[projectKnowledge.mjs](../../../../apps/desktop/test/projectKnowledge.mjs) · [knowledge.mjs](../../../../apps/desktop/test/knowledge.mjs)
