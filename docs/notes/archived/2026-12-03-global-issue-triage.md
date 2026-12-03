# Agent Note: 全局 Issue 分诊技能

Status: implemented

## Problem

[仓库版分诊方案](2026-12-03-repository-issue-triage.md)与用户级技能同名，依赖专用启动入口。工单还需要体现待决定的提案和可执行的探索。

## Decision

项目使用用户级 `triage`，由[任务跟踪约定](../../issue-tracker.md)和[分诊标签映射](../../triage-labels.md)维护本仓库的标签。提案以采纳决定为产出，探索以验证证据为产出。全局技能按主要交付结果选择类型，仓库标签映射负责同一类型的命名。

## Changes

全局技能增加 `proposal`、`exploration` 及其交付要求。仓库移除本地副本及同名技能的会话启动入口，GitHub 增加 `proposal` 标签。

## Alternatives considered

继续维护仓库副本可以单独调整流程，但每次上游更新时需要维护两份实现，同名调用也依赖启动方式。

## Consequences

本项目只加载用户级 `triage`。其他仓库可按自身标签映射采用新增类型。全局技能仍由上游安装源跟踪，更新覆盖本地定制时需重新应用这些改动。

## Verification

变更时核对项目的技能发现结果、GitHub 类型标签和四类工单的交付目标。分诊状态继续由原有分诊标签维护。
