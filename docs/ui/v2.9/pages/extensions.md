# 工具箱 · 扩展工具包

[页面目录](../README.md) · [打开离线稿](extensions.html) · [公共交互](../workspace-spec.md#33-桌面主窗口与导航)

分别管理外部扩展包和外部提示词包，先检查来源和版本。

## 布局与入口

工具箱第二个标签。上半部是外部扩展包，下半部为外部提示词包。每区各有导入按钮、数量、空态和版本列表。

## 主要操作

1. 选本机目录或说明文件，先看导入预览。
2. 核对名称、版本、接受内容和被排除内容，再确认导入。
3. 技术字段折叠进开发者信息。配置状态和导入版本分别呈现。

## 边界与异常

新版本默认停用。重复导入不应重置已有画布设置。只保留获准的静态说明和素材，不加载外部脚本或继承执行权限。

## 走查

检查两类导入不混用。打开样例预览，取消后回到列表，核对没有新增启用项。

桌面对照　[portable.tsx](../../../../apps/desktop/web/portable.tsx) · [plugins.tsx](../../../../apps/desktop/web/plugins.tsx)

相关测试　[portable.mjs](../../../../apps/desktop/test/portable.mjs) · [plugins.mjs](../../../../apps/desktop/test/plugins.mjs)

[内置小工具](plugins.md) · [常用模板](skills.md)
