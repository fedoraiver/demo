# Agent Note: 赫尔辛基街区空气墙

Status: implemented

## Problem

玩家走到赫尔辛基街区的裁切线时需要被挡住，以免从地图外落下。这项决定更新了[街区导入记录](2026-11-30-helsinki-map.md)中的边界行为。

## Decision

沿地图四侧添加不可见的静态碰撞体，内壁与实际裁切线对齐。四角的墙体互相重叠。墙体上下各覆盖到地图高程范围外 10 米，使沿地面移动和跳跃都受边界约束。

## Changes

[场景装配](../../../src/scene_assembly/helsinki.rs)从地图顶点取得边界，开局将四面空气墙挂到地图根下。墙面沿用世界碰撞层，暂停时保留，返回主菜单时随地图清理。

## Alternatives considered

钳制角色坐标也能限制出界，需要额外同步角色、物品和物理写回。静态碰撞体复用既有的碰撞与携带机制。

## Consequences

玩家可以走到裁切线前并贴墙移动。港湾水面仅提供渲染，走入水域仍会下落。

## Verification

[场景测试](../../testing/scene_assembly.md)覆盖四侧步行、南侧跳跃、墙体无网格和重开清理。[应用验收](../../testing/app-acceptance.md#人物移动与镜头)用真实按键检查南侧空气墙的阻挡及暂停和重开。
