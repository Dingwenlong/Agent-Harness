# 会话记忆

[页面目录](../README.md) · [打开离线稿](session-memory.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

查看当前对话采用的个人默认值、自己指定的要求和从交付中学到的建议。

## 布局与入口

从「会话偏好」进入管理页。新对话的入口在输入框下方，已有会话的入口在[底部状态栏](conversation.md#会话状态栏)左侧，也可从个人空间进入。顶部标注项目与当前会话，正文按生效习惯、快捷选择、自定义要求、学习方式排列。任务反馈用同一内容的抽屉。

## 主要操作

1. 在详略、形式两组内各选至多一项，再次点选可撤销。未覆盖的个人值单独标注，撤销会话偏好不改个人空间。
2. 本机偏好最多 240 字且不超过 720 字节，保存须确认，替换上一条自定义要求并撤销旧版对应云端提示。
3. 可固定或撤销推断，查看摘要、学习模式与复盘。已授权提示与仍在本机的内容分别展示。

## 边界与异常

会话已切换或读取失败时不允许对旧目标继续操作。自动学习不改写个人默认。发送提示需单独审阅和授权，不能用本机原文预填。

## 走查

两组各选一项，撤销一组。切换到常用模板再返回。桌面端核对取消确认仍保留原偏好，返回会话后目标草稿未丢失。

桌面对照　[projectLearning.tsx](../../../../apps/desktop/web/features/learning/projectLearning.tsx) · [projectLearning.css](../../../../apps/desktop/web/features/learning/projectLearning.css)

相关测试　[learning.mjs](../../../../apps/desktop/test/learning.mjs) · [personalSpace.mjs](../../../../apps/desktop/test/personalSpace.mjs)

[个人空间](personal-space.md) · [常用模板](skills.md) · [复盘](reflection.md)
