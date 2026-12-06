# 分诊标签映射

分诊标签记录工单的处理状态。

| 角色／标签 | 含义 |
| --- | --- |
| `needs-triage` | 维护者需要评估 |
| `needs-info` | 等待报告者补充信息 |
| `ready-for-agent` | 目标、范围和完成条件已明确，代理可独立执行 |
| `ready-for-human` | 工作需要人工执行 |
| `wontfix` | 维护者已确认不安排后续处理 |

新工单需要维护者评估时使用 `needs-triage`。缺少报告者的信息且无法继续判断时使用 `needs-info`；收到所需信息后转回 `needs-triage`。有明确交付条件的工作按执行主体选择 `ready-for-agent` 或 `ready-for-human`。明确结束跟踪时，在 Issue 中记录原因。

调整分诊状态时替换现有分诊标签，保留[工单类型](issue-tracker.md#类型标签)及其他标签。操作步骤见用户级 `triage` 技能。

今后变更标签名称时，同步更新本表与 GitHub 仓库标签。

## 待评审标记

PR 中已有可评审的实现并覆盖工单范围时，在 GitHub Development 中关联 Issue 与 PR，并给两边加上 `ready-for-review`。分诊状态继续按上表维护。启用自动关闭设置时，关联 PR 合入默认分支会关闭 Issue。[GitHub 自动关闭设置](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/managing-repository-settings/managing-auto-closing-issues)
