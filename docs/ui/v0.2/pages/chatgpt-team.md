# 双模型协作

[页面目录](../README.md) · [打开离线稿](chatgpt-team.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

查看规划、执行、复核和返工各自的提交范围。

## 布局与入口

从已支持的个人文本任务页切换协作任务。页首标出双模型角色，输入旁说明轮次上限。函数示例验证材料是可选输入。

## 主要操作

1. 规划模型拆解目标和复核，执行模型生成交付并依据反馈返工。
2. 核对每一步所发的正文和明确填写的示例。新任务最多返工两次，含首轮最多三轮、七次套餐请求。
3. 检查协作记录及完整交付，最后由用户采纳。

## 边界与异常

当前账号缺少任一必要模型则停止。协作用例若被填写，属于明确发送范围。只验证给定示例，不写原文件，不代表项目测试通过。

## 走查

展开示例验证材料，确认文案明确其会随任务发送。核对页只显示合成数据，无真实协作请求。

桌面对照　[text.tsx](../../../../apps/desktop/web/views/text/text.tsx) · [text.css](../../../../apps/desktop/web/views/text/text.css)

相关测试　[text.mjs](../../../../apps/desktop/test/text.mjs) · [workSurface.mjs](../../../../apps/desktop/test/workSurface.mjs)

[文本任务](chatgpt-text.md) · [确认范围](review.md)
