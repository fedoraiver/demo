# Bevy 插件使用文档

本文档索引面向在项目中接入和维护插件的开发者。示例使用项目锁定的 Bevy 0.20.1。依赖声明和实际解析版本见 [Cargo.toml](../../Cargo.toml) 与 [Cargo.lock](../../Cargo.lock)。

| 插件 | 版本 | 用途 |
| --- | --- | --- |
| [bevy_enhanced_input](bevy_enhanced_input/README.md) | 0.27.0 | 将设备输入映射为按 Context 求值的 Action |
| [bevy_framepace](bevy_framepace/README.md) | 0.23.0 | 限制渲染帧率并调整帧间等待 |
| [avian3d](avian3d/README.md) | 0.8.0 | 3D 刚体模拟、碰撞检测与 Spatial Query |
| [bevy_seedling](bevy_seedling/README.md) | 0.9.0 | 音频采样播放、节点和混音 |

项目的数据归属和 ECS 实现约定见 [Bevy ECS 开发规范](../bevy_ecs/README.md)。应用装配与模块职责见 [Bevy App 与项目模块](../architecture/README.md)。
