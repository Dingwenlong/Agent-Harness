# Centaurus 桌面界面设计 · 第一稿

[打开独立交互稿](centaurus.html) · [桌面首页](screens/home.png) · [Work](screens/work.png) · [Coding](screens/coding.png) · [窄屏首页](screens/mobile.png) · [菜单](screens/menu.png) · [单次授权](screens/approval.png)

[查看已接入的桌面预览和验证记录](../archive/v2/phase-2/g0-preview.md) · [真实桌面首页](runtime/home.png)

**原型评审范围**　个人桌面工作空间。目标是让使用者进入时能交代一项工作，回来时能看清还有什么需要自己决定。独立 HTML 只演示界面。打开原型时，产品运行时、已安装应用、签名、数据和 [v2.8 封存基线](../v2/phase-2/BASELINE.md)均保持原状。

![Centaurus 首页](screens/home.png)

## 体验路径

双击本地 `centaurus.html` 即可预览。页面自包含，无需登录、项目文件、服务器或联网。内置任务可演练决定，自定义内容只生成内存草稿。刷新页面会恢复样例。网页上的确认只更新预览状态，不能用于真实授权。

| 入口 | 试用动作 | 应能判断的事实 |
|---|---|---|
| 新建任务 | 在 Work 输入目标，切换到 Coding，再切回来。用加号选择资料，按 Enter 预览 | 两种模式分别保留草稿。预览展示项目、版本、权限和模型。普通内容可存为草稿 |
| 待你处理 · 撰写新品发布邀请函 | 核对简报、品牌语气、字数和关键词，验收后到资料库打开成果。再撤回验收或提出修改 | 检查通过后仍需人决定。撤回保留原成果和来源，待处理数量随状态变化 |
| 待你处理 · 调整商品单价与结算逻辑 | 先看差异与引用范围，拒绝授权，再主动查看范围并允许本次验证 | 拒绝后保留补丁。演示用例通过后仍明确显示工程未运行、未写回。接受补丁不批准文件操作 |
| 任务中心 | 查看全部、待处理、Work、Coding、草稿。用 Ctrl K 搜索，按 Enter 进入首个匹配项 | 同一任务在同一列表中只有一行。最近列表和检查记录共用同一份状态 |
| 窄屏 | 切换深色，打开菜单，再查看任务详情或授权范围 | 任务内容单列。详情临时展开，授权从底部弹出，关闭后保留阅读位置 |

## 阅读字号

在独立交互稿的「个人空间 → 设置」或桌面与 v2.9 离线稿左栏底部的「设置 → 外观」中，切换「紧凑」「标准」「大号」可即时预览。默认选择「标准」，重新选中即可恢复推荐值。三档正文分别为 14、16、18 px，输入框最小 16 px。字号变化不缩放画布坐标。桌面应用沿用已有的本机偏好，v2.9 离线稿的更改只在本页生效。已归档的初稿截图保留当时的样式。

## 桌面主窗口与 v2.9 离线稿

[打开 v2.9 工作面板](v2.9/workspace-panel.html) · [主窗口设计](../v2/architecture-v2.9.md#33-桌面主窗口与导航) · [验收场景](../v2/v2.9/acceptance.md)

- Windows 主窗口顶部保留 Centaurus 标识，提供工作区搜索、收件提醒和窗口控制。点击铃铛可查看文件夹变化，打开收件箱或明确断开。离线稿只演示示例数据，窗口按钮仅控制页面内的演示窗口。
- 点击左栏底部「设置」或按 `Ctrl + ,`。在「外观」分别选择颜色模式和主题，调整强调色、背景、前景、界面字体及字号。展开「高级」可设置代码字体。在「模型选择」管理 ChatGPT 个人模型或本机模型包。按 Esc 或「返回」继续原任务。离线稿中的模型选择仅为示例。
- 主菜单使用线性图标和文字。拖动左栏右边缘调宽，拖至 144 px 及以下松开隐藏。鼠标在左缘停留可临时查看，点顶部展开图标恢复。双击分隔条恢复默认宽度。
- 顶部搜索和 Ctrl K 打开同一搜索框。按任务、画布、资料和知识分组。方向键选择，Enter 跳转，Esc 退出。搜索范围限当前工作区的可见标题和任务已有的画布名、状态。

## 初稿界面规则

- **初稿菜单。** `centaurus.html` 和本页归档截图保留最初的纯文字布局。当前桌面和 v2.9 离线稿采用上方的图文导航。
- **一个输入区。** Work 用资料与交付要求，Coding 用源码与验证目标。输入斜线可选择技能。模型、权限和项目随任务展示。用户更换项目时先确认是否移除旧来源。Alt N 返回输入，Shift Enter 换行。
- **一个任务页。** 最上方保留原目标，中段给出进度与产物，决定紧邻对应版本。可由步骤进入来源、差异或用例。画布、知识维护和模型安装留作独立后续设计，不占新建任务首屏。
- **区分完成与许可。** 分别呈现执行事实、验收依据、用户决定及是否写回。正式产品需由可信窗口重新取得冻结详情。界面不自行签发授权或产生测试证明。
- **布局。** 常规侧栏 244 px，输入区最大宽度 740 px。宽度达到 1180 px 时任务详情默认并排。1060 px 及以下按需打开侧面抽屉，880 px 及以下导航收起，630 px 及以下采用单列和底部弹层。窄屏为同一套界面的布局验证，尚未提供跨端连接。
- **视觉。** 亮色正文 `#191D27`、侧栏 `#F7F8FA`、操作蓝 `#3066EB`、深色画面 `#16181D`。标准档正文和输入 16 px，侧栏任务、步骤与代码 14 px，辅助文字 13 px，桌面首页标题 30 px。采用 Segoe UI、微软雅黑与 PingFang SC，代码使用等宽字体。状态的名称与颜色同时出现。

布局参考了 MiniMax Code 的桌面输入区和 [Agents Anywhere 的窄屏会话与确认方式](https://github.com/anywhere-labs/Agents-Anywhere/blob/main/docs/images/readme-mobile.webp)。本稿采用独立绘制的标识、控件及示例任务。

## Centaurus 应用图标

<img src="centaurus.svg" width="100" alt="蓝色 C 环抱四角星">

蓝色弧带形成首字母 C，开口处留出一枚四角星。小尺寸保留弧带和星点之间的透空区域，亮色和深色使用同一图形。

| 文件 | 用途 |
|---|---|
| [centaurus.svg](centaurus.svg) | 可缩放的矢量母版。交互稿内置相同路径，单独复制 HTML 也可使用 |
| [centaurus.png](centaurus.png) | 矢量母版导出的 512 × 512 透明图 |
| [centaurus.ico](centaurus.ico) | Windows 图标，内含 16、20、24、32、40、48、64、96、128、256 px |
| [界面尺寸预览](screens/icon-sizes.png) | 同一枚图标在亮色与深色底上的小尺寸检查 |
| [原始概念图](centaurus-concept.png) | 内置图像生成工具输出的透明概念图。正式预览图形以重绘的 SVG 为准 |

<details>
<summary>概念图生成提示词</summary>

```text
Use case: logo-brand
Asset type: a single finished square transparent application icon for Centaurus, a desktop agent workspace.
Design a distinctive, compact blue letter C curling around a single precise four-point navigation star in the open counter on the right. The C is sculpted from a single broad, folded orbital ribbon, nearly circular with an unmistakable opening pointing right. The flat upturned lower swoosh crosses the front of the satin upper arc at the lower left and lifts smoothly to a tapered end on the right. Upper arc fades from sky blue into rich ultramarine, lower sweep from indigo at the fold through royal blue to luminous arctic blue at the right tip. Small deep blue to bright cyan star, about 35% of the mark height, sits slightly right of centre in the negative space, crisply detached with generous clear separation all around. Smooth controlled gradients, bold silhouette, exact curves, polished restrained depth. Extremely clear at 24px on white or dark surfaces. Front-facing, optically centered, fills 88% of the square. Transparent canvas and transparent inner cutouts. No tile or backdrop, no outer shadow, no outline, no text or other lettering, no extra stars, no texture, no additional elements, no mockup.
```

</details>

## 本轮检查

Chrome 中检查了 320、375、390、768、1024、1280、1440 px 七种宽度下的首页、Coding 模板、任务页面、任务中心和技能页，核对主要容器没有横向溢出，侧栏及顶栏没有图像。另验证 Work 验收与撤回、修改要求、Coding 拒绝与再授权、草稿隔离及搜索。未发生外部请求或页面脚本错误。这些结果只覆盖界面样例，不能代替引擎、持久化或安全验收。
