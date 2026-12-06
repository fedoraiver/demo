# 任务跟踪约定

本仓库的需求、缺陷和 PRD 记录在 [fedoraiver/demo 的 GitHub Issues](https://github.com/fedoraiver/demo/issues)。

玩法设计的确认状态由 [游戏设计](game-design.md) 维护。

## 开发记录

用 Issue 跟踪需要独立验收、协调或继续推进的工作。判断依据是任务的目标、状态和完成条件是否需要在本次对话之外独立查阅。

- 已有适用的关联 Issue 时，复用该 Issue 记录进展。用户明确要求跟踪时，按要求处理。
- 缺少 Issue 时，独立的新需求、需要保留复现或回归依据的缺陷，以及需要后续决定、分工推进或单独验收的变更，适合创建 Issue。
- 纯问答、只读查阅和当次可交付的例行维护，直接在对话或报告中交付。常规文档审查、纠错和链接整理使用审查报告。审查发现需要另行处理的独立问题时，再按跟踪需要判断是否为该问题建 Issue。

在任务的 Issue 中维护目标与范围、方案讨论、实施方案、关键决定和进度。交付前补齐实际改动、验证结果、未验证事项和相关证据，可引用 PR 检查或报告。PR 记录实现变更和评审。

符合[架构决策记录条件](adr/README.md)的决定须在仓库的 `docs/adr/` 保存完整正文，无论是否有关联 Issue 或 PR。ADR 链接关联的 Issue 和 PR，供读者追溯讨论、实现和评审。

## 类型标签

按工单当前的主要交付结果选择一个英文类型标签。标题直接写问题或工作目标。

| 类型标签 | 使用场景 | 正文要点 |
| --- | --- | --- |
| `bug` | 实际行为与预期不一致 | 复现条件、实际与预期行为、回归检查 |
| `enhancement` | 有明确交付目标的新增、改进、重构或集成 | 目标、范围、依赖和验收条件 |
| `proposal` | 待决定是否采纳的改动提案 | 问题、备选方案、取舍和待决定事项 |
| `exploration` | 调研、可行性验证或为回答问题而制作原型 | 待验证问题、验证方法、证据和完成条件 |

分诊完成后，每条 Issue 带一个类型标签和一个[分诊标签](triage-labels.md)，其他标签按需添加。待采纳的提案通常使用 `proposal` 与 `needs-triage`。问题和验证方法明确、代理能独立执行的探索可使用 `exploration` 与 `ready-for-agent`。维护者采纳提案并确认实施范围后，可把原提案改为 `enhancement` 跟踪实施。如果另开实施 Issue，在原提案记录决定、关联新 Issue，再将已完成决策的提案按完成关闭。

工单分诊使用用户级 `triage` 技能。本仓库的类型和分诊角色使用同名 GitHub 标签。

待分诊列表只查开放 Issue。用户指定 PR 时，按该 PR 的改动和讨论分诊。GitHub Issue 和 PR 共用编号，按查询结果确定对象类型。

## 常用操作

使用已连接的 GitHub 工具或已登录的 `gh` CLI 操作。使用 CLI 时显式指定 `--repo fedoraiver/demo`，并通过 `git remote -v` 核对目标仓库。

- 创建：`gh issue create --repo fedoraiver/demo --title "标题" --body-file <正文文件> --label <类型标签>`。
- 读取：`gh issue view <编号> --repo fedoraiver/demo --json number,title,body,labels,comments,state,url`；交互查看可使用 `gh issue view <编号> --repo fedoraiver/demo --comments`，其管道输出只包含评论。
- 列表：`gh issue list --repo fedoraiver/demo --state open --json number,title,body,labels,url`；按需添加 `--label` 或调整 `--state`。
- 评论：`gh issue comment <编号> --repo fedoraiver/demo --body-file <正文文件>`。
- 添加或移除标签：`gh issue edit <编号> --repo fedoraiver/demo --add-label <标签>` 或 `--remove-label <标签>`。
- 关闭：`gh issue close <编号> --repo fedoraiver/demo`；需要说明时先添加评论。

多行正文先保存到 UTF-8 文件，再用 `--body-file` 传入，保留真实换行。

## 技能指令的含义

- “发布到任务跟踪器”：在上述仓库创建 GitHub Issue。
- “获取相关工单”：读取对应 Issue 的正文、标签和评论。

连接不可用时，明确说明限制，保留草稿；不要静默改用本地任务文件。
