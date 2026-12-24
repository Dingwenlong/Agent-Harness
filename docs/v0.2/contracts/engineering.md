# 工程执行与写回边界

[架构决策 AD20–AD29](../architecture-decisions.md) · [工程验收 E01–E33](../../regression/sources/engineering.md) · [现行状态与拒绝路径](../../regression/inherited-base.md)

**V0.2.0 保持工程执行关闭。** 没有专用的受管隔离环境、可信监督器和离线镜像时，工程能力返回不可用。现有静态检查、受限函数验证、预览补丁和人工验收不授予安装、原目录写入、提交、推送、部署或远程执行权限。

| 范围 | 允许的验证 | 不能据此放行的行为 |
| --- | --- | --- |
| G0 | 离线契约、状态判定、合成证据和故障恢复 | 启动真实引擎、签发实机执行回执 |
| G1 | 保留隔离、拒绝与资源限额场景。合成工程实验暂缓 | 访问宿主凭据、项目原目录或外部网络 |
| G2、G3 | 在隔离副本中核对进度、证据、验收和恢复规则，分别取证 | 把旧报告绑定到新候选，自动写回、安装或激活 |

恢复实施须重新核对 P0 八项、P1 五项、P2 两项及 E01–E33 的原有条件。工程执行、审批、补丁验收与写回各自授权。未决结果先查原记录，禁止自动重放。后续变更须登记适用版本、变更依据和重验场景。

## 封存依据

保留 Git 标签 `design/v2.8` 中的原文及其校验清单。对应的[封存决议](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v2/phase-2/BASELINE.md)、[执行契约](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v2/phase-2/project-execution.md)与[安全评审](https://github.com/Dingwenlong/Agent-Harness/blob/3fc1256e2fe428446966507d15207172e5a8b06b/docs/v2/phase-2/security-review.md)可从固定版本查阅。原阶段门槛和证据要求继续生效。
