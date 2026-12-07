# Avian3D 接入与最小示例

## 使用仓库的依赖配置

仓库关闭 `avian3d` 的默认 features，显式启用 `3d` 和 `parry-f32`。`parry-f32` 同时启用 `default-collider`，提供本指南使用的 `Collider` 和空间查询。`PhysicsDebugPlugin` 需要额外启用 `debug-plugin` 并单独安装。 [仓库配置](../../../Cargo.toml) · [Avian 0.8.0 features](https://docs.rs/avian3d/0.8.0/avian3d/#feature-flags)

仓库的应用通过 `GamePhysicsPlugin` 安装 `PhysicsPlugins`。编写独立实验时，可像下一节一样直接安装 `PhysicsPlugins::default()`。 [项目物理架构](../../architecture/physics.md) · [PhysicsPlugins](https://docs.rs/avian3d/0.8.0/avian3d/struct.PhysicsPlugins.html)

## 无窗口验证落地

在使用 Bevy `0.20.1` 和上述 Avian 配置的独立入口中，安装 `MinimalPlugins` 提供时间设施，并安装 `TransformPlugin` 提供变换传播。示例将静态地面的顶面设在 `y = 0`，从 `y = 2` 释放半径为 `0.5` 的动态球。`Collider::cuboid` 接收三个方向的完整边长。 [Collider](https://docs.rs/avian3d/0.8.0/avian3d/collision/collider/struct.Collider.html#method.cuboid)

```rust
use avian3d::prelude::*;
use bevy::{prelude::*, time::TimeUpdateStrategy};

fn main() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin, PhysicsPlugins::default()))
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.finish();
    app.cleanup();

    app.world_mut().spawn((
        Name::new("Floor"),
        RigidBody::Static,
        Collider::cuboid(8.0, 1.0, 8.0),
        Transform::from_xyz(0.0, -0.5, 0.0),
    ));
    let ball = app
        .world_mut()
        .spawn((
            Name::new("Ball"),
            RigidBody::Dynamic,
            Collider::sphere(0.5),
            Transform::from_xyz(0.0, 2.0, 0.0),
        ))
        .id();

    for _ in 0..120 {
        app.update();
    }

    let ball_y = app.world().get::<Position>(ball).unwrap().0.y;
    assert!((ball_y - 0.5).abs() < 0.05, "ball y = {ball_y}");
}
```

手动使用 `App::update()` 时，先调用 `finish()` 和 `cleanup()` 完成插件初始化。首次更新建立时钟基准，随后 `TimeUpdateStrategy::FixedTimesteps(1)` 在本例中每次更新推进一个固定步。最终断言检查球心是否停在地面上方约一个半径处。 [首次时钟更新](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_time/src/real.rs#L99-L105) · [TimeUpdateStrategy](https://docs.rs/bevy/0.20.1/bevy/time/enum.TimeUpdateStrategy.html#variant.FixedTimesteps) · [项目物理测试](../../testing/physics.md)

需要读取或改变运动状态时，参见[模拟、位姿与调度](simulation.md)。需要检查路径或支撑面时，参见[碰撞与空间查询](collision-and-queries.md#射线和形状扫掠)。
