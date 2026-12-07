# Avian3D

本组文档面向使用 Avian 编写 Bevy 系统的开发者，适用于仓库锁定的 Bevy `0.20.1` 和 `avian3d` `0.8.0`。升级时以 [Cargo.toml](../../../Cargo.toml) 和 [Cargo.lock](../../../Cargo.lock) 为准。

- [接入与最小示例](usage.md)演示如何安装插件、创建刚体和碰撞体，并在无窗口应用中推进物理。
- [模拟、位姿与调度](simulation.md)说明力与冲量、物理时钟、固定步内的顺序，以及读取真实位姿的时机。
- [碰撞与空间查询](collision-and-queries.md)说明碰撞归属、碰撞层、事件，以及射线、形状扫掠和候选筛选。

项目中的装配与运行约定见[物理架构](../../architecture/physics.md)和[应用流程架构](../../architecture/game_flow.md)。完整 API 见 [Avian3D 0.8.0 文档](https://docs.rs/avian3d/0.8.0/avian3d/)。
