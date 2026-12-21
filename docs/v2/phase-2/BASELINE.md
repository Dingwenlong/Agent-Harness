# v2.8 工程执行与隔离验证 · 已封存

2026-12-17　设计决议生效。下列四份评审原文在 `design/v2.8` 标签中按原字节保存，文中“评审稿”保留撰写时的状态。当前决议以本页为准。后续变更另开版本，记录变更理由与需要重验的场景。

**范围**　冻结离线、可选、只交付补丁的首批边界与工程验证、授权、恢复契约。保留 P0 八项、P1 五项、P2 两项及 E01–E33 的全部实证要求。封存不等于通过实测。

**实施顺序**　当前先评审独立 UI 原型。G0 契约实现与 G1 合成工程实验暂缓。真实工程执行、原目录写回及工具安装仍关闭。后续按原有 G0–G3 条件逐级验证，UI 评审不能替代任何安全门。

| 归档内容 | 标签原文 SHA-256（UTF-8，LF） |
|---|---|
| [架构蓝图](../../archive/v2/architecture-v2.8.md) | `36a572f13237e1912e8b1f72972d714625092883442013e4e0d5e37e9c3e68d0` |
| [执行契约](project-execution.md) | `b8df2761a350a3740019f5029243e01abf6c5af712b0291dc2772f6ac1baa765` |
| [安全评审](security-review.md) | `077dc639a8ed96ca8ae5c8d0cb1a63a46f103f18d845b05d9474e62a2e4c34dd` |
| [验收矩阵](acceptance.md) | `8e54f1eaef312c182ef5b554c0b5589c6bf7e789d543c9aef856667d205d9e0c` |

Git 标签 `design/v2.8` 独立保存四份原文和原清单。标签中的蓝图路径为 `docs/v2/architecture-v2.8.md`。上表只核对标签原文。原始评审引用的代码与旧设计不在封存范围内。

### v2.9 文档迁址核对

本次仅调整四份文件内的链接目标。去除 Markdown 链接目的地后，四份正文分别与标签原文一致，工程验收、授权与放行条件保持不变。下表用于核对迁址后的文件，计算前须将 CRLF 还原为 LF。

| 工作区文件 | 迁址后 SHA-256（UTF-8，LF） |
|---|---|
| `docs/archive/v2/architecture-v2.8.md` | `d902b8005ae134b8c247a6bf610c8eedc32079fe83eb35046037a3c8efa6b28c` |
| `project-execution.md` | `c78bdbe24231f25799ee82892f8a4089bdee9e6c1b1eb02769433dd9c4fd8b98` |
| `security-review.md` | `8fae6b98f955fc245cd6df22a6fb3f6c56dd278637859169be0d846a13c61dd0` |
| `acceptance.md` | `bcc53f82e85ad8ed9730e822b28b85e2a895f71256b5bfe619974c5692617388` |
