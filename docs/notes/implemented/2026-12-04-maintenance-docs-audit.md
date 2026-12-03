# Agent Note: 核对仓库维护文档

Status: implemented

## Decision

用源码、配置和测试核对维护文档的现行事实，以开始审查时的工作区为基线。跨模块机制和验收条件在各自的归属文档说明，历史笔记保留当时的结论。

## Changes

将共享的连续碰撞检测说明归入[物理架构](../../architecture/physics.md#碰撞检测与重力)。补正[设置读写测试](../../testing/settings.md)、[无窗验收](../../testing/README.md#输入截图与收尾)、[菜单音效](../../assets/audio/events.md)和[玩家指南](../../player-guide.md)的行为与验证边界。验收证据的引用和记录位置沿用[开发记录约定](../README.md)。

## Verification

依据本地文件、锁定依赖和静态脚本核对文档。本地链接和锚点检查通过。实机表现及外部来源另行验证。
