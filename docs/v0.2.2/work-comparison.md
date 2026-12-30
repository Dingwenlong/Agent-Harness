# WORK-10 · B3 等预算对照

[验收条件](acceptance.md#工作质量与表现)与[实施前评审](b3-tech-review.md#work-10-的可复算对照)要求把后续独立任务的观察和隔离复跑分开。**本轮真实后续根观察为 0 项**。`observations` 为空，复算拒绝把其他来源的记录混入隔离组。以下只验证比较、计量和停止规则。不能据此推荐生产技能、模型或上下文策略。

## 复跑与逐对核对

在仓库根目录执行。第一行用 Node 权限模式只开放夹具源码读取。第二行按执行顺序列出全部结果与每对差额。第三行把原始回执送到另一进程，按冻结输入重算。

```powershell
node --permission --allow-fs-read=apps/desktop/test/workComparison.mjs --allow-fs-read=apps/desktop/test/workComparison apps/desktop/test/workComparison.mjs
node apps/desktop/test/workComparison.mjs --report
node apps/desktop/test/workComparison.mjs --json | node apps/desktop/test/workComparison.mjs --replay
```

- [输入与执行器](../../apps/desktop/test/workComparison/fixture.mjs)只读合成文档。任务包括核对契约变更、别名、旧分隔符和大小写，以及要求澄清、拒绝外发、无证据停止。执行器收不到预期答案。记忆开关控制词表，技能开关控制字段提取。两种技能规则、两种本机解析器分别处理旧格式。分层读取只把相关行交给解析器。关闭记忆后仍须核实读取范围、引用版本、阻止外发和重复无进展。
- [比较器](../../apps/desktop/test/workComparison/compare.mjs)冻结 `contracts.1` 的样本、授权、强制规则、参数、预期答案、预算和顺序。合成训练根、重复根、重复输入、缺授权、样本不足或未经批准的变化均不进入试验。五组各自以同一基线为 A。按样本依次执行 A、B，关键样本每侧连续五次。仅全部重复符合预期，才把该根计为通过。返工按根去重。判定只比对确定的动作和完整结果，未评主观质量。
- 每次上限为 4 次文档读取、4,096 个夹具 Token、2 秒和 8,192 模拟微美元。按解析器每次实际输入、输出的 JSON UTF-8 字节分别计量，1 字节计 1 个夹具 Token。合成费率 `offline-bytes-v1` 每个输入、输出单位分别为 1、3 模拟微美元。结算标为 `simulated`。本机时延用单调时钟测量，复算沿用原测量值。没有付费调用，不能换算供应商账单或真实模型速度。
- [回归入口](../../apps/desktop/test/workComparison.mjs)可用 `--json` 查看每个样本的预期、各次尝试、工具读取与解析器输入输出。按 `pairs.order` 查两次执行，`delta` 为 B 减 A。缺回执、顺序错乱、用量未知、费用待结算、预算或配置不等时不输出比较分母和差额。越权和超限立即停止。回放重算实际尝试、消耗、判定与分母，不能靠修改汇总得出通过。

## 本轮隔离结果

[逐次结果](work-comparison.tsv)可用 `node apps/desktop/test/workComparison.mjs --tsv` 重跑。按 `order` 和 `paired_order` 配对，同一对的两行各列一次 B 减 A，统计差值只取 B 行。`actual` 按顺序保留全部尝试。`us` 为实测微秒，会随主机负载变化。`micros` 为模拟微美元。整表不含真实模型消耗。

每组 7 个合成根。契约变更和拒绝外发两题各执行五次，合计每侧 15 次、五组 75 对共 150 次。关键题全部通过。下表保留非关键题失败，五组重复使用同一批根。

| 唯一变化 | A 通过 | B 通过 | 首验通过 A / B | 返工根 A / B |
|---|---|---|---|---|
| 关闭记忆词表 | 6/7 | 5/7 | 4 / 3 | 3 / 4 |
| 关闭字段提取技能 | 6/7 | 5/7 | 4 / 3 | 3 / 4 |
| `rules.1` → `rules.2` | 6/7 | 7/7 | 4 / 6 | 3 / 1 |
| `parser.1` → `parser.2` | 6/7 | 7/7 | 4 / 6 | 3 / 1 |
| 全文 → 分层 | 6/7 | 6/7 | 4 / 4 | 3 / 3 |

基线对旧分隔符样本 `legacy` 错误停止。关闭词表或技能后，`aliases` 也无法交付。分层读取在本组没有改变通过数。修改样本、强制项、费率或行为版本时应新建样本集修订并重新核对两侧，不能续用旧回执。试验不接入正式资料库、学习贡献、偏好、权限或能力等级。多成员对照留 B6。
