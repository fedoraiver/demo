# Avian3D 碰撞与空间查询

## 碰撞体、碰撞层与事件

`Collider` 提供碰撞几何。刚体与碰撞体可以在同一实体，也可通过 `ColliderOf` 将多个碰撞体附加到一个刚体。Avian 默认沿实体层级寻找最近的刚体，也接受显式设置的 `ColliderOf { body }`。碰撞检测会跳过属于同一刚体的碰撞体对。查询返回命中的碰撞体实体，需要所属刚体时读取 `ColliderOf.body`。 [ColliderOf](https://docs.rs/avian3d/0.8.0/avian3d/collision/collider/collider_hierarchy/struct.ColliderOf.html) · [项目持物关系](../../architecture/item_interaction.md#持有关系与生命周期)

`CollisionLayers::new(memberships, filters)` 分别声明碰撞体归属的层和允许对方归属的层。两个碰撞体都须接受对方，等价于双方的 `CollisionLayers::interacts_with` 返回 `true`。未设层的碰撞体使用默认成员层、接受所有层。 [CollisionLayers](https://docs.rs/avian3d/0.8.0/avian3d/collision/collider/struct.CollisionLayers.html)

`Sensor` 将该碰撞体的接触处理限制为重叠检测，空间查询仍可命中它。需要接触开始和结束通知时，在碰撞体上加 `CollisionEventsEnabled`，再通过 `MessageReader<CollisionStart>` 或 `MessageReader<CollisionEnd>` 读取通知。`ColliderDisabled` 可暂时停用碰撞体并保留其形状组件。 [碰撞事件](https://docs.rs/avian3d/0.8.0/avian3d/collision/index.html#collision-events) · [ColliderDisabled](https://docs.rs/avian3d/0.8.0/avian3d/collision/collider/struct.ColliderDisabled.html)

高速刚体可通过连续碰撞检测降低单步穿过薄障碍的风险。`SweptCcd` 扫掠刚体的运动路径，`SpeculativeCcd` 按速度扩展碰撞候选。`SweptCcd` 的默认过滤器覆盖静态与运动学刚体，要扫掠动态刚体时还须将其加入过滤器。 [CCD](https://docs.rs/avian3d/0.8.0/avian3d/dynamics/ccd/index.html) · [项目碰撞配置与回归](../../architecture/physics.md#碰撞检测与重力)

## 射线和形状扫掠

在系统中通过 `SpatialQuery` 发起即时查询。`cast_ray` 和 `cast_shape` 返回满足过滤条件的最近命中。下面的系统可接到[落地示例](usage.md#无窗口验证落地)中，注册在 `FixedPostUpdate` 并用 `.after(PhysicsSystems::Writeback)` 排在回写之后。从 `(2, 2, 0)` 向下发射会避开落球，命中地面。 [SpatialQuery](https://docs.rs/avian3d/0.8.0/avian3d/spatial_query/struct.SpatialQuery.html)

```rust
use avian3d::prelude::*;
use bevy::prelude::*;

fn probe_floor(spatial: SpatialQuery) {
    let origin = Vec3::new(2.0, 2.0, 0.0);
    let direction = Dir3::NEG_Y;
    let filter = SpatialQueryFilter::default();
    let ray = spatial.cast_ray(origin, direction, 3.0, true, &filter);
    let sphere = spatial.cast_shape(
        &Collider::sphere(0.25),
        origin,
        Quat::IDENTITY,
        direction,
        &ShapeCastConfig::from_max_distance(3.0),
        &filter,
    );

    let ray_distance = ray.unwrap().distance;
    let sphere_hit = sphere.unwrap();
    assert!((ray_distance - 2.0).abs() < 0.01);
    assert!((sphere_hit.distance - 1.75).abs() < 0.01);
    assert!(sphere_hit.normal1.y > 0.99);
}
```

`cast_ray` 的 `solid = true` 使位于碰撞体内的射线起点以距离零命中。`cast_shape` 沿单位方向平移指定形状，整段使用同一朝向。`ShapeHitData.distance` 表示形状已移动的距离，`normal1` 是命中表面朝外的世界空间法线。使用 `ShapeCastConfig::from_max_distance` 时，形状若在起点穿入就报告零距离命中，同时计算接触几何。形状在途中转动时，可用支持旋转的窄阶段查询检查整段路径。 [ShapeCastConfig](https://docs.rs/avian3d/0.8.0/avian3d/spatial_query/struct.ShapeCastConfig.html) · [ShapeHitData](https://docs.rs/avian3d/0.8.0/avian3d/spatial_query/struct.ShapeHitData.html) · [项目转向路径检查](../../architecture/item_interaction.md#持有关系与生命周期)

## 过滤条件与索引时机

`SpatialQueryFilter::from_mask` 只匹配目标的 `memberships`，`from_excluded_entities` 和 `with_excluded_entities` 排除给定的碰撞体实体。要复现物理碰撞层的双向规则，应对候选调用 `CollisionLayers::interacts_with`。要排除复合刚体，应排除各碰撞体实体，或者按 `ColliderOf.body` 过滤候选。若还要检查命中法线，可遍历 `shape_hits_callback`。0.8.0 的实现逐棵碰撞树调用，回调返回 `false` 只终止当前树，而且多命中顺序无保证。 [SpatialQueryFilter](https://docs.rs/avian3d/0.8.0/avian3d/spatial_query/struct.SpatialQueryFilter.html) · [shape_hits_callback 源码](https://docs.rs/avian3d/0.8.0/src/avian3d/spatial_query/system_param.rs.html) · [项目接地判定](../../architecture/character.md#接地移动与跳跃)

`aabb_intersections_with_aabb_callback` 返回包围盒重叠的候选。判断真实形状是否接触，需进一步进行窄阶段几何检查。`SpatialQuery` 使用 Avian 的碰撞树和碰撞体世界位姿。直接修改 `Transform`、碰撞层或碰撞归属后，查询同一步的数据前应确认命令已应用，且物理位姿和空间索引已在相应阶段更新。 [AABB 查询](https://docs.rs/avian3d/0.8.0/avian3d/spatial_query/struct.SpatialQuery.html#method.aabb_intersections_with_aabb_callback) · [固定步与系统顺序](simulation.md#固定步与系统顺序)
