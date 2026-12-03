# Agent Note: 按 Issue 归属和实施状态维护开发记录

Status: implemented

## Decision

以关联 Issue 作为有工单任务的开发记录。没有关联 Issue 时维护 Agent Note。实施完成后放入 `implemented/`，维护者可在合适时移入 `archived/`，两处都表示已实施。文首呈现方案、决定或否决结论，后附所需细节。

## Problem

[原记录约定](../archived/2026-11-14-agent-development-notes.md)对所有任务使用 Notes。按 Issue 归属确定记录位置后，一个任务有一个开发记录入口。已实施的笔记可移动存放，合入和当前适用性分别由对应改动和现行依据说明。

## Changes

更新 [Notes 约定](../README.md)、[仓库开发指南](../../../AGENTS.md#conventions)和[工单约定](../../issue-tracker.md)。此前将 26 份历史笔记移入 [`archived/`](../archived/)，保留文件名、历史结论和证据链接。审查时从两个目录查找已实施记录。仅用于确认功能移除的检查留作当次验证，结论写入开发记录。长期回归覆盖现行行为。 [审查与取舍](../../../.agents/skills/review-docs/references/review-rules.md) · [测试指南](../../testing/README.md#按变更类型选择检查)

## Verification

本地文档链接、锚点与 Skill 结构检查通过。独立场景审查区分了仅确认旧入口移除的检查，与仍有效的拒绝和设置兼容契约。
