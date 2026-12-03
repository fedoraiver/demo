# Agent Note: 仓库 Issue 分诊技能

Status: implemented
Archived: 2026-12-03

后续方案见[全局 Issue 分诊技能](2026-12-03-global-issue-triage.md)。

## Problem

项目用三个类型区分缺陷、明确改动和探索。已安装的通用分诊技能只有 `bug` 与 `enhancement` 两种类型，无法表达探索的独立交付。

## Decision

工单类型使用 `bug`、`enhancement` 与 `exploration`，分诊状态独立维护。仓库以原 `triage` 文件为基线，保持相同调用名。当前 Codex 从用户层和会话参数读取技能禁用配置，仓库启动入口用会话参数屏蔽用户级同名技能。

## Changes

仓库版 `triage` 保留通用分诊流程，为探索补充类型、验证范围和完成条件。[任务跟踪约定](../../issue-tracker.md)和[分诊标签映射](../../triage-labels.md)维护标签用法。已有明确交付的后续工单归入 `enhancement`，覆盖 Issue 的可评审 PR 用 Development 关联和 `ready-for-review` 标记。

## Alternatives considered

把探索映射为通用技能的 `enhancement` 会丢失类型与验收标准。独立命名能避开同名选择，但会改变原调用名。用户级禁用会影响其他仓库。

## Consequences

探索可在问题和验证方法明确后由代理接手。实现建议确认后可通过关联的改进工单跟踪。

## Verification

维护时核对 GitHub 关联和标签、仓库与用户技能的发现路径及分诊实例。会话级禁用通过仓库启动入口生效。现有 T3 项目设置未提供向 Codex 注入这项会话参数的入口。
