# Centaurus v2.9 · 新建任务与会话交互核对

[打开离线原型](home.html) · [发送前](home-before.png) · [进入会话后](home-after.png)

本稿核对桌面源码 `752b474` 和既有设计。原型只演示交互，未改动桌面应用或已发布契约。页面使用少量关键词与预设数据，刷新即清空。所有模型名称、状态、审批和结果仅供演示。

## 先看同一条请求

打开「离线演示」，选择「核对接口，再写说明」。此时目标、源码和兼容规则均已填入，**首页仍然没有计划**。可以选择画布，也可以留空。按 Enter 进入会话，首条消息下方才出现核对规则、验证留空、起草说明三个步骤。对话输入框保留添加资料和模型选择，画布关联已经固定。

| 发送前 | 进入会话后 |
| --- | --- |
| ![首页只有目标、选材和输入工具](home-before.png) | ![已发出的目标和三步安排只在对话中出现](home-after.png) |

## 现有设计与实现的偏差

| 问题 | 可复核的现状 | 本轮交互 |
| --- | --- | --- |
| 为什么有两个首页和任务中心 | [项目页](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/apps/desktop/web/projectDesk.tsx#L153) 进入 Studio 后切换整套导航。[项目导航](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/apps/desktop/web/projectDesk.tsx#L228) 和 [Studio 导航](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/apps/desktop/web/centaurus.tsx#L89) 都有新建和任务入口，因而出现了 [返回项目任务](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/apps/desktop/web/app.tsx#L1081)。 | 只保留一个新建页、一个任务中心。画布用于关联和筛选。对话不显示「返回首页」或「返回项目任务」。 |
| 为什么还要选 Work 或 Coding | [v2.5 第 297–300 行](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/docs/v2/architecture-v2.5.md#L297) 规定按本次选择、项目默认、模板建议、Work 取值。[第 682–700 行](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/docs/v2/architecture-v2.5.md#L682) 允许同一目标拆成跨模式子任务。[v2.9 第 125 行](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/docs/v2/architecture-v2.9.md#L125) 仍要求展示两种模式。[当前 Studio](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/apps/desktop/web/app.tsx#L687) 使用手动覆盖、画布默认或 Work。 | 只输入目标。系统依据目标和所选材料建议步骤，内部保留每步的工作方式、验收条件和权限边界。缺信息时在对话中问一个具体问题。 |
| 为什么默认「新建待办」，箭头却打开弹窗 | [Studio 第 178 行](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/apps/desktop/web/centaurus.tsx#L178) 在没有指定操作时，Work 有本机模型默认写作，否则默认待办，Coding 默认索引。[第 214 行](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/apps/desktop/web/centaurus.tsx#L214) 打开的 [类型弹层](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/apps/desktop/web/centaurus.tsx#L271) 混合了操作、模型通道和插件。[项目首页](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/apps/desktop/web/projectDesk.tsx#L258) 又有一套选择器。 | 去掉模式和类型选择。用户要写通知就保持该目标，模型未就绪时保留原文并说明缺口。明确要求待办时才走待办流程。 |
| 为什么 ChatGPT 会跳设置 | [v2.9 第 137 行](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/docs/v2/architecture-v2.9.md#L137) 把快捷入口定义为设置入口。[当前按钮](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/apps/desktop/web/app.tsx#L1115) 请求独立文本窗口。[主进程检查](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/apps/desktop/electron/personal.ts#L337) 返回 setup 时，[界面打开个人模型设置](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/apps/desktop/web/app.tsx#L974)。仅凭跳转无法判定账号失效。 | 模型在输入框旁就地切换，保留草稿和选材。选择不触发登录、传输或扣费。需要连接、外发或更换费用来源时单独处理。 |
| 「权限范围」「本机能力」能做什么 | [两个弹层](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/apps/desktop/web/centaurus.tsx#L303) 分别说明限制、展示本机能力和设置入口。它们不授予本次权限，也不承担模型切换。 | 首页移除。会话里结合动作说明会读什么、会发送什么、会修改哪里。需要授权时保留真实确认。 |
| 加号和底部两组入口 | [第 230–270 行](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/apps/desktop/web/centaurus.tsx#L230) 加号在画布前。快捷操作下面的区域会随任务状态变为最近任务、进行中或待处理。 | 画布在前，紧跟加号。去掉四个快捷按钮和整个下方区域，已有历史也不恢复。资料从加号选择，进度从任务中心查看。 |

## 交互边界

- **新建页**只编辑草稿。输入、换模型、选资料、选画布均不显示步骤。切换画布不自动读取其中的文件。
- **会话**在首次发送后出现。缺源码时只问要检查哪一份。示例中旧版允许留空，新版执行必填校验。验证缺证据时，后续说明不能宣称测试通过。真实跨模式任务图的实现范围仍以[任务模式契约](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/docs/v2/phase-1/task-modes.md#L5)为准。
- **任务中心**按会话保留一条临时记录。补充目标和重新打开不重复建条目。会话中的左栏画布与搜索结果用于筛选关联任务，不能把已有会话迁走。未关联的会话也保持原状。
- **模型与授权**可用「仅限本机的资料」「确认外发文字」体验阻止外发和取消确认。选模型不能放宽驻留、授权或计费规则。原型仅演示纯文本路径，真实[预览与提交](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/docs/v2/v2.9/task-space.md#L47)及[个人通道多步授权](https://github.com/Dingwenlong/Agent-Harness/blob/752b4741147edaa0856e692dc22bc65f2d929b42/docs/v2/v2.9/chatgpt-loop-preview.md#L34)仍分别有效。
- **演示控件**中，「修改目标」把原文放回输入框，允许修改或取消。「查看示例结果」直接展示预设样例，不运行模型、用例或工具。两者只用于体验交互，不要求真实任务逐次点击。普通补充可直接回复，实际执行后应自动呈现结果。修改已经确认的目标或验收条件仍需重新核对。

本轮只确定可见行为。两套页面如何合并、存量记录如何对应、受信授权窗口如何与统一输入框衔接，留待实施讨论。
