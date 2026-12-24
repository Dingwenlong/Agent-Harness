# 设置

[页面目录](../README.md) · [打开离线稿](settings.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

按分类调整外观、管理模型与授权、核对项目数据，返回时延续原来的工作。

## 布局与入口

左下角齿轮或 `Ctrl + ,` 打开。也可从输入区的「管理模型」进入，直接定位到「模型与授权」。左侧分类为「外观」「模型与授权」，有项目且提供账本接口时再显示「数据与核对」。方向键上下切换分类。高级代码字体默认收起。个人记忆从旁边的头像进入。

## 主要操作

1. 颜色模式可跟随系统或单独选浅色、深色。主题有独立的明暗配色，可调强调色、背景、前景。
2. 阅读字号紧凑、标准、大号分别预览 14、16、18 px 正文。画布坐标不随字号缩放。
3. 在 OpenAI 行用「Token Plan 授权」读取 ChatGPT 当前账号的全部可选模型。另一个入口「配置 API Key」单独管理按量计费。真实密钥交给原生窗口，设置页不接受密钥。

4. Claude、Gemini、DeepSeek 分行配置各自的 API Key。同一厂商可以关联多个模型。
5. 进入「数据与核对」，选择项目，再核对本机任务账本或关联旧画布记录。见[项目核对](reconcile.md)。

## 边界与异常

保存失败提示仅在当前窗口生效。重置外观不触碰账号、项目授权和任务。真实审批期间先处理当前确认。

## 走查

切换颜色与字号，检查预览行和明暗对比。打开两个模型入口，确认离线稿不访问账号。

桌面对照　[settings.tsx](../../../../apps/desktop/web/features/settings/settings.tsx) · [appearancePanel.tsx](../../../../apps/desktop/web/features/settings/appearancePanel.tsx) · [appearance.ts](../../../../apps/desktop/web/features/settings/appearance.ts)

相关测试　[centaurus.mjs](../../../../apps/desktop/test/centaurus.mjs) · [personalSurface.mjs](../../../../apps/desktop/test/personalSurface.mjs)

[个人空间](personal-space.md) · [ChatGPT](chatgpt-account.md) · [自定义模型](custom-models.md)
